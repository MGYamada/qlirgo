//! Resolve the layout rules against the current line and emit only whitespace.

use qleisli::frontend::lexer::TokenKind;

use super::{
    Boundary, Candidate, Delimiter, Diagnostic, Edge, Form, FormatStyle, Gap, Piece, Rule,
    Settings, Signature, Tape, token,
};

pub(super) fn render(
    tape: &Tape<'_>,
    rules: &[Rule],
    settings: Settings,
    newline: &str,
    output: Candidate<'_>,
) -> Result<String, Diagnostic> {
    let mut renderer = Renderer {
        tape,
        rules,
        settings,
        writer: Writer::new(newline, settings, output),
        frames: Vec::new(),
        inline_until: 0,
        clause_until: 0,
        line_after_comments: false,
    };
    for index in 0..tape.items.len() {
        renderer.emit(index)?;
    }
    renderer.writer.line()?;
    Ok(renderer.writer.output.text)
}

struct Writer<'a> {
    output: Candidate<'a>,
    newline: &'a str,
    column: Option<usize>,
    indent: String,
    tab_spaces: usize,
}

impl<'a> Writer<'a> {
    fn new(newline: &'a str, settings: Settings, output: Candidate<'a>) -> Self {
        Self {
            output,
            newline,
            column: None,
            indent: if settings.hard_tabs {
                "\t".into()
            } else {
                " ".repeat(settings.tab_spaces)
            },
            tab_spaces: settings.tab_spaces,
        }
    }

    fn line(&mut self) -> Result<(), Diagnostic> {
        if self.column.take().is_some() {
            self.output.push_str(self.newline)?;
        }
        Ok(())
    }

    fn blank_line(&mut self) -> Result<(), Diagnostic> {
        self.line()?;
        self.output.push_str(self.newline)?;
        Ok(())
    }

    fn occupied(&self) -> bool {
        self.column.is_some()
    }

    fn position(&self, indentation: usize, space: bool) -> usize {
        self.column.map_or(indentation * self.tab_spaces, |column| {
            column + usize::from(space)
        })
    }

    fn write(&mut self, text: &str, indentation: usize, space: bool) -> Result<(), Diagnostic> {
        let column = self.position(indentation, space);
        if !self.occupied() {
            for _ in 0..indentation {
                self.output.push_str(&self.indent)?;
            }
        } else if space {
            self.output.push_str(" ")?;
        }
        self.output.push_str(text)?;
        self.column = match text.rsplit_once('\n') {
            Some((_, "")) => None,
            Some((_, last)) => Some(last.chars().count()),
            None => Some(column + text.chars().count()),
        };
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Scope {
    Block,
    InlineBrace,
    Delimited(usize),
}

impl Scope {
    fn breaks_at_close(self) -> bool {
        matches!(self, Self::Block | Self::Delimited(1..))
    }
}

#[derive(Clone, Copy, Default)]
struct Indentation {
    blocks: usize,
    lists: usize,
    in_delimiter: bool,
}

impl Indentation {
    fn inside(self, scope: Scope) -> Self {
        match scope {
            Scope::Block => Self {
                blocks: self.blocks + 1,
                in_delimiter: false,
                ..self
            },
            Scope::Delimited(extra) => Self {
                lists: self.lists + extra,
                in_delimiter: true,
                ..self
            },
            Scope::InlineBrace => self,
        }
    }
}

struct Frame {
    scope: Scope,
    indent: Indentation,
}

struct Renderer<'a, 'n> {
    tape: &'a Tape<'a>,
    rules: &'a [Rule],
    settings: Settings,
    writer: Writer<'n>,
    frames: Vec<Frame>,
    inline_until: usize,
    clause_until: usize,
    line_after_comments: bool,
}

impl Renderer<'_, '_> {
    fn indentation(&self) -> Indentation {
        self.frames
            .last()
            .map_or(Indentation::default(), |frame| frame.indent)
    }

    fn emit(&mut self, index: usize) -> Result<(), Diagnostic> {
        let item = &self.tape.items[index];
        let slot = self.tape.slots[index];
        if self.settings.style == FormatStyle::Standard
            && slot.gap == Gap::Blank
            && self.paragraph_boundary(index)
        {
            self.writer.blank_line()?;
        }
        match &item.piece {
            Piece::Token(kind, spelling) => self.emit_token(index, kind, spelling)?,
            Piece::Comment(text) => {
                if slot.gap != Gap::Adjacent {
                    self.writer.line()?;
                }
                let indent = self.indentation();
                self.writer
                    .write(text, indent.blocks + indent.lists, slot.space)?;
                let inline_right = text.starts_with("/*")
                    && !text.contains('\n')
                    && self.tape.items.get(index + 1).is_some_and(|next| {
                        self.tape.slots[index + 1].gap == Gap::Adjacent
                            && (!self.line_after_comments
                                || matches!(next.piece, Piece::Comment(_)))
                    });
                if !inline_right {
                    self.line_after_comments = false;
                    self.writer.line()?;
                }
            }
        }
        Ok(())
    }

    fn paragraph_boundary(&self, index: usize) -> bool {
        use TokenKind::*;
        let before = &self.tape.items[index - 1];
        let after = &self.tape.items[index];
        // An end-of-line comment on the header carries its paragraph boundary.
        let after_header = self.tape.slots[index - 1].header_end
            || (matches!(before.piece, Piece::Comment(_))
                && self.tape.slots[index - 1].gap == Gap::Adjacent
                && self.tape.slots[index - 1]
                    .previous
                    .is_some_and(|prior| self.tape.slots[prior].header_end));
        !matches!(token(before), Some(LBrace))
            && !matches!(token(after), Some(RBrace | Else))
            && (after_header
                || matches!(token(before), Some(Semicolon | RBrace))
                || token(before).is_none()
                || token(after).is_none())
    }

    fn emit_token(
        &mut self,
        index: usize,
        kind: &TokenKind,
        spelling: &str,
    ) -> Result<(), Diagnostic> {
        use TokenKind::*;
        let rule = self.rules[index];
        let slot = self.tape.slots[index];
        self.choose_inline(index, rule)?;

        match rule.signature {
            Signature::ClauseStart { end, width }
                if !self.writer.occupied() || !self.fits(width, slot.space) =>
            {
                self.clause_until = end;
                self.writer.line()?;
            }
            _ => {}
        }
        let expanded = index >= self.inline_until && rule.form != Form::PackedImport;
        let closed = match slot.edge {
            Some(Edge::Close(_)) => self.frames.pop().map(|frame| frame.scope),
            _ => None,
        };
        let prior = self.tape.prior(index);
        let after_block = expanded
            && prior == Some(&RBrace)
            && !matches!(kind, Else | Comma | Semicolon | RParen | RBracket | RAngle)
            && (*kind != Dot || self.settings.style == FormatStyle::Legacy);
        if after_block
            || closed.is_some_and(Scope::breaks_at_close)
            || rule.before == Boundary::Import
            || expanded && matches!(rule.before, Boundary::Line | Boundary::Indented)
            || index < self.clause_until && rule.signature == Signature::ClauseItem
        {
            self.writer.line()?;
        }

        let space = if rule.form == Form::PackedImport {
            slot.packed_space
        } else {
            slot.space
        };
        let soft_wrap = expanded
            && self.writer.occupied()
            && (space || matches!(prior, Some(LParen | LBracket)))
            && rule.before != Boundary::Keep
            && !self.fits(Some(slot.joined_width), space);
        let return_wrap = match rule.signature {
            Signature::ReturnStart(width) => !self.fits(width, space),
            _ => false,
        };
        if soft_wrap || return_wrap {
            self.writer.line()?;
        }
        let current = self.indentation();
        // A wrapped inline comment ends the line on the next pass too.
        // Use the same line-start indentation in both representations.
        let follows_comment =
            index > 0 && matches!(self.tape.items[index - 1].piece, Piece::Comment(_));
        let continuation = usize::from(
            rule.before == Boundary::Indented
                || soft_wrap && !follows_comment
                || !self.writer.occupied() && current.in_delimiter && *kind != RBrace,
        );
        let signature_indent = if !self.writer.occupied()
            && (matches!(
                rule.signature,
                Signature::ReturnStart(_) | Signature::Return
            ) || index < self.clause_until)
        {
            2
        } else {
            0
        };
        let indentation = current.blocks + current.lists.max(continuation).max(signature_indent);
        let list_indent = rule
            .list
            .filter(|list| {
                expanded
                    && (list.force
                        || list.width.is_none_or(|width| {
                            self.writer.position(indentation, space) + width
                                > self.settings.max_width
                        }))
            })
            .map_or(0, |list| list.continuation);
        self.writer.write(spelling, indentation, space)?;

        let opened = match slot.edge {
            Some(Edge::Open(Delimiter::Brace)) if expanded && rule.form == Form::Flow => {
                Some(Scope::Block)
            }
            Some(Edge::Open(Delimiter::Brace)) => Some(Scope::InlineBrace),
            Some(Edge::Open(_)) => Some(Scope::Delimited(list_indent)),
            _ => None,
        };
        if let Some(scope) = opened {
            self.frames.push(Frame {
                scope,
                indent: current.inside(scope),
            });
        }
        let ends_list_item = *kind == Comma
            && !slot.closure
            && matches!(
                self.frames.last().map(|frame| frame.scope),
                Some(Scope::Delimited(1..))
            );
        let ends_statement_line = matches!(opened, Some(Scope::Block)) || *kind == Semicolon;
        if ends_statement_line
            || slot.header_end
            || expanded && rule.after
            || list_indent > 0
            || ends_list_item
        {
            let trailing_comment = self.tape.items.get(index + 1).is_some_and(|next| {
                matches!(next.piece, Piece::Comment(_))
                    && self.tape.slots[index + 1].gap == Gap::Adjacent
            });
            // Defer statement breaks until after their attached comments.
            self.line_after_comments = ends_statement_line && trailing_comment;
            if !trailing_comment {
                self.writer.line()?;
            }
        }
        Ok(())
    }

    fn choose_inline(&mut self, index: usize, rule: Rule) -> Result<(), Diagnostic> {
        let Some(inline) = rule.inline.filter(|_| index >= self.inline_until) else {
            return Ok(());
        };
        let fits_here =
            self.writer.occupied() && self.fits(Some(inline.width), self.tape.slots[index].space);
        let indent = self.indentation();
        let fits_next = rule.signature != Signature::Brace
            && (indent.blocks + indent.lists.max(1)) * self.settings.tab_spaces + inline.width
                <= self.settings.max_width;
        if fits_here || fits_next {
            if !fits_here {
                self.writer.line()?;
            }
            self.inline_until = inline.end;
        }
        Ok(())
    }

    fn fits(&self, width: Option<usize>, space: bool) -> bool {
        width.is_some_and(|width| self.writer.position(0, space) + width <= self.settings.max_width)
    }
}
