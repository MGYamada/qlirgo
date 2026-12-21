//! A shared, syntax-derived inventory for both documentation formats.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::rc::Rc;

use qleisli::frontend::ast::{Decl, FnBody, TypeDeclKind};
use qleisli::frontend::documentation::DocComment;
use qleisli::frontend::lexer::{Token, TokenKind, lex};
use qleisli::frontend::parser::parse_documented_module;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{Files, portable_relative};
use crate::support::source::parse_diagnostic;

use super::super::output_error;

// Keep one path key per module. Names stay local even under deep roots.
type Symbols = HashMap<String, HashMap<String, Option<(usize, usize)>>>;

pub(super) struct Document<'a> {
    pub modules: Vec<Module<'a>>,
    declarations: Symbols,
}

pub(super) struct Module<'a> {
    pub name: String,
    pub stem: &'a str,
    pub source: &'a str,
    pub docs: String,
    pub no_implicit_prelude: bool,
    pub items: Vec<Item<'a>>,
}

pub(super) struct Item<'a> {
    pub name: String,
    pub anchor: String,
    pub declaration: Declaration<'a>,
    pub signature: Cow<'a, str>,
    pub docs: Rc<str>,
    pub visibility: &'static str,
    pub line: usize,
}

pub(super) enum Declaration<'a> {
    Reexport(String),
    Type {
        members: Vec<Member<'a>>,
        omitted_fields: bool,
    },
    Function,
}

pub(super) struct Member<'a> {
    pub name: String,
    pub signature: &'a str,
    pub docs: String,
    pub kind: &'static str,
}

impl Item<'_> {
    pub fn label(&self) -> &'static str {
        match self.declaration {
            Declaration::Reexport(_) => "public reexport",
            _ => self.visibility,
        }
    }
}

impl<'a> Document<'a> {
    pub fn parse(files: &'a Files, include_private: bool) -> Result<Self, Diagnostic> {
        let mut modules = Vec::new();
        let mut declarations = Symbols::new();
        let mut reexport_bytes = crate::support::snapshot::TOTAL_BYTES;
        for (label, bytes) in files {
            let mut module = Module::parse(label, bytes, include_private, &mut reexport_bytes)?;
            let local = declarations.entry(module.name.clone()).or_default();
            let mut anchor_counts = BTreeMap::<String, usize>::new();
            for (index, item) in module.items.iter_mut().enumerate() {
                let count = anchor_counts.entry(item.anchor.clone()).or_default();
                *count += 1;
                if *count > 1 {
                    item.anchor = format!("{}-{count}", item.anchor);
                }
                local
                    .entry(item.name.clone())
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some((modules.len(), index)));
            }
            modules.push(module);
        }
        // Compress each reexport chain once. A temporarily empty slot
        // breaks cycles, just like a missing or ambiguous declaration.
        // Every alias is traversed at most once, even for unresolved chains.
        for module in &modules {
            for item in &module.items {
                if !matches!(item.declaration, Declaration::Reexport(_)) {
                    continue;
                }
                let mut key = (module.name.as_str(), item.name.as_str());
                let mut chain = Vec::new();
                let target = loop {
                    let Some(slot) = declarations
                        .get_mut(key.0)
                        .and_then(|local| local.get_mut(key.1))
                    else {
                        break None;
                    };
                    let Some((owner, index)) = *slot else {
                        break None;
                    };
                    let Declaration::Reexport(next) = &modules[owner].items[index].declaration
                    else {
                        break *slot;
                    };
                    *slot = None;
                    chain.push(key);
                    let Some(next_key) = next.rsplit_once("::") else {
                        break None;
                    };
                    key = next_key;
                };
                for (owner, alias) in chain {
                    *declarations
                        .get_mut(owner)
                        .and_then(|local| local.get_mut(alias))
                        .expect("visited alias") = target;
                }
            }
        }
        Ok(Self {
            modules,
            declarations,
        })
    }

    pub fn resolve(&self, name: &str) -> Option<(&Module<'a>, &Item<'a>)> {
        let (owner, symbol) = name.rsplit_once("::")?;
        let (module, item) = self
            .declarations
            .get(owner)?
            .get(symbol)
            .copied()
            .flatten()?;
        let module = &self.modules[module];
        Some((module, &module.items[item]))
    }
}

impl<'a> Module<'a> {
    fn parse(
        label: &'a str,
        bytes: &'a [u8],
        include_private: bool,
        reexport_bytes: &mut usize,
    ) -> Result<Self, Diagnostic> {
        if portable_relative(Path::new(label))? != label {
            return Err(output_error(
                "Documentation inputs must have canonical paths.",
            ));
        }
        let stem = label.strip_suffix(".qli").ok_or_else(|| {
            output_error("Documentation inputs must have canonical relative .qli paths.")
        })?;
        let source = std::str::from_utf8(bytes).map_err(|_| {
            Diagnostic::error(
                "source_encoding",
                "compiler",
                "Qleisli source must be UTF-8.",
            )
        })?;
        let documented = parse_documented_module(source)
            .map_err(|error| parse_diagnostic(label, source, &error))?;
        // Basis and static bodies do not carry the opening brace's span.
        let tokens = lex(source).map_err(|error| parse_diagnostic(label, source, &error.into()))?;
        let mut line_starts = vec![0];
        line_starts.extend(source.match_indices('\n').map(|(offset, _)| offset + 1));
        let line = |offset| line_starts.partition_point(|&start| start <= offset);
        let mut items = Vec::new();
        // The parser expands each public group consecutively. Retain one
        // normalized string for all names with the same source comments.
        let mut previous: &[DocComment] = &[];
        let mut shared = Rc::<str>::from("");
        for (export, docs) in documented.syntax.uses.iter().zip(&documented.import_docs) {
            if !export.public {
                continue;
            }
            if previous != docs.as_slice() {
                shared = comments(docs).into();
                previous = docs;
            }
            let name = export.path.last().expect("parsed public import");
            // Charge both retained strings before allocating either of them.
            let path_bytes = export
                .path
                .iter()
                .map(|part| part.text.len())
                .sum::<usize>()
                + 2 * (export.path.len() - 1);
            *reexport_bytes = reexport_bytes
                .checked_sub(2 * path_bytes + "pub use ;".len())
                .ok_or_else(|| {
                    Diagnostic::error(
                        "limit",
                        "qlidoc",
                        "Expanded reexport paths and signatures exceed the 16 MiB document budget.",
                    )
                })?;
            let target = export
                .path
                .iter()
                .map(|part| part.text.as_str())
                .collect::<Vec<_>>()
                .join("::");
            items.push(Item {
                name: name.text.clone(),
                anchor: format!("reexport-{}", name.text),
                signature: format!("pub use {target};").into(),
                declaration: Declaration::Reexport(target),
                docs: Rc::clone(&shared),
                visibility: "public",
                line: line(export.span.start),
            });
        }
        for ((decl, docs), member_docs) in documented
            .syntax
            .type_decls
            .iter()
            .zip(&documented.type_declaration_docs)
            .zip(&documented.type_member_docs)
        {
            if !decl.public && !include_private {
                continue;
            }
            let (members, omitted_fields) = match &decl.kind {
                TypeDeclKind::Enum { variants } => (
                    variants
                        .iter()
                        .zip(member_docs)
                        .map(|(variant, docs)| Member {
                            name: variant.text.clone(),
                            signature: &source[variant.span.start..variant.span.end],
                            docs: comments(docs),
                            kind: "variant",
                        })
                        .collect(),
                    false,
                ),
                TypeDeclKind::Record { fields } => (
                    fields
                        .iter()
                        .zip(member_docs)
                        .filter(|(field, _)| field.public || include_private)
                        .map(|(field, docs)| Member {
                            name: field.name.text.clone(),
                            signature: &source[field.span.start..field.span.end],
                            docs: comments(docs),
                            kind: if field.public {
                                "public field"
                            } else {
                                "private field"
                            },
                        })
                        .collect(),
                    !include_private && fields.iter().any(|field| !field.public),
                ),
            };
            items.push(Item {
                name: decl.name.text.clone(),
                anchor: format!("type-{}", decl.name.text),
                signature: (&source[decl.span.start..decl.body_span.start]).into(),
                declaration: Declaration::Type {
                    members,
                    omitted_fields,
                },
                docs: comments(docs).into(),
                visibility: visibility(decl.public),
                line: line(decl.span.start),
            });
        }
        for (decl, docs) in documented
            .syntax
            .decls
            .iter()
            .zip(&documented.declaration_docs)
        {
            if !decl.public && !include_private {
                continue;
            }
            items.push(Item {
                name: decl.name.text.clone(),
                anchor: format!("decl-{}", decl.name.text),
                signature: signature(source, decl, &tokens).into(),
                declaration: Declaration::Function,
                docs: comments(docs).into(),
                visibility: visibility(decl.public),
                line: line(decl.span.start),
            });
        }
        Ok(Self {
            name: stem.replace('/', "::"),
            stem,
            source,
            docs: comments(&documented.module_docs),
            no_implicit_prelude: documented.syntax.no_implicit_prelude,
            items,
        })
    }

    pub fn path(&self, extension: &str) -> String {
        format!("modules/{}.{extension}", self.stem)
    }

    pub fn source_path(&self, extension: &str) -> String {
        format!("source/{}.{extension}", self.stem)
    }
}

fn visibility(public: bool) -> &'static str {
    if public { "public" } else { "private" }
}

fn comments(comments: &[DocComment]) -> String {
    let mut output = String::new();
    for comment in comments {
        for line in comment.text.split('\n') {
            output.push_str(line.strip_prefix(' ').unwrap_or(line));
            output.push('\n');
        }
    }
    if !comments.is_empty() {
        output.push('\n');
    }
    output
}

fn signature<'a>(source: &'a str, declaration: &Decl, tokens: &[Token]) -> &'a str {
    let end = match &declaration.body {
        FnBody::Meaning { .. }
        | FnBody::MeaningReference { .. }
        | FnBody::MeaningCompose { .. }
        | FnBody::MeaningTensor { .. } => declaration.span.end,
        FnBody::Quantum(block) => block.span.start,
        FnBody::Natural(_) | FnBody::Basis(_) => {
            let start =
                tokens.partition_point(|token| token.span.start < declaration.return_type.span.end);
            tokens[start..]
                .iter()
                .take_while(|token| token.span.start < declaration.span.end)
                .find(|token| token.kind == TokenKind::LBrace)
                .map_or(declaration.return_type.span.end, |token| token.span.start)
        }
    };
    &source[declaration.span.start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_reexports_share_one_document_wide_allocation_limit() {
        let names = (0..500)
            .map(|i| format!("N{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let text = format!("pub use {}::{{{names}}};", "m".repeat(1200));
        let files = (0..16)
            .map(|i| (format!("m{i}.qli"), text.as_bytes().to_vec()))
            .collect();
        let error = Document::parse(&files, false)
            .err()
            .expect("reexport budget");
        assert_eq!(error.id, "limit");
        assert!(error.message.contains("reexport"));
    }

    #[test]
    fn deep_grouped_imports_share_module_keys_and_documentation() {
        let stem = format!("{}m", format!("{}/", "d".repeat(240)).repeat(15));
        let names = (0..600)
            .map(|n| format!("A{n}"))
            .collect::<Vec<_>>()
            .join(",");
        let text = format!(
            "/// {}\npub use other::{{{names}}};\n/// next\npub use other::B;",
            "c".repeat(1700)
        );
        let files = Files::from([(format!("{stem}.qli"), text.into_bytes())]);
        let doc = Document::parse(&files, false).unwrap();
        let items = &doc.modules[0].items;
        assert_eq!(doc.declarations.len(), 1);
        let local = &doc.declarations[&stem.replace('/', "::")];
        assert_eq!(local.len(), 601);
        assert!(local.keys().all(|key| key.len() <= 4));
        assert!(
            items[..600]
                .iter()
                .all(|item| Rc::ptr_eq(&items[0].docs, &item.docs))
        );
        assert_ne!(items[0].docs, items[600].docs);
    }

    #[test]
    fn long_reexport_chains_are_flattened_including_cycles_and_unknown_targets() {
        let mut files = Files::new();
        for i in 0..3200 {
            files.insert(
                format!("m{i:04}.qli"),
                format!(
                    "pub use m{:04}::{{item, looped, unknown, duplicate}};",
                    i + 1
                )
                .into_bytes(),
            );
        }
        files.insert(
            "m3200.qli".into(),
            b"pub classical fn item() -> Bit { 0 } pub use m0000::looped;
              pub use absent::unknown; pub use a::duplicate; pub use b::duplicate;"
                .to_vec(),
        );
        let document = Document::parse(&files, false).unwrap();
        let target = document.declarations["m3200"]["item"];
        assert!(target.is_some());
        for i in 0..3200 {
            let name = format!("m{i:04}::item");
            assert_eq!(document.declarations[&format!("m{i:04}")]["item"], target);
            assert_eq!(document.resolve(&name).unwrap().0.name, "m3200");
            for key in ["looped", "unknown", "duplicate"] {
                assert!(document.declarations[&format!("m{i:04}")][key].is_none());
            }
        }
    }
}
