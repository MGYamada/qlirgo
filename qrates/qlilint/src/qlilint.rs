//! Advisory linting of frozen sources, with a syntax-only mode for graph roots.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;

use crate::support::source::{parse_diagnostic, syntax_step};
use crate::support::syntax::{ExternalPaths, lex, parse_with_external_paths};
use qleisli::frontend::ast::{
    AxisSelection, BasisExpr, BasisExprKind, Block, CoherentArm, Compare, Count, Decl, Expr,
    ExprKind, FnBody, FnKind, Ident, MatchArm, Module, NatKind, Natural, Pattern, PatternKind,
    Predicate, QuantumLabel, Requirement, Span, StaticOp, StaticOpKind, StaticParamKind, StmtKind,
    Type, TypeDeclKind, TypeKind, UseDecl, VariantValue,
};
use qleisli::frontend::lexer::TokenKind;
use qleisli::frontend::project::{ImportKind, ImportOrigin, ModuleOrigin, Project, SourceModule};
use serde_json::json;

use super::adapter;
use super::policy::{CapturedPolicy, Level, Policy, ScopeReporting};
use super::rules::{
    self, ABSOLUTE_PATHS, BIT_ANNIHILATOR, BIT_COMPLEMENT, BIT_IDENTITY, BIT_XOR_ONE,
    COHERENT_SAME_ARMS, DOUBLE_INVERSE, DOUBLE_NEGATION, EMPTY_STATIC_FOLD, EQ_OP,
    IF_KNOWN_BIT_BRANCH, IF_NOT_ELSE, IF_REPEATED_CONDITION, IF_SAME_THEN_ELSE, LET_AND_RETURN,
    LET_UNDERSCORE_UNTYPED, LET_UNIT_VALUE, LITERAL_BIT_EXPRESSION, LITERAL_IF_CONDITION,
    LITERAL_MATCH_SCRUTINEE, LITERAL_STATIC_ARITHMETIC, LITERAL_STATIC_IF_CONDITION,
    MATCH_SAME_ARMS, NEEDLESS_BOOL, NESTED_BIT_REPETITION, REDUNDANT_LOCALS, REDUNDANT_REPEAT_ONE,
    REDUNDANT_REPEAT_ZERO, REDUNDANT_STATIC_ARITHMETIC, REDUNDANT_STATIC_COMPARISON, Rule,
    SINGLE_ARM_MATCH, STATIC_MULTIPLY_ZERO, STATIC_NAT_ZERO_COMPARISON, STATIC_SELF_SUBTRACTION,
    UNCHANGED_STATIC_FOLD_CARRY, UNIT_ARG, UNUSED_CLASSICAL_PARAMETER, UNUSED_IMPORT,
};
#[cfg(test)]
use crate::report::coordinates;
use crate::report::{Diagnostic, Location, Report, SourcePositions, path_argument, tool_info};
use crate::snapshot::{Files, FrozenSources};

mod patterns;
pub mod review;

const FORMAT: &str = "qlilint.result";
const HELP: &str = "qlilint <source-root> [--format=json] [--lint-config=PATH] [--report-unmatched-scopes|--deny-unmatched-scopes] [--deny-warnings] [--no-inherited-manifests] [--syntax-only]\nqlilint --list-rules [--format=json]\nqlilint --explain ID [--format=json]\nqlilint --version [--format=json]\nqlilint --help [--format=json]\n\nLint frozen Qleisli sources. Local dependencies or --syntax-only select syntax rules without native checking.\nNo source rewriting or mathematical evidence is produced.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LintMode {
    Checked,
    SyntaxOnly,
}

impl LintMode {
    /// Standalone selection uses the captured root manifest only. The
    /// linked loader still validates all editions before either analysis.
    pub(crate) fn for_configuration(configuration: &Files) -> Self {
        let dependencies = configuration
            .get(crate::support::manifest::CANONICAL)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|table| {
                table
                    .get("dependencies")
                    .and_then(toml::Value::as_table)
                    .is_some_and(|edges| !edges.is_empty())
            });
        if dependencies {
            Self::SyntaxOnly
        } else {
            Self::Checked
        }
    }
}

struct Options {
    source_root: Option<PathBuf>,
    lint_config: Option<PathBuf>,
    scope_reporting: ScopeReporting,
    deny_warnings: bool,
    no_inherited_manifests: bool,
    syntax_only: bool,
    help: bool,
    version: bool,
    list_rules: bool,
    explain: Option<String>,
}

fn usage(message: &str) -> Report {
    Report::fail(
        FORMAT,
        "lint",
        Diagnostic::error("invalid_arguments", "usage", message),
        2,
    )
}

fn options(args: &[OsString]) -> Result<Options, Box<Report>> {
    let mut options = Options {
        source_root: None,
        lint_config: None,
        scope_reporting: ScopeReporting::Ignore,
        deny_warnings: false,
        no_inherited_manifests: false,
        syntax_only: false,
        help: false,
        version: false,
        list_rules: false,
        explain: None,
    };
    let mut format_seen = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--format=json") if !format_seen => format_seen = true,
            Some(flag @ ("--report-unmatched-scopes" | "--deny-unmatched-scopes"))
                if options.scope_reporting == ScopeReporting::Ignore =>
            {
                options.scope_reporting = if flag == "--deny-unmatched-scopes" {
                    ScopeReporting::Deny
                } else {
                    ScopeReporting::Report
                };
            }
            Some("--deny-warnings") if !options.deny_warnings => options.deny_warnings = true,
            Some("--syntax-only") if !options.syntax_only => options.syntax_only = true,
            Some("--no-inherited-manifests") if !options.no_inherited_manifests => {
                options.no_inherited_manifests = true;
            }
            Some("--help") if !options.help => options.help = true,
            Some("--version") if !options.version => options.version = true,
            Some("--list-rules") if !options.list_rules => options.list_rules = true,
            Some(argument)
                if options.lint_config.is_none()
                    && (argument == "--lint-config" || argument.starts_with("--lint-config=")) =>
            {
                options.lint_config = Some(
                    path_argument("--lint-config", argument, &mut args)
                        .map_err(|message| Box::new(usage(&message)))?,
                );
            }
            Some(argument)
                if options.explain.is_none()
                    && (argument == "--explain" || argument.starts_with("--explain=")) =>
            {
                let id = match argument.strip_prefix("--explain=") {
                    Some(id) => Some(id),
                    None => args.next().and_then(|value| value.to_str()),
                };
                let Some(id) = id.filter(|id| !id.is_empty() && !id.starts_with('-')) else {
                    return Err(Box::new(usage(
                        "--explain requires a nonempty UTF-8 rule ID.",
                    )));
                };
                options.explain = Some(id.to_owned());
            }
            _ if arg.to_string_lossy().starts_with('-') => {
                return Err(Box::new(usage("Unknown, repeated, or malformed option.")));
            }
            _ if arg.is_empty() => {
                return Err(Box::new(usage("The source root must not be empty.")));
            }
            _ if options.source_root.is_some() => {
                return Err(Box::new(usage("Only one source root may be supplied.")));
            }
            _ => options.source_root = Some(PathBuf::from(arg)),
        }
    }
    let special_count = [
        options.help,
        options.version,
        options.list_rules,
        options.explain.is_some(),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    if special_count > 0 {
        if special_count > 1
            || options.source_root.is_some()
            || options.deny_warnings
            || options.lint_config.is_some()
            || options.scope_reporting != ScopeReporting::Ignore
            || options.no_inherited_manifests
            || options.syntax_only
        {
            return Err(Box::new(usage(
                "Help, version, rule listing, and explanations must be used separately, without lint arguments.",
            )));
        }
    } else if options.source_root.is_none() {
        return Err(Box::new(usage(
            "A source root is required. Use --help for usage.",
        )));
    }
    if options.scope_reporting != ScopeReporting::Ignore && options.lint_config.is_none() {
        return Err(Box::new(usage(&format!(
            "{} requires --lint-config.",
            options.scope_reporting.flag(),
        ))));
    }
    Ok(options)
}

/// Handle CLI arguments without process-global state or a host-language runner.
pub fn run(args: &[OsString]) -> Report {
    let options = match options(args) {
        Ok(options) => options,
        Err(report) => return *report,
    };
    if options.help {
        return Report::ok(FORMAT, "help", json!({ "help": HELP }));
    }
    if options.version {
        return match tool_info("qlilint", super::VERSION) {
            Ok(tool) => Report::ok(FORMAT, "version", json!({ "tool": tool })),
            Err(diagnostic) => Report::fail(FORMAT, "version", diagnostic, 1),
        };
    }
    if options.list_rules {
        return match tool_info("qlilint", super::VERSION) {
            Ok(tool) => {
                let mut catalog = rules::catalog();
                catalog["tool"] = tool;
                Report::ok(FORMAT, "list-rules", catalog)
            }
            Err(diagnostic) => Report::fail(FORMAT, "list-rules", diagnostic, 1),
        };
    }
    if let Some(id) = options.explain {
        return explain(&id);
    }
    let Some(root) = options.source_root else {
        return usage("A source root is required.");
    };
    let input = match adapter::CapturedCheckInput::capture_from_root(
        &root,
        !options.no_inherited_manifests,
    ) {
        Ok(input) => input,
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    };
    let policy = match options
        .lint_config
        .as_deref()
        .map(CapturedPolicy::capture)
        .transpose()
    {
        Ok(policy) => policy,
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    };
    analyze(
        input.sources(),
        input.configuration(),
        input.manifest_paths(),
        if options.syntax_only {
            LintMode::SyntaxOnly
        } else {
            LintMode::for_configuration(input.configuration())
        },
        options.deny_warnings,
        policy.as_ref(),
        options.scope_reporting,
    )
}

fn explain(id: &str) -> Report {
    let Some(rule) = rules::find(id) else {
        return Report::fail(
            FORMAT,
            "explain",
            Diagnostic::error(
                "unknown_rule",
                "usage",
                format!("Unknown qlilint rule {id:?}. Use --list-rules to show rule IDs."),
            ),
            2,
        );
    };
    match tool_info("qlilint", super::VERSION) {
        Ok(tool) => Report::ok(
            FORMAT,
            "explain",
            json!({
                "catalog_version": rules::CATALOG_VERSION,
                "explanation": {
                    "id": rule.id,
                    "description": rule.description,
                    "rationale": rule.rationale,
                    "correction": rule.suggestion,
                    "example": rule.example,
                    "corrected_example": rule.corrected_example,
                },
                "tool": tool,
            }),
        ),
        Err(diagnostic) => Report::fail(FORMAT, "explain", diagnostic, 1),
    }
}

fn analyze(
    sources: &FrozenSources,
    configuration: &Files,
    manifest_paths: &BTreeMap<String, String>,
    mode: LintMode,
    deny_warnings: bool,
    configured: Option<&CapturedPolicy>,
    scope_reporting: ScopeReporting,
) -> Report {
    let tool = match tool_info("qlilint", super::VERSION) {
        Ok(tool) => tool,
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    };
    let bound_result = |step| {
        let mut result = json!({
            "source_count": sources.count(),
            "source_id": sources.source_id(),
            "qleisli_check": step,
            "tool": tool,
        });
        if let Some(configured) = configured {
            result["lint_config_id"] = json!(configured.id());
        }
        result
    };
    let defaults = Policy::default();
    let policy = configured.map(CapturedPolicy::policy).unwrap_or(&defaults);
    let analysis = match mode {
        LintMode::Checked => {
            adapter::check_qrate(sources, configuration, manifest_paths).and_then(|checked| {
                let diagnostics = match checked.project() {
                    Some(project) => lint_project(project, sources, policy)?,
                    None => Vec::new(),
                };
                Ok((checked.qleisli_check(), diagnostics))
            })
        }
        LintMode::SyntaxOnly => lint_syntax(sources, configuration, manifest_paths, policy)
            .map(|diagnostics| (syntax_step(sources.count()), diagnostics)),
    };
    let (step, mut diagnostics) = match analysis {
        Ok(analysis) => analysis,
        Err(diagnostic) if diagnostic.category != "compiler" || sources.count() == 0 => {
            return Report::fail(FORMAT, "lint", diagnostic, 1);
        }
        Err(diagnostic) => {
            let mut report = Report::fail(FORMAT, "lint", diagnostic, 1);
            report.envelope.result = Some(bound_result(match mode {
                LintMode::Checked => json!({"status":"failed", "reason":"compiler_error"}),
                LintMode::SyntaxOnly => syntax_step(sources.count()),
            }));
            return report;
        }
    };
    let mut result = bound_result(step);
    if mode == LintMode::SyntaxOnly && sources.count() != 0 {
        result["skipped_rules"] = json!(policy.skipped_rules());
    }
    match scope_reporting.record(policy, sources, &mut result) {
        Ok(scope_error) => diagnostics.extend(scope_error),
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    }
    let denied = diagnostics.iter().any(|diagnostic| {
        diagnostic.severity == "error" || (deny_warnings && diagnostic.severity == "warning")
    });
    let mut report = Report::ok(FORMAT, "lint", result);
    report.envelope.diagnostics = diagnostics;
    if denied {
        report.envelope.outcome = "error".to_owned();
        report.exit_code = 1;
    }
    report
}

/// Only ordinary checking can supply resolved imports. An external
/// declaration and a local declaration with the same name stay distinct.
struct CheckedImport {
    module: String,
    function: bool,
    bundled: bool,
}

struct CheckedImports<'a> {
    items: BTreeMap<String, CheckedImport>,
    qualified: Option<review::Qualified<'a>>,
}

fn checked_imports(module: &SourceModule) -> CheckedImports<'_> {
    let items = module
        .imports
        .iter()
        .map(|(name, import)| {
            (
                name.clone(),
                CheckedImport {
                    module: import.module.clone(),
                    function: matches!(import.kind, ImportKind::Function(_))
                        && import.name == *name,
                    bundled: import.origin == ImportOrigin::Bundled,
                },
            )
        })
        .collect();
    CheckedImports {
        items,
        qualified: None,
    }
}

#[derive(Default)]
struct Output {
    syntax_remaining: Option<usize>,
    diagnostics: Vec<Diagnostic>,
    trace: Option<review::Trace>,
}

fn lint_project(
    project: &Project,
    sources: &FrozenSources,
    policy: &Policy,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    let mut output = Output::default();
    for module in project.modules.values() {
        if module.origin != ModuleOrigin::Local {
            continue;
        }
        let path = module
            .path
            .strip_prefix(&project.root)
            .ok()
            .and_then(|path| path.to_str())
            .map(|path| path.replace('\\', "/"))
            .ok_or_else(|| {
                Diagnostic::error("snapshot_mismatch", "tool", "Invalid checked source path.")
            })?;
        if sources.files().get(&path).map(Vec::as_slice) != Some(module.source.as_bytes()) {
            return Err(Diagnostic::error(
                "snapshot_mismatch",
                "tool",
                "Checked source bytes do not match the captured source snapshot.",
            ));
        }
        lint_module(
            &path,
            &module.source,
            &module.ast,
            Some(&checked_imports(module)),
            ExternalPaths::default(),
            policy,
            &mut output,
        );
    }
    sort_diagnostics(&mut output.diagnostics);
    Ok(output.diagnostics)
}

// Reserve space for the tool identity, policy, and envelope in the
// parent's 4 MiB response budget. Count exact encoded diagnostic bytes.
const SYNTAX_DIAGNOSTIC_BYTES: usize = (4 * 1024 - 64) * 1024;

fn lint_syntax(
    sources: &FrozenSources,
    configuration: &Files,
    manifest_paths: &BTreeMap<String, String>,
    policy: &Policy,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    // Validate the staged configuration with the linked loader's empty
    // project path. No module resolution or native checker is involved.
    let empty = FrozenSources::from_files(Files::new())?;
    adapter::check_qrate(&empty, configuration, manifest_paths)?;
    let mut output = Output {
        syntax_remaining: Some(SYNTAX_DIAGNOSTIC_BYTES + 1),
        ..Output::default()
    };
    for (path, bytes) in sources.files() {
        let source = std::str::from_utf8(bytes).map_err(|_| {
            Diagnostic::error("parse", "compiler", format!("{path} must be UTF-8."))
        })?;
        let (module, paths) = parse_with_external_paths(source)
            .map_err(|error| parse_diagnostic(path, source, &error))?;
        lint_module(
            path,
            source,
            &module.syntax,
            None,
            paths,
            policy,
            &mut output,
        );
        if output.syntax_remaining == Some(0) {
            return Err(Diagnostic::error(
                "limit",
                "compiler",
                "Syntax-only lint diagnostics exceed 4032 KiB. Narrow the source root or the enabled rules.",
            ));
        }
    }
    sort_diagnostics(&mut output.diagnostics);
    Ok(output.diagnostics)
}

fn lint_module(
    path: &str,
    source: &str,
    ast: &Module,
    checked: Option<&CheckedImports<'_>>,
    paths: ExternalPaths,
    policy: &Policy,
    output: &mut Output,
) {
    let level = |rule: &Rule, span| policy.level(rule, path, span, Some(ast));
    let mut visitor = match checked {
        Some(imports) => Visitor::for_checked_module(ast, source, imports, paths),
        None => Visitor {
            source,
            paths,
            ..Visitor::default()
        },
    };
    visitor.references = output.trace.as_ref().map(|_| Vec::new());
    visitor.gate_policy = Some(&level);
    visitor.module(ast);
    visitor.select_gate_windows();
    visitor.import_layout(&ast.uses);
    if let Some(trace) = &mut output.trace {
        trace.references = visitor.references.take().unwrap_or_default();
    }
    let positions = SourcePositions::new(source);
    let mut emit = |rule: &Rule, span, message, suggestion: Option<&str>| {
        let span = visitor.paths.original_span(span);
        let decision = policy.decision(rule, path, span, Some(ast));
        let severity = decision.level.severity();
        let sink = match severity {
            Some(_) => &mut output.diagnostics,
            None => match &mut output.trace {
                Some(trace) if decision.source != "catalog" => &mut trace.suppressed,
                _ => return false,
            },
        };
        if output.syntax_remaining == Some(0) {
            return false;
        }
        let diagnostic = lint_diagnostic(
            rule,
            path,
            &positions,
            span,
            severity.unwrap_or("allow"),
            message,
            suggestion.unwrap_or(rule.suggestion),
        );
        if let Some(remaining) = &mut output.syntax_remaining {
            let bytes = serde_json::to_vec(&diagnostic)
                .expect("serializable diagnostic")
                .len()
                + 1;
            *remaining = remaining.saturating_sub(bytes);
            if *remaining == 0 {
                return false;
            }
        }
        sink.push(diagnostic);
        severity.is_some()
    };
    let written_import_paths: BTreeSet<_> = ast
        .uses
        .iter()
        .map(|usage| {
            usage
                .path
                .iter()
                .map(|part| part.text.as_str())
                .collect::<Vec<_>>()
                .join("::")
        })
        .collect();
    let mut reported_qualified_imports = BTreeSet::new();
    for call in &visitor.qualified_calls {
        let written = visitor.written_name(call);
        let Some((origin, short)) = visitor.resolved_name(call).rsplit_once("::") else {
            continue;
        };
        if checked
            .and_then(|imports| imports.items.get(short))
            .is_some_and(|import| {
                import.function
                    && (import.module == origin || written_import_paths.contains(written.as_ref()))
            })
            && emit(
                &ABSOLUTE_PATHS,
                call.span,
                format!("Call uses a qualified path for the imported declaration `{short}`."),
                None,
            )
        {
            reported_qualified_imports.insert(short.to_owned());
        }
    }
    let imports = &ast.uses;
    let mut unused_statements = BTreeSet::new();
    let mut unused_nested = BTreeSet::new();
    for statement in imports.chunk_by(|a, b| a.span == b.span) {
        if statement.len() == 1 || statement[0].public {
            continue;
        }
        let removable: BTreeSet<_> = statement
            .iter()
            .filter_map(|leaf| leaf.path.last())
            .filter(|name| {
                !visitor.names.contains(&name.text)
                    && !reported_qualified_imports.contains(name.text.as_str())
                    && level(&UNUSED_IMPORT, name.span).severity().is_some()
            })
            .map(|name| name.span.start)
            .collect();
        if removable.len() == statement.len() {
            unused_statements.insert(statement[0].span.start);
        } else if !removable.is_empty() {
            unused_nested.extend(empty_nested_imports(source, statement, &removable));
        }
    }
    for (index, import) in imports.iter().enumerate() {
        // A public reexport may be used externally even without a local call.
        if import.public {
            continue;
        }
        let Some(name) = import.path.last() else {
            continue;
        };
        if !visitor.names.contains(&name.text) {
            // The parser expands a group into adjacent leaves sharing a statement span.
            let shared_group = index
                .checked_sub(1)
                .is_some_and(|previous| imports[previous].span == import.span)
                || imports
                    .get(index + 1)
                    .is_some_and(|next| next.span == import.span);
            let suffix = &source[name.span.end..import.span.end];
            let grouped = shared_group
                || (suffix.contains('}')
                    && lex(suffix).is_ok_and(|tokens| {
                        tokens.iter().any(|token| token.kind == TokenKind::RBrace)
                    }));
            let has_reported_call = reported_qualified_imports.contains(name.text.as_str());
            let message = if has_reported_call {
                format!(
                    "Import `{}` is unused because the reported calls are qualified.",
                    name.text
                )
            } else {
                format!("Import `{}` has no possible use in this module.", name.text)
            };
            let suggestion = if has_reported_call {
                Some("Keep this import and use its short name in the reported qualified calls.")
            } else if unused_statements.contains(&import.span.start) {
                Some("Remove the entire use statement for this unused group.")
            } else if unused_nested.contains(&name.span.start) {
                Some(
                    "Remove the unused nested import group, including any enclosing groups it leaves empty and the separating comma, if present.",
                )
            } else if shared_group {
                Some("Remove only this member from the grouped import.")
            } else {
                grouped.then_some("Remove the entire use statement for this single-member group.")
            };
            emit(
                &UNUSED_IMPORT,
                if grouped { name.span } else { import.span },
                message,
                suggestion,
            );
        }
    }
    let literal_spans: BTreeSet<_> = visitor
        .findings
        .iter()
        .filter(|finding| finding.rule.id == LITERAL_BIT_EXPRESSION.id)
        .map(|finding| (finding.span.start, finding.span.end))
        .collect();
    for finding in visitor.findings {
        if finding.rule.id == EQ_OP.id
            && literal_spans.contains(&(finding.span.start, finding.span.end))
            && level(&EQ_OP, finding.span) == level(&LITERAL_BIT_EXPRESSION, finding.span)
        {
            continue;
        }
        emit(
            finding.rule,
            finding.span,
            finding.message.into_owned(),
            finding.suggestion,
        );
    }
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|a, b| {
        a.primary
            .as_ref()
            .map(|location| (location.path.as_str(), location.start, location.end))
            .cmp(
                &b.primary
                    .as_ref()
                    .map(|location| (location.path.as_str(), location.start, location.end)),
            )
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Locate written groups whose leaves would all be removed by this lint run.
fn empty_nested_imports(
    source: &str,
    statement: &[UseDecl],
    removable: &BTreeSet<usize>,
) -> Vec<usize> {
    let span = statement[0].span;
    let Ok(tokens) = lex(&source[span.start..span.end]) else {
        return Vec::new();
    };
    let mut names = statement
        .iter()
        .filter_map(|leaf| leaf.path.last().map(|name| name.span.start))
        .peekable();
    let mut open_groups: Vec<usize> = Vec::new();
    let mut kept_leaves = Vec::new();
    let mut leaf_parents = Vec::new();
    for token in tokens {
        let position = span.start + token.span.start;
        match token.kind {
            TokenKind::LBrace => {
                open_groups.push(kept_leaves.len());
                kept_leaves.push(false);
            }
            TokenKind::RBrace => {
                if let Some(group) = open_groups.pop() {
                    if let Some(&parent) = open_groups.last() {
                        kept_leaves[parent] |= kept_leaves[group];
                    }
                }
            }
            _ if names.next_if_eq(&position).is_some() => {
                if let Some(&parent) = open_groups.last() {
                    if removable.contains(&position) {
                        leaf_parents.push((position, parent));
                    } else {
                        kept_leaves[parent] = true;
                    }
                }
            }
            _ => {}
        }
    }
    leaf_parents
        .into_iter()
        .filter_map(|(position, group)| (!kept_leaves[group]).then_some(position))
        .collect()
}

fn lint_diagnostic(
    rule: &Rule,
    path: &str,
    positions: &SourcePositions<'_>,
    span: Span,
    severity: &str,
    message: String,
    suggestion: &str,
) -> Diagnostic {
    let (line, column) = positions.coordinates(span.start);
    Diagnostic {
        id: rule.id.to_owned(),
        category: "lint".to_owned(),
        severity: severity.to_owned(),
        primary: Some(Box::new(Location {
            path: path.to_owned(),
            start: span.start,
            end: span.end,
            line,
            column,
        })),
        message,
        suggestion: Some(suggestion.into()),
    }
}

struct Finding {
    // The full source span includes the operand. Only calls before the
    // operand belong to the simplification and compete with other runs.
    gate_end: Option<usize>,
    rule: &'static Rule,
    span: Span,
    message: Cow<'static, str>,
    suggestion: Option<&'static str>,
}

impl Finding {
    fn before(mut self, input: &Expr) -> Self {
        self.gate_end = Some(input.span.start);
        self
    }

    fn new(rule: &'static Rule, span: Span, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            gate_end: None,
            rule,
            span,
            message: message.into(),
            suggestion: None,
        }
    }
}

enum ValueOrigin {
    ClassicalLiteral,
    ClassicalUnitCall,
    MeasureZ,
    Discard,
}

#[derive(PartialEq, Eq)]
enum SimpleResult<'a> {
    Name(&'a str),
    Bit(bool),
    Unit,
}

impl<'a> SimpleResult<'a> {
    fn runtime(kind: &'a ExprKind) -> Option<Self> {
        match kind {
            ExprKind::Name(name) => Some(Self::Name(&name.text)),
            ExprKind::Bit(value) => Some(Self::Bit(*value)),
            ExprKind::Unit => Some(Self::Unit),
            _ => None,
        }
    }

    fn block(block: &'a Block) -> Option<Self> {
        if block.statements.is_empty() && !block.implicit_result {
            Self::runtime(&block.result.kind)
        } else {
            None
        }
    }

    fn basis(expression: &'a BasisExpr) -> Option<Self> {
        match &expression.kind {
            BasisExprKind::Name(name) => Some(Self::Name(&name.text)),
            BasisExprKind::Bit(value) => Some(Self::Bit(*value)),
            BasisExprKind::Unit => Some(Self::Unit),
            _ => None,
        }
    }
}

/// A shallow view of the Bit syntax shared by runtime and basis expressions.
#[derive(Clone, Copy)]
enum BitExpr<'a> {
    Runtime(&'a Expr),
    Basis(&'a BasisExpr),
}

impl<'a> BitExpr<'a> {
    fn simple(self) -> Option<SimpleResult<'a>> {
        match self {
            Self::Runtime(expr) => SimpleResult::runtime(&expr.kind),
            Self::Basis(expr) => SimpleResult::basis(expr),
        }
    }

    fn name(self) -> Option<&'a str> {
        match self.simple()? {
            SimpleResult::Name(name) => Some(name),
            _ => None,
        }
    }

    fn negated(self) -> Option<Self> {
        match self {
            Self::Runtime(Expr {
                kind: ExprKind::Not(operand),
                ..
            }) => Some(Self::Runtime(operand)),
            Self::Basis(BasisExpr {
                kind: BasisExprKind::Not(operand),
                ..
            }) => Some(Self::Basis(operand)),
            _ => None,
        }
    }

    fn binary(self) -> Option<(bool, [Self; 2])> {
        Some(match self {
            Self::Runtime(Expr {
                kind: ExprKind::And(left, right),
                ..
            }) => (true, [Self::Runtime(left), Self::Runtime(right)]),
            Self::Runtime(Expr {
                kind: ExprKind::Xor(left, right),
                ..
            }) => (false, [Self::Runtime(left), Self::Runtime(right)]),
            Self::Basis(BasisExpr {
                kind: BasisExprKind::And(left, right),
                ..
            }) => (true, [Self::Basis(left), Self::Basis(right)]),
            Self::Basis(BasisExpr {
                kind: BasisExprKind::Xor(left, right),
                ..
            }) => (false, [Self::Basis(left), Self::Basis(right)]),
            _ => return None,
        })
    }

    fn branch(block: &'a Block) -> Option<Self> {
        (block.statements.is_empty() && !block.implicit_result)
            .then_some(Self::Runtime(&block.result))
    }
}

fn same_simple_result(left: &ExprKind, right: &ExprKind) -> bool {
    SimpleResult::runtime(left).is_some_and(|left| Some(left) == SimpleResult::runtime(right))
}

fn single_literal_is(operands: [Option<i128>; 2], expected: i128) -> bool {
    matches!(operands, [Some(value), None] | [None, Some(value)] if value == expected)
}

fn literal_static_arithmetic(natural: &Natural, left: i128, right: i128) -> Option<Finding> {
    // Concrete Qleisli Naturals use unsigned 32-bit checked arithmetic.
    let value = checked_static_arithmetic(
        &natural.kind,
        u32::try_from(left).ok()?,
        u32::try_from(right).ok()?,
    )?;
    Some(Finding::new(
        &LITERAL_STATIC_ARITHMETIC,
        natural.span,
        format!("This static natural operation evaluates to {value}."),
    ))
}

fn checked_static_arithmetic(kind: &NatKind, left: u32, right: u32) -> Option<u32> {
    match kind {
        NatKind::Add(..) => left.checked_add(right),
        NatKind::Sub(..) => left.checked_sub(right),
        NatKind::Mul(..) => left.checked_mul(right),
        _ => None,
    }
}

fn static_offset(natural: &Natural) -> Option<(&str, u32)> {
    let NatKind::Add(left, right) = &natural.kind else {
        return None;
    };
    match (&left.kind, &right.kind) {
        (NatKind::Name(name), NatKind::Number(offset))
        | (NatKind::Number(offset), NatKind::Name(name)) => {
            Some((name, u32::try_from(*offset).ok()?))
        }
        _ => None,
    }
}

fn static_fold_finding(
    start: &Natural,
    end: &Natural,
    carry: &Pattern,
    body: &Block,
) -> Option<Finding> {
    let (NatKind::Number(first), NatKind::Number(last)) = (&start.kind, &end.kind) else {
        return None;
    };
    let (first, last) = (u32::try_from(*first).ok()?, u32::try_from(*last).ok()?);
    match first.cmp(&last) {
        Ordering::Equal => Some(Finding::new(
            &EMPTY_STATIC_FOLD,
            start.span.cover(end.span),
            "This static fold has an empty range and returns the initial carry.",
        )),
        Ordering::Less
            if matches!((&carry.kind, SimpleResult::block(body)),
                (PatternKind::Name(name), Some(SimpleResult::Name(result))) if name.text == result) =>
        {
            Some(Finding::new(
                &UNCHANGED_STATIC_FOLD_CARRY,
                body.result.span,
                "Every iteration of this static fold yields its carry unchanged.",
            ))
        }
        Ordering::Less if last - first == 1 => Some(Finding::new(
            &rules::SINGLE_ITERATION_STATIC_FOLD,
            start.span.cover(end.span),
            format!("This static fold executes once with index {first}."),
        )),
        _ => None,
    }
}

fn repeated_bit_condition(outer: &Ident, branch: &Block, established: bool) -> Option<Finding> {
    if !branch.statements.is_empty() || branch.implicit_result {
        return None;
    }
    let ExprKind::If { condition, .. } = &branch.result.kind else {
        return None;
    };
    let (rule, message) = match &condition.kind {
        ExprKind::Name(inner) if inner.text == outer.text => (
            &IF_REPEATED_CONDITION,
            format!(
                "The enclosing branch already establishes this Bit as {}.",
                u8::from(established)
            ),
        ),
        ExprKind::Not(inner) if matches!(&inner.kind, ExprKind::Name(name) if name.text == outer.text) => {
            (
                &rules::IF_COMPLEMENTED_CONDITION,
                format!(
                    "The enclosing branch establishes this condition as {}.",
                    u8::from(!established)
                ),
            )
        }
        _ => return None,
    };
    Some(Finding::new(rule, condition.span, message))
}

fn coherent_same_arms<'a>(
    paths: &ExternalPaths,
    span: Span,
    arms: impl Iterator<Item = &'a CoherentArm>,
) -> Option<Finding> {
    let mut names = arms.map(|arm| match &arm.operation()?.kind {
        StaticOpKind::Name(name) => Some(paths.key(name)),
        _ => None,
    });
    let first = names.next()??;
    let second = names.next()?;
    if second != Some(first) || !names.all(|name| name == Some(first)) {
        return None;
    }
    Some(Finding::new(
        &COHERENT_SAME_ARMS,
        span,
        "Every coherent arm names the same operation.",
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindingKind {
    Static,
    Value,
    ClassicalLocal(usize),
}

impl BindingKind {
    fn is_value(&self) -> bool {
        !matches!(self, Self::Static)
    }
}

type GatePolicy<'a> = &'a dyn Fn(&Rule, Span) -> Level;

#[derive(Default)]
struct Visitor<'a> {
    gate_policy: Option<GatePolicy<'a>>,
    source: &'a str,
    names: BTreeSet<String>,
    active_binders: BTreeMap<&'a str, BindingKind>,
    unused_parameters: BTreeMap<&'a str, Span>,
    unused_static: BTreeMap<&'a str, (Span, &'static Rule)>,
    unused_locals: BTreeSet<usize>,
    binding_undo: Vec<(&'a str, Option<BindingKind>)>,
    qualified_calls: Vec<&'a Ident>,
    qualified: Option<review::Qualified<'a>>,
    references: Option<Vec<(Span, String)>>,
    paths: ExternalPaths,
    resolved: bool,
    bare_primitives: BTreeSet<&'static str>,
    classical_unit_calls: BTreeSet<&'a str>,
    bare_std_functions: BTreeSet<&'static str>,
    findings: Vec<Finding>,
}

impl<'a> Visitor<'a> {
    fn select_gate_windows(&mut self) {
        use std::cmp::Reverse;
        let mut candidates = Vec::new();
        for (index, finding) in self.findings.iter().enumerate() {
            if let Some(end) = finding.gate_end {
                let span = self.paths.original_span(finding.span);
                let level = self
                    .gate_policy
                    .map_or(Level::Warn, |policy| policy(finding.rule, span));
                // Allowances stay visible to review but never cover another rule.
                if level != Level::Allow {
                    candidates.push((Reverse(level), span.start, Reverse(end), index));
                }
            }
        }
        candidates.sort_unstable();
        let mut accepted = BTreeMap::new();
        let mut hidden = BTreeSet::new();
        for (_, start, Reverse(end), index) in candidates {
            // Accepted windows are disjoint. Only the last window starting
            // before this one's end can overlap it.
            if accepted
                .range(..end)
                .next_back()
                .is_some_and(|(_, &last)| last > start)
            {
                hidden.insert(index);
            } else {
                accepted.insert(start, end);
            }
        }
        if !hidden.is_empty() {
            let mut index = 0;
            self.findings.retain(|_| {
                let keep = !hidden.contains(&index);
                index += 1;
                keep
            });
        }
    }

    fn for_checked_module(
        ast: &'a Module,
        source: &'a str,
        checked: &CheckedImports<'a>,
        paths: ExternalPaths,
    ) -> Self {
        let imports = &checked.items;
        // The fixed Qleisli prelude cannot export language primitive spellings.
        let has_declaration = |name: &str| {
            ast.decls.iter().any(|decl| decl.name.text == name)
                || ast.type_decls.iter().any(|decl| decl.name.text == name)
        };
        let bare_primitives = [
            "measure_z",
            "discard",
            "split",
            "join",
            "finish",
            "unit",
            "h",
            "global_phase_eighth",
        ]
        .into_iter()
        .filter(|name| !imports.contains_key(*name) && !has_declaration(name))
        .collect();
        let bare_std_functions = [
            ("std::state", "init0"),
            ("std::state", "reset"),
            ("std::gate", "id"),
            ("std::gate", "x"),
            ("std::gate", "z"),
            ("std::gate", "s"),
            ("std::gate", "sdg"),
            ("std::gate", "t"),
            ("std::gate", "tdg"),
        ]
        .into_iter()
        .filter_map(|(module_name, name)| {
            let standard = match imports.get(name) {
                Some(import) => import.bundled && import.module == module_name && import.function,
                None => {
                    matches!(name, "init0" | "id" | "x" | "z" | "t")
                        && !ast.no_implicit_prelude
                        && !has_declaration(name)
                }
            };
            standard.then_some(name)
        })
        .collect();
        let classical_unit_calls = ast
            .decls
            .iter()
            .filter(|decl| {
                decl.kind == FnKind::Classical
                    && decl.params.is_empty()
                    && decl.static_params.is_empty()
                    && decl.return_type.kind == TypeKind::Unit
            })
            .map(|decl| decl.name.text.as_str())
            .collect();
        Self {
            source,
            paths,
            resolved: true,
            qualified: checked.qualified,
            bare_primitives,
            classical_unit_calls,
            bare_std_functions,
            ..Self::default()
        }
    }

    fn value_origin(&self, value: &Expr) -> Option<ValueOrigin> {
        match &value.kind {
            ExprKind::Bit(_) | ExprKind::Unit => Some(ValueOrigin::ClassicalLiteral),
            ExprKind::Call {
                callee,
                args,
                static_args,
            } if static_args.is_empty() => {
                let name = callee.text.as_str();
                if self.active_binders.contains_key(name) {
                    return None;
                }
                if args.is_empty() && self.classical_unit_calls.contains(name) {
                    return Some(ValueOrigin::ClassicalUnitCall);
                }
                if args.len() == 1 && self.bare_primitives.contains(name) {
                    return match name {
                        "measure_z" => Some(ValueOrigin::MeasureZ),
                        "discard" => Some(ValueOrigin::Discard),
                        _ => None,
                    };
                }
                None
            }
            _ => None,
        }
    }

    fn ownership_binding(&self, pattern: &Pattern, value: &Expr, span: Span) -> Option<Finding> {
        let (rule, message, suggestion) = match (&pattern.kind, self.value_origin(value)?) {
            (
                PatternKind::Wildcard,
                ValueOrigin::ClassicalLiteral | ValueOrigin::ClassicalUnitCall,
            ) => (
                &LET_UNDERSCORE_UNTYPED,
                "This wildcard ignores a classical value. A wildcard cannot dispose of a quantum owner.",
                Some("Confirm that the classical result is intentionally unused."),
            ),
            (PatternKind::Wildcard, ValueOrigin::MeasureZ) => (
                &LET_UNDERSCORE_UNTYPED,
                "This wildcard ignores the classical Bit outcome. The measure_z call consumes the quantum owner.",
                Some(
                    "Keep the measurement and its evaluation order. Review whether the classical outcome should be used.",
                ),
            ),
            (PatternKind::Wildcard, ValueOrigin::Discard) => (
                &LET_UNDERSCORE_UNTYPED,
                "This wildcard ignores the classical Unit result. The discard call consumes the quantum owner.",
                Some(
                    "Keep the explicit discard and its evaluation order. Review whether the classical result needs a binding.",
                ),
            ),
            (PatternKind::Name(_), ValueOrigin::ClassicalUnitCall) => (
                &LET_UNIT_VALUE,
                "This name binds the classical Unit returned by a classical call. No quantum owner crosses this call.",
                None,
            ),
            (PatternKind::Name(_), ValueOrigin::Discard) => (
                &LET_UNIT_VALUE,
                "This name binds the classical Unit result. The discard call consumes the quantum owner.",
                Some(
                    "Keep the explicit discard and its evaluation order. Review whether the classical Unit result needs a name.",
                ),
            ),
            _ => return None,
        };
        Some(Finding {
            gate_end: None,
            rule,
            span,
            message: message.into(),
            suggestion,
        })
    }

    fn unit_argument(&self, argument: &Expr) -> Option<Finding> {
        let message = match self.value_origin(argument)? {
            ValueOrigin::ClassicalUnitCall => {
                "This argument passes the classical Unit returned by a classical call."
            }
            ValueOrigin::Discard => {
                "The discard call consumes the quantum owner. Its classical Unit result is passed to the callee."
            }
            _ => return None,
        };
        Some(Finding::new(&UNIT_ARG, argument.span, message))
    }

    fn coherent_arm(&mut self, arm: &'a CoherentArm) {
        match arm {
            CoherentArm::Operation(operation) => self.static_op(operation),
            CoherentArm::Block(block) => self.block(block),
        }
    }

    fn possible_use(&mut self, name: &str) {
        self.names.insert(name.to_owned());
        self.unused_static.remove(name);
    }

    fn name(&mut self, name: &Ident) {
        self.possible_use(&name.text);
        // A reference or shadowing binder with this spelling can suppress the lint.
        self.unused_parameters.remove(name.text.as_str());
    }

    fn track_static(&mut self, name: &'a Ident, rule: &'static Rule) {
        if !name.text.starts_with('_') {
            self.unused_static.insert(&name.text, (name.span, rule));
        }
    }

    fn report_unused_static(&mut self, name: &Ident) {
        if let Some((span, rule)) = self.unused_static.remove(name.text.as_str()) {
            self.findings
                .push(Finding::new(rule, span, rule.description));
        }
    }

    fn binder(&mut self, name: &'a Ident, kind: BindingKind) {
        // Binder names still count as possible uses for unused_import.
        self.name(name);
        let name = name.text.as_str();
        let previous = self.active_binders.insert(name, kind);
        self.binding_undo.push((name, previous));
    }

    fn restore_binders(&mut self, checkpoint: usize) {
        for (name, previous) in self.binding_undo.drain(checkpoint..).rev() {
            if let Some(previous) = previous {
                self.active_binders.insert(name, previous);
            } else {
                self.active_binders.remove(name);
            }
        }
    }

    fn scoped(&mut self, visit: impl FnOnce(&mut Self)) {
        let checkpoint = self.binding_undo.len();
        visit(self);
        self.restore_binders(checkpoint);
    }

    fn written_name<'b>(&self, name: &'b Ident) -> Cow<'b, str> {
        if self.paths.key(name).1 {
            Cow::Owned(format!("@{}", name.text))
        } else {
            Cow::Borrowed(&name.text)
        }
    }

    fn resolved_name<'b>(&self, name: &'b Ident) -> &'b str
    where
        'a: 'b,
    {
        if let Some(qualified) = self.qualified {
            if name.text.contains("::") {
                let written = self.written_name(name);
                // Unresolved paths must never acquire a bundled identity
                // by dropping the marker or comparing a module suffix.
                return qualified.origin(&written).unwrap_or("");
            }
        }
        &name.text
    }

    fn reference(&mut self, name: &Ident) {
        self.name(name);
        if self.references.is_some() && !self.active_binders.contains_key(name.text.as_str()) {
            let reference = (
                self.paths.original_span(name.span),
                self.written_name(name).into_owned(),
            );
            if let Some(references) = &mut self.references {
                references.push(reference);
            }
        }
    }

    fn call(&mut self, callee: &'a Ident) {
        self.reference(callee);
        if callee
            .text
            .rsplit_once("::")
            .is_some_and(|(_, short)| !self.active_binders.contains_key(short))
        {
            self.qualified_calls.push(callee);
        }
    }

    fn module(&mut self, module: &'a Module) {
        for decl in &module.type_decls {
            if let TypeDeclKind::Record { fields } = &decl.kind {
                for field in fields {
                    self.ty(&field.ty);
                }
            }
        }
        for decl in &module.decls {
            self.decl(decl);
        }
    }

    fn decl(&mut self, decl: &'a Decl) {
        let checkpoint = self.binding_undo.len();
        // Static parameters are visible in all parameter annotations.
        for parameter in &decl.static_params {
            self.binder(&parameter.name, BindingKind::Static);
        }
        for parameter in &decl.static_params {
            self.track_static(&parameter.name, &rules::UNUSED_STATIC_PARAMETER);
        }
        for parameter in &decl.static_params {
            match &parameter.kind {
                StaticParamKind::Natural | StaticParamKind::Basis => {}
                StaticParamKind::Operation {
                    basis,
                    codomain,
                    meaning,
                } => {
                    self.ty(basis);
                    if let Some(codomain) = codomain {
                        self.ty(codomain);
                    }
                    if let Some(meaning) = meaning {
                        self.name(meaning);
                    }
                }
            }
        }
        for requirement in &decl.requires {
            match requirement {
                Requirement::Access(constraint) => self.name(&constraint.name),
                Requirement::Predicate(predicate) => {
                    self.findings
                        .extend(patterns::trivial_requirement(predicate));
                    let finding = self.reflexive_requirement(predicate);
                    self.findings.extend(finding);
                    self.predicate(predicate);
                }
            }
        }
        for parameter in &decl.params {
            self.ty(&parameter.ty);
            self.pattern(&parameter.pattern);
        }
        if let Some(domain) = &decl.meaning_domain {
            self.ty(domain);
        }
        self.ty(&decl.return_type);
        if matches!(decl.body, FnBody::Basis(_) | FnBody::Quantum(_)) {
            self.unused_parameters
                .extend(decl.params.iter().filter_map(|parameter| {
                    match (&parameter.pattern.kind, &parameter.ty.kind) {
                        (
                            PatternKind::Name(name),
                            TypeKind::Bit | TypeKind::Bits(_) | TypeKind::Unit,
                        ) if !name.text.starts_with('_') => Some((name.text.as_str(), name.span)),
                        _ => None,
                    }
                }));
        }
        match &decl.body {
            FnBody::Natural(natural) => self.natural(natural),
            FnBody::Meaning { function, .. } | FnBody::MeaningReference { function } => {
                self.name(function);
            }
            FnBody::MeaningCompose { first, second } => {
                self.name(first);
                self.name(second);
            }
            FnBody::MeaningTensor { left, right } => {
                self.name(left);
                self.name(right);
            }
            FnBody::Basis(expression) => self.basis(expression),
            FnBody::Quantum(block) => self.block(block),
        }
        self.findings
            .extend(self.unused_parameters.values().map(|&span| {
                Finding::new(
                    &UNUSED_CLASSICAL_PARAMETER,
                    span,
                    "This classical parameter has no possible use in the function body.",
                )
            }));
        self.unused_parameters.clear();
        for parameter in &decl.static_params {
            self.report_unused_static(&parameter.name);
        }
        self.restore_binders(checkpoint);
    }

    fn ty(&mut self, ty: &'a Type) {
        match &ty.kind {
            TypeKind::Unit | TypeKind::Bit => {}
            TypeKind::Bits(size) => self.natural(size),
            TypeKind::Named(name) => self.name(name),
            TypeKind::Q(basis) => self.ty(basis),
            TypeKind::Tuple(items) => {
                for item in items {
                    self.ty(item);
                }
            }
        }
    }

    fn natural(&mut self, natural: &'a Natural) {
        let mut nested = Vec::new();
        self.evaluated_natural(natural, &mut nested);
        self.findings
            .extend(nested.into_iter().map(|(span, value)| {
                Finding::new(
                    &rules::NESTED_LITERAL_STATIC_ARITHMETIC,
                    span,
                    format!("This nested static arithmetic evaluates to {value}."),
                )
            }));
    }

    fn evaluated_natural(
        &mut self,
        natural: &'a Natural,
        nested: &mut Vec<(Span, u32)>,
    ) -> Option<u32> {
        match &natural.kind {
            NatKind::Number(value) => return u32::try_from(*value).ok(),
            NatKind::Name(name) => {
                self.possible_use(name);
            }
            NatKind::Call { callee, arguments } => {
                self.call(callee);
                for argument in arguments {
                    self.natural(argument);
                }
            }
            NatKind::Add(left, right) | NatKind::Sub(left, right) | NatKind::Mul(left, right) => {
                let finding = self.static_arithmetic(natural, left, right);
                self.findings.extend(finding);
                let first_nested = nested.len();
                let left_value = self.evaluated_natural(left, nested);
                let right_value = self.evaluated_natural(right, nested);
                let value = checked_static_arithmetic(&natural.kind, left_value?, right_value?)?;
                if !matches!(
                    (&left.kind, &right.kind),
                    (NatKind::Number(_), NatKind::Number(_))
                ) {
                    nested.truncate(first_nested);
                    nested.push((natural.span, value));
                }
                return Some(value);
            }
        }
        None
    }

    fn static_arithmetic(
        &self,
        natural: &Natural,
        left: &Natural,
        right: &Natural,
    ) -> Option<Finding> {
        let literal = |operand: &Natural| match operand.kind {
            NatKind::Number(value) => Some(value),
            _ => None,
        };
        let operands = [literal(left), literal(right)];
        if let [Some(left), Some(right)] = operands {
            return literal_static_arithmetic(natural, left, right);
        }
        let identity = match natural.kind {
            NatKind::Add(..) => single_literal_is(operands, 0),
            NatKind::Sub(..) => matches!(operands, [None, Some(0)]),
            NatKind::Mul(..) => single_literal_is(operands, 1),
            _ => false,
        };
        let (rule, message) = if identity {
            (
                &REDUNDANT_STATIC_ARITHMETIC,
                "This static natural operation combines an expression with its identity literal.",
            )
        } else if matches!(natural.kind, NatKind::Mul(..)) && single_literal_is(operands, 0) {
            (
                &STATIC_MULTIPLY_ZERO,
                "This static multiplication produces zero when the other operand evaluates successfully.",
            )
        } else if matches!(natural.kind, NatKind::Sub(..))
            && matches!((&left.kind, &right.kind), (NatKind::Name(left), NatKind::Name(right))
                if self.same_static_name(left, right))
        {
            (
                &STATIC_SELF_SUBTRACTION,
                "Subtracting this static natural from itself produces zero.",
            )
        } else if matches!(natural.kind, NatKind::Add(..))
            && matches!((&left.kind, &right.kind), (NatKind::Name(left), NatKind::Name(right))
                if self.same_static_name(left, right))
        {
            (
                &rules::STATIC_REPEATED_ADDEND,
                "The same static natural is added twice.",
            )
        } else {
            return self.static_arithmetic_pattern(natural);
        };
        Some(Finding::new(rule, natural.span, message))
    }

    fn same_static_name(&self, left: &str, right: &str) -> bool {
        left == right && self.active_binders.get(left) == Some(&BindingKind::Static)
    }

    fn predicate(&mut self, predicate: &'a Predicate) {
        self.natural(&predicate.left);
        self.natural(&predicate.right);
    }

    fn static_if_condition(&self, predicate: &Predicate) -> Option<Finding> {
        let (order, rule, first, second) = match (
            &predicate.left.kind,
            predicate.comparison,
            &predicate.right.kind,
        ) {
            (NatKind::Number(left), _, NatKind::Number(right)) => (
                left.cmp(right),
                &LITERAL_STATIC_IF_CONDITION,
                "The literal comparison selects the first static branch.",
                "The literal comparison selects the second static branch.",
            ),
            (NatKind::Name(left), _, NatKind::Name(right))
                if self.same_static_name(left, right) =>
            {
                (
                    Ordering::Equal,
                    &REDUNDANT_STATIC_COMPARISON,
                    "Comparing this static natural name with itself selects the first branch.",
                    "Comparing this static natural name with itself selects the second branch.",
                )
            }
            (NatKind::Name(name), Compare::Ge | Compare::Lt, NatKind::Number(0))
            | (NatKind::Number(0), Compare::Le | Compare::Gt, NatKind::Name(name))
                if self.active_binders.get(name.as_str()) == Some(&BindingKind::Static) =>
            {
                // Equality and a positive natural give the same result for these comparisons.
                (
                    Ordering::Equal,
                    &STATIC_NAT_ZERO_COMPARISON,
                    "This natural is at least zero, so the comparison selects the first static branch.",
                    "This natural is at least zero, so the comparison selects the second static branch.",
                )
            }
            (NatKind::Name(name), Compare::Le | Compare::Gt, NatKind::Number(max))
            | (NatKind::Number(max), Compare::Ge | Compare::Lt, NatKind::Name(name))
                if *max == i128::from(u32::MAX) && self.same_static_name(name, name) =>
            {
                (
                    Ordering::Equal,
                    &rules::STATIC_NAT_UPPER_BOUND_COMPARISON,
                    "This natural cannot exceed 4294967295, so the comparison selects the first static branch.",
                    "This natural cannot exceed 4294967295, so the comparison selects the second static branch.",
                )
            }
            _ => {
                if let (Some((left, left_offset)), Some((right, right_offset))) = (
                    static_offset(&predicate.left),
                    static_offset(&predicate.right),
                ) {
                    if !self.same_static_name(left, right) {
                        return None;
                    }
                    (
                        left_offset.cmp(&right_offset),
                        &rules::STATIC_AFFINE_COMPARISON,
                        "When both sums are defined, their literal offsets select the first static branch.",
                        "When both sums are defined, their literal offsets select the second static branch.",
                    )
                } else {
                    return self
                        .shifted_comparison(predicate)
                        .or_else(|| self.scaled_comparison(predicate));
                }
            }
        };
        Some(Finding::new(
            rule,
            predicate.left.span.cover(predicate.right.span),
            if patterns::compare(predicate.comparison, order) {
                first
            } else {
                second
            },
        ))
    }

    fn pattern(&mut self, pattern: &'a Pattern) {
        match &pattern.kind {
            PatternKind::Name(name) => self.binder(name, BindingKind::Value),
            PatternKind::Wildcard => {}
            PatternKind::Tuple(items) => {
                for item in items {
                    self.pattern(item);
                }
            }
        }
    }

    fn block(&mut self, block: &'a Block) {
        if let Some(StmtKind::Let { pattern, .. }) = block.statements.last().map(|stmt| &stmt.kind)
        {
            if matches!(pattern.kind, PatternKind::Tuple(_))
                && patterns::repacks(pattern, &block.result)
            {
                self.findings.push(Finding::new(
                    &rules::LET_TUPLE_AND_RETURN,
                    block.result.span,
                    rules::LET_TUPLE_AND_RETURN.description,
                ));
            }
        }
        if let (Some(last), ExprKind::Name(result)) = (block.statements.last(), &block.result.kind)
        {
            if matches!(&last.kind, StmtKind::Let { pattern, .. }
                if matches!(&pattern.kind, PatternKind::Name(name) if name.text == result.text))
            {
                self.findings.push(Finding::new(
                    &LET_AND_RETURN,
                    result.span,
                    "The block returns its last local binding directly.",
                ));
            }
        }
        let checkpoint = self.binding_undo.len();
        for statement in &block.statements {
            match &statement.kind {
                StmtKind::StaticLet { name, value } => {
                    self.natural(value);
                    self.binder(name, BindingKind::Static);
                    self.track_static(name, &rules::UNUSED_STATIC_LOCAL);
                }
                StmtKind::Let { pattern, value } => {
                    let ownership = self.ownership_binding(pattern, value, statement.span);
                    self.findings.extend(ownership);
                    if matches!((&pattern.kind, &value.kind),
                        (PatternKind::Name(name), ExprKind::Name(initializer))
                        if name.text == initializer.text
                            && self.active_binders.get(name.text.as_str()).is_some_and(BindingKind::is_value))
                    {
                        self.findings.push(Finding::new(
                            &REDUNDANT_LOCALS,
                            statement.span,
                            "This binding reuses an existing local with the same name.",
                        ));
                    }
                    self.expr(value);
                    self.bind_local(pattern, value);
                }
                StmtKind::MutableLet { pattern, value, .. } => {
                    self.expr(value);
                    self.pattern(pattern);
                }
                StmtKind::Assign { target, value } => {
                    self.name(target);
                    self.expr(value);
                }
                StmtKind::Expr(expression) => {
                    if matches!(expression.kind, ExprKind::Unit) {
                        self.findings.push(Finding::new(
                            &rules::REDUNDANT_UNIT_STATEMENT,
                            statement.span,
                            rules::REDUNDANT_UNIT_STATEMENT.description,
                        ));
                    }
                    self.expr(expression);
                }
            }
        }
        self.expr(&block.result);
        for statement in &block.statements {
            match &statement.kind {
                StmtKind::StaticLet { name, .. } => self.report_unused_static(name),
                StmtKind::Let { pattern, .. } => self.report_unused_local(pattern),
                _ => {}
            }
        }
        self.restore_binders(checkpoint);
    }

    fn ordinary_match<A>(
        &mut self,
        span: Span,
        selector_span: Span,
        literal: Option<&VariantValue>,
        arms: &'a [MatchArm<A>],
        result: impl Fn(&'a A) -> Option<SimpleResult<'a>>,
        variant: impl Fn(&'a A) -> Option<&'a VariantValue>,
    ) {
        if literal.is_some_and(|value| {
            arms.iter().any(|arm| {
                self.paths.key(&arm.label.type_name) == self.paths.key(&value.type_name)
                    && arm.label.variant.text == value.variant.text
            })
        }) {
            self.findings.push(Finding::new(
                &LITERAL_MATCH_SCRUTINEE,
                selector_span,
                "This enum variant selects its matching arm directly.",
            ));
        }
        match arms {
            [_, _, ..]
                if literal.is_none()
                    && arms.iter().all(|arm| {
                        variant(&arm.body).is_some_and(|value| {
                            self.paths.key(&value.type_name) == self.paths.key(&arm.label.type_name)
                                && value.variant.text == arm.label.variant.text
                        })
                    }) =>
            {
                self.findings.push(Finding::new(
                    &rules::MATCH_VARIANT_IDENTITY,
                    span,
                    rules::MATCH_VARIANT_IDENTITY.description,
                ));
            }
            [_] if literal.is_none() => self.findings.push(Finding::new(
                &SINGLE_ARM_MATCH,
                span,
                "The only arm handles every possible value of the selector.",
            )),
            [first, rest @ ..]
                if !rest.is_empty()
                    && result(&first.body).is_some_and(|first| {
                        rest.iter()
                            .all(|arm| result(&arm.body).as_ref() == Some(&first))
                    }) =>
            {
                self.findings.push(Finding::new(
                    &MATCH_SAME_ARMS,
                    span,
                    "All arms of this match return the same simple result.",
                ));
            }
            _ => {}
        }
    }

    fn local_bit_name(&self, expression: BitExpr<'a>) -> Option<&'a str> {
        expression.name().filter(|name| {
            self.active_binders
                .get(name)
                .is_some_and(BindingKind::is_value)
        })
    }

    fn local_bit_pair(&self, expression: BitExpr<'a>, conjunction: bool) -> Option<[&'a str; 2]> {
        let (is_and, [left, right]) = expression.binary()?;
        if is_and != conjunction {
            return None;
        }
        let (left, right) = (self.local_bit_name(left)?, self.local_bit_name(right)?);
        (left != right).then_some([left, right])
    }

    fn bit_idioms(&mut self, span: Span, is_and: bool, [left, right]: [BitExpr<'a>; 2]) {
        let parity = self.paired_parity(span, is_and, left, right);
        self.findings.extend(parity);
        if is_and {
            let finding = self.paired_masks(span, left, right);
            self.findings.extend(finding);
        } else {
            if left.negated().is_some() && right.negated().is_some() {
                self.findings.push(Finding::new(
                    &rules::BIT_XOR_NEGATED_OPERANDS,
                    span,
                    "Negating both operands leaves the xor result unchanged.",
                ));
            }
            let finding = self.paired_bit_idiom(span, left, right);
            self.findings.extend(finding);
        }
        for (outer, nested) in [(left, right), (right, left)] {
            let (Some(outer), Some((nested_and, [a, b]))) =
                (self.local_bit_name(outer), nested.binary())
            else {
                continue;
            };
            if is_and != nested_and {
                if let (Some(a), Some(b)) = (self.local_bit_name(a), self.local_bit_name(b)) {
                    if a != b && [a, b].contains(&outer) {
                        self.findings.push(Finding::new(
                            &rules::BIT_MIXED_ABSORPTION,
                            span,
                            format!(
                                "The result is one only when `{outer}` is one and the other Bit is zero."
                            ),
                        ));
                    }
                }
            } else if is_and
                && [(a, b), (b, a)].into_iter().any(|(negated, other)| {
                    negated
                        .negated()
                        .and_then(|inner| self.local_bit_name(inner))
                        == Some(outer)
                        && self.local_bit_name(other).is_some_and(|name| name != outer)
                })
            {
                self.findings.push(Finding::new(
                    &rules::BIT_NESTED_COMPLEMENT,
                    span,
                    format!("This conjunction tests both `{outer}` and its negation."),
                ));
            }
        }
    }

    fn conditional_bit_idiom(
        &self,
        span: Span,
        condition: &'a Expr,
        then_branch: &'a Block,
        else_branch: &'a Block,
    ) -> Option<Finding> {
        let condition = self.local_bit_name(BitExpr::Runtime(condition))?;
        let first = BitExpr::branch(then_branch)?;
        let second = BitExpr::branch(else_branch)?;
        let when = |value: BitExpr<'a>, established: bool| {
            if value.name() == Some(condition) {
                Some(established)
            } else if value.negated().and_then(BitExpr::name) == Some(condition) {
                Some(!established)
            } else if let Some(SimpleResult::Bit(value)) = value.simple() {
                Some(value)
            } else {
                None
            }
        };
        if let (Some(first_value), Some(second_value)) = (when(first, true), when(second, false)) {
            let both_literal = matches!(
                (first.simple(), second.simple()),
                (Some(SimpleResult::Bit(_)), Some(SimpleResult::Bit(_)))
            );
            if first_value == second_value && !both_literal {
                return Some(Finding::new(
                    &rules::IF_FIXED_BIT_RESULT,
                    span,
                    format!(
                        "This conditional always produces Bit {}.",
                        u8::from(first_value)
                    ),
                ));
            }
        }
        for (negative, positive, operation) in
            [(first, second, "xor"), (second, first, "negated xor")]
        {
            if let Some(bit) = self
                .local_bit_name(positive)
                .filter(|name| *name != condition)
            {
                if negative
                    .negated()
                    .and_then(|inner| self.local_bit_name(inner))
                    == Some(bit)
                {
                    return Some(Finding::new(
                        &rules::IF_BIT_XOR,
                        span,
                        format!(
                            "This conditional computes the {operation} of `{condition}` and `{bit}`."
                        ),
                    ));
                }
            }
        }
        self.bit_mask(span, condition, first, second)
            .or_else(|| self.bit_or(span, condition, first, second))
    }

    fn record_projection(&mut self, span: Span) {
        self.findings.push(Finding::new(
            &rules::IMMEDIATE_RECORD_PROJECTION,
            span,
            "This expression immediately reads a field of a record it just constructed.",
        ));
    }

    fn basis(&mut self, expression: &'a BasisExpr) {
        match &expression.kind {
            BasisExprKind::Match(selection) => {
                let literal = match &selection.scrutinee.kind {
                    BasisExprKind::Variant(value) => Some(value.as_ref()),
                    _ => None,
                };
                self.ordinary_match(
                    expression.span,
                    selection.scrutinee.span,
                    literal,
                    &selection.arms,
                    SimpleResult::basis,
                    |body| match &body.kind {
                        BasisExprKind::Variant(value) => Some(value),
                        _ => None,
                    },
                );
                self.basis(&selection.scrutinee);
                for arm in &selection.arms {
                    self.name(&arm.label.type_name);
                    self.basis(&arm.body);
                }
            }
            BasisExprKind::Variant(value) => self.name(&value.type_name),
            BasisExprKind::Record(record) => {
                self.name(&record.type_name);
                for field in &record.fields {
                    self.basis(&field.value);
                }
            }
            BasisExprKind::Field { receiver, .. } => {
                if matches!(&receiver.kind, BasisExprKind::Record(record)
                    if record.fields.iter().all(|field| SimpleResult::basis(&field.value).is_some()))
                {
                    self.record_projection(expression.span);
                }
                self.basis(receiver);
            }
            BasisExprKind::BitIndex { receiver, .. } => {
                self.basis(receiver);
            }
            BasisExprKind::Name(name) => self.name(name),
            BasisExprKind::Bit(_) | BasisExprKind::Unit => {}
            BasisExprKind::Tuple(items) => {
                for item in items {
                    self.basis(item);
                }
            }
            BasisExprKind::Call { callee, args } => {
                self.call(callee);
                for arg in args {
                    self.basis(arg);
                }
            }
            BasisExprKind::Not(inner) => {
                match inner.kind {
                    BasisExprKind::Bit(value) => self.literal_bit_result(expression.span, !value),
                    BasisExprKind::Not(_) => self.findings.push(Finding::new(
                        &DOUBLE_NEGATION,
                        expression.span,
                        "Negating a Bit twice is redundant.",
                    )),
                    _ => {}
                }
                self.basis(inner);
            }
            BasisExprKind::Xor(a, b) | BasisExprKind::And(a, b) => {
                let literal = |operand: &BasisExpr| match operand.kind {
                    BasisExprKind::Bit(value) => Some(value),
                    _ => None,
                };
                let is_and = matches!(expression.kind, BasisExprKind::And(..));
                self.bit_idioms(
                    expression.span,
                    is_and,
                    [BitExpr::Basis(a), BitExpr::Basis(b)],
                );
                self.binary_bit_operation(expression.span, [literal(a), literal(b)], is_and);
                if let (BasisExprKind::Name(name), BasisExprKind::Not(inner))
                | (BasisExprKind::Not(inner), BasisExprKind::Name(name)) = (&a.kind, &b.kind)
                {
                    if let BasisExprKind::Name(negated) = &inner.kind {
                        self.bit_complement(expression.span, name, negated, is_and);
                    }
                }
                let same = match (&a.kind, &b.kind) {
                    (BasisExprKind::Name(left), BasisExprKind::Name(right)) => {
                        left.text == right.text
                    }
                    (BasisExprKind::Bit(left), BasisExprKind::Bit(right)) => left == right,
                    _ => false,
                };
                if same {
                    self.findings.push(Finding::new(
                        &EQ_OP,
                        expression.span,
                        "This Bit operation has the same operand on both sides.",
                    ));
                }
                for (outer, nested) in [(a, b), (b, a)] {
                    let (left, right) = match (&nested.kind, is_and) {
                        (BasisExprKind::And(left, right), true)
                        | (BasisExprKind::Xor(left, right), false) => (left, right),
                        _ => continue,
                    };
                    self.nested_bit_repetition(
                        expression.span,
                        SimpleResult::basis(outer),
                        [SimpleResult::basis(left), SimpleResult::basis(right)],
                        is_and,
                    );
                }
                self.basis(a);
                self.basis(b);
            }
        }
    }

    fn literal_bit_result(&mut self, span: Span, result: bool) {
        self.findings.push(Finding::new(
            &LITERAL_BIT_EXPRESSION,
            span,
            if result {
                "This Bit operation produces literal 1."
            } else {
                "This Bit operation produces literal 0."
            },
        ));
    }

    fn binary_bit_operation(&mut self, span: Span, operands: [Option<bool>; 2], is_and: bool) {
        let literal = match operands {
            [Some(left), Some(right)] => {
                let result = if is_and { left && right } else { left ^ right };
                self.literal_bit_result(span, result);
                return;
            }
            [Some(literal), None] | [None, Some(literal)] => literal,
            [None, None] => return,
        };
        let (rule, message) = if literal == is_and {
            (
                &BIT_IDENTITY,
                "This Bit operation combines an expression with its identity literal.",
            )
        } else if is_and {
            (&BIT_ANNIHILATOR, "This conjunction always produces Bit 0.")
        } else {
            (&BIT_XOR_ONE, "Xor with literal 1 negates the other Bit.")
        };
        self.findings.push(Finding::new(rule, span, message));
    }

    fn bit_complement(&mut self, span: Span, name: &Ident, negated: &Ident, is_and: bool) {
        if name.text == negated.text
            && self
                .active_binders
                .get(name.text.as_str())
                .is_some_and(BindingKind::is_value)
        {
            self.findings.push(Finding::new(
                &BIT_COMPLEMENT,
                span,
                if is_and {
                    "This conjunction of a Bit and its complement produces literal 0."
                } else {
                    "This xor of a Bit and its complement produces literal 1."
                },
            ));
        }
    }

    fn nested_bit_repetition(
        &mut self,
        span: Span,
        outer: Option<SimpleResult<'_>>,
        nested: [Option<SimpleResult<'_>>; 2],
        is_and: bool,
    ) {
        let (
            Some(SimpleResult::Name(repeated)),
            [
                Some(SimpleResult::Name(left)),
                Some(SimpleResult::Name(right)),
            ],
        ) = (outer, nested)
        else {
            return;
        };
        // Equal inner operands already have their own diagnostic.
        if left == right || (repeated != left && repeated != right) {
            return;
        }
        if [left, right].into_iter().any(|name| {
            !self
                .active_binders
                .get(name)
                .is_some_and(BindingKind::is_value)
        }) {
            return;
        }
        let message = if is_and {
            format!("This conjunction tests the same Bit `{repeated}` twice.")
        } else {
            format!("The two occurrences of Bit `{repeated}` cancel in this xor.")
        };
        self.findings
            .push(Finding::new(&NESTED_BIT_REPETITION, span, message));
    }

    fn double_inverse(&mut self, span: Span) {
        self.findings.push(Finding::new(
            &DOUBLE_INVERSE,
            span,
            "Taking the inverse twice is redundant.",
        ));
    }

    fn static_op(&mut self, operation: &'a StaticOp) {
        match &operation.kind {
            StaticOpKind::Name(name) => self.reference(name),
            StaticOpKind::Type(ty) => self.ty(ty),
            StaticOpKind::Natural(natural) => self.natural(natural),
            StaticOpKind::Specialize { name, arguments } => {
                self.reference(name);
                for argument in arguments {
                    self.static_op(argument);
                }
            }
            StaticOpKind::Bind {
                implementation,
                meaning,
            } => {
                self.name(implementation);
                self.name(meaning);
            }
            StaticOpKind::Inverse(inner) => {
                if matches!(inner.kind, StaticOpKind::Inverse(_)) {
                    self.double_inverse(operation.span);
                }
                let finding = self.standard_adjoint(inner);
                self.findings.extend(finding);
                self.static_op(inner);
            }
            StaticOpKind::Controlled(inner) => self.static_op(inner),
            StaticOpKind::Repeat(count, inner) => {
                if let Count::Natural(natural) = count {
                    let finding = match natural.kind {
                        NatKind::Number(0) => Some(Finding::new(
                            &REDUNDANT_REPEAT_ZERO,
                            operation.span,
                            "This operation constructor has literal count zero.",
                        )),
                        NatKind::Number(1) => Some(Finding::new(
                            &REDUNDANT_REPEAT_ONE,
                            operation.span,
                            "Repeating an operation once is redundant.",
                        )),
                        NatKind::Number(count) => match &inner.kind {
                            StaticOpKind::Name(name) => {
                                self.standard_power(self.resolved_name(name), count, operation.span)
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    self.findings.extend(finding);
                }
                let (Count::Natural(natural) | Count::Power(natural)) = count;
                self.natural(natural);
                self.static_op(inner);
            }
            StaticOpKind::Then(a, b)
            | StaticOpKind::Tensor(a, b)
            | StaticOpKind::Conjugate(a, b) => {
                self.static_op(a);
                self.static_op(b);
            }
        }
    }

    fn expr(&mut self, expression: &'a Expr) {
        self.expr_in_call(expression, None);
    }

    fn expr_in_call(&mut self, expression: &'a Expr, parent: Option<&str>) {
        match &expression.kind {
            ExprKind::Match(selection) => {
                let literal = match &selection.scrutinee.kind {
                    ExprKind::Variant(value) => Some(value.as_ref()),
                    _ => None,
                };
                self.ordinary_match(
                    expression.span,
                    selection.scrutinee.span,
                    literal,
                    &selection.arms,
                    SimpleResult::block,
                    |body| match &body.result.kind {
                        ExprKind::Variant(value)
                            if body.statements.is_empty() && !body.implicit_result =>
                        {
                            Some(value)
                        }
                        _ => None,
                    },
                );
                self.expr(&selection.scrutinee);
                for arm in &selection.arms {
                    self.name(&arm.label.type_name);
                    self.block(&arm.body);
                }
            }
            ExprKind::Variant(value) => self.name(&value.type_name),
            ExprKind::Record(record) => {
                self.name(&record.type_name);
                for field in &record.fields {
                    self.expr(&field.value);
                }
            }
            ExprKind::Field { receiver, .. } => {
                if matches!(&receiver.kind, ExprKind::Record(record)
                    if record.fields.iter().all(|field| SimpleResult::runtime(&field.value.kind).is_some()))
                {
                    self.record_projection(expression.span);
                }
                self.expr(receiver);
            }
            ExprKind::UnsupportedClosure(closure) => {
                self.scoped(|visitor| {
                    for parameter in &closure.parameters {
                        visitor.pattern(parameter);
                    }
                    visitor.block(&closure.body);
                });
            }
            ExprKind::AccessCall {
                callee,
                static_args,
                args,
            } => {
                self.call(callee);
                for argument in static_args {
                    self.static_op(argument);
                }
                for argument in args {
                    self.expr(&argument.value);
                    if let Some(selection) = argument.selection() {
                        match selection {
                            AxisSelection::Index(index) => self.natural(index),
                            AxisSelection::Range { start, end } => {
                                self.natural(start);
                                self.natural(end);
                            }
                        }
                    }
                }
            }
            ExprKind::Adjoint { operation, input } => {
                let finding = self.standard_adjoint(operation);
                self.findings.extend(finding);
                if matches!(operation.kind, StaticOpKind::Inverse(_)) {
                    let start = operation.span.end;
                    let end = self
                        .source
                        .get(start..self.paths.original_span(input.span).start)
                        .and_then(|suffix| lex(suffix).ok())
                        .and_then(|tokens| {
                            tokens
                                .into_iter()
                                .find(|token| token.kind == TokenKind::RParen)
                        })
                        .map_or(expression.span.end, |token| start + token.span.end);
                    self.double_inverse(Span::new(expression.span.start, end));
                }
                self.static_op(operation);
                self.expr(input);
            }
            ExprKind::ApplyStatic { operation, input } => {
                self.static_op(operation);
                self.expr(input);
            }
            ExprKind::ApplyContract {
                implementation,
                specification,
                input,
            } => {
                self.name(implementation);
                self.name(specification);
                self.expr(input);
            }
            ExprKind::RepeatStatic {
                count,
                function,
                input,
            } => {
                if *count == 1 {
                    self.findings.push(Finding::new(
                        &REDUNDANT_REPEAT_ONE,
                        expression.span,
                        "Repeating an operation once is redundant.",
                    ));
                }
                let finding = self.standard_power(
                    self.resolved_name(function),
                    i128::from(*count),
                    function.span,
                );
                self.findings.extend(finding);
                self.name(function);
                self.expr(input);
            }
            ExprKind::QuantumMatch(selection) => {
                self.findings.extend(coherent_same_arms(
                    &self.paths,
                    expression.span,
                    selection.arms.iter().map(|arm| &arm.body),
                ));
                self.expr(&selection.selector);
                self.expr(&selection.target);
                for arm in &selection.arms {
                    if let QuantumLabel::Variant(value) = &arm.label {
                        self.name(&value.type_name);
                    }
                    self.coherent_arm(&arm.body);
                }
            }
            ExprKind::QuantumIf {
                control,
                target,
                zero,
                one,
            } => {
                self.findings.extend(coherent_same_arms(
                    &self.paths,
                    expression.span,
                    [zero, one].into_iter(),
                ));
                self.expr(control);
                self.expr(target);
                self.coherent_arm(zero);
                self.coherent_arm(one);
            }
            ExprKind::Controlled { operation, args } => {
                self.static_op(operation);
                for argument in args {
                    self.expr(argument);
                }
            }
            ExprKind::StaticIf {
                predicate,
                then_branch,
                else_branch,
            } => {
                let finding = self.static_if_condition(predicate);
                self.findings.extend(finding);
                let first = SimpleResult::block(then_branch);
                if first.is_some() && first == SimpleResult::block(else_branch) {
                    self.findings.push(Finding::new(
                        &rules::STATIC_IF_SAME_RESULT,
                        expression.span,
                        "Both static branches return the same simple result.",
                    ));
                }
                self.predicate(predicate);
                self.block(then_branch);
                self.block(else_branch);
            }
            ExprKind::StaticFold {
                index,
                start,
                end,
                carry,
                initial,
                body,
                ..
            } => {
                let finding = self
                    .extra_static_fold(start, end, carry, body)
                    .or_else(|| static_fold_finding(start, end, carry, body));
                self.findings.extend(finding);
                self.natural(start);
                self.natural(end);
                self.expr(initial);
                self.scoped(|visitor| {
                    visitor.binder(index, BindingKind::Static);
                    visitor.pattern(carry);
                    visitor.track_static(index, &rules::UNUSED_STATIC_FOLD_INDEX);
                    visitor.block(body);
                    visitor.report_unused_static(index);
                });
            }
            ExprKind::Name(name) => {
                if let Some(BindingKind::ClassicalLocal(start)) =
                    self.active_binders.get(name.text.as_str())
                {
                    self.unused_locals.remove(start);
                }
                self.name(name);
            }
            ExprKind::Bit(_) | ExprKind::Unit => {}
            ExprKind::Tuple(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            ExprKind::Not(inner) => {
                match inner.kind {
                    ExprKind::Bit(value) => self.literal_bit_result(expression.span, !value),
                    ExprKind::Not(_) => self.findings.push(Finding::new(
                        &DOUBLE_NEGATION,
                        expression.span,
                        "Negating a Bit twice is redundant.",
                    )),
                    _ => {}
                }
                self.expr(inner);
            }
            ExprKind::And(a, b) | ExprKind::Xor(a, b) => {
                let literal = |operand: &Expr| match operand.kind {
                    ExprKind::Bit(value) => Some(value),
                    _ => None,
                };
                let is_and = matches!(expression.kind, ExprKind::And(..));
                self.bit_idioms(
                    expression.span,
                    is_and,
                    [BitExpr::Runtime(a), BitExpr::Runtime(b)],
                );
                self.binary_bit_operation(expression.span, [literal(a), literal(b)], is_and);
                if let (ExprKind::Name(name), ExprKind::Not(inner))
                | (ExprKind::Not(inner), ExprKind::Name(name)) = (&a.kind, &b.kind)
                {
                    if let ExprKind::Name(negated) = &inner.kind {
                        self.bit_complement(expression.span, name, negated, is_and);
                    }
                }
                if same_simple_result(&a.kind, &b.kind) {
                    self.findings.push(Finding::new(
                        &EQ_OP,
                        expression.span,
                        "This Bit operation has the same operand on both sides.",
                    ));
                }
                for (outer, nested) in [(a, b), (b, a)] {
                    let (left, right) = match (&nested.kind, is_and) {
                        (ExprKind::And(left, right), true)
                        | (ExprKind::Xor(left, right), false) => (left, right),
                        _ => continue,
                    };
                    self.nested_bit_repetition(
                        expression.span,
                        SimpleResult::runtime(&outer.kind),
                        [
                            SimpleResult::runtime(&left.kind),
                            SimpleResult::runtime(&right.kind),
                        ],
                        is_and,
                    );
                }
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Call {
                callee,
                static_args,
                args,
            } => {
                let finding = self.resource_pattern(expression);
                self.findings.extend(finding);
                let observation = self.observation_pattern(expression, parent);
                self.findings.extend(observation);
                let mixed = self.mixed_phases(expression, parent);
                self.findings.extend(mixed);
                let nested = self.nested_gates(expression, parent);
                self.findings.extend(nested);
                if args.len() == 1
                    && self.standard_function(self.resolved_name(callee), "std::gate", "id")
                {
                    self.findings.push(Finding::new(
                        &rules::REDUNDANT_STANDARD_IDENTITY,
                        expression.span,
                        rules::REDUNDANT_STANDARD_IDENTITY.description,
                    ));
                }
                self.call(callee);
                for arg in static_args {
                    self.static_op(arg);
                }
                let unary = static_args.is_empty() && args.len() == 1;
                for arg in args {
                    let unit_argument = self.unit_argument(arg);
                    self.findings.extend(unit_argument);
                    self.expr_in_call(arg, unary.then(|| self.resolved_name(callee)));
                }
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let finding = self.conditional_bit_idiom(
                    expression.span,
                    condition,
                    then_branch,
                    else_branch,
                );
                self.findings.extend(finding);
                if let ExprKind::Bit(value) = condition.kind {
                    self.findings.push(Finding::new(
                        &LITERAL_IF_CONDITION,
                        condition.span,
                        if value {
                            "The literal condition selects the first branch."
                        } else {
                            "The literal condition selects the second branch."
                        },
                    ));
                }
                if matches!(condition.kind, ExprKind::Not(_)) {
                    self.findings.push(Finding::new(
                        &IF_NOT_ELSE,
                        expression.span,
                        "The conditional starts with a negated Bit.",
                    ));
                }
                if then_branch.statements.is_empty()
                    && else_branch.statements.is_empty()
                    && matches!((&then_branch.result.kind, &else_branch.result.kind),
                        (ExprKind::Bit(first), ExprKind::Bit(second)) if first != second)
                {
                    self.findings.push(Finding::new(
                        &NEEDLESS_BOOL,
                        expression.span,
                        "The conditional branches produce opposite literal Bits.",
                    ));
                }
                let then_result = SimpleResult::block(then_branch);
                let else_result = SimpleResult::block(else_branch);
                let same_result = then_result.is_some() && then_result == else_result;
                if same_result {
                    self.findings.push(Finding::new(
                        &IF_SAME_THEN_ELSE,
                        expression.span,
                        "The conditional branches return the same simple result.",
                    ));
                }
                if let ExprKind::Name(name) = &condition.kind {
                    if self
                        .active_binders
                        .get(name.text.as_str())
                        .is_some_and(BindingKind::is_value)
                    {
                        for (branch, result, established) in [
                            (then_branch, then_result, true),
                            (else_branch, else_result, false),
                        ] {
                            self.findings
                                .extend(repeated_bit_condition(name, branch, established));
                            if !same_result && result == Some(SimpleResult::Name(&name.text)) {
                                self.findings.push(Finding::new(
                                    &IF_KNOWN_BIT_BRANCH,
                                    branch.result.span,
                                    if established {
                                        "The selected branch establishes this Bit as 1."
                                    } else {
                                        "The selected branch establishes this Bit as 0."
                                    },
                                ));
                            }
                        }
                    }
                }
                self.expr(condition);
                self.block(then_branch);
                self.block(else_branch);
            }
            ExprKind::CoherentLift {
                binder,
                input,
                basis,
            } => {
                self.expr(input);
                self.scoped(|visitor| {
                    // A coherent basis body inherits static names only.
                    visitor.active_binders.retain(|&name, kind| {
                        if *kind == BindingKind::Static {
                            return true;
                        }
                        visitor.binding_undo.push((name, Some(*kind)));
                        false
                    });
                    visitor.pattern(binder);
                    visitor.basis(basis);
                });
            }
            ExprKind::Workspace(scope) => {
                self.expr(&scope.data);
                if let Some(dirty) = &scope.dirty {
                    self.expr(dirty);
                }
                self.name(&scope.logical);
                self.scoped(|visitor| {
                    visitor.binder(&scope.data_binder, BindingKind::Value);
                    visitor.binder(&scope.scratch_binder, BindingKind::Value);
                    visitor.block(&scope.body);
                });
            }
            ExprKind::WithComputed {
                source,
                function,
                static_args,
                binder,
                body,
            } => {
                self.expr(source);
                self.name(function);
                for argument in static_args {
                    self.static_op(argument);
                }
                self.scoped(|visitor| {
                    visitor.binder(binder, BindingKind::Value);
                    visitor.block(body);
                });
            }
            ExprKind::CertifiedComputed {
                source,
                function,
                static_args,
                logical,
                data_binder,
                ancilla_binder,
                body,
            } => {
                self.expr(source);
                self.name(function);
                for argument in static_args {
                    self.static_op(argument);
                }
                self.name(logical);
                self.scoped(|visitor| {
                    visitor.binder(data_binder, BindingKind::Value);
                    visitor.binder(ancilla_binder, BindingKind::Value);
                    visitor.block(body);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{UNUSED_STATIC_FOLD_INDEX, UNUSED_STATIC_LOCAL};
    use crate::snapshot::Files;

    #[test]
    fn frozen_sources_remain_bound_after_the_original_changes() {
        if std::env::var_os("QLEISLI_KERNEL").is_none_or(|path| path.is_empty()) {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let source = "use std::gate::x; unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
        std::fs::write(root.path().join("module.qli"), source).unwrap();
        std::fs::write(
            root.path().join("Qlirgo.toml"),
            "schema-version=2\n[qrate]\nedition=\"2026\"\n",
        )
        .unwrap();
        let input = adapter::CapturedCheckInput::capture(root.path()).unwrap();
        let frozen = input.sources();
        std::fs::write(root.path().join("module.qli"), "invalid source").unwrap();
        let report = analyze(
            frozen,
            input.configuration(),
            input.manifest_paths(),
            LintMode::Checked,
            false,
            None,
            ScopeReporting::Ignore,
        );
        assert_eq!(report.exit_code, 0);
        assert_eq!(report.envelope.diagnostics[0].id, "unused_import");
        assert_eq!(
            report.envelope.result.as_ref().unwrap()["source_id"],
            frozen.source_id()
        );
    }

    #[test]
    fn scalar_coordinates_count_crlf_once() {
        let source = "// 雪\r\n// é\r\n α constructor";
        assert_eq!(
            coordinates(source, source.find("constructor").unwrap()),
            (3, 4)
        );
    }

    #[test]
    fn a_frozen_empty_input_skips_the_compiler() {
        let source = FrozenSources::from_files(Files::new()).unwrap();
        let report = analyze(
            &source,
            &Files::new(),
            &BTreeMap::new(),
            LintMode::Checked,
            true,
            None,
            ScopeReporting::Ignore,
        );
        assert_eq!(report.exit_code, 0);
        let result = report.envelope.result.as_ref().unwrap();
        assert_eq!(result["source_count"], 0);
        assert_eq!(result["qleisli_check"]["status"], "not_run");
    }

    #[test]
    fn an_empty_input_with_invalid_explicit_configuration_is_not_a_source_check() {
        let source = FrozenSources::from_files(Files::new()).unwrap();
        let configuration = Files::from([(
            "Qlirgo.toml".to_owned(),
            b"schema-version=2\n[qrate]\nedition='2027'\n".to_vec(),
        )]);
        let report = analyze(
            &source,
            &configuration,
            &BTreeMap::new(),
            LintMode::Checked,
            false,
            None,
            ScopeReporting::Ignore,
        );
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.envelope.version, 1);
        assert!(report.envelope.result.is_none());
        assert_eq!(report.envelope.diagnostics.len(), 1);
        assert_eq!(report.envelope.diagnostics[0].category, "compiler");
        assert!(report.envelope.diagnostics[0].primary.is_none());
        assert!(report.envelope.diagnostics[0].message.contains("2027"));
    }

    // These parser/visitor tests check lexical coverage, not Qleisli acceptance.
    #[test]
    fn nominal_forms_visit_references_without_counting_member_labels() {
        let source = r#"struct Shape { pub member_only: FieldType, hidden_field: Bits<field_width> }
enum Local { VariantOnly, Other }
classical fn basis_value() -> Unit {
    match basis_input {
        BasisArm::Left => BasisRecord { member_only: basis_call(BasisValue::Only) }.member_only,
        BasisArm::Right => basis_fallback
    }
}
fn runtime_value() -> Unit {
    let record = RuntimeRecord { member_only: RuntimeValue::Only };
    match record.member_only {
        RuntimeArm::Left => { power(operation, 1)(runtime_input) },
        RuntimeArm::Right => { runtime_call(runtime_fallback) }
    }
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.module(&syntax);
        for name in "FieldType field_width basis_input BasisArm BasisRecord basis_call BasisValue basis_fallback RuntimeRecord RuntimeValue RuntimeArm operation runtime_input runtime_call runtime_fallback".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        for member in [
            "member_only",
            "hidden_field",
            "VariantOnly",
            "Other",
            "Left",
            "Right",
            "Only",
        ] {
            assert!(
                !visitor.names.contains(member),
                "member is not an import use: {member}"
            );
        }
        let findings: Vec<_> = visitor
            .findings
            .iter()
            .map(|finding| {
                (
                    finding.rule.id,
                    &source[finding.span.start..finding.span.end],
                )
            })
            .collect();
        assert_eq!(findings, [(REDUNDANT_REPEAT_ONE.id, "power(operation, 1)")]);
    }

    #[test]
    fn bit_index_and_scoped_forms_keep_possible_import_uses() {
        let source = r#"classical fn bit() -> Bit { basis_receiver[0] }
fn computed() -> Unit { with_computed(source, predicate[predicate_width]) { |flag| flag } }
fn certified() -> Unit {
    with_computed(source, equation[type(Bits<equation_width>)], logical) { |data, scratch| (data, scratch) }
}
fn workspace() -> Unit {
    let prepared = clean(workspace_input, clean_logical) { |state, work| clean_body(state, work) };
    dirty(prepared, incoming_scratch, dirty_logical) { |owner, auxiliary| dirty_body(owner, auxiliary) }
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.module(&syntax);
        for name in [
            "basis_receiver",
            "predicate_width",
            "equation_width",
            "workspace_input",
            "clean_logical",
            "clean_body",
            "incoming_scratch",
            "dirty_logical",
            "dirty_body",
        ] {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        assert!(visitor.findings.is_empty());
    }

    #[test]
    fn quantum_match_visits_both_inputs_all_labels_and_operations() {
        let source = r#"fn nominal() -> Unit {
    qmatch(select(selector_input), power(target_op, 1)(target_input)) {
        EnumOnly::Third => third,
        alias::Choice::First => other::first,
        EnumOnly::Second => second
    }
}
fn ordinals() -> Unit { qmatch(ordinal_selector, ordinal_target) { 3 => d, 0 => a, 2 => c, 1 => b } }
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.module(&syntax);
        for name in "select selector_input target_op target_input EnumOnly alias::Choice third other::first second ordinal_selector ordinal_target a b c d".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        for label in ["Third", "First", "Second", "0", "1", "2", "3"] {
            assert!(!visitor.names.contains(label));
        }
        assert_eq!(visitor.findings.len(), 1);
        assert_eq!(visitor.findings[0].rule.id, REDUNDANT_REPEAT_ONE.id);
        assert_eq!(
            &source[visitor.findings[0].span.start..visitor.findings[0].span.end],
            "power(target_op, 1)"
        );
    }

    #[test]
    fn current_declaration_forms_keep_possible_import_uses() {
        let source = r#"static fn size[const n: Nat]() -> Nat { dimension[n]() + offset - adjustment * factor }
classical fn label(q: Bit) -> Bit { flip(q) }
meaning reference_target: Bit = reference(reference_op);
meaning composition_target: Bit = compose(first, second);
meaning tensor_target: (Bit, Bit) = tensor(left, right);
meaning phase_target: Unit = phase_by(phase_body);
fn typed[const B: Basis, const U: Op<B -> Bits<width>, specification>, const n: Nat](q: Q<Bits<input_width>>) -> Q<Bits<output_width>> requires Applicable(U), Adjointable(U), Controllable(U), n >= threshold { q }
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        for decl in &syntax.decls {
            visitor.decl(decl);
        }
        for name in "n dimension offset adjustment factor flip reference_op first second left right phase_body B U width specification input_width output_width threshold".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        assert!(!visitor.names.contains("unused"));
        assert!(visitor.findings.is_empty());
    }

    #[test]
    fn current_operation_forms_keep_names_and_complete_constructor_spans() {
        let source = r#"// λ
fn expressions(q: Q<Bit>) -> Q<Bit> {
    static let local = dimension[extent]();
    let a = invoke[type(Bits<arity>), specialized[extent], then_op(first_op, second_op), tensor_op(left_op, right_op), conjugate_op(before_op, after_op), checked_op(implementation, specification), 1 + increment](q);
    let b = invoke[adjoint(adjoint(operation))](adjoint(single_operation)(a));
    let c = power(repeatable, 1)(b);
    let d = power(repeatable, 2^exponent)(c);
    let e = controlled(controlled(operation))(control, d);
    let f = visit[selector](excl e[index], ctrl other[begin..end]);
    if static check_limit > ceiling {
        for static i in floor..upper carry value = f { yield value }
    } else {
        qfor static j in floor..upper carry other_value = fallback { yield other_value }
    }
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.decl(&syntax.decls[0]);
        for name in "local dimension extent invoke arity specialized first_op second_op left_op right_op before_op after_op implementation specification increment operation single_operation repeatable exponent control visit selector index other begin end check_limit ceiling i j floor upper value other_value fallback".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        let findings: Vec<_> = visitor
            .findings
            .iter()
            .map(|finding| {
                (
                    finding.rule.id,
                    &source[finding.span.start..finding.span.end],
                )
            })
            .collect();
        assert_eq!(
            findings,
            [
                (DOUBLE_INVERSE.id, "adjoint(adjoint(operation))"),
                (REDUNDANT_REPEAT_ONE.id, "power(repeatable, 1)"),
                (UNUSED_STATIC_FOLD_INDEX.id, "i"),
                (UNUSED_STATIC_FOLD_INDEX.id, "j"),
                (UNUSED_STATIC_LOCAL.id, "local"),
            ]
        );
        // A natural expression or exponent is not evaluated by the literal-one lint.
        let nonliteral =
            "fn f(q: Q<Bit>) -> Q<Bit> { let a = power(op, 1 + 0)(q); power(op, 2^0)(a) }";
        let syntax = qleisli::frontend::parser::parse_module(nonliteral).unwrap();
        let mut visitor = Visitor::default();
        visitor.decl(&syntax.decls[0]);
        let [finding] = visitor.findings.as_slice() else {
            panic!("Expected only the literal arithmetic advisory");
        };
        assert_eq!(finding.rule.id, LITERAL_STATIC_ARITHMETIC.id);
        assert_eq!(&nonliteral[finding.span.start..finding.span.end], "1 + 0");
    }

    #[test]
    fn retained_diagnostic_syntax_is_traversed_without_becoming_accepted() {
        let source = r#"fn diagnostic() -> Unit {
    let mut shadow = first;
    shadow = replacement;
    let closure = |captured| { captured and external };
    ()
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.decl(&syntax.decls[0]);
        for name in "shadow first replacement closure captured external".split_whitespace() {
            assert!(visitor.names.contains(name), "missing lexical name: {name}");
        }
        assert!(visitor.findings.is_empty());
        // analyze still requires ordinary checker success before invoking this visitor.
    }
}
