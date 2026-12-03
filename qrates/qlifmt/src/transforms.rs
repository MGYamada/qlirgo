//! Individually enabled rewrites with conservative syntax and binding conditions.

use std::collections::BTreeSet;
use std::ops::Range;

use qleisli::frontend::ast::{BasisExprKind, ExprKind, FnBody, Span};
use qleisli::frontend::documentation::DocumentedModule;
use qleisli::frontend::lexer::{TokenKind, lex};
use qleisli::frontend::parser::parse_documented_module;
use qleisli::frontend::project::bundled_std;

use crate::support::report::Diagnostic;
use crate::support::source::parse_diagnostic;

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
    settings: Settings,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<String, Diagnostic> {
    let original = parse_documented_module(source)
        .map_err(|failure| parse_diagnostic(label, source, &failure))?;
    let mut output = source.to_owned();
    if settings.remove_nested_parens {
        let mut edits = Vec::new();
        for (index, declaration) in original.syntax.decls.iter().enumerate() {
            let Some((span, value)) = atom(&declaration.body) else {
                continue;
            };
            let text = &source[span.start..span.end];
            let mut inner = text.trim();
            let mut pairs = 0;
            while let Some(group) = inner
                .strip_prefix('(')
                .and_then(|group| group.strip_suffix(')'))
            {
                inner = group.trim();
                pairs += 1;
            }
            if pairs < 2 || inner != value {
                continue;
            }
            edits.push((index, span, value));
        }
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
        let valid = !edits.is_empty()
            && parse_documented_module(&proposed).is_ok_and(|reparsed| {
                original.syntax.decls.len() == reparsed.syntax.decls.len()
                    && edits.iter().all(|&(index, _, value)| {
                        atom(&reparsed.syntax.decls[index].body)
                            .is_some_and(|(_, candidate)| candidate == value)
                    })
                    && same_documentation(&original, &reparsed)
            });
        if valid {
            output = proposed;
        } else {
            diagnostics.push(skipped(format!("{label}: nested parentheses are eligible only around an uncommented atomic function result.")));
        }
    }
    if settings.reorder_imports {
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
                .is_ok_and(|candidate| same_documentation(&original, &candidate))
            {
                output = proposed;
            } else {
                diagnostics.push(skipped(format!(
                    "{label}: terminal block-arm commas did not preserve parsed documentation."
                )));
            }
        }
    }
    Ok(output)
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
                if let Some(next) = terminal.filter(|_| leaf_block) {
                    if braces.last().is_some_and(|(_, qif)| *qif)
                        || !source[item.span.end..next.span.start].trim().is_empty()
                    {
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

fn atom(body: &FnBody) -> Option<(Span, &str)> {
    let bit = |value| if value { "1" } else { "0" };
    match body {
        FnBody::Quantum(block) => {
            let result = &block.result;
            let value = match &result.kind {
                ExprKind::Name(name) => name.text.as_str(),
                ExprKind::Bit(value) => bit(*value),
                _ => return None,
            };
            Some((result.span, value))
        }
        FnBody::Basis(result) => {
            let value = match &result.kind {
                BasisExprKind::Name(name) => name.text.as_str(),
                BasisExprKind::Bit(value) => bit(*value),
                _ => return None,
            };
            Some((result.span, value))
        }
        _ => None,
    }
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
