//! Whitespace layout over compiler tokens; comments remain byte-exact pieces.

use std::collections::HashMap;
use std::fmt::Write;
use std::ops::Range;
use std::path::Path;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{FILE_BYTES, Files, TOTAL_BYTES, portable_relative};
use crate::support::source::parse_diagnostic;
use qleisli::frontend::ast::{FnBody, Module, Requirement, Span};
use qleisli::frontend::documentation::{DocComment, DocumentedModule};
use qleisli::frontend::lexer::{TokenKind, lex};
use qleisli::frontend::parser::parse_documented_module;

use super::editor::{LineRange, SourceLines};
use super::settings::{ParamsLayout, Settings};
use super::{error, source_text, transforms};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatStyle {
    Legacy,
    #[default]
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
    text: &'a str,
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
    let mut result = SourcePieces {
        text: source,
        ..SourcePieces::default()
    };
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
    indentation: String,
    tab_spaces: usize,
}

impl<'a> Writer<'a> {
    fn new(newline: &'a str, layout: Settings) -> Self {
        Self {
            output: String::new(),
            newline,
            column: 0,
            line_start: true,
            indentation: if layout.hard_tabs {
                "\t".into()
            } else {
                " ".repeat(layout.tab_spaces)
            },
            tab_spaces: layout.tab_spaces,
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
            self.output.push_str(&self.indentation.repeat(indent));
            self.column = indent * self.tab_spaces;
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

fn compact_space(previous: Option<&TokenKind>, current: &TokenKind) -> bool {
    previous != Some(&TokenKind::LBrace)
        && *current != TokenKind::RBrace
        && space_before(previous, current)
}

fn standard_space(previous: Option<&TokenKind>, current: &TokenKind) -> bool {
    use TokenKind::*;
    if matches!(current, Dot | DotDot) || matches!(previous, Some(Dot | DotDot)) {
        return false;
    }
    if *current == LParen
        && matches!(
            previous,
            Some(
                Colon
                    | LBrace
                    | Comma
                    | Arrow
                    | FatArrow
                    | Equals
                    | LeftArrow
                    | Let
                    | And
                    | Xor
                    | Not
                    | Pipe
            )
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
    inline_width: usize,
    inline_end: usize,
    record_inline: bool,
    continuation: bool,
    arguments: Option<ArgumentLayout>,
    return_width: usize,
    return_type: bool,
    requires_width: usize,
    requirement: bool,
    starts_requirement: bool,
    signature_brace: bool,
}

#[derive(Clone, Copy)]
struct ArgumentLayout {
    width: usize,
    continuation: usize,
    always_vertical: bool,
}

fn expression_block_end(items: &[SpannedPiece<'_>], start: usize) -> Option<usize> {
    use TokenKind::*;
    let mut depth = 0;
    for (index, item) in items.iter().enumerate().skip(start) {
        match item.piece {
            Piece::Token(LBrace, _) => depth += 1,
            Piece::Token(RBrace, _) => {
                depth -= 1;
                if depth == 0 {
                    return (index > start + 1).then_some(index + 1);
                }
            }
            Piece::Token(Semicolon, _) | Piece::Comment(_) => return None,
            _ => {}
        }
    }
    None
}

fn flat_width(
    items: &[SpannedPiece<'_>],
    range: std::ops::Range<usize>,
    spacing: &impl Fn(usize, Option<&TokenKind>, &TokenKind) -> bool,
) -> usize {
    let mut previous = None;
    let mut width = 0;
    for index in range {
        let Piece::Token(kind, text) = &items[index].piece else {
            return usize::MAX / 2;
        };
        width += text.chars().count()
            + usize::from(previous.is_some() && spacing(index, previous, kind));
        previous = Some(kind);
    }
    width
}

fn short_if_end(items: &[SpannedPiece<'_>], start: usize) -> Option<usize> {
    use TokenKind::*;
    let offset = items[start + 1..].iter().position(|item| {
        matches!(
            item.piece,
            Piece::Token(LBrace | RBrace | Semicolon | Static, _)
        )
    })?;
    let first = start + 1 + offset;
    if !matches!(items[first].piece, Piece::Token(LBrace, _)) {
        return None;
    }
    let second = expression_block_end(items, first)?;
    if !matches!(
        items.get(second..second + 2)?,
        [
            SpannedPiece {
                piece: Piece::Token(Else, _),
                ..
            },
            SpannedPiece {
                piece: Piece::Token(LBrace, _),
                ..
            }
        ]
    ) {
        return None;
    }
    expression_block_end(items, second + 1)
}

fn compact_record(items: &[SpannedPiece<'_>], limit: usize) -> Option<usize> {
    use TokenKind::*;
    let mut tokens = items.iter().map(|item| match &item.piece {
        Piece::Token(kind, spelling) => Some((kind, spelling.chars().count())),
        Piece::Comment(_) => None,
    });
    tokens.next()??; // Opening brace.
    let mut width = 2; // Braces.
    let mut count = 1;
    loop {
        let (Ident(_), field) = tokens.next()?? else {
            return None;
        };
        let (Colon, _) = tokens.next()?? else {
            return None;
        };
        let (Ident(_) | Zero | One, value) = tokens.next()?? else {
            return None;
        };
        width += 3 + field + value; // Space, colon, space.
        count += 4;
        match tokens.next()?? {
            (RBrace, _) => return (width < limit).then_some(count),
            (Comma, _) if width + 1 < limit => width += 1,
            _ => return None,
        }
    }
}

fn mark_argument_layout(
    items: &[SpannedPiece<'_>],
    module: &Module,
    settings: Settings,
    layout: &mut [Layout],
    spacing: &impl Fn(usize, Option<&TokenKind>, &TokenKind) -> bool,
) {
    use TokenKind::*;
    let parameters: std::collections::BTreeSet<_> = module
        .decls
        .iter()
        .filter_map(|decl| decl.params.first().map(|param| param.span.start))
        .collect();
    let mut open = Vec::new();
    let mut previous = None;
    let mut width = 0;
    for (index, item) in items.iter().enumerate() {
        let Piece::Token(kind, spelling) = &item.piece else {
            continue;
        };
        width += usize::from(standard_space(previous, kind)) + spelling.chars().count();
        match kind {
            LParen => {
                let parameter_list = items[index + 1..]
                    .iter()
                    .find(|item| matches!(item.piece, Piece::Token(_, _)))
                    .is_some_and(|item| parameters.contains(&item.start));
                let call = !parameter_list && matches!(previous, Some(Ident(_)));
                open.push((index, width, parameter_list, call));
            }
            RParen => {
                if let Some((start, before, parameters, call)) =
                    open.pop().filter(|(start, _, _, _)| index > start + 1)
                {
                    let width = width - before + 1;
                    if parameters && settings.fn_params_layout != ParamsLayout::Auto || call {
                        layout[start].arguments = Some(ArgumentLayout {
                            width,
                            continuation: 1 + usize::from(
                                parameters && settings.fn_params_layout == ParamsLayout::Tall,
                            ),
                            always_vertical: parameters
                                && settings.fn_params_layout == ParamsLayout::Vertical
                                || call
                                    && settings.use_small_heuristics
                                    && settings.fn_call_width > 0
                                    && width > settings.fn_call_width,
                        });
                    }
                }
            }
            _ => {}
        }
        previous = Some(kind);
    }
    for declaration in &module.decls {
        let type_start =
            items.partition_point(|item| item.start < declaration.return_type.span.start);
        let end = items.partition_point(|item| item.start < declaration.return_type.span.end);
        let Some(arrow) = items[..type_start]
            .iter()
            .rposition(|item| !matches!(item.piece, Piece::Comment(_)))
            .filter(|index| matches!(items[*index].piece, Piece::Token(Arrow, _)))
        else {
            continue;
        };
        for mark in &mut layout[arrow..end] {
            mark.return_type = true;
        }
        let declaration_end = items.partition_point(|item| item.start < declaration.span.end);
        let brace = (end..declaration_end)
            .find(|&index| matches!(items[index].piece, Piece::Token(LBrace, _)));
        let requires = brace.and_then(|brace| {
            (end..brace).find(|&index| matches!(items[index].piece, Piece::Token(Requires, _)))
        });
        let width = flat_width(items, arrow..end, spacing);
        layout[arrow].return_width = width + 2 * usize::from(brace.is_some() && requires.is_none());
        if let Some(brace) = brace {
            layout[brace].signature_brace = true;
            if let Some(requires) = requires {
                layout[requires].requires_width = flat_width(items, requires..brace + 1, spacing);
                for mark in &mut layout[requires..brace] {
                    mark.requirement = true;
                }
                for requirement in declaration.requires.iter().skip(1) {
                    let start = match requirement {
                        Requirement::Access(access) => access.span.start,
                        Requirement::Predicate(predicate) => predicate.left.span.start,
                    };
                    let index = items.partition_point(|item| item.start < start);
                    layout[index].starts_requirement = true;
                }
            }
            if settings.use_small_heuristics && settings.single_line_fn_max_width > 0 {
                if let Some(end) =
                    expression_block_end(items, brace).filter(|&end| end == declaration_end)
                {
                    let width = flat_width(items, brace..end, spacing);
                    if width <= settings.single_line_fn_max_width {
                        layout[brace].inline_end = end;
                        layout[brace].inline_width = width;
                    }
                }
            }
        }
    }
}

fn mark_chain_layout(items: &[SpannedPiece<'_>], limit: usize, layout: &mut [Layout]) {
    use TokenKind::*;
    let mut index = 0;
    while let Some(item) = items.get(index) {
        let Piece::Token(kind, spelling) = &item.piece else {
            index += 1;
            continue;
        };
        let first = index;
        let mut width = spelling.chars().count();
        if matches!(kind, Ident(_) | RParen) {
            while let [
                SpannedPiece {
                    piece: Piece::Token(Dot, _),
                    ..
                },
                SpannedPiece {
                    piece: Piece::Token(Ident(_), field),
                    ..
                },
                ..,
            ] = &items[index + 1..]
            {
                width += 1 + field.chars().count();
                index += 2;
            }
        }
        if width > limit {
            for mark in layout[first + 1..index + 1].iter_mut().step_by(2) {
                mark.before = true;
                mark.continuation = true;
            }
        }
        index += 1;
    }
}

fn compact_import(items: &[SpannedPiece<'_>], max_width: usize) -> bool {
    let mut previous = None;
    let mut width = 0;
    for item in items {
        let Piece::Token(kind, spelling) = &item.piece else {
            return false;
        };
        width += usize::from(compact_space(previous, kind)) + spelling.chars().count();
        if width > max_width {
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

fn standard_layout(
    items: &[SpannedPiece<'_>],
    module: &Module,
    settings: Settings,
    spacing: &impl Fn(usize, Option<&TokenKind>, &TokenKind) -> bool,
) -> Vec<Layout> {
    use TokenKind::*;
    let mut layout = vec![Layout::default(); items.len()];
    mark_argument_layout(items, module, settings, &mut layout, spacing);
    if settings.use_small_heuristics && settings.chain_width > 0 {
        mark_chain_layout(items, settings.chain_width, &mut layout);
    }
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
        let compact =
            settings.use_small_heuristics && compact_import(&items[start..end], settings.max_width);
        for (item, mark) in items[start..end].iter().zip(&mut layout[start..end]) {
            mark.compact = compact;
            mark.after = !compact && matches!(item.piece, Piece::Token(Comma, _));
        }
    }
    for member in module.type_decls.iter().flat_map(|ty| ty.member_spans()) {
        let index = items.partition_point(|item| item.start < member.start);
        layout[index].before = true;
    }
    if settings.use_small_heuristics && settings.single_line_if_else_max_width > 0 {
        for (start, item) in items.iter().enumerate() {
            if matches!(item.piece, Piece::Token(If, _)) {
                if let Some(end) = short_if_end(items, start) {
                    let width = flat_width(items, start..end, spacing);
                    if width <= settings.single_line_if_else_max_width {
                        layout[start].inline_end = end;
                        layout[start].inline_width = width;
                    }
                }
            }
        }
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
                // Record literals and struct declarations can start with the same
                // field tokens. The declaration spans distinguish their layout.
                let mut tokens = items[index + 1..]
                    .iter()
                    .filter_map(|item| match &item.piece {
                        Piece::Token(kind, _) => Some(kind),
                        Piece::Comment(_) => None,
                    });
                let first = tokens.next();
                let second = tokens.next();
                let record = matches!((first, second), (Some(Ident(_)), Some(Colon)));
                let mut path_end = second;
                while path_end == Some(&DoubleColon) && matches!(tokens.next(), Some(Ident(_))) {
                    path_end = tokens.next();
                }
                let ordinary_match = matches!(first, Some(Ident(_)))
                    && second == Some(&DoubleColon)
                    && path_end == Some(&FatArrow);
                let inline =
                    (record && settings.use_small_heuristics && settings.struct_lit_width > 0)
                        .then(|| {
                            let next_decl = module
                                .type_decls
                                .partition_point(|decl| decl.span.end <= item.start);
                            if module
                                .type_decls
                                .get(next_decl)
                                .is_some_and(|decl| decl.span.start <= item.start)
                            {
                                return None;
                            }
                            compact_record(&items[index..], settings.struct_lit_width)
                        })
                        .flatten();
                if let Some(count) = inline {
                    for mark in &mut layout[index..index + count] {
                        mark.record_inline = true;
                    }
                }
                delimiters.push(Delimiter::Brace {
                    list: follows_coherent_head || record && inline.is_none() || ordinary_match,
                });
            }
            RParen | RBracket | RBrace => {
                coherent_brace = matches!(
                    delimiters.pop(),
                    Some(Delimiter::Paren {
                        coherent_head: true,
                        ..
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

fn format_source(
    source: &SourcePieces<'_>,
    module: &Module,
    settings: Settings,
    newline: &str,
) -> String {
    let mut writer = Writer::new(newline, settings);
    let mut blocks = 0usize;
    let mut delimiters = 0usize;
    let mut block_delimiters = Vec::new();
    let mut list_indent = 0usize;
    let mut groups = Vec::new();
    let mut module_header = false;
    let mut after_module_header = false;
    let mut closure_parameters = false;
    let mut wrapped_requires = false;
    let mut previous = None;
    let mut previous_comparison = false;
    let source_pieces = &source.items;
    let comparisons = angle_comparisons(source_pieces);
    let mut joined_bars = vec![false; source_pieces.len()];
    if settings.style == FormatStyle::Standard {
        let mut opening = true;
        for (index, piece) in source_pieces.iter().enumerate() {
            if matches!(piece.piece, Piece::Token(TokenKind::Pipe, _)) {
                if let Some(joined) = joined_bars.get_mut(index + usize::from(opening)) {
                    *joined = true;
                }
                opening = !opening;
            }
        }
    }
    let spacing = |index: usize, previous: Option<&TokenKind>, kind: &TokenKind| {
        (comparisons[index] || index > 0 && comparisons[index - 1])
            || match settings.style {
                FormatStyle::Legacy => space_before(previous, kind),
                FormatStyle::Standard => !joined_bars[index] && standard_space(previous, kind),
            }
    };
    let layout = (settings.style == FormatStyle::Standard)
        .then(|| standard_layout(source_pieces, module, settings, &spacing));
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
                if !spacing(index + 1, Some(kind), next)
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
    let mut inline_end = 0;
    let mut line_break_after_comment = false;
    for (index, piece) in source_pieces.iter().enumerate() {
        let mark = layout
            .as_ref()
            .map_or_else(Layout::default, |layout| layout[index]);
        let header_boundary = std::mem::take(&mut after_module_header);
        if layout.is_some() && index != 0 {
            let prior = &source_pieces[index - 1];
            let boundary = header_boundary
                || matches!(
                    prior.piece,
                    Piece::Comment(_) | Piece::Token(TokenKind::Semicolon | TokenKind::RBrace, _)
                )
                || matches!(piece.piece, Piece::Comment(_));
            if boundary
                && !matches!(prior.piece, Piece::Token(TokenKind::LBrace, _))
                && !matches!(
                    piece.piece,
                    Piece::Token(TokenKind::RBrace | TokenKind::Else, _)
                )
                && source.text[prior.span().end..piece.start]
                    .bytes()
                    .filter(|byte| *byte == b'\n')
                    .take(2)
                    .count()
                    == 2
            {
                writer.newline();
                writer.output.push_str(newline);
            }
        }
        match &piece.piece {
            Piece::Comment(comment) => {
                let inline_left = index > 0
                    && !source.text[source_pieces[index - 1].span().end..piece.start]
                        .contains('\n');
                let inline_right = comment.starts_with("/*")
                    && !comment.contains('\n')
                    && source_pieces.get(index + 1).is_some_and(|next| {
                        !source.text[piece.span().end..next.start].contains('\n')
                            && (!line_break_after_comment
                                || matches!(next.piece, Piece::Comment(_)))
                    });
                if !inline_left {
                    writer.newline();
                }
                let after_open = index > 0
                    && matches!(
                        source_pieces[index - 1].piece,
                        Piece::Token(
                            TokenKind::LParen | TokenKind::LBracket | TokenKind::LAngle,
                            _
                        )
                    );
                writer.write(comment, blocks + list_indent, inline_left && !after_open);
                if !inline_right {
                    writer.newline();
                }
            }
            Piece::Token(kind, spelling) => {
                use TokenKind::*;
                if index >= inline_end && mark.inline_width > 0 {
                    let fits_here = !writer.line_start
                        && writer.column + 1 + mark.inline_width <= settings.max_width;
                    let fits_expression_line = !mark.signature_brace
                        && (blocks + list_indent.max(1)) * settings.tab_spaces + mark.inline_width
                            <= settings.max_width;
                    if fits_here || fits_expression_line {
                        if !fits_here {
                            writer.newline();
                        }
                        inline_end = mark.inline_end;
                    }
                }
                if mark.requires_width > 0 {
                    wrapped_requires = writer.column + 1 + mark.requires_width > settings.max_width;
                    if wrapped_requires {
                        writer.newline();
                    }
                }
                let multiline = !mark.compact && index >= inline_end;
                if *kind == Hash {
                    module_header = true;
                }
                if *kind == RBrace && multiline && !mark.record_inline {
                    blocks = blocks.saturating_sub(1);
                    block_delimiters.pop();
                    writer.newline();
                } else if multiline
                    && previous == Some(&RBrace)
                    && !matches!(kind, Else | Comma | Semicolon | RParen | RBracket | RAngle)
                    && (*kind != Dot || settings.style == FormatStyle::Legacy)
                {
                    writer.newline();
                }
                if mark.starts_import
                    || multiline && mark.before
                    || wrapped_requires && mark.starts_requirement
                {
                    writer.newline();
                }
                let comparison = comparisons[index];
                if !comparison && matches!(kind, RParen | RBracket | RAngle | RBrace) {
                    let continuation = groups.pop().unwrap_or(0);
                    list_indent -= continuation;
                    if continuation != 0 {
                        writer.newline();
                    }
                }
                if !comparison && matches!(kind, RParen | RBracket | RAngle) {
                    delimiters = delimiters.saturating_sub(1);
                }
                let after_block_comment = index > 0
                    && matches!(
                        source_pieces[index - 1].piece, Piece::Comment(text) if text.starts_with("/*")
                    );
                let space = if after_block_comment
                    && !matches!(
                        kind,
                        RParen | RBracket | RAngle | Comma | Semicolon | Dot | DoubleColon
                    ) {
                    true
                } else if mark.compact {
                    compact_space(previous, kind)
                } else {
                    previous_comparison || spacing(index, previous, kind)
                };
                let breakable = space || matches!(previous, Some(LParen | LBracket));
                let wrap = multiline
                    && !writer.line_start
                    && breakable
                    && !mark.signature_brace
                    && previous != Some(&Requires)
                    && writer.column + usize::from(space) + widths[index] > settings.max_width;
                let wrap_return = mark.return_width != 0
                    && writer.column + 1 + mark.return_width > settings.max_width;
                if wrap || wrap_return {
                    writer.newline();
                }
                let continuation = usize::from(
                    mark.continuation
                        || wrap
                        || writer.line_start
                            && delimiters > block_delimiters.last().copied().unwrap_or(0)
                            && *kind != RBrace,
                );
                let return_indent = if writer.line_start
                    && (mark.return_type || mark.requirement && wrapped_requires)
                {
                    2
                } else {
                    0
                };
                let indent = blocks + list_indent.max(continuation).max(return_indent);
                let column = if writer.line_start {
                    indent * settings.tab_spaces
                } else {
                    writer.column
                };
                let vertical = mark
                    .arguments
                    .filter(|arguments| {
                        multiline
                            && (arguments.always_vertical
                                || column + usize::from(space) + arguments.width
                                    > settings.max_width)
                    })
                    .map_or(0, |arguments| arguments.continuation);
                writer.write(spelling, indent, space);
                if *kind == Pipe {
                    closure_parameters = !closure_parameters;
                }
                if !comparison && matches!(kind, LParen | LBracket | LAngle | LBrace) {
                    groups.push(vertical);
                    list_indent += vertical;
                }
                if !comparison && matches!(kind, LParen | LBracket | LAngle) {
                    delimiters += 1;
                }
                let trailing_comment = source_pieces.get(index + 1).is_some_and(|next| {
                    matches!(next.piece, Piece::Comment(_))
                        && !source.text[piece.span().end..next.start].contains('\n')
                });
                let block = *kind == LBrace && multiline && !mark.record_inline;
                line_break_after_comment = block || *kind == Semicolon;
                if block {
                    blocks += 1;
                    block_delimiters.push(delimiters);
                }
                if !trailing_comment
                    && (block
                        || *kind == Semicolon
                        || multiline && mark.after
                        || vertical != 0
                        || *kind == Comma
                            && !closure_parameters
                            && groups.last().is_some_and(|continuation| *continuation != 0))
                {
                    writer.newline();
                }
                if module_header && *kind == RBracket {
                    if !trailing_comment {
                        writer.newline();
                    }
                    module_header = false;
                    after_module_header = true;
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
    format_files_with_style(original, FormatStyle::default())
}

pub fn format_files_with_style(original: &Files, style: FormatStyle) -> Result<Files, Diagnostic> {
    format_files_with_settings(
        original,
        Settings {
            style,
            ..Settings::default()
        },
        &mut Vec::new(),
    )
}

pub(super) fn format_files_with_settings(
    original: &Files,
    settings: Settings,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Files, Diagnostic> {
    validate_file_set(original, FileSet::Input)?;
    let mut formatted = Files::new();
    let mut candidate_total = 0;
    for (label, bytes) in original {
        let source = source_text(label, bytes)?;
        let parsed = parse_documented_module(source)
            .map_err(|failure| parse_diagnostic(label, source, &failure))?;
        if settings.disable_all_formatting {
            formatted.insert(label.clone(), bytes.clone());
            continue;
        }

        let original_pieces = pieces(source)?;
        let newline = settings
            .newline_style
            .select(original_pieces.layout_newline());
        let rewritten = settings
            .transforms_tokens()
            .then(|| transforms::rewrite(label, source, &parsed, settings, diagnostics));
        let layout_source = rewritten.as_deref().unwrap_or(source);
        let (layout_pieces, layout_ast) = if layout_source == source {
            (original_pieces, parsed)
        } else {
            let rewritten_ast = parse_documented_module(layout_source).map_err(|_| {
                error(format!(
                    "Formatter token rewrite produced invalid syntax: {label}"
                ))
            })?;
            (pieces(layout_source)?, rewritten_ast)
        };

        let candidate = format_source(&layout_pieces, &layout_ast.syntax, settings, newline);
        FileSet::Candidate.account(label, candidate.len(), &mut candidate_total)?;
        validate_layout_candidate(label, &layout_ast, &layout_pieces, &candidate, newline)?;
        formatted.insert(label.clone(), candidate.into_bytes());
    }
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
    settings: Settings,
    requested: LineRange,
    allow_recovery: bool,
) -> Result<RangeFormat, Diagnostic> {
    let source = source_text(label, bytes)?;
    let lines = SourceLines::new(source);
    lines.validate_range(requested)?;
    let (candidate, expanded, recovery) = match parse_documented_module(source) {
        Ok(parsed) => {
            let (candidate, expanded) =
                format_parsed_selection(label, source, "", &parsed, &lines, settings, requested)?;
            (candidate, expanded, None)
        }
        Err(failure) => {
            let diagnostic = parse_diagnostic(label, source, &failure);
            if !allow_recovery {
                return Err(diagnostic);
            }
            let Some((candidate, expanded)) = recover_selection(
                label,
                source,
                &lines,
                settings,
                requested,
                failure.span.start,
            )?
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
    settings: Settings,
    requested: LineRange,
) -> Result<(String, LineRange), Diagnostic> {
    let original = pieces(source)?;
    let expanded = if suffix.is_empty() {
        statement_selection(source, &parsed.syntax, lines, requested)
    } else {
        None
    }
    .unwrap_or_else(|| lines.expand(requested, range_units(parsed, &original.items)));
    if settings.disable_all_formatting {
        return Ok((format!("{source}{suffix}"), expanded));
    }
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
        let newline = settings.newline_style.select(original.layout_newline());
        let complete = format_source(&original, &parsed.syntax, settings, newline);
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
        if settings.style == FormatStyle::Standard && first != 0 {
            let original_start = original.items[first].start;
            if let Some((blank_lines, _)) = source[selected.start..original_start].rsplit_once('\n')
            {
                candidate.push_str(blank_lines);
                candidate.push('\n');
            }
        }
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
            candidate.push_str(newline);
            if settings.style == FormatStyle::Standard {
                let original_end = original.items[end - 1].span().end;
                if let Some((_, blank_lines)) = source[original_end..selected.end].split_once('\n')
                {
                    candidate.push_str(blank_lines);
                }
            }
        }
    } else if settings.style == FormatStyle::Standard {
        candidate.push_str(&source[selected.clone()]);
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
    settings: Settings,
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
        format_parsed_selection(label, prefix, suffix, &parsed, lines, settings, requested)?;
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

// Direct body statements occupy self-contained physical lines only when
// the surrounding braces, other statements and comments are outside them.
fn statement_selection(
    source: &str,
    module: &Module,
    lines: &SourceLines,
    requested: LineRange,
) -> Option<LineRange> {
    let requested_bytes = lines.bytes(requested);
    for decl in &module.decls {
        let FnBody::Quantum(block) = &decl.body else {
            continue;
        };
        let statements = &block.statements;
        let first = statements.partition_point(|stmt| stmt.span.end <= requested_bytes.start);
        let Some(first) = statements.get(first) else {
            continue;
        };
        if first.span.start >= requested_bytes.end {
            continue;
        }
        let last = statements.partition_point(|stmt| stmt.span.start < requested_bytes.end) - 1;
        let span = first.span.cover(statements[last].span);
        let expanded = LineRange {
            start: lines.line_at(span.start),
            end: lines.line_at(span.end - 1),
        };
        let bytes = lines.bytes(expanded);
        if expanded.start <= requested.start
            && requested.end <= expanded.end
            && source[bytes.start..span.start].trim().is_empty()
            && source[span.end..bytes.end].trim().is_empty()
        {
            return Some(expanded);
        }
    }
    None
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

pub(super) fn same_documentation(
    original: &DocumentedModule,
    formatted: &DocumentedModule,
) -> bool {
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
        validate_layout_candidate(
            label,
            &original_ast,
            &original,
            after,
            original.layout_newline(),
        )?;
    }
    Ok(())
}

fn validate_layout_candidate(
    label: &str,
    original_ast: &DocumentedModule,
    original: &SourcePieces<'_>,
    formatted: &str,
    newline: &str,
) -> Result<(), Diagnostic> {
    let candidate = validate_source_candidate(label, original_ast, &original.items, formatted)?;
    let wrong_line_endings = if newline == "\r\n" {
        candidate.layout_has_lf
    } else {
        candidate.layout_has_crlf
    };
    if wrong_line_endings {
        return Err(error(format!(
            "Formatter output changed layout line endings: {label}"
        )));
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

/// Render a complete unified patch for validated sources, preserving line endings.
pub(super) fn patch(original: &Files, formatted: &Files) -> String {
    const CONTEXT: usize = 3;
    fn lines(bytes: &[u8]) -> Vec<&str> {
        std::str::from_utf8(bytes)
            .expect("validated patch source")
            .split_inclusive('\n')
            .collect()
    }

    let mut output = String::new();
    for label in changed_files(original, formatted) {
        let before = lines(&original[&label]);
        let after = lines(&formatted[&label]);
        patch_path(&mut output, "--- ", "a/", &label);
        patch_path(&mut output, "+++ ", "b/", &label);

        let changes = changed_hunks(&before, &after);
        for group in changes.chunk_by(|(left, _), (right, _)| right.start - left.end <= 2 * CONTEXT)
        {
            let (first_before, first_after) = &group[0];
            let (last_before, last_after) = group.last().expect("nonempty hunk group");
            let leading = CONTEXT.min(first_before.start).min(first_after.start);
            let trailing = CONTEXT
                .min(before.len() - last_before.end)
                .min(after.len() - last_after.end);
            let before_range = first_before.start - leading..last_before.end + trailing;
            let after_range = first_after.start - leading..last_after.end + trailing;
            writeln!(
                output,
                "@@ -{},{} +{},{} @@",
                before_range.start + usize::from(!before_range.is_empty()),
                before_range.len(),
                after_range.start + usize::from(!after_range.is_empty()),
                after_range.len(),
            )
            .expect("write to string");

            let mut cursor = before_range.start;
            for (removed, added) in group {
                patch_lines(&mut output, ' ', &before[cursor..removed.start]);
                patch_lines(&mut output, '-', &before[removed.clone()]);
                patch_lines(&mut output, '+', &after[added.clone()]);
                cursor = removed.end;
            }
            patch_lines(&mut output, ' ', &before[cursor..before_range.end]);
        }
    }
    output
}

fn patch_lines(output: &mut String, marker: char, lines: &[&str]) {
    for line in lines {
        output.push(marker);
        output.push_str(line);
        if !line.ends_with('\n') {
            output.push_str("\n\\ No newline at end of file\n");
        }
    }
}

fn patch_path(output: &mut String, marker: &str, prefix: &str, label: &str) {
    output.push_str(marker);
    let quote = label
        .chars()
        .any(|character| character.is_ascii_control() || matches!(character, ' ' | '"' | '\\'));
    if quote {
        output.push('"');
    }
    output.push_str(prefix);
    for character in label.chars() {
        match character {
            '"' | '\\' => {
                output.push('\\');
                output.push(character);
            }
            control if control.is_ascii_control() => {
                write!(output, "\\{:03o}", control as u8).expect("write to string");
            }
            character => output.push(character),
        }
    }
    if quote {
        output.push('"');
    }
    output.push('\n');
}
