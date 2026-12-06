//! Select layout groups and boundaries from syntax and preserved tokens.

use qleisli::frontend::ast::{Module, Requirement};
use qleisli::frontend::lexer::TokenKind;

use super::super::super::settings::ParamsLayout;
use super::{
    Boundary, Delimiter, Edge, Form, Inline, List, Rule, Settings, Signature, Tape, token,
};

pub(super) fn plan(tape: &Tape<'_>, module: &Module, settings: Settings) -> Vec<Rule> {
    let mut rules = vec![Rule::default(); tape.items.len()];
    imports(tape, module, settings, &mut rules);
    signatures(tape, module, settings, &mut rules);
    lists(tape, module, settings, &mut rules);
    blocks(tape, module, settings, &mut rules);
    if settings.use_small_heuristics && settings.chain_width != 0 {
        chains(tape, settings.chain_width, &mut rules);
    }
    for member in module.type_decls.iter().flat_map(|ty| ty.member_spans()) {
        rules[tape.at(member.start)].before = Boundary::Line;
    }
    rules
}

fn imports(tape: &Tape<'_>, module: &Module, settings: Settings, rules: &mut [Rule]) {
    let mut previous = None;
    for import in &module.uses {
        // All leaves of a written import group share its statement span.
        if previous == Some(import.span) {
            continue;
        }
        previous = Some(import.span);
        let start = tape.at(import.span.start);
        let end = tape.at(import.span.end);
        rules[start].before = Boundary::Import;
        let packed = settings.use_small_heuristics
            && tape.items[start..end]
                .iter()
                .all(|item| token(item).is_some())
            && tape
                .flat_width(start..end, Form::PackedImport)
                .is_some_and(|width| width <= settings.max_width);
        for (item, rule) in tape.items[start..end].iter().zip(&mut rules[start..end]) {
            if packed {
                rule.form = Form::PackedImport;
            } else if token(item) == Some(&TokenKind::Comma) {
                rule.after = true;
            }
        }
    }
}

fn signatures(tape: &Tape<'_>, module: &Module, settings: Settings, rules: &mut [Rule]) {
    use TokenKind::*;
    for declaration in &module.decls {
        let type_start = tape.at(declaration.return_type.span.start);
        let type_end = tape.at(declaration.return_type.span.end);
        let decl_end = tape.at(declaration.span.end);
        let Some(arrow) = tape.slots[type_start]
            .previous
            .filter(|&index| token(&tape.items[index]) == Some(&Arrow))
        else {
            continue;
        };
        let brace = (type_end..decl_end).find(|&i| token(&tape.items[i]) == Some(&LBrace));
        let clause = brace.and_then(|brace| {
            (type_end..brace).find(|&i| token(&tape.items[i]) == Some(&Requires))
        });
        for rule in &mut rules[arrow..type_end] {
            rule.signature = Signature::Return;
        }
        let return_end = match (brace, clause) {
            (Some(brace), None) => brace + 1,
            _ => type_end,
        };
        rules[arrow].signature =
            Signature::ReturnStart(tape.flat_width(arrow..return_end, Form::Flow));

        let Some(brace) = brace else { continue };
        rules[brace].signature = Signature::Brace;
        rules[brace].before = Boundary::Keep;
        if let Some(clause) = clause {
            for rule in &mut rules[clause..brace] {
                rule.signature = Signature::Clause;
            }
            rules[clause].signature = Signature::ClauseStart {
                end: brace,
                width: tape.flat_width(clause..brace + 1, Form::Flow),
            };
            for (index, requirement) in declaration.requires.iter().enumerate() {
                let start = match requirement {
                    Requirement::Access(access) => access.span.start,
                    Requirement::Predicate(predicate) => predicate.left.span.start,
                };
                let rule = &mut rules[tape.at(start)];
                if index == 0 {
                    rule.before = Boundary::Keep;
                } else {
                    rule.signature = Signature::ClauseItem;
                }
            }
        }
        if settings.use_small_heuristics && settings.single_line_fn_max_width > 0 {
            rules[brace].inline = tape
                .expression_body_end(brace)
                .filter(|&end| end == decl_end)
                .and_then(|end| {
                    fitting_inline(tape, brace, end, settings.single_line_fn_max_width)
                });
        }
    }
}

fn lists(tape: &Tape<'_>, module: &Module, settings: Settings, rules: &mut [Rule]) {
    use TokenKind::*;
    let mut parameters = module
        .decls
        .iter()
        .filter_map(|decl| decl.params.first().map(|param| param.span.start))
        .peekable();
    for (start, slot) in tape.slots.iter().enumerate() {
        let Some(end) = slot.close.filter(|&end| end > start + 1) else {
            continue;
        };
        if !matches!(slot.edge, Some(Edge::Open(Delimiter::Round))) {
            continue;
        }
        let first_argument = tape.items[start + 1..end]
            .iter()
            .find(|item| token(item).is_some())
            .map(|item| item.start);
        while parameters
            .peek()
            .is_some_and(|offset| *offset < tape.items[start].start)
        {
            parameters.next();
        }
        let parameter_list =
            first_argument.is_some() && first_argument == parameters.peek().copied();
        let width = tape.flat_width(start..end + 1, Form::Flow);
        rules[start].list = if parameter_list {
            match settings.fn_params_layout {
                ParamsLayout::Tall => Some(List {
                    width,
                    continuation: 2,
                    force: false,
                }),
                ParamsLayout::Vertical => Some(List {
                    width,
                    continuation: 1,
                    force: true,
                }),
                ParamsLayout::Auto => None,
            }
        } else if matches!(tape.prior(start), Some(Ident(_))) {
            Some(List {
                width,
                continuation: 1,
                force: settings.use_small_heuristics
                    && settings.fn_call_width > 0
                    && width.is_some_and(|width| width > settings.fn_call_width),
            })
        } else {
            None
        };
    }
}

#[derive(Clone, Copy)]
enum Scope {
    Delimited,
    CoherentHead,
    Block { items: bool },
}

fn blocks(tape: &Tape<'_>, module: &Module, settings: Settings, rules: &mut [Rule]) {
    use TokenKind::*;
    let mut scopes = Vec::new();
    let mut coherent = false;
    for (index, item) in tape.items.iter().enumerate() {
        let Some(kind) = token(item) else { continue };
        let follows_coherent_head = std::mem::take(&mut coherent);
        match tape.slots[index].edge {
            Some(Edge::Open(Delimiter::Round))
                if matches!(tape.prior(index), Some(Qif | Qmatch)) =>
            {
                scopes.push(Scope::CoherentHead);
            }
            Some(Edge::Open(Delimiter::Brace)) => {
                let end = tape.slots[index].close.unwrap_or(index);
                let mut tokens = tape.items[index + 1..end.max(index + 1)]
                    .iter()
                    .filter_map(token);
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
                let type_decl = module
                    .type_decls
                    .partition_point(|decl| decl.span.end <= item.start);
                let declared_fields = module
                    .type_decls
                    .get(type_decl)
                    .is_some_and(|decl| decl.span.start <= item.start);
                let compact = record
                    && !declared_fields
                    && settings.use_small_heuristics
                    && settings.struct_lit_width > 0
                    && simple_record(&tape.items[index + 1..end])
                    && tape
                        .flat_width(index..end + 1, Form::Flow)
                        .is_some_and(|width| width <= settings.struct_lit_width);
                if compact {
                    rules[index].form = Form::CompactRecord;
                }
                scopes.push(Scope::Block {
                    items: follows_coherent_head || record && !compact || ordinary_match,
                });
            }
            Some(Edge::Open(_)) => scopes.push(Scope::Delimited),
            Some(Edge::Close(_)) => coherent = matches!(scopes.pop(), Some(Scope::CoherentHead)),
            None if *kind == Comma
                && matches!(scopes.last(), Some(Scope::Block { items: true })) =>
            {
                rules[index].after = true;
            }
            _ => {}
        }
        if *kind == If
            && settings.use_small_heuristics
            && settings.single_line_if_else_max_width > 0
        {
            rules[index].inline = conditional_end(tape, index).and_then(|end| {
                fitting_inline(tape, index, end, settings.single_line_if_else_max_width)
            });
        }
    }
}

fn simple_record(fields: &[super::SpannedPiece<'_>]) -> bool {
    use TokenKind::*;
    let mut items = fields.iter().peekable();
    loop {
        if !matches!(items.next().and_then(token), Some(Ident(_)))
            || items.next().and_then(token) != Some(&Colon)
            || !matches!(items.next().and_then(token), Some(Ident(_) | Zero | One))
        {
            return false;
        }
        match items.next() {
            None => return true,
            Some(item) if token(item) == Some(&Comma) && items.peek().is_some() => {}
            _ => return false,
        }
    }
}

fn conditional_end(tape: &Tape<'_>, start: usize) -> Option<usize> {
    use TokenKind::*;
    let first = (start + 1..tape.items.len()).find(|&index| {
        matches!(
            token(&tape.items[index]),
            Some(LBrace | RBrace | Semicolon | Static)
        )
    })?;
    if token(&tape.items[first]) != Some(&LBrace) {
        return None;
    }
    let second = tape.expression_body_end(first)?;
    let following = tape.items.get(second..second + 2)?;
    if token(&following[0]) != Some(&Else) || token(&following[1]) != Some(&LBrace) {
        return None;
    }
    tape.expression_body_end(second + 1)
}

fn fitting_inline(tape: &Tape<'_>, start: usize, end: usize, limit: usize) -> Option<Inline> {
    let width = tape.flat_width(start..end, Form::Flow)?;
    (width <= limit).then_some(Inline { end, width })
}

fn chains(tape: &Tape<'_>, limit: usize, rules: &mut [Rule]) {
    use TokenKind::*;
    let mut index = 0;
    while let Some(item) = tape.items.get(index) {
        let first = index;
        if matches!(token(item), Some(Ident(_) | RParen)) {
            while let Some(pair) = tape.items.get(index + 1..index + 3) {
                if token(&pair[0]) != Some(&Dot) || !matches!(token(&pair[1]), Some(Ident(_))) {
                    break;
                }
                index += 2;
            }
        }
        if tape
            .flat_width(first..index + 1, Form::Flow)
            .is_some_and(|width| width > limit)
        {
            for rule in rules[first + 1..index + 1].iter_mut().step_by(2) {
                rule.before = Boundary::Indented;
            }
        }
        index += 1;
    }
}
