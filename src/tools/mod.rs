//! One guarded boundary for selection, execution, and acceptance of auxiliaries.

use std::path::Path;

use serde_json::{Value, json};

use crate::qlilint::LintMode;
use crate::qlilint_engine::policy::{CapturedPolicy, POLICY_FILE, ScopeReporting};
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{Files, FrozenSources, materialize};

mod document;
mod executable;
mod format;
mod process;
mod response;
mod selection;

#[cfg(unix)]
pub(crate) use process::{ToolScope, check_interruption, install_cli_handlers};

pub(crate) use document::prepare as prepare_document;
pub(crate) use executable::SelectedExecutable;
pub(crate) use format::{FormatterInvocation, prepare as prepare_format};

struct Invocation<'a> {
    args: &'a [String],
    stdout_limit: usize,
}

impl<'a> Invocation<'a> {
    fn new(args: &'a [String]) -> Self {
        Self {
            args,
            stdout_limit: process::DEFAULT_STDOUT_LIMIT,
        }
    }
}

/// The callback must validate response identity, semantics, and all output bytes.
/// It returns an accepted report or effect plan while cleanup remains armed.
fn execute<T>(
    name: &str,
    explicit: Option<&Path>,
    sources: &FrozenSources,
    invocation: Invocation<'_>,
    orchestrator: &ToolIdentity,
    validate: impl FnOnce(&[u8], i32, &str, &Path) -> Result<T, Diagnostic>,
) -> Result<T, Diagnostic> {
    execute_with_configuration(
        name,
        explicit,
        sources,
        invocation,
        orchestrator,
        None,
        validate,
    )
}

fn execute_with_configuration<T>(
    name: &str,
    explicit: Option<&Path>,
    sources: &FrozenSources,
    invocation: Invocation<'_>,
    orchestrator: &ToolIdentity,
    configuration: Option<&Files>,
    validate: impl FnOnce(&[u8], i32, &str, &Path) -> Result<T, Diagnostic>,
) -> Result<T, Diagnostic> {
    #[cfg(unix)]
    let _scope = process::ToolScope::enter()?;
    let path = selection::find_tool(name, explicit)?;
    let tool = executable::SelectedExecutable::capture(&path)?;
    let stage = if let Some(configuration) = configuration {
        sources.stage_with_configuration(configuration)?
    } else {
        sources.stage()?
    };
    run_staged(tool, stage.root(), invocation, orchestrator, validate)
}

fn run_staged<T>(
    tool: executable::SelectedExecutable,
    stage: &Path,
    invocation: Invocation<'_>,
    orchestrator: &ToolIdentity,
    validate: impl FnOnce(&[u8], i32, &str, &Path) -> Result<T, Diagnostic>,
) -> Result<T, Diagnostic> {
    let mut command = tool.command()?;
    command
        .arg(stage)
        .arg("--format=json")
        .args(invocation.args);
    let output = process::bounded_output(&mut command, invocation.stdout_limit)?;
    tool.verify()?;
    let accepted = validate(&output.stdout, output.status, tool.digest(), stage)?;
    tool.verify()?;
    orchestrator.verify()?;
    #[cfg(unix)]
    process::check_interruption()?;
    output.accept();
    Ok(accepted)
}

pub(crate) fn inspect_version(
    name: &str,
    orchestrator: &ToolIdentity,
) -> Result<Value, Diagnostic> {
    let path = selection::find_tool(name, None)?;
    inspect_version_at(name, &path, None, orchestrator)
}

#[cfg(unix)]
pub(crate) fn inspect_qualified_version(
    name: &str,
    path: &Path,
    sha256: &str,
    orchestrator: &ToolIdentity,
) -> Result<Value, Diagnostic> {
    inspect_version_at(name, path, Some(sha256), orchestrator)
}

fn inspect_version_at(
    name: &str,
    path: &Path,
    sha256: Option<&str>,
    orchestrator: &ToolIdentity,
) -> Result<Value, Diagnostic> {
    #[cfg(unix)]
    let _scope = process::ToolScope::enter()?;
    let tool = SelectedExecutable::capture(path)?;
    if sha256.is_some_and(|expected| tool.digest() != expected) {
        return Err(crate::executable::identity_error(format!(
            "{} differs from the qualified executable",
            path.display()
        )));
    }
    let mut command = tool.command()?;
    command.args(["--version", "--format=json"]);
    let output = process::bounded_output(&mut command, 16 * 1024)?;
    tool.verify()?;
    let result = response::version_response(&output.stdout, output.status, name, tool.digest())
        .map_err(|mut diagnostic| {
            diagnostic.message = format!("Selected {}: {}", path.display(), diagnostic.message);
            diagnostic
        })?;
    orchestrator.verify()?;
    #[cfg(unix)]
    process::check_interruption()?;
    output.accept();
    Ok(result)
}

#[derive(Clone, Copy)]
pub(crate) struct LintInput<'a> {
    pub sources: &'a FrozenSources,
    pub configuration: &'a Files,
    pub mode: LintMode,
}

pub(crate) fn lint(
    input: LintInput<'_>,
    explicit: Option<&Path>,
    lint_config: Option<&Path>,
    scope_reporting: ScopeReporting,
    deny_warnings: bool,
    orchestrator: &ToolIdentity,
) -> Result<Report, Diagnostic> {
    let LintInput {
        sources,
        configuration,
        mode,
    } = input;
    let policy = lint_config.map(CapturedPolicy::capture).transpose()?;
    // Configuration failures on empty inputs precede source checking. Reject
    // them here without asking a child for an impossible count-zero failed
    // checking result under the unchanged qlilint schema.
    if sources.count() == 0 {
        crate::adapter::check(sources, configuration)?;
    }
    // The child sees the captured configuration, including captured absence.
    let mut args = vec!["--no-inherited-manifests".into()];
    if mode == LintMode::SyntaxOnly {
        args.push("--syntax-only".into());
    }
    if deny_warnings {
        args.push("--deny-warnings".into());
    }
    let staged_policy = policy
        .as_ref()
        .map(|policy| materialize(policy.files()))
        .transpose()?;
    if let Some(stage) = &staged_policy {
        let file = stage.path().join(POLICY_FILE);
        let path = file.to_str().ok_or_else(|| {
            Diagnostic::error(
                "transport",
                "tool",
                "Staged lint settings path is not UTF-8.",
            )
        })?;
        args.push(format!("--lint-config={path}"));
    }
    execute_with_configuration(
        "qlilint",
        explicit,
        sources,
        Invocation::new(&args),
        orchestrator,
        Some(configuration),
        |bytes, status, digest, _stage| {
            let mut envelope = response::lint_response(
                bytes,
                status,
                input,
                digest,
                deny_warnings,
                policy.as_ref(),
            )?;
            let mut scope_denied = false;
            if let Some(result) = envelope.result.as_mut() {
                let compiler_failed = envelope
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.category == "compiler");
                if let Some(policy) = policy.as_ref().filter(|_| !compiler_failed) {
                    if let Some(diagnostic) =
                        scope_reporting.record(policy.policy(), sources, result)?
                    {
                        scope_denied = true;
                        envelope.diagnostics.push(diagnostic);
                    }
                }
                let denied_lints = envelope.diagnostics.iter().any(|diagnostic| {
                    diagnostic.category == "lint" && diagnostic.severity == "error"
                });
                let (lint_status, lint_reason) = if compiler_failed {
                    ("not_run", json!("compiler_error"))
                } else if denied_lints {
                    ("failed", json!("denied_lints"))
                } else if status != 0 {
                    ("failed", json!("denied_warnings"))
                } else if scope_denied {
                    ("failed", json!("unmatched_scopes"))
                } else if sources.count() == 0 {
                    ("not_run", json!("no_sources"))
                } else {
                    ("passed", Value::Null)
                };
                result["steps"] = json!([
                    {"name":"snapshot","status":"passed","reason":null},
                    {"name":"qleisli","status":result["qleisli_check"]["status"],"reason":result["qleisli_check"]["reason"]},
                    {"name":"lint","status":lint_status,"reason":lint_reason}
                ]);
            }
            if scope_denied {
                envelope.outcome = "error".into();
            }
            Ok(Report {
                envelope,
                exit_code: if scope_denied { 1 } else { status as u8 },
            })
        },
    )
}

#[cfg(test)]
mod configuration_tests {
    use super::*;

    #[test]
    fn invalid_empty_configuration_fails_before_child_selection() {
        let sources = FrozenSources::from_files(Files::new()).unwrap();
        let configuration = Files::from([(
            "Qlirgo.toml".to_owned(),
            b"schema-version=2\n[qrate]\nedition='2027'\n".to_vec(),
        )]);
        let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION).unwrap();
        let diagnostic = lint(
            LintInput {
                sources: &sources,
                configuration: &configuration,
                mode: LintMode::Checked,
            },
            Some(Path::new("/nonexistent/qlilint-not-selected")),
            None,
            ScopeReporting::Ignore,
            false,
            &orchestrator,
        )
        .err()
        .unwrap();
        assert_eq!(diagnostic.category, "compiler");
        assert_eq!(diagnostic.id, "project");
        assert!(diagnostic.message.contains("2027"));
        assert!(diagnostic.primary.is_none());
    }
}
