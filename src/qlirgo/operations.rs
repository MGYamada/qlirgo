//! Execute typed requests through captured subjects and accepted effect plans.

use std::path::Path;

use qleisli::interchange::native::Kernel;
use serde_json::{Value, json};

use crate::qlidoc_engine::{HtmlInputs, OutputFormat, ReferenceInputs};
use crate::report::{Diagnostic, Report, ToolIdentity, tool_info};
use crate::snapshot::{Files, digest_files};
use crate::tools;

use super::environment::EffectiveStd;
use super::manifest;
use super::request::{QrateOperation, Request, SourceSelection};
use super::subject::CapturedSubject;
use super::{FORMAT, build, cli, doctor, error, project, version};

fn failed(command: &str, diagnostic: Diagnostic, result: Value) -> Report {
    let mut report = Report::fail(FORMAT, command, diagnostic, 1);
    report.envelope.result = Some(result);
    report
}

fn qrate_operation(
    operation: QrateOperation,
    manifest: Option<&Path>,
) -> Result<Report, Diagnostic> {
    qrate_operation_with_verifier(operation, manifest, None, ToolIdentity::verify)
}

#[cfg(unix)]
pub(super) fn qualified_operation(
    operation: QrateOperation,
    manifest: Option<&Path>,
    selection: super::graph::Selection<'_>,
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Report, Diagnostic> {
    qrate_operation_with_verifier(operation, manifest, Some(selection), |host| {
        host.verify()?;
        verify()
    })
}

fn qrate_operation_with_verifier(
    operation: QrateOperation,
    manifest: Option<&Path>,
    selection: Option<super::graph::Selection<'_>>,
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Result<Report, Diagnostic> {
    let qrate = manifest::capture_graph(manifest)?;
    let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    if matches!(operation, QrateOperation::Lock { .. })
        || (matches!(operation, QrateOperation::Check | QrateOperation::Trial)
            && (!qrate.manifest().dependencies.is_empty() || super::graph::has_lock(&qrate)?))
    {
        return super::graph::execute(qrate, operation, selection.as_ref(), &orchestrator, verify);
    }
    let qrate = qrate.single()?;
    let selected = selection.map(|s| Kernel::new(s.path, qleisli::edition::Edition::E2026));
    let kernel = selected.as_ref();
    if let QrateOperation::Build = operation {
        qrate.held_directory().editable_root()?;
    }
    let tool = orchestrator.to_value();
    if let QrateOperation::Test = operation {
        verify(&orchestrator)?;
        let mut diagnostic = error(
            "backend_unavailable",
            "qlirgo",
            "QLT execution is not implemented.",
        );
        diagnostic.suggestion =
            Some("For a single qrate without dependencies, run qleisli test <root> --qrate. For runnable Markdown examples, use qlirgo doc --test.".into());
        return Ok(failed(
            "test",
            diagnostic,
            json!({
                "input_id":qrate.input_id(),"source_count":qrate.sources().count(),"tool":tool,
                "backend":{"name":"QLT","status":"unavailable","reason":"not_implemented"}
            }),
        ));
    }
    let effective_std = EffectiveStd::capture(&tool)?;
    let configuration = qrate.source_configuration();
    let configuration_id = crate::adapter::configuration_id(&configuration);
    let subject = match qrate.check(&effective_std, &configuration, kernel) {
        Ok(subject) => subject,
        Err(diagnostic) if diagnostic.category != "compiler" || qrate.sources().count() == 0 => {
            return Err(diagnostic);
        }
        Err(diagnostic) => {
            verify(&orchestrator)?;
            return Ok(failed(
                operation.name(),
                qrate.remap(diagnostic),
                json!({
                    "input_id":qrate.input_id(),"source_count":qrate.sources().count(),"source_id":qrate.sources().source_id(),
                    "qleisli_check":{"status":"failed","reason":"compiler_error"},"tool":tool,
                    "effective_std":effective_std.value(),"source_configuration_id":configuration_id,"native_decisions":null
                }),
            ));
        }
    };
    let checked = subject.checked();
    let mut result = json!({
        "input_id":qrate.input_id(),"source_count":checked.source_count(),"source_id":qrate.sources().source_id(),
        "qleisli_check":checked.qleisli_check(),"tool":tool,
        "effective_std":subject.effective_std().value(),
        "source_configuration_id":checked.configuration_id(),"native_decisions":checked.native_summary()
    });
    if let QrateOperation::Build = operation {
        match build::publish(&subject, &tool, || verify(&orchestrator)) {
            Ok(path) => result["artifact_path"] = json!(path),
            Err(diagnostic) => {
                result["build"] = json!({"status":"failed","reason":diagnostic.id});
                return Ok(failed("build", diagnostic, result));
            }
        }
    } else {
        verify(&orchestrator)?;
    }
    Ok(Report::ok(FORMAT, operation.name(), result))
}

pub(super) fn execute(request: &Request) -> Result<Report, Diagnostic> {
    execute_with_lint_guard(request, || Ok(()))
}

/// Only the captured root determines whether lint requires native checking.
pub(super) fn execute_with_lint_guard(
    request: &Request,
    allow_native_lint: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Report, Diagnostic> {
    match request {
        Request::Help => Ok(Report::ok(FORMAT, "help", json!({"help":cli::HELP}))),
        Request::Version => Ok(Report::ok(
            FORMAT,
            "version",
            tool_info("qlirgo", crate::VERSION)?,
        )),
        Request::Doctor => doctor::inspect(),
        #[cfg(unix)]
        Request::QualificationTrial { .. } => Err(super::qualification::failure(
            "qualification-trial requires the qlirgo executable",
        )),
        Request::SetVersion {
            manifest,
            version,
            dry_run,
        } => version::set(manifest.as_deref(), version, *dry_run),
        Request::Scaffold { kind, path, name } => project::scaffold(*kind, path, name.as_deref()),
        Request::Metadata { manifest } => project::metadata(manifest.as_deref()),
        Request::Qrate {
            operation,
            manifest,
        } => qrate_operation(*operation, manifest.as_deref()),
        Request::Lint {
            review: Some(selection),
            input: SourceSelection::Qrate { manifest },
            lint_config,
            deny_warnings,
            ..
        } => {
            allow_native_lint()?;
            super::graph::review(
                manifest::capture_graph(manifest.as_deref())?,
                selection,
                lint_config.as_deref(),
                *deny_warnings,
            )
        }
        Request::Lint {
            review: _,
            input,
            executable,
            lint_config,
            scope_reporting,
            deny_warnings,
        } => {
            let subject = CapturedSubject::capture_for_lint(input)?;
            let configuration = subject.lint_configuration()?;
            let mode = subject.lint_mode(&configuration);
            if mode == crate::qlilint::LintMode::Checked {
                allow_native_lint()?;
            }
            let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
            let mut report = tools::lint(
                tools::LintInput {
                    sources: subject.sources(),
                    configuration: &configuration,
                    mode,
                },
                executable.as_deref(),
                lint_config.as_deref(),
                *scope_reporting,
                *deny_warnings,
                &orchestrator,
            )?;
            subject.remap_lint_manifests(&mut report, &configuration);
            // The parent records only the configuration it actually staged;
            // this does not attest the child executable's bundled library.
            if let Some(result) = report.envelope.result.as_mut() {
                result["source_configuration_id"] =
                    json!(crate::adapter::configuration_id(&configuration));
            }
            Ok(subject.bind_report(report, orchestrator.to_value()))
        }
        Request::Format {
            input,
            executable,
            style,
            config,
            overrides,
            check,
            backup,
        } => {
            let subject = CapturedSubject::capture(input)?;
            let original_root = subject.original_root();
            if !check {
                original_root.editable_root()?;
            }
            let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
            let settings = subject.format_configuration(config.as_deref(), overrides, *style)?;
            let plan = tools::prepare_format(
                subject.sources(),
                executable.as_deref(),
                tools::FormatterInvocation {
                    style: *style,
                    settings: &settings,
                    overrides,
                },
                *check,
                &orchestrator,
            )?;
            let report = plan.apply(original_root, *backup, || orchestrator.verify())?;
            Ok(subject.bind_report(report, orchestrator.to_value()))
        }
        Request::DocumentTest(selection) => super::doctest::execute(selection),
        Request::Document {
            manifest,
            executable,
            include_private,
            output_format,
            include_source,
            include_proofs,
        } => {
            let qrate = manifest::capture_document(manifest.as_deref(), *include_proofs)?;
            qrate.held_directory().editable_root()?;
            let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
            let format = output_format.unwrap_or_default();
            let (source_qlt, tests_qlt, markdown) = if format == OutputFormat::Markdown {
                (Files::new(), Files::new(), Files::new())
            } else {
                let (source, tests) = qrate.documentation_tests();
                (source, tests, qrate.documentation_markdown())
            };
            let reference = ReferenceInputs {
                html: HtmlInputs {
                    qlt: &source_qlt,
                    proofs: qrate.proofs(),
                    include_source: *include_source,
                },
                qrate_tests: &tests_qlt,
                markdown: &markdown,
                qrate_name: (format != OutputFormat::Markdown)
                    .then_some(qrate.manifest().qrate.name.as_str()),
                qrate_link_roots: (!markdown.is_empty()).then_some([
                    qrate.manifest().source.root.as_str(),
                    qrate.manifest().docs.root.as_str(),
                ]),
            };
            let address = if format == OutputFormat::Markdown {
                qrate.input_id().to_owned()
            } else {
                let documentation_id =
                    reference.identity(qrate.sources().source_id(), *include_private, format);
                digest_files(
                    "qlirgo.documentation.v1",
                    &Files::from([
                        ("qrate".into(), qrate.input_id().as_bytes().to_vec()),
                        ("reference".into(), documentation_id.into_bytes()),
                    ]),
                )
            };
            let plan = tools::prepare_document(
                qrate.sources(),
                executable.as_deref(),
                *include_private,
                *output_format,
                &reference,
                &orchestrator,
            )?;
            let relative = format!(
                "target/qlidoc/{}/{}/{}",
                address.trim_start_matches("sha256:"),
                plan.tool_digest().trim_start_matches("sha256:"),
                format.output_leaf(*include_private),
            );
            let mut report = plan.publish(
                qrate.held_directory(),
                Path::new(&relative),
                |report| {
                    super::subject::bind_tool_report(Some(&qrate), report, orchestrator.to_value())
                },
                || orchestrator.verify(),
            );
            if report.exit_code == 0
                && format == OutputFormat::Markdown
                && qrate.has_documentation_markdown()
            {
                report.envelope.diagnostics.push(Diagnostic {
                    severity: "warning".into(),
                    ..Diagnostic::error(
                        "doc_guides_omitted",
                        "qlirgo",
                        "Markdown output omits the qrate guides. Use --output-format=html or --output-format=both to render them.",
                    )
                });
            }
            Ok(report)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn check_and_build_revalidate_the_captured_host_before_acceptance() {
        if std::env::var_os("QLEISLI_KERNEL").is_none_or(|path| path.is_empty()) {
            return;
        }
        for source in ["", "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}"] {
            for operation in [QrateOperation::Check, QrateOperation::Build] {
                let root = tempfile::tempdir().unwrap();
                for directory in ["src", "tests", "docs"] {
                    fs::create_dir(root.path().join(directory)).unwrap();
                }
                let manifest = root.path().join("Qlirgo.toml");
                fs::write(&manifest, "schema-version=2\n[qrate]\nname=\"host\"\nversion=\"0.1.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n").unwrap();
                if !source.is_empty() {
                    fs::write(root.path().join("src/module.qli"), source).unwrap();
                }
                let mut rejected_identity = None;
                let rejected =
                    qrate_operation_with_verifier(operation, Some(&manifest), None, |host| {
                        rejected_identity = Some(host.to_value());
                        assert!(!root.path().join("target").exists());
                        Err(Diagnostic::error(
                            "tool_identity",
                            "tool",
                            "Injected host identity rejection.",
                        ))
                    });
                let diagnostic = match rejected {
                    Err(diagnostic) => diagnostic,
                    Ok(report) => {
                        assert_eq!(report.exit_code, 1);
                        assert!(
                            report.envelope.result.as_ref().unwrap()["artifact_path"].is_null()
                        );
                        report.envelope.diagnostics.into_iter().next().unwrap()
                    }
                };
                assert_eq!(diagnostic.id, "tool_identity");
                assert!(rejected_identity.is_some());
                assert!(!root.path().join("target").exists());

                let mut accepted_identity = None;
                let accepted =
                    qrate_operation_with_verifier(operation, Some(&manifest), None, |host| {
                        host.verify()?;
                        accepted_identity = Some(host.to_value());
                        Ok(())
                    })
                    .unwrap();
                assert_eq!(accepted.exit_code, 0);
                let result = accepted.envelope.result.unwrap();
                let identity = accepted_identity.unwrap();
                assert_eq!(result["tool"], identity);
                if let QrateOperation::Build = operation {
                    let path = result["artifact_path"].as_str().unwrap();
                    use sha2::{Digest, Sha256};
                    let bytes = fs::read(root.path().join(path).join("build-record.json")).unwrap();
                    assert!(path.ends_with(&format!("{:x}", Sha256::digest(&bytes))));
                    let record: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(record["tool"], identity);
                }
            }
        }
    }
}
