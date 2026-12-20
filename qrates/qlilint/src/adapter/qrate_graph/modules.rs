//! Resolve each external path in its referring instance. The ordinary
//! resolver uses strings as module keys. Intern a distinct key per typed
//! module, never a joined package/module spelling or an ambient search path.
//! Preserve each source separately with its own reversible byte map.
// Copyright 2026 Qleisli Project Contributors. SPDX-License-Identifier: Apache-2.0.

use super::super::frontend::ast::UseDecl;
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Module {
    owner: String,
    name: String,
}

impl Module {
    fn label(&self) -> String {
        format!("{}::{}", self.owner, self.name)
    }
}

#[derive(Default)]
struct Symbols {
    keys: BTreeMap<Module, String>,
    names: BTreeMap<String, Module>,
}

struct Reference {
    spelling: String,
    target: String,
    item: String,
    span: Span,
}

struct Original<'a> {
    id: Module,
    path: &'a str,
    text: &'a str,
    edits: Vec<(Span, Span)>,
    refs: Vec<Reference>,
}

impl Original<'_> {
    fn failure(&self, class: &'static str, span: Span, message: impl Into<String>) -> Failure {
        let mut error = Failure::new(class, message);
        error.primary =
            SourceLocation::from_span(Path::new(self.path), self.text, span).map(|source| {
                Box::new(Location {
                    instance: self.id.owner.clone(),
                    module: self.id.name.clone(),
                    source,
                })
            });
        error
    }

    fn original_span(&self, span: Span) -> Span {
        let offset = |index: usize, end: bool| {
            let mut previous = (0, 0);
            for (current, original) in &self.edits {
                if index < current.start || (end && index == current.start) {
                    break;
                }
                if index < current.end {
                    return if end { original.end } else { original.start };
                }
                previous = (current.end, original.end);
            }
            index - previous.0 + previous.1
        };
        let start = offset(span.start, false);
        Span::new(start, offset(span.end, true).max(start))
    }

    fn dependency<'a>(
        &self,
        node: &'a Instance<'_>,
        alias: &str,
        span: Span,
    ) -> Result<&'a String, Failure> {
        node.direct
            .get(alias)
            .map(|edge| &edge.target)
            .ok_or_else(|| {
                self.failure(
                    "undeclared_dependency",
                    span,
                    format!("No direct dependency @{alias} in {}", self.id.owner),
                )
            })
    }

    /// Each parser-expanded leaf may name a different module. Keep the
    /// original item position for errors in each generated declaration.
    fn group(
        &mut self,
        leaves: &[UseDecl],
        tokens: &[Token],
        symbols: &Symbols,
        node: &Instance<'_>,
        source: &mut String,
    ) -> Result<(), Failure> {
        let starts = leaves
            .iter()
            .map(|u| u.path[0].span.start)
            .collect::<std::collections::BTreeSet<_>>();
        let mut external = BTreeMap::new();
        for pair in tokens.windows(2) {
            let marker = pair[0].span;
            if pair[0].kind == TokenKind::Hash && self.text.as_bytes()[marker.start] == b'@' {
                if self.text[..marker.start]
                    .ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                {
                    return Err(self.failure("parse", marker, "Expected a separate external path"));
                }
                if !starts.contains(&pair[1].span.start) {
                    return Err(self.failure(
                        "parse",
                        marker,
                        "An external alias must start its import path",
                    ));
                }
                external.insert(pair[1].span.start, marker);
            }
        }
        for u in leaves {
            let (item, prefix) = u
                .path
                .split_last()
                .ok_or_else(|| Failure::graph("Missing import"))?;
            let first = &u.path[0];
            let marker = external.get(&first.span.start);
            let (owner, modules) = if let Some(marker) = marker {
                let owner = self.dependency(node, &first.text, marker.cover(first.span))?;
                (owner, &prefix[1..])
            } else {
                (&self.id.owner, prefix)
            };
            if modules.is_empty() {
                return Err(self.failure(
                    "unresolved_item",
                    item.span,
                    "An import needs a module and item",
                ));
            }
            let name = modules
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join("::");
            let key = if marker.is_none() && first.text == "std" {
                name
            } else {
                symbols
                    .keys
                    .get(&Module {
                        owner: owner.clone(),
                        name,
                    })
                    .cloned()
                    .ok_or_else(|| {
                        self.failure(
                            "unresolved_item",
                            item.span,
                            format!("No such module in {owner}"),
                        )
                    })?
            };
            let here = source.len();
            if u.public {
                source.push_str("pub ");
            }
            source.push_str(&format!("use {key}::{};", item.text));
            self.edits.push((Span::new(here, source.len()), item.span));
        }
        // Re-anchor the remainder after the original closing brace and semicolon.
        let end = leaves[0].span.end;
        self.edits
            .push((Span::new(source.len(), source.len()), Span::new(end, end)));
        Ok(())
    }

    fn resolve(&mut self, symbols: &Symbols, node: &Instance<'_>) -> Result<String, Failure> {
        // A same-width marker lets the existing lexer handle UTF-8 offsets,
        // documentation and nested comments. No rewritten comment is retained.
        let tokens = lex(&self.text.replace('@', "#"))
            .map_err(|e| self.failure("parse", e.span, e.message))?;
        // Preserve byte offsets when removing the external marker. The
        // ordinary syntax determines whether a path ends in a variant.
        let parsed = parse_module(&self.text.replace('@', " "))
            .map_err(|e| self.failure("parse", e.span, e.message))?;
        let variants = super::variants::starts(&parsed);
        let mut imports = parsed.uses.chunk_by(|a, b| a.span == b.span).peekable();
        let mut source = String::new();
        let mut copied = 0;
        let mut i = 0;
        while i < tokens.len() {
            let start = tokens[i].span.start;
            if let Some(leaves) = imports.next_if(|group| group[0].span.start == start) {
                let end = leaves[0].span.end;
                let after = i + tokens[i..].partition_point(|t| t.span.start < end);
                let statement = &tokens[i..after];
                if statement.iter().any(|t| t.kind == TokenKind::LBrace) {
                    source.push_str(&self.text[copied..start]);
                    self.group(leaves, statement, symbols, node, &mut source)?;
                    copied = end;
                    i = after;
                    continue;
                }
            }
            let external = tokens[i].kind == TokenKind::Hash && self.text.as_bytes()[start] == b'@';
            if external
                && i > 0
                && (tokens[i - 1].kind == TokenKind::DoubleColon
                    || (tokens[i - 1].span.end == start
                        && self.text[..start]
                            .ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')))
            {
                return Err(self.failure(
                    "parse",
                    tokens[i].span,
                    "Expected a separate external path",
                ));
            }
            let mut j = i + usize::from(external);
            let mut parts = Vec::new();
            while let Some(Token {
                kind: TokenKind::Ident(name),
                span,
            }) = tokens.get(j)
            {
                parts.push((name.as_str(), *span));
                j += 1;
                if tokens
                    .get(j)
                    .is_none_or(|t| t.kind != TokenKind::DoubleColon)
                    || !matches!(
                        tokens.get(j + 1).map(|t| &t.kind),
                        Some(TokenKind::Ident(_))
                    )
                {
                    break;
                }
                j += 1;
            }
            if parts.is_empty() {
                if external {
                    return Err(self.failure(
                        "parse",
                        tokens[i].span,
                        "Expected a direct alias after @",
                    ));
                }
                i += 1;
                continue;
            }
            i = j;
            let span = Span::new(start, parts.last().unwrap().1.end);
            let first = parts[0].0;
            let owner = if external {
                self.dependency(node, first, span)?
            } else {
                &self.id.owner
            };
            let path = &parts[usize::from(external)..];
            let suffix = 1 + usize::from(variants.contains(&parts[0].1.start));
            let count = path.len().saturating_sub(suffix);
            if count == 0 {
                if external {
                    return Err(self.failure(
                        "unresolved_item",
                        span,
                        "An external reference needs a module and item",
                    ));
                }
                continue;
            }
            if !external && first == "std" {
                continue;
            }
            let name = path[..count]
                .iter()
                .map(|p| p.0)
                .collect::<Vec<_>>()
                .join("::");
            let Some(symbol) = symbols.keys.get(&Module {
                owner: owner.clone(),
                name,
            }) else {
                if external || symbols.names.contains_key(first) {
                    return Err(self.failure(
                        "unresolved_item",
                        span,
                        format!("No such module in {owner}"),
                    ));
                }
                continue;
            };
            let original = Span::new(start, path[count - 1].1.end);
            source.push_str(&self.text[copied..start]);
            let here = source.len();
            source.push_str(symbol);
            self.edits.push((Span::new(here, source.len()), original));
            copied = original.end;
            if let Some((item, _)) = path.get(count) {
                let mut spelling = parts.iter().map(|p| p.0).collect::<Vec<_>>().join("::");
                if external {
                    spelling.insert(0, '@');
                }
                self.refs.push(Reference {
                    spelling,
                    target: symbol.clone(),
                    item: (*item).into(),
                    span,
                });
            }
        }
        source.push_str(&self.text[copied..]);
        Ok(source)
    }
}

pub(super) struct Collection<'a> {
    pub(super) project: Project,
    symbols: Symbols,
    originals: BTreeMap<String, Original<'a>>,
}

impl<'a> Collection<'a> {
    pub(super) fn read(graph: &'a FrozenGraph<'_>, binding: &'a Binding) -> Result<Self, Failure> {
        let mut symbols = Symbols::default();
        let mut originals = BTreeMap::new();
        for (owner, identity) in &binding.instances {
            for (name, path) in &identity.modules {
                let id = Module {
                    owner: owner.clone(),
                    name: name.clone(),
                };
                let key = if owner == graph.root && name == "main" {
                    "main".into()
                } else {
                    format!("__qg{}_", symbols.keys.len())
                };
                symbols.keys.insert(id.clone(), key.clone());
                symbols.names.insert(key.clone(), id.clone());
                let text = std::str::from_utf8(&graph.instances[owner.as_str()].files[path])
                    .map_err(|_| Failure::graph("Missing source bytes"))?;
                originals.insert(
                    key,
                    Original {
                        id,
                        path,
                        text,
                        edits: Vec::new(),
                        refs: Vec::new(),
                    },
                );
            }
        }
        let mut modules = BTreeMap::new();
        for (key, original) in &mut originals {
            let source =
                original.resolve(&symbols, &graph.instances[original.id.owner.as_str()])?;
            let ast = parse_module(&source).map_err(|e| {
                original.failure("parse", original.original_span(e.span), e.message)
            })?;
            modules.insert(
                key.clone(),
                SourceModule {
                    name: key.clone(),
                    path: PathBuf::from(key),
                    source,
                    ast,
                    imports: BTreeMap::new(),
                    origin: ModuleOrigin::Local,
                },
            );
        }
        for (name, text) in bundled_std()
            .map_err(|d| Failure::graph(d.message))?
            .modules()
        {
            let ast = parse_module(text).map_err(|e| Failure::graph(e.message))?;
            modules.insert(
                name.into(),
                SourceModule {
                    name: name.into(),
                    path: PathBuf::from(name),
                    source: text.into(),
                    ast,
                    imports: BTreeMap::new(),
                    origin: ModuleOrigin::Bundled,
                },
            );
        }
        let project = Project::from_modules(PathBuf::from("."), modules, Edition::E2026);
        Ok(Self {
            project,
            symbols,
            originals,
        })
    }

    pub(super) fn diagnostic(&self, d: Diagnostic) -> Failure {
        let Some(location) = d.primary else {
            return Failure::new(d.code, d.message);
        };
        let Some(original) = location.path.to_str().and_then(|k| self.originals.get(k)) else {
            return Failure::new(d.code, d.message);
        };
        let class = match d.code {
            _ if d.message.contains("not public") || d.message.contains("is private") => {
                "private_item"
            }
            "type" => "type_mismatch",
            "unknown_name" => "unresolved_item",
            _ => d.code,
        };
        let mut span = original.original_span(location.span);
        if matches!(class, "private_item" | "unresolved_item") {
            if let Some(r) = original
                .refs
                .iter()
                .find(|r| r.span.start < span.end && span.start < r.span.end)
            {
                span = r.span;
            }
        }
        let mut message = d.message;
        for (symbol, module) in &self.symbols.names {
            if symbol != "main" {
                message = message.replace(symbol, &module.label());
            }
        }
        original.failure(class, span, message)
    }

    // Observe only after the ordinary resolver accepted the entire project.
    // Public uses do not introduce a distinct nominal declaration.
    fn origin(&self, module: &str, item: &str) -> Option<String> {
        let mut key = module.to_owned();
        for _ in 0..=self.project.modules.len() {
            let source = self.project.modules.get(&key)?;
            let ast = &source.ast;
            if ast.decls.iter().any(|d| d.name.text == item)
                || ast.type_decls.iter().any(|d| d.name.text == item)
            {
                let prefix = self
                    .symbols
                    .names
                    .get(&key)
                    .map(Module::label)
                    .unwrap_or(key);
                return Some(format!("{prefix}::{item}"));
            }
            let u = ast
                .uses
                .iter()
                .find(|u| u.public && u.path.last().is_some_and(|n| n.text == item))?;
            key = u.path[..u.path.len() - 1]
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join("::");
        }
        None
    }

    pub(super) fn origins(&self) -> Result<BTreeMap<String, String>, Failure> {
        let mut result = BTreeMap::new();
        for (key, o) in &self.originals {
            let prefix = o.id.label();
            for u in &self.project.modules[key].ast.uses {
                let item = &u
                    .path
                    .last()
                    .ok_or_else(|| Failure::graph("Missing import"))?
                    .text;
                let target = u.path[..u.path.len() - 1]
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                let origin = self
                    .origin(&target, item)
                    .ok_or_else(|| Failure::graph("Missing checked declaration origin"))?;
                result.insert(format!("{prefix}::{item}"), origin);
            }
            for r in &o.refs {
                if let Some(origin) = self.origin(&r.target, &r.item) {
                    result.insert(format!("{prefix}::{}", r.spelling), origin);
                }
            }
        }
        Ok(result)
    }
}
