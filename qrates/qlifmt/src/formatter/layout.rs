//! Lower validated syntax to layout rules, then emit its original spelling.

mod emit;
mod syntax;

use std::ops::Range;

use qleisli::frontend::ast::Module;
use qleisli::frontend::lexer::TokenKind;

use super::{Candidate, Diagnostic, FormatStyle, Piece, Settings, SourcePieces, SpannedPiece};

pub(super) fn format(
    source: &SourcePieces<'_>,
    module: &Module,
    settings: Settings,
    newline: &str,
    output: Candidate<'_>,
) -> Result<String, Diagnostic> {
    let tape = Tape::new(source, settings.style);
    let rules = if settings.style == FormatStyle::Standard {
        syntax::plan(&tape, module, settings)
    } else {
        vec![Rule::default(); tape.items.len()]
    };
    emit::render(&tape, &rules, settings, newline, output)
}

#[derive(Clone, Copy, Default)]
struct Rule {
    before: Boundary,
    after: bool,
    form: Form,
    list: Option<List>,
    inline: Option<Inline>,
    signature: Signature,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Boundary {
    #[default]
    Flow,
    Keep,
    Line,
    Indented,
    Import,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Form {
    #[default]
    Flow,
    PackedImport,
    CompactRecord,
}

#[derive(Clone, Copy)]
struct List {
    width: Option<usize>,
    continuation: usize,
    force: bool,
}

#[derive(Clone, Copy)]
struct Inline {
    end: usize,
    width: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Signature {
    #[default]
    Ordinary,
    ReturnStart(Option<usize>),
    Return,
    ClauseStart {
        end: usize,
        width: Option<usize>,
    },
    ClauseItem,
    Clause,
    Brace,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Gap {
    #[default]
    Adjacent,
    Line,
    Blank,
}

impl Gap {
    fn from_text(text: &str) -> Self {
        match text.bytes().filter(|&byte| byte == b'\n').take(2).count() {
            0 => Self::Adjacent,
            1 => Self::Line,
            _ => Self::Blank,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delimiter {
    Brace,
    Round,
    Square,
    Type,
}

#[derive(Clone, Copy)]
enum Edge {
    Open(Delimiter),
    Close(Delimiter),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LexicalContext {
    Code,
    Predicate,
    ClosureParameters,
    Header,
}

impl LexicalContext {
    fn after(self, previous: Option<&TokenKind>, kind: &TokenKind) -> Self {
        use TokenKind::*;
        match (self, kind) {
            (_, Requires) => Self::Predicate,
            (_, Static) if previous == Some(&If) => Self::Predicate,
            (Self::Predicate, LBrace | Equals | Semicolon) => Self::Code,
            (_, Hash) => Self::Header,
            (Self::Header, RBracket) => Self::Code,
            (Self::ClosureParameters, Pipe) => Self::Code,
            (_, Pipe) => Self::ClosureParameters,
            _ => self,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Slot {
    gap: Gap,
    previous: Option<usize>,
    edge: Option<Edge>,
    close: Option<usize>,
    space: bool,
    packed_space: bool,
    closure: bool,
    header_end: bool,
    joined_width: usize,
}

#[derive(Clone, Copy, Default)]
struct Measure {
    columns: usize,
    packed_columns: usize,
    hard_comments: usize,
    inline_obstacles: usize,
}

struct Tape<'a> {
    items: &'a [SpannedPiece<'a>],
    slots: Vec<Slot>,
    prefix: Vec<Measure>,
}

impl<'a> Tape<'a> {
    fn new(source: &'a SourcePieces<'a>, style: FormatStyle) -> Self {
        use TokenKind::*;
        let items = &source.items;
        let mut slots = vec![Slot::default(); items.len()];
        let mut prefix = vec![Measure::default(); items.len() + 1];
        let mut previous: Option<usize> = None;
        let mut context = LexicalContext::Code;
        let mut delimiters = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let left = index.checked_sub(1).map(|left| &items[left]);
            let gap = left.map_or(Gap::Adjacent, |left| {
                Gap::from_text(&source.text[left.span().end..item.start])
            });
            let mut slot = Slot {
                gap,
                previous,
                closure: context == LexicalContext::ClosureParameters,
                ..Slot::default()
            };
            let mut width = prefix[index];
            match &item.piece {
                Piece::Token(kind, spelling) => {
                    let prior = previous.and_then(|previous| token(&items[previous]));
                    let comparison =
                        context == LexicalContext::Predicate && matches!(kind, LAngle | RAngle);
                    let after_comparison = matches!(prior, Some(LAngle | RAngle))
                        && previous.is_some_and(|prior| slots[prior].edge.is_none());
                    let after_opening_bar = prior == Some(&Pipe) && slot.closure;
                    let at_closing_bar = *kind == Pipe && slot.closure;
                    let after_comment = left.is_some_and(|left| {
                        matches!(left.piece, Piece::Comment(text) if text.starts_with("/*"))
                            && !matches!(
                                kind,
                                RParen | RBracket | RAngle | Comma | Semicolon | Dot | DoubleColon
                            )
                    });
                    slot.space = after_comment
                        || comparison
                        || after_comparison
                        || match style {
                            FormatStyle::Legacy => legacy_space(prior, kind),
                            FormatStyle::Standard => {
                                !after_opening_bar && !at_closing_bar && standard_space(prior, kind)
                            }
                        };
                    slot.packed_space = prior != Some(&LBrace) && *kind != RBrace && slot.space;
                    slot.header_end = context == LexicalContext::Header && *kind == RBracket;
                    context = context.after(prior, kind);
                    if !comparison {
                        slot.edge = edge(kind);
                        match slot.edge {
                            Some(Edge::Open(delimiter)) => delimiters.push((index, delimiter)),
                            Some(Edge::Close(delimiter)) => {
                                if let Some((open, opening)) = delimiters.pop() {
                                    debug_assert!(opening == delimiter);
                                    slots[open].close = Some(index);
                                }
                            }
                            None => {}
                        }
                    }
                    let columns = spelling.chars().count();
                    width.columns += columns + usize::from(slot.space);
                    width.packed_columns += columns + usize::from(slot.packed_space);
                    width.inline_obstacles += usize::from(*kind == Semicolon);
                    slot.joined_width = columns;
                    previous = Some(index);
                }
                Piece::Comment(text) => {
                    slot.space = gap == Gap::Adjacent
                        && !matches!(left.and_then(token), Some(LParen | LBracket | LAngle));
                    let columns = text.chars().count() + usize::from(slot.space);
                    width.columns += columns;
                    width.packed_columns += columns;
                    width.hard_comments += usize::from(
                        !text.starts_with("/*")
                            || text.contains('\n')
                            || gap != Gap::Adjacent
                            || items.get(index + 1).is_some_and(|right| {
                                source.text[item.span().end..right.start].contains('\n')
                            }),
                    );
                    width.inline_obstacles += 1;
                }
            }
            slots[index] = slot;
            prefix[index + 1] = width;
        }

        // A soft break measures the token and its attached punctuation as a unit.
        for index in (1..items.len()).rev() {
            if !slots[index].space
                && matches!(token(&items[index]), Some(kind) if *kind != RBrace)
                && matches!(token(&items[index - 1]), Some(kind) if !matches!(kind, LBrace | RBrace | Semicolon))
            {
                slots[index - 1].joined_width += slots[index].joined_width;
            }
        }
        Self {
            items,
            slots,
            prefix,
        }
    }

    fn flat_width(&self, range: Range<usize>, form: Form) -> Option<usize> {
        let before = self.prefix[range.start];
        let after = self.prefix[range.end];
        if after.hard_comments != before.hard_comments {
            return None;
        }
        let first = &self.slots[range.start];
        Some(if form == Form::PackedImport {
            after.packed_columns - before.packed_columns - usize::from(first.packed_space)
        } else {
            after.columns - before.columns - usize::from(first.space)
        })
    }

    fn expression_body_end(&self, start: usize) -> Option<usize> {
        let end = self.slots[start].close? + 1;
        (end > start + 2
            && self.prefix[end].inline_obstacles == self.prefix[start].inline_obstacles)
            .then_some(end)
    }

    fn at(&self, offset: usize) -> usize {
        self.items.partition_point(|item| item.start < offset)
    }

    fn prior(&self, index: usize) -> Option<&TokenKind> {
        self.slots[index]
            .previous
            .and_then(|index| token(&self.items[index]))
    }
}

fn token<'a>(item: &'a SpannedPiece<'_>) -> Option<&'a TokenKind> {
    match &item.piece {
        Piece::Token(kind, _) => Some(kind),
        Piece::Comment(_) => None,
    }
}

fn edge(kind: &TokenKind) -> Option<Edge> {
    use Delimiter::*;
    use TokenKind::*;
    Some(match kind {
        LBrace => Edge::Open(Brace),
        RBrace => Edge::Close(Brace),
        LParen => Edge::Open(Round),
        RParen => Edge::Close(Round),
        LBracket => Edge::Open(Square),
        RBracket => Edge::Close(Square),
        LAngle => Edge::Open(Type),
        RAngle => Edge::Close(Type),
        _ => return None,
    })
}

fn legacy_space(previous: Option<&TokenKind>, current: &TokenKind) -> bool {
    use TokenKind::*;
    if matches!((previous, current), (Some(Hash), HeaderBang))
        || matches!(
            current,
            RParen
                | RBracket
                | RAngle
                | Comma
                | Colon
                | DoubleColon
                | Semicolon
                | LAngle
                | LBracket
        )
    {
        return false;
    }
    let Some(previous) = previous else {
        return false;
    };
    if *current == LParen {
        return matches!(previous, If | Qif | Qmatch);
    }
    !matches!(previous, LParen | LBracket | LAngle | DoubleColon)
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
    legacy_space(previous, current)
}
