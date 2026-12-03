//! Whitespace layout over compiler tokens; comments remain byte-exact pieces.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{FILE_BYTES, Files, TOTAL_BYTES, portable_relative};
use crate::support::source::parse_diagnostic;
use qleisli::frontend::ast::{Module, Span};
use qleisli::frontend::documentation::{DocComment, DocumentedModule};
use qleisli::frontend::lexer::{TokenKind, lex};
use qleisli::frontend::parser::parse_documented_module;

use super::editor::{LineRange, SourceLines};
use super::{error, source_text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormatStyle {
    #[default]
    Legacy,
    Standard,
}

impl FormatStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "legacy" => Some(Self::Legacy),
            "standard" => Some(Self::Standard),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Standard => "standard",
        }
    }
}

#[derive(PartialEq, Eq)]
enum Piece<'a> {
    Token(TokenKind, &'a str),
    Comment(&'a str),
}

struct SpannedPiece<'a> {
    start: usize,
    piece: Piece<'a>,
}

impl SpannedPiece<'_> {
    fn span(&self) -> Span {
        let text = match &self.piece {
            Piece::Token(_, text) | Piece::Comment(text) => text,
        };
        Span::new(self.start, self.start + text.len())
    }
}

#[derive(Default)]
struct SourcePieces<'a> {
    items: Vec<SpannedPiece<'a>>,
    // Only layout whitespace can change. Tokens and comments retain their bytes.
    first_layout_newline: Option<&'static str>,
    layout_has_lf: bool,
    layout_has_crlf: bool,
}

impl SourcePieces<'_> {
    fn layout_newline(&self) -> &'static str {
        self.first_layout_newline.unwrap_or("\n")
    }
}

fn pieces(source: &str) -> Result<SourcePieces<'_>, Diagnostic> {
    let tokens = lex(source).map_err(|failure| error(failure.to_string()))?;
    let mut result = SourcePieces::default();
    let mut cursor = 0;
    for token in tokens {
        let gap = &source[cursor..token.span.start];
        let mut position = 0;
        while position < gap.len() {
            if gap[position..].starts_with("//") {
                let end = gap[position..]
                    .find('\n')
                    .map_or(gap.len(), |offset| position + offset);
                let end = if gap[..end].ends_with('\r') {
                    end - 1
                } else {
                    end
                };
                result.items.push(SpannedPiece {
                    start: cursor + position,
                    piece: Piece::Comment(&gap[position..end]),
                });
                position = end;
            } else if gap[position..].starts_with("/*") {
                let start = position;
                position += 2;
                let mut depth = 1;
                while depth > 0 {
                    if gap[position..].starts_with("/*") {
                        depth += 1;
                        position += 2;
                    } else if gap[position..].starts_with("*/") {
                        depth -= 1;
                        position += 2;
                    } else {
                        position += gap[position..]
                            .chars()
                            .next()
                            .expect("parsed comment")
                            .len_utf8();
                    }
                }
                result.items.push(SpannedPiece {
                    start: cursor + start,
                    piece: Piece::Comment(&gap[start..position]),
                });
            } else {
                let ch = gap[position..].chars().next().expect("gap character");
                if ch == '\n' {
                    let crlf = gap[..position].ends_with('\r');
                    result
                        .first_layout_newline
                        .get_or_insert(if crlf { "\r\n" } else { "\n" });
                    result.layout_has_crlf |= crlf;
                    result.layout_has_lf |= !crlf;
                }
                position += ch.len_utf8();
            }
        }
        if token.kind != TokenKind::Eof {
            result.items.push(SpannedPiece {
                start: token.span.start,
                piece: Piece::Token(token.kind, &source[token.span.start..token.span.end]),
            });
        }
        cursor = token.span.end;
    }
    Ok(result)
}

struct Writer<'a> {
    output: String,
    newline: &'a str,
    column: usize,
    line_start: bool,
}

impl<'a> Writer<'a> {
    fn new(newline: &'a str) -> Self {
        Self {
            output: String::new(),
            newline,
            column: 0,
            line_start: true,
        }
    }

    fn newline(&mut self) {
        if !self.line_start {
            self.output.push_str(self.newline);
            self.column = 0;
            self.line_start = true;
        }
    }

    fn write(&mut self, text: &str, indent: usize, space: bool) {
        if self.line_start {
            self.output.push_str(&"    ".repeat(indent));
            self.column = indent * 4;
            self.line_start = false;
        } else if space {
            self.output.push(' ');
            self.column += 1;
        }
        self.output.push_str(text);
        if let Some((_, last)) = text.rsplit_once('\n') {
            self.column = last.chars().count();
            self.line_start = last.is_empty();
        } else {
            self.column += text.chars().count();
        }
    }
}

fn space_before(previous: Option<&TokenKind>, current: &TokenKind) -> bool {
    use TokenKind::*;
    if matches!((previous, current), (Some(Hash), HeaderBang)) {
        return false;
    }
    if matches!(
        current,
        RParen | RBracket | RAngle | Comma | Colon | DoubleColon | Semicolon | LAngle | LBracket
    ) {
        return false;
    }
    let Some(previous) = previous else {
        return false;
    };
    if matches!(current, LParen) {
        return matches!(previous, If | Qif | Qmatch);
    }
    !matches!(previous, LParen | LBracket | LAngle | DoubleColon)
}

const LINE_WIDTH: usize = 100;

fn compact_space(previous: Option<&TokenKind>, current: &TokenKind) -> bool {
    previous != Some(&TokenKind::LBrace)
        && *current != TokenKind::RBrace
        && space_before(previous, current)
}

fn standard_space(previous: Option<&TokenKind>, current: &TokenKind) -> bool {
    use TokenKind::*;
    if *current == Dot || previous == Some(&Dot) {
        return false;
    }
    if *current == LParen
        && matches!(
            previous,
            Some(Colon | Comma | Arrow | FatArrow | Equals | LeftArrow | Let | And | Xor | Not)
        )
    {
        return true;
    }
    space_before(previous, current)
}

#[derive(Clone, Copy, Default)]
struct Layout {
    before: bool,
    after: bool,
    compact: bool,
    starts_import: bool,
}

fn compact_import(items: &[SpannedPiece<'_>]) -> bool {
    let mut previous = None;
    let mut width = 0;
    for item in items {
        let Piece::Token(kind, spelling) = &item.piece else {
            return false;
        };
        width += usize::from(compact_space(previous, kind)) + spelling.chars().count();
        if width > LINE_WIDTH {
            return false;
        }
        previous = Some(kind);
    }
    true
}

enum Delimiter {
    Paren { coherent_head: bool },
    Bracket,
    Brace { list: bool },
}

fn standard_layout(items: &[SpannedPiece<'_>], module: &Module) -> Vec<Layout> {
    use TokenKind::*;
    let mut layout = vec![Layout::default(); items.len()];
    let mut previous_import = None;
    for import in &module.uses {
        // Grouped imports share one written statement span across all their leaves.
        if previous_import == Some(import.span) {
            continue;
        }
        previous_import = Some(import.span);
        let start = items.partition_point(|item| item.start < import.span.start);
        let end = items.partition_point(|item| item.start < import.span.end);
        layout[start].starts_import = true;
        let compact = compact_import(&items[start..end]);
        for (item, mark) in items[start..end].iter().zip(&mut layout[start..end]) {
            mark.compact = compact;
            mark.after = !compact && matches!(item.piece, Piece::Token(Comma, _));
        }
    }
    for member in module.type_decls.iter().flat_map(|ty| ty.member_spans()) {
        let index = items.partition_point(|item| item.start < member.start);
        layout[index].before = true;
    }

    let mut delimiters = Vec::new();
    let mut previous: Option<&TokenKind> = None;
    let mut coherent_brace = false;
    for (index, item) in items.iter().enumerate() {
        let Piece::Token(kind, _) = &item.piece else {
            continue;
        };
        let follows_coherent_head = std::mem::take(&mut coherent_brace);
        match kind {
            LParen => delimiters.push(Delimiter::Paren {
                coherent_head: matches!(previous, Some(Qif | Qmatch)),
            }),
            LBracket => delimiters.push(Delimiter::Bracket),
            LBrace => {
                // In a parsed module a brace with an identifier and colon starts
                // a record literal. Declaration members use their AST spans above.
                let mut tokens = items[index + 1..]
                    .iter()
                    .filter_map(|item| match &item.piece {
                        Piece::Token(kind, _) => Some(kind),
                        Piece::Comment(_) => None,
                    });
                let record = matches!(
                    (tokens.next(), tokens.next()),
                    (Some(Ident(_)), Some(Colon))
                );
                delimiters.push(Delimiter::Brace {
                    list: follows_coherent_head || record,
                });
            }
            RParen | RBracket | RBrace => {
                coherent_brace = matches!(
                    delimiters.pop(),
                    Some(Delimiter::Paren {
                        coherent_head: true
                    })
                );
            }
            Comma if matches!(delimiters.last(), Some(Delimiter::Brace { list: true })) => {
                layout[index].after = true;
            }
            _ => {}
        }
        previous = Some(kind);
    }
    layout
}

/// In the linked grammar, angle comparisons occur only in a `requires`
/// clause or after `if static`. Neither predicate context contains braces
/// or type arguments before its opening body brace.
fn angle_comparisons(items: &[SpannedPiece<'_>]) -> Vec<bool> {
    use TokenKind::*;
    let mut predicate = false;
    let mut previous = None;
    items
        .iter()
        .map(|item| {
            let Piece::Token(kind, _) = &item.piece else {
                return false;
            };
            match kind {
                Requires => predicate = true,
                Static if previous == Some(&If) => predicate = true,
                LBrace => predicate = false,
                _ => {}
            }
            previous = Some(kind);
            predicate && matches!(kind, LAngle | RAngle)
        })
        .collect()
}

fn format_source(source: &SourcePieces<'_>, module: &Module, style: FormatStyle) -> String {
    let mut writer = Writer::new(source.layout_newline());
    let mut blocks = 0usize;
    let mut delimiters = 0usize;
    let mut module_header = false;
    let mut previous = None;
    let source_pieces = &source.items;
    let comparisons = angle_comparisons(source_pieces);
    let mut previous_comparison = false;
    let layout = (style == FormatStyle::Standard).then(|| standard_layout(source_pieces, module));
    let spacing = |previous: Option<&TokenKind>, kind: &TokenKind, beside_angle_comparison| {
        beside_angle_comparison
            || match style {
                FormatStyle::Legacy => space_before(previous, kind),
                FormatStyle::Standard => standard_space(previous, kind),
            }
    };
    // Include adjacent punctuation in the width of each breakable token group.
    let mut widths = vec![0usize; source_pieces.len()];
    for index in (0..source_pieces.len()).rev() {
        if let Piece::Token(kind, spelling) = &source_pieces[index].piece {
            widths[index] = spelling.chars().count();
            if let Some(SpannedPiece {
                piece: Piece::Token(next, _),
                ..
            }) = source_pieces.get(index + 1)
            {
                if !spacing(
                    Some(kind),
                    next,
                    comparisons[index] || comparisons[index + 1],
                ) && !matches!(
                    kind,
                    TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon
                ) && *next != TokenKind::RBrace
                {
                    widths[index] += widths[index + 1];
                }
            }
        }
    }
    for (index, piece) in source_pieces.iter().enumerate() {
        let mark = layout
            .as_ref()
            .map_or_else(Layout::default, |layout| layout[index]);
        match &piece.piece {
            Piece::Comment(comment) => {
                writer.newline();
                writer.write(comment, blocks, false);
                writer.newline();
            }
            Piece::Token(kind, spelling) => {
                use TokenKind::*;
                if *kind == Hash {
                    module_header = true;
                }
                if *kind == RBrace && !mark.compact {
                    blocks = blocks.saturating_sub(1);
                    writer.newline();
                } else if !mark.compact
                    && previous == Some(&RBrace)
                    && !matches!(kind, Else | Comma | Semicolon | RParen | RBracket | RAngle)
                {
                    writer.newline();
                }
                if mark.before || mark.starts_import {
                    writer.newline();
                }
                let comparison = comparisons[index];
                if !comparison && matches!(kind, RParen | RBracket | RAngle) {
                    delimiters = delimiters.saturating_sub(1);
                }
                let space = if mark.compact {
                    compact_space(previous, kind)
                } else {
                    spacing(previous, kind, previous_comparison || comparison)
                };
                let breakable = space || matches!(previous, Some(LParen | LBracket));
                let wrap = !mark.compact
                    && !writer.line_start
                    && breakable
                    && writer.column + usize::from(space) + widths[index] > LINE_WIDTH;
                if wrap {
                    writer.newline();
                }
                let indent = blocks
                    + usize::from(wrap || writer.line_start && delimiters > 0 && *kind != RBrace);
                writer.write(spelling, indent, space);
                if !comparison && matches!(kind, LParen | LBracket | LAngle) {
                    delimiters += 1;
                }
                if *kind == LBrace && !mark.compact {
                    blocks += 1;
                    writer.newline();
                } else if *kind == Semicolon || mark.after {
                    writer.newline();
                }
                if module_header && *kind == RBracket {
                    writer.newline();
                    module_header = false;
                }
                previous = Some(kind);
                previous_comparison = comparison;
            }
        }
    }
    writer.newline();
    writer.output
}

#[derive(Clone, Copy)]
enum FileSet {
    Input,
    Candidate,
}

impl FileSet {
    fn limit(self, message: &str) -> Diagnostic {
        let (id, subject) = match self {
            Self::Input => ("limit", "Formatter input"),
            Self::Candidate => ("format_candidate_limit", "Formatted candidate"),
        };
        Diagnostic::error(id, "qlirgo", format!("{subject} {message}"))
    }

    fn account(self, label: &str, bytes: usize, total: &mut usize) -> Result<(), Diagnostic> {
        if bytes as u64 > FILE_BYTES {
            return Err(self.limit(&format!(
                "{label:?} is {bytes} bytes and exceeds the 1 MiB per-file limit ({FILE_BYTES} bytes)."
            )));
        }
        *total += bytes;
        if *total > TOTAL_BYTES {
            return Err(self.limit(&format!(
                "totals {total} bytes through {label:?} and exceeds the 16 MiB aggregate limit ({TOTAL_BYTES} bytes)."
            )));
        }
        Ok(())
    }
}

fn validate_file_set(files: &Files, side: FileSet) -> Result<(), Diagnostic> {
    let mut total = 0;
    if files.len() > 4096 {
        return Err(side.limit(&format!(
            "has {} files and exceeds the 4096-file limit.",
            files.len()
        )));
    }
    for (label, bytes) in files {
        if !label.ends_with(".qli") || portable_relative(Path::new(label))? != *label {
            return Err(error(
                "Formatter source set contains a noncanonical .qli path.",
            ));
        }
        side.account(label, bytes.len(), &mut total)?;
    }
    Ok(())
}

/// Parse every input and produce candidates before permitting any source write.
pub fn format_files(original: &Files) -> Result<Files, Diagnostic> {
    format_files_with_style(original, FormatStyle::Legacy)
}

pub fn format_files_with_style(original: &Files, style: FormatStyle) -> Result<Files, Diagnostic> {
    validate_file_set(original, FileSet::Input)?;
    let mut formatted = Files::new();
    let mut candidate_total = 0;
    for (label, bytes) in original {
        let source = source_text(label, bytes)?;
        let parsed = parse_documented_module(source)
            .map_err(|failure| parse_diagnostic(label, source, &failure))?;
        let candidate = format_source(&pieces(source)?, &parsed.syntax, style).into_bytes();
        FileSet::Candidate.account(label, candidate.len(), &mut candidate_total)?;
        formatted.insert(label.clone(), candidate);
    }
    validate_formatted(original, &formatted)?;
    Ok(formatted)
}

pub(super) struct RangeFormat {
    pub candidate: Vec<u8>,
    pub expanded: LineRange,
    pub recovery: Option<Diagnostic>,
}

pub(super) fn format_selected_lines(
    label: &str,
    bytes: &[u8],
    style: FormatStyle,
    requested: LineRange,
    allow_recovery: bool,
) -> Result<RangeFormat, Diagnostic> {
    let source = source_text(label, bytes)?;
    let lines = SourceLines::new(source);
    lines.validate_range(requested)?;
    let (candidate, expanded, recovery) = match parse_documented_module(source) {
        Ok(parsed) => {
            let (candidate, expanded) =
                format_parsed_selection(label, source, "", &parsed, &lines, style, requested)?;
            (candidate, expanded, None)
        }
        Err(failure) => {
            let diagnostic = parse_diagnostic(label, source, &failure);
            if !allow_recovery {
                return Err(diagnostic);
            }
            let Some((candidate, expanded)) =
                recover_selection(label, source, &lines, style, requested, failure.span.start)?
            else {
                return Err(diagnostic);
            };
            let warning = Diagnostic {
                id: "format_selection_recovered".into(),
                category: "qlirgo".into(),
                severity: "warning".into(),
                message: format!(
                    "Only the validated selection was formatted. The unchanged suffix has a syntax error: {}",
                    diagnostic.message
                ),
                ..diagnostic
            };
            (candidate, expanded, Some(warning))
        }
    };
    Ok(RangeFormat {
        candidate: candidate.into_bytes(),
        expanded,
        recovery,
    })
}

fn format_parsed_selection(
    label: &str,
    source: &str,
    suffix: &str,
    parsed: &DocumentedModule,
    lines: &SourceLines,
    style: FormatStyle,
    requested: LineRange,
) -> Result<(String, LineRange), Diagnostic> {
    let original = pieces(source)?;
    let expanded = lines.expand(requested, range_units(parsed, &original.items));
    let selected = lines.bytes(expanded);
    let first = original
        .items
        .partition_point(|item| item.start < selected.start);
    let end = original
        .items
        .partition_point(|item| item.start < selected.end);
    let mut candidate = String::with_capacity(source.len());
    candidate.push_str(&source[..selected.start]);

    if first != end {
        let complete = format_source(&original, &parsed.syntax, style);
        let formatted = pieces(&complete)?;
        if !same_pieces(&original.items, &formatted.items) {
            return Err(error(format!(
                "Formatter output changed tokens or comments: {label}"
            )));
        }

        // Select the same tokens and comments in the formatter's output. Its
        // leading indentation belongs to the selection, while earlier lines do not.
        let previous_end = first
            .checked_sub(1)
            .map_or(0, |index| formatted.items[index].span().end);
        let first_start = formatted.items[first].start;
        let indent = if first == 0 {
            &complete[..first_start]
        } else {
            complete[previous_end..first_start]
                .rsplit_once('\n')
                .map_or("", |(_, indent)| indent)
        };
        candidate.push_str(indent);
        if selected.end == source.len() {
            candidate.push_str(&complete[first_start..]);
        } else {
            candidate.push_str(&complete[first_start..formatted.items[end - 1].span().end]);
            candidate.push_str(original.layout_newline());
        }
    }
    candidate.push_str(&source[selected.end..]);
    let mut candidate_total = 0;
    FileSet::Candidate.account(label, candidate.len() + suffix.len(), &mut candidate_total)?;
    // Untouched lines can retain mixed line endings. Only the selected bytes
    // come from the canonical layout or its line-ending convention.
    if candidate != source {
        validate_source_candidate(label, parsed, &original.items, &candidate)?;
    }
    candidate.push_str(suffix);
    Ok((candidate, expanded))
}

fn recover_selection(
    label: &str,
    source: &str,
    lines: &SourceLines,
    style: FormatStyle,
    requested: LineRange,
    error_offset: usize,
) -> Result<Option<(String, LineRange)>, Diagnostic> {
    let Ok(original) = pieces(source) else {
        return Ok(None);
    };
    let Some(cut_line) = recovery_boundary(&original.items, lines, error_offset) else {
        return Ok(None);
    };
    if requested.end >= cut_line {
        return Ok(None);
    }
    let (prefix, suffix) = source.split_at(lines.start(cut_line));
    let Ok(parsed) = parse_documented_module(prefix) else {
        return Ok(None);
    };
    let (candidate, expanded) =
        format_parsed_selection(label, prefix, suffix, &parsed, lines, style, requested)?;
    let selection = lines.bytes(expanded);
    let contains_decl = parsed
        .syntax
        .decls
        .iter()
        .map(|item| item.span)
        .chain(parsed.syntax.type_decls.iter().map(|item| item.span))
        .any(|span| selection.start <= span.start && span.end <= selection.end);
    if !contains_decl {
        return Ok(None);
    }
    let formatted = pieces(&candidate)?;
    Ok(same_pieces(&original.items, &formatted.items).then_some((candidate, expanded)))
}

fn recovery_boundary(
    items: &[SpannedPiece<'_>],
    lines: &SourceLines,
    error_offset: usize,
) -> Option<usize> {
    use TokenKind::*;
    let mut delimiters = Vec::new();
    let mut boundary = None;
    for (index, item) in items
        .iter()
        .enumerate()
        .take_while(|(_, item)| item.start < error_offset)
    {
        let Piece::Token(kind, _) = &item.piece else {
            continue;
        };
        match kind {
            LParen => delimiters.push(RParen),
            LBracket => delimiters.push(RBracket),
            LBrace => delimiters.push(RBrace),
            RParen | RBracket | RBrace => {
                delimiters.pop().filter(|expected| expected == kind)?;
            }
            _ => {}
        }
        if delimiters.is_empty() && matches!(kind, RBrace | Semicolon) {
            boundary = Some(index);
        }
    }
    let previous = boundary?;
    let trailing = &items[previous + 1..];
    let first = trailing.first()?;
    let next_token = trailing.iter().find_map(|item| match &item.piece {
        Piece::Token(kind, _) => Some(kind),
        Piece::Comment(_) => None,
    })?;
    if !matches!(
        next_token,
        Pub | Fn
            | Classical
            | Static
            | Isometry
            | Unitary
            | Observe
            | Meaning
            | Enum
            | Struct
            | Use
    ) {
        return None;
    }
    // Keep inter-item comments with the suffix, where they may document its
    // first declaration. A shared physical line leaves no safe splice.
    let line = lines.line_at(first.start);
    (lines.line_at(items[previous].span().end - 1) < line).then_some(line)
}

fn range_units(module: &DocumentedModule, items: &[SpannedPiece<'_>]) -> Vec<Span> {
    let with_docs = |span: Span, comments: &[DocComment]| {
        let start = comments
            .iter()
            .fold(span.start, |start, comment| start.min(comment.span.start));
        Span::new(start, span.end)
    };
    let syntax = &module.syntax;
    let mut units: Vec<_> = syntax
        .uses
        .iter()
        .map(|item| item.span)
        .zip(&module.import_docs)
        .chain(
            syntax
                .type_decls
                .iter()
                .map(|item| item.span)
                .zip(&module.type_declaration_docs),
        )
        .chain(
            syntax
                .decls
                .iter()
                .map(|item| item.span)
                .zip(&module.declaration_docs),
        )
        .map(|(span, comments)| with_docs(span, comments))
        .chain(
            items
                .iter()
                .filter(|item| matches!(item.piece, Piece::Comment(_)))
                .map(SpannedPiece::span),
        )
        .collect();
    if syntax.no_implicit_prelude {
        let header_start = items
            .iter()
            .find(|item| matches!(item.piece, Piece::Token(TokenKind::Hash, _)));
        let header_end = items
            .iter()
            .find(|item| matches!(item.piece, Piece::Token(TokenKind::RBracket, _)));
        if let (Some(start), Some(end)) = (header_start, header_end) {
            units.push(start.span().cover(end.span()));
        }
    }
    units
}

fn docs(comments: &[DocComment]) -> Vec<(qleisli::frontend::documentation::DocStyle, &str)> {
    comments
        .iter()
        .map(|comment| (comment.style, comment.text.as_str()))
        .collect()
}

fn same_pieces(original: &[SpannedPiece<'_>], candidate: &[SpannedPiece<'_>]) -> bool {
    original
        .iter()
        .map(|item| &item.piece)
        .eq(candidate.iter().map(|item| &item.piece))
}

fn validate_source_candidate<'a>(
    label: &str,
    original_ast: &DocumentedModule,
    original: &[SpannedPiece<'_>],
    after: &'a str,
) -> Result<SourcePieces<'a>, Diagnostic> {
    let formatted_ast = parse_documented_module(after)
        .map_err(|_| error(format!("Formatter output does not parse: {label}")))?;
    let candidate = pieces(after)?;
    if !same_pieces(original, &candidate.items) || !same_documentation(original_ast, &formatted_ast)
    {
        return Err(error(format!(
            "Formatter output changed tokens, comments or documentation attachment: {label}"
        )));
    }
    Ok(candidate)
}

fn same_documentation(original: &DocumentedModule, formatted: &DocumentedModule) -> bool {
    docs(&original.module_docs) == docs(&formatted.module_docs)
        && original.declaration_docs.len() == formatted.declaration_docs.len()
        && original.import_docs.len() == formatted.import_docs.len()
        && original
            .declaration_docs
            .iter()
            .zip(&formatted.declaration_docs)
            .all(|(a, b)| docs(a) == docs(b))
        && original
            .import_docs
            .iter()
            .zip(&formatted.import_docs)
            .all(|(a, b)| docs(a) == docs(b))
        && original.type_declaration_docs.len() == formatted.type_declaration_docs.len()
        && original
            .type_declaration_docs
            .iter()
            .zip(&formatted.type_declaration_docs)
            .all(|(a, b)| docs(a) == docs(b))
        && original.type_member_docs.len() == formatted.type_member_docs.len()
        && original
            .type_member_docs
            .iter()
            .zip(&formatted.type_member_docs)
            .all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| docs(a) == docs(b)))
}

/// Validate the file set, syntax, preserved pieces, documentation attachment and layout line endings.
pub fn validate_formatted(original: &Files, formatted: &Files) -> Result<(), Diagnostic> {
    validate_file_set(original, FileSet::Input)?;
    validate_file_set(formatted, FileSet::Candidate)?;
    if !original.keys().eq(formatted.keys()) {
        return Err(error("Formatter output changed the source file set."));
    }
    for (label, bytes) in original {
        let before = source_text(label, bytes)?;
        let after = source_text(label, &formatted[label])?;
        let original_ast = parse_documented_module(before)
            .map_err(|failure| parse_diagnostic(label, before, &failure))?;
        if before == after {
            continue;
        }
        let original = pieces(before)?;
        let candidate = validate_source_candidate(label, &original_ast, &original.items, after)?;
        let wrong_line_endings = if original.layout_newline() == "\r\n" {
            candidate.layout_has_lf
        } else {
            candidate.layout_has_crlf
        };
        if wrong_line_endings {
            return Err(error(format!(
                "Formatter output changed layout line endings: {label}"
            )));
        }
    }
    Ok(())
}

pub fn changed_files(original: &Files, formatted: &Files) -> Vec<String> {
    original
        .iter()
        .filter(|(label, bytes)| formatted.get(*label) != Some(*bytes))
        .map(|(label, _)| label.clone())
        .collect()
}

fn unique_line_positions<'a>(lines: &[&'a str]) -> HashMap<&'a str, Option<usize>> {
    let mut positions = HashMap::new();
    for (index, &line) in lines.iter().enumerate() {
        positions
            .entry(line)
            .and_modify(|position| *position = None)
            .or_insert(Some(index));
    }
    positions
}

// Match equal lines in order. Unique lines can reestablish alignment after an
// insertion or deletion. Nearby matches and indexed pairs realign repeated
// lines without searching for a minimum edit.
fn changed_hunks(before: &[&str], after: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let before_end = before.len() - suffix;
    let after_end = after.len() - suffix;
    let before_positions = unique_line_positions(&before[prefix..before_end]);
    let after_positions = unique_line_positions(&after[prefix..after_end]);

    let mut hunks = Vec::new();
    let mut before_start = prefix;
    let mut after_start = prefix;
    let mut after_pairs = None;
    for (offset, &line) in before[prefix..before_end].iter().enumerate() {
        let before_index = prefix + offset;
        let aligned = after_start + (before_index - before_start);
        let after_index = if aligned < after_end && after[aligned] == line {
            aligned
        } else if let (Some(Some(_)), Some(Some(index))) =
            (before_positions.get(line), after_positions.get(line))
        {
            let index = prefix + index;
            if index < after_start {
                continue;
            }
            index
        } else {
            const WINDOW: usize = 4;
            let lower = after_start.max(aligned.saturating_sub(WINDOW));
            let upper = after_end.min(aligned + WINDOW + 1);
            let nearby = after
                .get(lower..upper)
                .and_then(|nearby| nearby.iter().position(|&candidate| candidate == line))
                .map(|offset| lower + offset);
            let matched = nearby.or_else(|| {
                if !after_positions.contains_key(line) {
                    return None;
                }
                let next = *before[..before_end].get(before_index + 1)?;
                // Require a run of equal lines before jumping past the local window.
                let positions = after_pairs.get_or_insert_with(|| {
                    let mut positions = HashMap::<_, Vec<_>>::new();
                    for (offset, pair) in after[prefix..after_end].windows(2).enumerate() {
                        positions
                            .entry((pair[0], pair[1]))
                            .or_default()
                            .push(prefix + offset);
                    }
                    positions
                });
                let indexes = positions.get(&(line, next))?;
                indexes
                    .get(indexes.partition_point(|&index| index < after_start))
                    .copied()
            });
            let Some(index) = matched else {
                continue;
            };
            index
        };
        if before_start != before_index || after_start != after_index {
            hunks.push((before_start..before_index, after_start..after_index));
        }
        before_start = before_index + 1;
        after_start = after_index + 1;
    }
    if before_start != before_end || after_start != after_end {
        hunks.push((before_start..before_end, after_start..after_end));
    }
    hunks
}

const DIFF_LIMIT: usize = 64 * 1024;
const DIFF_TRUNCATED: &str = "... diff truncated ...\n";

fn append_diff(output: &mut String, parts: &[&str]) -> bool {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    if output.len() + length + DIFF_TRUNCATED.len() > DIFF_LIMIT {
        output.push_str(DIFF_TRUNCATED);
        return false;
    }
    for part in parts {
        output.push_str(part);
    }
    true
}

/// Render changed line ranges in order, with at most 64 KiB of UTF-8 output.
pub fn diff(original: &Files, formatted: &Files) -> String {
    let mut output = String::new();
    for label in changed_files(original, formatted) {
        let before_text = String::from_utf8_lossy(&original[&label]);
        let after_text = formatted
            .get(&label)
            .map_or_else(|| "".into(), |bytes| String::from_utf8_lossy(bytes));
        let before: Vec<_> = before_text.split_inclusive('\n').collect();
        let after: Vec<_> = after_text.split_inclusive('\n').collect();
        if !append_diff(&mut output, &["--- a/", &label, "\n+++ b/", &label, "\n"]) {
            return output;
        }
        for (removed, added) in changed_hunks(&before, &after) {
            let header = format!(
                "@@ -{},{} +{},{} @@\n",
                removed.start + usize::from(!removed.is_empty()),
                removed.len(),
                added.start + usize::from(!added.is_empty()),
                added.len(),
            );
            if !append_diff(&mut output, &[&header]) {
                return output;
            }
            for (marker, lines) in [("-", &before[removed]), ("+", &after[added])] {
                for line in lines {
                    let (content, annotation) = if let Some(content) = line.strip_suffix("\r\n") {
                        (content, "\\ CRLF line ending\n")
                    } else {
                        (line.strip_suffix('\n').unwrap_or(line), "")
                    };
                    if !append_diff(&mut output, &[marker, content, "\n", annotation]) {
                        return output;
                    }
                }
            }
        }
        if before_text.ends_with('\n') != after_text.ends_with('\n')
            && !append_diff(&mut output, &["\\ No newline at end of original file\n"])
        {
            return output;
        }
    }
    output
}
