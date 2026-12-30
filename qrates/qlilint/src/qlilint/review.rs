//! Review a checked, immutable local graph. Analysis consumes captured records.

pub mod baseline;
pub mod repair;

use std::collections::BTreeMap;

use qleisli::frontend::ast::{Module, Span, UseDecl};
use qleisli::frontend::project::bundled_std;
use qleisli::qrate_graph::{FrozenGraph, GraphReport};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::super::policy::{CapturedPolicy, Policy};
use super::{CheckedImport, CheckedImports, Output, lint_module, rules, sort_diagnostics};
use crate::report::{Diagnostic, Location, coordinates};
use crate::support::syntax::{ExternalPaths, parse_with_external_paths};

#[derive(Default)]
pub(super) struct Trace {
    pub references: Vec<(Span, String)>,
    pub suppressed: Vec<Diagnostic>,
}

/// Map written references in one checked module to terminal declarations.
#[derive(Clone, Copy)]
pub(super) struct Qualified<'a> {
    label: &'a str,
    checked: &'a GraphReport,
    standard: &'a BTreeMap<String, String>,
}

impl<'a> Qualified<'a> {
    pub(super) fn origin(self, spelling: &str) -> Option<&'a str> {
        if spelling.starts_with("std::") {
            // Direct std references are absent from graph origins. Follow
            // the verified bundled exports, including std::prelude.
            let mut target = self.standard.get(spelling)?;
            for _ in 0..=self.standard.len() {
                let next = self.standard.get(target)?;
                if target == next {
                    return Some(target);
                }
                target = next;
            }
            return None;
        }
        let origins = self.checked.origins();
        origins
            .get(&format!("{}#reference:{spelling}", self.label))
            .or_else(|| origins.get(&format!("{}::{spelling}", self.label)))
            .map(String::as_str)
    }
}

#[derive(Serialize)]
pub struct Review {
    format: &'static str,
    version: u32,
    engine: &'static str,
    engine_version: &'static str,
    catalog_version: u32,
    pub lint_config_id: Option<String>,
    pub deny_warnings: bool,
    root_only: bool,
    omitted_dependency_findings: usize,
    deny_new_warnings: bool,
    baseline: baseline::Baseline,
    baseline_id: String,
    comparison: Option<baseline::Comparison>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repair_plan: Option<repair::Plan>,
    pub findings: Vec<Finding>,
    pub suppressed: Vec<Finding>,
}

impl Review {
    pub fn denied(&self) -> bool {
        self.comparison
            .as_ref()
            .is_some_and(|result| result.status != "compared")
            || self.findings.iter().any(|finding| {
                self.deny_warnings
                    || finding.severity == "error"
                    || (self.deny_new_warnings
                        && finding
                            .comparison
                            .as_ref()
                            .is_none_or(baseline::Disposition::fails_gate))
            })
    }
}

#[derive(Serialize)]
pub struct Finding {
    pub finding_id: String,
    comparison: Option<baseline::Disposition>,
    pub owner: String,
    pub module: String,
    pub source_sha256: String,
    pub rule: &'static str,
    pub primary: Location,
    pub enclosing: Option<String>,
    pub related: Vec<Site>,
    setting: Value,
    pub severity: String,
    pub message: String,
    rationale: &'static str,
    pub next_action: String,
    example: &'static str,
    corrected_example: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Site {
    role: &'static str,
    owner: String,
    module: String,
    name: String,
    location: Location,
}

fn mismatch() -> Diagnostic {
    Diagnostic::error(
        "review_binding",
        "tool",
        "Cannot bind this review to the checked graph and original source ranges.",
    )
}

fn limit() -> Diagnostic {
    Diagnostic::error(
        "review_limit",
        "tool",
        "The checked lint review exceeds its output limit. Narrow the lint policy.",
    )
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn finding_id(
    owner: &str,
    file_digest: &str,
    rule: &str,
    primary: &Location,
) -> Result<String, Diagnostic> {
    let identity = (
        "qlilint.finding.v1",
        owner,
        &primary.path,
        file_digest,
        rule,
        primary.start,
        primary.end,
    );
    Ok(digest(
        &serde_json::to_vec(&identity).map_err(|_| mismatch())?,
    ))
}

struct Source<'a> {
    owner: String,
    module: String,
    path: String,
    sha256: String,
    text: &'a str,
    ast: Module,
    paths: ExternalPaths,
}

impl<'a> Source<'a> {
    fn parse(owner: &str, module: &str, path: String, text: &'a str) -> Result<Self, Diagnostic> {
        let (parsed, paths) = parse_with_external_paths(text).map_err(|_| mismatch())?;
        Ok(Self {
            owner: owner.into(),
            module: module.into(),
            path,
            text,
            sha256: digest(text.as_bytes()),
            ast: parsed.syntax,
            paths,
        })
    }

    fn site(&self, role: &'static str, name: &str, span: Span) -> Site {
        let (line, column) = coordinates(self.text, span.start);
        Site {
            role,
            owner: self.owner.clone(),
            module: self.module.clone(),
            name: name.into(),
            location: Location {
                path: self.path.clone(),
                start: span.start,
                end: span.end,
                line,
                column,
            },
        }
    }

    fn import(&self, item: &str) -> Option<&UseDecl> {
        self.ast
            .uses
            .iter()
            .find(|u| u.path.last().is_some_and(|name| name.text == item))
    }

    fn declaration(&self, item: &str) -> Option<(Span, bool)> {
        self.ast
            .decls
            .iter()
            .find(|decl| decl.name.text == item)
            .map(|decl| (decl.name.span, true))
            .or_else(|| {
                self.ast
                    .type_decls
                    .iter()
                    .find(|decl| decl.name.text == item)
                    .map(|decl| (decl.name.span, false))
            })
    }
}

fn spelling(import: &UseDecl) -> String {
    import
        .path
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join("::")
}

/// The linked checker resolves names. Follow written imports only after
/// acceptance, and compare the terminal declaration with that observation.
struct Index<'a> {
    modules: BTreeMap<String, Source<'a>>,
    edges: BTreeMap<(String, String), String>,
    standard: BTreeMap<String, String>,
}

impl<'a> Index<'a> {
    fn read(graph: &FrozenGraph<'a>, checked: &GraphReport) -> Result<Self, Diagnostic> {
        if &graph.bind().map_err(|_| mismatch())? != checked.binding() {
            return Err(mismatch());
        }
        let mut modules = BTreeMap::new();
        let mut edges = BTreeMap::new();
        for (owner, identity) in &checked.binding().instances {
            let node = &graph.instances[owner.as_str()];
            for (alias, edge) in &node.direct {
                edges.insert((owner.clone(), alias.clone()), edge.target.clone());
            }
            for (module, path) in &identity.modules {
                let text = std::str::from_utf8(node.files.get(path).ok_or_else(mismatch)?)
                    .map_err(|_| mismatch())?;
                modules.insert(
                    format!("{owner}::{module}"),
                    Source::parse(owner, module, path.clone(), text)?,
                );
            }
        }
        let mut standard = BTreeMap::new();
        if !modules.is_empty() {
            let std = bundled_std().map_err(|_| mismatch())?;
            for (module, text) in std.modules() {
                let path = format!(
                    "std://{}.qli",
                    module.trim_start_matches("std::").replace("::", "/")
                );
                let source = Source::parse("std", module, path, text)?;
                for declaration in &source.ast.decls {
                    let path = format!("{module}::{}", declaration.name.text);
                    standard.insert(path.clone(), path);
                }
                for export in source.ast.uses.iter().filter(|u| u.public) {
                    let item = &export.path.last().ok_or_else(mismatch)?.text;
                    standard.insert(format!("{module}::{item}"), spelling(export));
                }
                modules.insert(module.into(), source);
            }
        }
        Ok(Self {
            modules,
            edges,
            standard,
        })
    }

    fn target(&self, owner: &str, path: &str) -> Option<String> {
        if let Some(rest) = path.strip_prefix('@') {
            let (alias, suffix) = rest.split_once("::")?;
            let target = self.edges.get(&(owner.into(), alias.into()))?;
            Some(format!("{target}::{suffix}"))
        } else if path.starts_with("std::") {
            Some(path.into())
        } else {
            Some(format!("{owner}::{path}"))
        }
    }

    fn imports<'b>(
        &'b self,
        label: &'b str,
        source: &Source<'_>,
        checked: &'b GraphReport,
    ) -> Result<CheckedImports<'b>, Diagnostic> {
        let mut items = BTreeMap::new();
        for import in &source.ast.uses {
            let item = &import.path.last().ok_or_else(mismatch)?.text;
            let origin = checked
                .origins()
                .get(&format!("{label}#import:{item}"))
                .or_else(|| checked.origins().get(&format!("{label}::{item}")))
                .ok_or_else(mismatch)?;
            let (module, name) = origin.rsplit_once("::").ok_or_else(mismatch)?;
            let definition = self.modules.get(module).ok_or_else(mismatch)?;
            let (_, function) = definition.declaration(name).ok_or_else(mismatch)?;
            if name != item {
                return Err(mismatch());
            }
            let bundled = definition.owner == "std";
            items.insert(
                item.clone(),
                CheckedImport {
                    module: module.into(),
                    function,
                    bundled,
                },
            );
        }
        Ok(CheckedImports {
            items,
            qualified: Some(Qualified {
                label,
                checked,
                standard: &self.standard,
            }),
        })
    }

    fn trace(
        &self,
        source: &Source<'_>,
        written: &str,
        sites: &mut Vec<Site>,
        checked: &GraphReport,
    ) -> Result<(), Diagnostic> {
        let key = format!("{}::{}", source.owner, source.module);
        let mut expected = None;
        let mut target = if written.contains("::") {
            expected = Qualified {
                label: &key,
                checked,
                standard: &self.standard,
            }
            .origin(written);
            self.target(&source.owner, written).ok_or_else(mismatch)?
        } else if let Some(import) = source.import(written) {
            let path = spelling(import);
            sites.push(source.site("import", &path, import.span));
            expected = checked
                .origins()
                .get(&format!("{key}#import:{written}"))
                .or_else(|| checked.origins().get(&format!("{key}::{written}")))
                .map(String::as_str);
            self.target(&source.owner, &path).ok_or_else(mismatch)?
        } else if source.declaration(written).is_some() {
            format!("{}::{}::{written}", source.owner, source.module)
        } else if !source.ast.no_implicit_prelude
            && self
                .modules
                .get("std::prelude")
                .is_some_and(|m| m.import(written).is_some())
        {
            format!("std::prelude::{written}")
        } else {
            // Language primitives, such as measure_z, have no source declaration.
            return Ok(());
        };
        for _ in 0..=self.modules.len() {
            let (label, name) = target.rsplit_once("::").ok_or_else(mismatch)?;
            let module = self.modules.get(label).ok_or_else(mismatch)?;
            if let Some((span, _)) = module.declaration(name) {
                if expected.is_some_and(|e| e != target) {
                    return Err(mismatch());
                }
                sites.push(module.site("declaration", name, span));
                return Ok(());
            }
            let export = module
                .import(name)
                .filter(|u| u.public)
                .ok_or_else(mismatch)?;
            let path = spelling(export);
            sites.push(module.site("reexport", &path, export.span));
            target = self.target(&module.owner, &path).ok_or_else(mismatch)?;
        }
        Err(mismatch())
    }

    fn finding(
        &self,
        source: &Source<'_>,
        policy: &Policy,
        module_path: &str,
        checked: &GraphReport,
        references: &[(Span, String)],
        diagnostic: Diagnostic,
    ) -> Result<Finding, Diagnostic> {
        let rule = rules::find(&diagnostic.id).ok_or_else(mismatch)?;
        let mut primary = *diagnostic.primary.ok_or_else(mismatch)?;
        primary.path.clone_from(&source.path);
        let span = Span::new(primary.start, primary.end);
        let decision = policy.decision(rule, module_path, span, Some(&source.ast));
        if decision.level.severity().unwrap_or("allow") != diagnostic.severity
            || source.text.get(span.start..span.end).is_none()
        {
            return Err(mismatch());
        }
        let enclosing = source
            .ast
            .decls
            .iter()
            .find(|d| d.span.start <= span.start && span.end <= d.span.end);
        let mut related = Vec::new();
        if let Some(decl) = enclosing {
            related.push(source.site("enclosing", &decl.name.text, decl.name.span));
        }
        if rule.id == "unused_import" {
            let import = source
                .ast
                .uses
                .iter()
                .find(|u| u.span == span || u.path.last().is_some_and(|name| name.span == span))
                .ok_or_else(mismatch)?;
            self.trace(
                source,
                &import.path.last().ok_or_else(mismatch)?.text,
                &mut related,
                checked,
            )?;
        }
        let at = references.partition_point(|(reference, _)| reference.start < span.start);
        for (reference, written) in references[at..]
            .iter()
            .take_while(|(s, _)| s.start < span.end)
        {
            if reference.end > span.end {
                continue;
            }
            related.push(source.site("reference", written, *reference));
            if rule.id == "absolute_paths" {
                let (_, item) = written.rsplit_once("::").ok_or_else(mismatch)?;
                self.trace(source, item, &mut related, checked)?;
                if source
                    .import(item)
                    .is_some_and(|import| spelling(import) != *written)
                {
                    self.trace(source, written, &mut related, checked)?;
                }
            } else {
                self.trace(source, written, &mut related, checked)?;
            }
            if related.len() > 1024 {
                return Err(limit());
            }
        }
        let finding_id = finding_id(&source.owner, &source.sha256, rule.id, &primary)?;
        Ok(Finding {
            finding_id,
            comparison: None,
            owner: source.owner.clone(),
            module: source.module.clone(),
            source_sha256: source.sha256.clone(),
            rule: rule.id,
            primary,
            enclosing: enclosing.map(|d| d.name.text.clone()),
            related,
            setting: json!(decision),
            severity: diagnostic.severity,
            message: diagnostic.message,
            rationale: rule.rationale,
            next_action: diagnostic.suggestion.ok_or_else(mismatch)?.into(),
            example: rule.example,
            corrected_example: rule.corrected_example,
        })
    }
}

pub struct Options {
    pub root_only: bool,
    pub deny_warnings: bool,
    pub deny_new_warnings: bool,
    pub preview: bool,
}

/// Include each selected qrate once. The explicit source-relative selectors
/// of the root policy have no authority over a dependency's local names.
pub fn analyze(
    graph: &FrozenGraph<'_>,
    checked: &GraphReport,
    config: Option<&CapturedPolicy>,
    previous: Option<&baseline::Baseline>,
    options: Options,
) -> Result<Review, Diagnostic> {
    let Options {
        root_only,
        deny_warnings,
        deny_new_warnings,
        preview,
    } = options;
    let index = Index::read(graph, checked)?;
    let defaults = Policy::default();
    let policy = config.map_or(&defaults, CapturedPolicy::policy);
    let global = policy.global_only();
    let mut review = Review {
        format: "qlilint.review",
        version: 1,
        engine: "qlilint",
        engine_version: super::super::VERSION,
        catalog_version: rules::CATALOG_VERSION,
        lint_config_id: config.map(|p| p.id().to_owned()),
        deny_warnings,
        deny_new_warnings,
        root_only,
        omitted_dependency_findings: 0,
        baseline: baseline::Baseline::new(
            graph,
            checked,
            config.map(CapturedPolicy::id),
            deny_warnings,
            root_only,
        )?,
        baseline_id: String::new(),
        comparison: None,
        repair_plan: None,
        findings: Vec::new(),
        suppressed: Vec::new(),
    };
    let mut remaining = 8 * 1024 * 1024usize;
    for (label, source) in &index.modules {
        if source.owner == "std" {
            continue;
        }
        let policy = if source.owner == graph.root {
            policy
        } else {
            &global
        };
        let root = graph.instances[source.owner.as_str()].source_root;
        let path = source
            .path
            .strip_prefix(root)
            .and_then(|s| s.strip_prefix('/'))
            .ok_or_else(mismatch)?;
        let imports = index.imports(label, source, checked)?;
        let mut output = Output {
            trace: Some(Trace::default()),
            ..Output::default()
        };
        lint_module(
            path,
            source.text,
            &source.ast,
            Some(&imports),
            source.paths.clone(),
            policy,
            &mut output,
        );
        // Resolution and checking always cover the graph. Only the visible
        // findings, policy gate, baseline and repair plan are root-scoped.
        if root_only && source.owner != graph.root {
            review.omitted_dependency_findings += output.diagnostics.len();
            continue;
        }
        let mut trace = output.trace.ok_or_else(mismatch)?;
        trace
            .references
            .sort_unstable_by_key(|(span, _)| span.start);
        let mut context = baseline::Context::default();
        for (mut diagnostics, findings, active) in [
            (output.diagnostics, &mut review.findings, true),
            (trace.suppressed, &mut review.suppressed, false),
        ] {
            sort_diagnostics(&mut diagnostics);
            for diagnostic in diagnostics {
                let finding =
                    index.finding(source, policy, path, checked, &trace.references, diagnostic)?;
                remaining = remaining
                    .checked_sub(serde_json::to_vec(&finding).map_err(|_| mismatch())?.len())
                    .ok_or_else(limit)?;
                if active {
                    review.baseline.observe(source, &finding, &mut context)?;
                }
                findings.push(finding);
            }
        }
    }
    review.baseline_id = review.baseline.id()?;
    if let Some(previous) = previous {
        review.comparison = Some(review.baseline.compare(previous, &mut review.findings)?);
    }
    if preview {
        review.repair_plan = Some(repair::Plan::generate(&review, &index, graph, checked)?);
    }
    Ok(review)
}
