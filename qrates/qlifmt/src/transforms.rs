//! Individually enabled rewrites with conservative syntax and binding conditions.

use std::collections::BTreeSet;
use std::ops::Range;

use qleisli::frontend::ast::{BasisExprKind, ExprKind, FnBody, Span};
use qleisli::frontend::documentation::DocumentedModule;
use qleisli::frontend::lexer::{TokenKind, lex};
use qleisli::frontend::parser::parse_documented_module;
use qleisli::frontend::project::bundled_std;

use crate::support::report::Diagnostic;

use super::formatter::same_documentation;
use super::settings::Settings;

pub(super) fn skipped(message: String) -> Diagnostic {
    Diagnostic {
        severity: "warning".into(),
        ..Diagnostic::error("format_transform_skipped", "qlifmt", message)
    }
}

pub(super) fn rewrite(
    label: &str,
    source: &str,
    original: &DocumentedModule,
    settings: Settings,
    diagnostics: &mut Vec<Diagnostic>,
) -> String {
    let mut output = source.to_owned();
    if settings.remove_nested_parens {
        let mut edits = Vec::new();
        let mut blocked = false;
        for (index, declaration) in original.syntax.decls.iter().enumerate() {
            let Some((span, value)) = atomic_result(&declaration.body) else {
                continue;
            };
            let text = &source[span.start..span.end];
            if !nested_grouping(text) {
                continue;
            }

            let mut inner = text.trim();
            while let Some(group) = inner
                .strip_prefix('(')
                .and_then(|group| group.strip_suffix(')'))
            {
                inner = group.trim();
            }
            if let Some(value) = value.filter(|&value| inner == value) {
                edits.push((index, span, value));
            } else {
                blocked = true;
            }
        }
        if !edits.is_empty() {
            let mut proposed = String::with_capacity(source.len());
            let mut cursor = 0;
            for &(_, span, value) in &edits {
                proposed.push_str(&source[cursor..span.start]);
                proposed.push('(');
                proposed.push_str(value);
                proposed.push(')');
                cursor = span.end;
            }
            proposed.push_str(&source[cursor..]);
            if parse_documented_module(&proposed).is_ok_and(|reparsed| {
                original.syntax.decls.len() == reparsed.syntax.decls.len()
                    && edits.iter().all(|&(index, _, value)| {
                        atomic_result(&reparsed.syntax.decls[index].body)
                            .and_then(|(_, candidate)| candidate)
                            == Some(value)
                    })
                    && same_documentation(original, &reparsed)
            }) {
                output = proposed;
            } else {
                blocked = true;
            }
        }
        if blocked {
            diagnostics.push(skipped(format!("{label}: nested parentheses are eligible only around an uncommented atomic function result.")));
        }
    }
    if settings.reorder_imports && has_unordered_group(original) {
        // Reparse after parenthesis edits so every span is relative to these bytes.
        let parsed = parse_documented_module(&output).expect("validated rewrite");
        if let Some((range, replacement)) = private_gate_group(&output, &parsed) {
            let mut proposed = output.clone();
            proposed.replace_range(range, &replacement);
            if parse_documented_module(&proposed).is_ok_and(|candidate| {
                same_documentation(&parsed, &candidate) && imports(&parsed) == imports(&candidate)
            }) {
                output = proposed;
            } else {
                diagnostics.push(skipped(format!("{label}: the reordered import group did not preserve the imported paths and documentation.")));
            }
        } else {
            diagnostics.push(skipped(format!("{label}: import ordering requires one uncommented private std::gate group, no implicit prelude, and distinct bundled names.")));
        }
    }
    if settings.match_block_trailing_comma {
        let (proposed, skipped_block) = block_trailing_commas(&output);
        if skipped_block {
            diagnostics.push(skipped(format!("{label}: terminal block-arm commas require match or qmatch with no intervening comment.")));
        }
        if proposed != output {
            if parse_documented_module(&proposed)
                .is_ok_and(|candidate| same_documentation(original, &candidate))
            {
                output = proposed;
            } else {
                diagnostics.push(skipped(format!(
                    "{label}: terminal block-arm commas did not preserve parsed documentation."
                )));
            }
        }
    }
    output
}

// In the linked grammar only match, qmatch and qif accept an arrow
// followed by an explicit block. A terminal separator is valid in the
// first two forms, with a required separator between nonterminal arms.
fn block_trailing_commas(source: &str) -> (String, bool) {
    use TokenKind::*;
    let tokens = lex(source).expect("parsed transform input");
    let mut braces = Vec::new();
    let mut parentheses = Vec::new();
    let mut previous = None;
    let mut qif_head = false;
    let mut skipped = false;
    let mut cursor = 0;
    let mut result = String::with_capacity(source.len());
    for (index, item) in tokens.iter().enumerate() {
        let closes_qif_head = std::mem::take(&mut qif_head);
        match item.kind {
            LParen => parentheses.push(previous == Some(&Qif)),
            RParen => qif_head = parentheses.pop().unwrap_or(false),
            LBrace => braces.push((previous == Some(&FatArrow), closes_qif_head)),
            RBrace => {
                let leaf_block = braces.pop().is_some_and(|(after_arrow, _)| after_arrow);
                let terminal = tokens.get(index + 1).filter(|next| next.kind == RBrace);
                let eligible = leaf_block && braces.last().is_some_and(|(_, qif)| !qif);
                if let Some(next) = terminal.filter(|_| eligible) {
                    if !source[item.span.end..next.span.start].trim().is_empty() {
                        skipped = true;
                    } else {
                        result.push_str(&source[cursor..item.span.end]);
                        result.push(',');
                        cursor = item.span.end;
                    }
                }
            }
            _ => {}
        }
        previous = Some(&item.kind);
    }
    result.push_str(&source[cursor..]);
    (result, skipped)
}

// Both outer pairs must surround the whole expression. A tuple such as
// ((a), (b)) has adjacent opening parentheses but no second enclosing pair.
fn nested_grouping(text: &str) -> bool {
    use TokenKind::{LParen, RParen};
    if !text.trim_start().starts_with('(') {
        return false;
    }
    let Ok(tokens) = lex(text) else {
        return false;
    };
    let [first, second, .., penultimate, last, _eof] = tokens.as_slice() else {
        return false;
    };
    if first.kind != LParen
        || second.kind != LParen
        || penultimate.kind != RParen
        || last.kind != RParen
    {
        return false;
    }
    let trailing = tokens.len() - 3;
    let mut depth = 0;
    for token in &tokens[..trailing] {
        match token.kind {
            LParen => depth += 1,
            RParen => {
                if depth <= 2 {
                    return false;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    depth == 2
}

fn atomic_result(body: &FnBody) -> Option<(Span, Option<&str>)> {
    let bit = |value| if value { "1" } else { "0" };
    match body {
        FnBody::Quantum(block) => {
            let result = &block.result;
            let value = match &result.kind {
                ExprKind::Name(name) => Some(name.text.as_str()),
                ExprKind::Bit(value) => Some(bit(*value)),
                _ => None,
            };
            Some((result.span, value))
        }
        FnBody::Basis(result) => {
            let value = match &result.kind {
                BasisExprKind::Name(name) => Some(name.text.as_str()),
                BasisExprKind::Bit(value) => Some(bit(*value)),
                _ => None,
            };
            Some((result.span, value))
        }
        _ => None,
    }
}

fn has_unordered_group(module: &DocumentedModule) -> bool {
    module.syntax.uses.windows(2).any(|pair| {
        pair[0].span == pair[1].span
            && pair[0]
                .path
                .iter()
                .map(|part| &part.text)
                .cmp(pair[1].path.iter().map(|part| &part.text))
                .is_gt()
    })
}

fn imports(module: &DocumentedModule) -> BTreeSet<Vec<&str>> {
    module
        .syntax
        .uses
        .iter()
        .map(|import| import.path.iter().map(|part| part.text.as_str()).collect())
        .collect()
}

fn private_gate_group(source: &str, parsed: &DocumentedModule) -> Option<(Range<usize>, String)> {
    let module = &parsed.syntax;
    let first = module.uses.first()?;
    if !module.no_implicit_prelude
        || module.uses.len() < 2
        || parsed.import_docs.iter().any(|docs| !docs.is_empty())
    {
        return None;
    }
    let bundled = bundled_std().ok()?;
    let (_, gate) = bundled.modules().find(|(name, _)| *name == "std::gate")?;
    let gate = parse_documented_module(gate).ok()?;
    let exported: BTreeSet<_> = gate
        .syntax
        .decls
        .iter()
        .filter(|declaration| declaration.public)
        .map(|declaration| declaration.name.text.as_str())
        .collect();
    let mut order = Vec::new();
    let mut names = BTreeSet::new();
    for import in &module.uses {
        let [namespace, group, leaf] = import.path.as_slice() else {
            return None;
        };
        if import.span != first.span
            || import.public
            || namespace.text != "std"
            || group.text != "gate"
            || !exported.contains(leaf.text.as_str())
            || !names.insert(leaf.text.as_str())
        {
            return None;
        }
        order.push(leaf.text.as_str());
    }
    if module
        .decls
        .iter()
        .any(|declaration| names.contains(declaration.name.text.as_str()))
        || module
            .type_decls
            .iter()
            .any(|declaration| names.contains(declaration.name.text.as_str()))
    {
        return None;
    }
    let range = first.span.start..first.span.end;
    let written: String = source[range.clone()]
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    let comma = if written.ends_with(",};") { "," } else { "" };
    if written != format!("usestd::gate::{{{}{comma}}};", order.join(",")) {
        return None;
    }
    Some((
        range,
        format!(
            "use std::gate::{{{}{comma}}};",
            names.into_iter().collect::<Vec<_>>().join(", ")
        ),
    ))
}
