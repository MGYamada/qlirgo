//! Whitespace layout over compiler tokens; comments remain byte-exact pieces.

use std::path::Path;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{FILE_BYTES, Files, TOTAL_BYTES, portable_relative};
use crate::support::source::parse_diagnostic;
use qleisli::frontend::ast::Module;
use qleisli::frontend::documentation::{DocComment, DocumentedModule};
use qleisli::frontend::lexer::{TokenKind, lex};
use qleisli::frontend::parser::parse_documented_module;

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

#[derive(Default)]
struct SourcePieces<'a> {
    items: Vec<SpannedPiece<'a>>,
    // Only layout whitespace can change. Tokens and comments retain their bytes.
    layout_has_lf: bool,
    layout_has_crlf: bool,
}

fn is_crlf(source: &str, lf: usize) -> bool {
    source[..lf].ends_with('\r')
}

fn layout_uses_crlf(source: &str) -> bool {
    source.find('\n').is_some_and(|lf| is_crlf(source, lf))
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
                    let crlf = is_crlf(source, cursor + position);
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

fn format_source(source: &str, module: &Module, style: FormatStyle) -> Result<Vec<u8>, Diagnostic> {
    let newline = if layout_uses_crlf(source) {
        "\r\n"
    } else {
        "\n"
    };
    let mut writer = Writer::new(newline);
    let mut blocks = 0usize;
    let mut delimiters = 0usize;
    let mut module_header = false;
    let mut previous = None;
    let source_pieces = pieces(source)?.items;
    let layout = (style == FormatStyle::Standard).then(|| standard_layout(&source_pieces, module));
    let spacing: fn(Option<&TokenKind>, &TokenKind) -> bool = match style {
        FormatStyle::Legacy => space_before,
        FormatStyle::Standard => standard_space,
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
                if !spacing(Some(kind), next)
                    && !matches!(
                        kind,
                        TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon
                    )
                    && *next != TokenKind::RBrace
                {
                    widths[index] += widths[index + 1];
                }
            }
        }
    }
    for (index, piece) in source_pieces.into_iter().enumerate() {
        let mark = layout
            .as_ref()
            .map_or_else(Layout::default, |layout| layout[index]);
        match piece.piece {
            Piece::Comment(comment) => {
                writer.newline();
                writer.write(comment, blocks, false);
                writer.newline();
            }
            Piece::Token(kind, spelling) => {
                use TokenKind::*;
                if kind == Hash {
                    module_header = true;
                }
                if kind == RBrace && !mark.compact {
                    blocks = blocks.saturating_sub(1);
                    writer.newline();
                } else if !mark.compact
                    && previous == Some(RBrace)
                    && !matches!(kind, Else | Comma | Semicolon | RParen | RBracket | RAngle)
                {
                    writer.newline();
                }
                if mark.starts_import {
                    // A top-level import starts outside the preceding declaration.
                    delimiters = 0;
                }
                if mark.before || mark.starts_import {
                    writer.newline();
                }
                if matches!(kind, RParen | RBracket | RAngle) {
                    delimiters = delimiters.saturating_sub(1);
                }
                let space = if mark.compact {
                    compact_space(previous.as_ref(), &kind)
                } else {
                    spacing(previous.as_ref(), &kind)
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
                    + usize::from(wrap || writer.line_start && delimiters > 0 && kind != RBrace);
                writer.write(spelling, indent, space);
                if matches!(kind, LParen | LBracket | LAngle) {
                    delimiters += 1;
                }
                if kind == LBrace && !mark.compact {
                    blocks += 1;
                    writer.newline();
                } else if kind == Semicolon || mark.after {
                    writer.newline();
                }
                if module_header && kind == RBracket {
                    writer.newline();
                    module_header = false;
                }
                previous = Some(kind);
            }
        }
    }
    writer.newline();
    Ok(writer.output.into_bytes())
}

fn validate_file_set(files: &Files) -> Result<(), Diagnostic> {
    let mut total = 0usize;
    if files.len() > 4096 {
        return Err(error("Too many source files."));
    }
    for (label, bytes) in files {
        if !label.ends_with(".qli") || portable_relative(Path::new(label))? != *label {
            return Err(error("Formatter input contains a noncanonical .qli path."));
        }
        total = total
            .checked_add(bytes.len())
            .ok_or_else(|| error("Source byte accounting overflow."))?;
        if bytes.len() as u64 > FILE_BYTES || total > TOTAL_BYTES {
            return Err(error("Formatter input exceeds source byte limits."));
        }
    }
    Ok(())
}

/// Parse every input and produce candidates before permitting any source write.
pub fn format_files(original: &Files) -> Result<Files, Diagnostic> {
    format_files_with_style(original, FormatStyle::Legacy)
}

pub fn format_files_with_style(original: &Files, style: FormatStyle) -> Result<Files, Diagnostic> {
    validate_file_set(original)?;
    let mut formatted = Files::new();
    for (label, bytes) in original {
        let source = source_text(label, bytes)?;
        let parsed = parse_documented_module(source)
            .map_err(|failure| parse_diagnostic(label, source, &failure))?;
        formatted.insert(label.clone(), format_source(source, &parsed.syntax, style)?);
    }
    validate_formatted(original, &formatted)?;
    Ok(formatted)
}

fn docs(comments: &[DocComment]) -> Vec<(qleisli::frontend::documentation::DocStyle, &str)> {
    comments
        .iter()
        .map(|comment| (comment.style, comment.text.as_str()))
        .collect()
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
    validate_file_set(original)?;
    validate_file_set(formatted)?;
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
        let formatted_ast = parse_documented_module(after)
            .map_err(|_| error(format!("Formatter output does not parse: {label}")))?;
        let candidate = pieces(after)?;
        if !pieces(before)?
            .items
            .iter()
            .map(|item| &item.piece)
            .eq(candidate.items.iter().map(|item| &item.piece))
            || !same_documentation(&original_ast, &formatted_ast)
        {
            return Err(error(format!(
                "Formatter output changed tokens, comments or documentation attachment: {label}"
            )));
        }
        let wrong_line_endings = if layout_uses_crlf(before) {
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

/// Linear-time line diff bounded to 64 KiB; common prefix/suffix are omitted.
pub fn diff(original: &Files, formatted: &Files) -> String {
    const LIMIT: usize = 64 * 1024;
    const END: &str = "... diff truncated ...\n";
    let mut output = String::new();
    for label in changed_files(original, formatted) {
        let before = String::from_utf8_lossy(&original[&label]);
        let after = formatted
            .get(&label)
            .map_or_else(|| "".into(), |bytes| String::from_utf8_lossy(bytes));
        let before: Vec<_> = before.split_inclusive('\n').collect();
        let after: Vec<_> = after.split_inclusive('\n').collect();
        let prefix = before
            .iter()
            .zip(&after)
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = before[prefix..]
            .iter()
            .rev()
            .zip(after[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let header = format!(
            "--- a/{label}\n+++ b/{label}\n@@ -{},{} +{},{} @@\n",
            prefix + 1,
            before.len() - prefix - suffix,
            prefix + 1,
            after.len() - prefix - suffix
        );
        if output.len() + header.len() + END.len() > LIMIT {
            output.push_str(END);
            return output;
        }
        output.push_str(&header);
        for (marker, lines) in [
            ('-', &before[prefix..before.len() - suffix]),
            ('+', &after[prefix..after.len() - suffix]),
        ] {
            for line in lines {
                let (content, annotation) = if let Some(content) = line.strip_suffix("\r\n") {
                    (content, "\\ CRLF line ending\n")
                } else {
                    (line.strip_suffix('\n').unwrap_or(line), "")
                };
                if output.len() + content.len() + annotation.len() + 2 + END.len() > LIMIT {
                    output.push_str(END);
                    return output;
                }
                output.push(marker);
                output.push_str(content);
                output.push('\n');
                output.push_str(annotation);
            }
        }
        if original[&label].ends_with(b"\n")
            != formatted
                .get(&label)
                .is_some_and(|bytes| bytes.ends_with(b"\n"))
        {
            let annotation = "\\ No newline at end of original file\n";
            if output.len() + annotation.len() + END.len() > LIMIT {
                output.push_str(END);
                return output;
            }
            output.push_str(annotation);
        }
    }
    output
}
