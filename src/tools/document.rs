//! Accept a complete documentation candidate before publishing its captured bytes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::qlidoc_engine::{self, OutputFormat, ReferenceInputs};
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{self, Files, FrozenSources, InputDirectory};

use super::Invocation;
use super::process::DEFAULT_STDOUT_LIMIT;
use super::response::{Step, Tool, redact, syntax_response, transport, valid_digest};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DocResult {
    source_count: usize,
    source_id: String,
    qleisli_check: Step,
    tool: Tool,
    document_private_items: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_format: Option<OutputFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    documentation_input_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    include_source: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    include_proofs: Option<bool>,
    artifact_path: Option<String>,
    files: Vec<OutputFile>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OutputFile {
    path: String,
    sha256: String,
}

pub(crate) struct DocumentPlan {
    report: Report,
    files: Option<Files>,
    tool_digest: String,
}

fn stdout_limit(
    sources: &FrozenSources,
    format: OutputFormat,
    reference: &ReferenceInputs<'_>,
) -> usize {
    // Each format generates one inventory row per captured source. Allow 128
    // bytes per row for the path prefix, extension, digest and JSON framing.
    let module_rows: usize = sources
        .files()
        .keys()
        .map(|path| {
            serde_json::to_string(path)
                .expect("serializable path")
                .len()
                + 128
        })
        .sum();
    let formats = if format == OutputFormat::Both { 2 } else { 1 };
    // Reserve space for the envelope, diagnostics and fixed index and asset rows.
    let extra_rows = reference
        .html
        .qlt
        .keys()
        .chain(reference.qrate_tests.keys())
        .chain(reference.markdown.keys())
        .chain(reference.html.proofs.into_iter().flat_map(Files::keys))
        .map(|path| {
            serde_json::to_string(path)
                .expect("serializable path")
                .len()
                + 128
        })
        .sum::<usize>();
    let listing_rows = if reference.html.include_source {
        module_rows + extra_rows
    } else {
        0
    };
    DEFAULT_STDOUT_LIMIT.max(64 * 1024 + formats * module_rows + extra_rows + listing_rows)
}

fn stage_reference_root(
    files: Option<&Files>,
    option: &str,
    args: &mut Vec<String>,
) -> Result<Option<(tempfile::TempDir, PathBuf)>, Diagnostic> {
    files
        .map(|files| {
            let directory = snapshot::materialize(files)?;
            let path = std::fs::canonicalize(directory.path())
                .map_err(|_| transport("Cannot resolve staged documentation inputs."))?;
            let label = path
                .to_str()
                .ok_or_else(|| transport("Staged documentation input path must be UTF-8."))?;
            args.push(format!("{option}={label}"));
            Ok((directory, path))
        })
        .transpose()
}

pub(crate) fn prepare(
    sources: &FrozenSources,
    explicit: Option<&Path>,
    include_private: bool,
    output_format: Option<OutputFormat>,
    reference: &ReferenceInputs<'_>,
    orchestrator: &ToolIdentity,
) -> Result<DocumentPlan, Diagnostic> {
    let stage_parent = tempfile::Builder::new()
        .prefix("qlirgo-doc-")
        .tempdir()
        .map_err(|error| {
            Diagnostic::error(
                "doc_output",
                "qlirgo",
                format!("Cannot stage documentation: {error}"),
            )
        })?;
    let stage = std::fs::canonicalize(stage_parent.path())
        .map_err(|error| {
            Diagnostic::error(
                "doc_output",
                "qlirgo",
                format!("Cannot resolve document stage: {error}"),
            )
        })?
        .join("document");
    let mut args = vec![format!("--output={}", stage.display())];
    if include_private {
        args.push("--document-private-items".into());
    }
    let mut fields = vec![
        "source_count",
        "source_id",
        "qleisli_check",
        "tool",
        "document_private_items",
        "artifact_path",
        "files",
    ];
    if let Some(format) = output_format {
        args.push(format!("--output-format={}", format.name()));
        fields.push("output_format");
    }
    let format = output_format.unwrap_or_default();
    let html = &reference.html;
    let documentation_id = (format != OutputFormat::Markdown)
        .then(|| reference.identity(sources.source_id(), include_private, format));
    if documentation_id.is_some() {
        fields.extend(["documentation_input_id", "include_source", "include_proofs"]);
        if let Some(name) = reference.qrate_name {
            args.push(format!("--qrate-name={name}"));
        }
        if let Some(roots) = reference.qrate_link_roots {
            args.push(format!("--qrate-link-roots={}", json!(roots)));
        }
    }
    if html.include_source {
        args.push("--include-source".into());
    }
    let proof_stage = stage_reference_root(html.proofs, "--proofs", &mut args)?;
    let test_stage = stage_reference_root(
        (!reference.qrate_tests.is_empty()).then_some(reference.qrate_tests),
        "--qrate-tests",
        &mut args,
    )?;
    let docs_stage = stage_reference_root(
        (!reference.markdown.is_empty()).then_some(reference.markdown),
        "--qrate-docs",
        &mut args,
    )?;
    let tool = super::executable::SelectedExecutable::capture(&super::selection::find_tool(
        "qlidoc", explicit,
    )?)?;
    let mut stage_files = sources.files().clone();
    stage_files.extend(html.qlt.clone());
    let source_directory = snapshot::materialize(&stage_files)?;
    let source_root = std::fs::canonicalize(source_directory.path())
        .map_err(|_| transport("Cannot resolve staged documentation sources."))?;
    super::run_staged(
        tool,
        &source_root,
        Invocation {
            args: &args,
            stdout_limit: stdout_limit(sources, format, reference),
        },
        orchestrator,
        |bytes, status, digest, source_stage| {
            let mut envelope = syntax_response::<DocResult>(
                bytes, status, sources, "qlidoc", "doc", digest, &fields,
            )?;
            let mut staged_paths = vec![
                source_stage,
                stage_parent.path(),
                stage.parent().expect("stage parent"),
            ];
            for (_, path) in [
                proof_stage.as_ref(),
                test_stage.as_ref(),
                docs_stage.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                staged_paths.push(path);
            }
            let result = envelope.result.as_mut().expect("validated result");
            if result["document_private_items"] != include_private {
                return Err(transport(
                    "The document tool used different visibility options.",
                ));
            }
            if result["output_format"] != json!(output_format) {
                return Err(transport(
                    "The document tool used a different output format.",
                ));
            }
            if let Some(id) = &documentation_id {
                if result["documentation_input_id"] != *id
                    || result["include_source"] != html.include_source
                    || result["include_proofs"] != html.proofs.is_some()
                {
                    return Err(transport(
                        "The document tool used different reference inputs or settings.",
                    ));
                }
            }
            let inventory = result["files"].as_array().expect("typed file inventory");
            let mut previous: Option<&str> = None;
            for file in inventory {
                let label = file["path"].as_str().expect("typed path");
                if snapshot::portable_relative(Path::new(label))
                    .ok()
                    .as_deref()
                    != Some(label)
                    || previous.is_some_and(|previous| previous >= label)
                    || !valid_digest(file["sha256"].as_str().expect("typed digest"))
                {
                    return Err(transport(
                        "Document tool returned unsafe paths, repeated files or invalid digests.",
                    ));
                }
                previous = Some(label);
            }
            let files = if status != 0 {
                result["artifact_path"] = Value::Null;
                result["files"] = json!([]);
                None
            } else {
                let reported = result["artifact_path"]
                    .as_str()
                    .ok_or_else(|| transport("Document tool omitted its artifact path."))?;
                if std::fs::canonicalize(reported).ok() != std::fs::canonicalize(&stage).ok()
                    || !stage.is_dir()
                {
                    return Err(transport(
                        "Document tool wrote to an unexpected artifact path.",
                    ));
                }
                let expected = reference
                    .render(sources.files(), include_private, format)
                    .map_err(|_| transport("Document tool reported success for invalid syntax."))?;
                if envelope.diagnostics != expected.diagnostics {
                    return Err(transport(
                        "Document diagnostics differ from the captured source documentation.",
                    ));
                }
                let expected = expected.files;
                let directories: BTreeSet<_> = expected
                    .keys()
                    .flat_map(|label| {
                        Path::new(label)
                            .ancestors()
                            .skip(1)
                            .filter(|parent| !parent.as_os_str().is_empty())
                            .map(Path::to_path_buf)
                    })
                    .collect();
                // Generated documentation is bounded by known renderer output sizes.
                if !crate::publication::artifacts_match(&stage, &expected, &directories)
                    .map_err(|_| transport("Cannot validate generated document artifacts."))?
                {
                    return Err(transport(
                        "Document artifacts differ from the captured source documentation.",
                    ));
                }
                let manifest: Vec<_> = expected.iter().map(|(path, bytes)| {
                json!({"path":path, "sha256":format!("sha256:{:x}", Sha256::digest(bytes))})
            }).collect();
                if result["files"] != json!(manifest) {
                    return Err(transport(
                        "Document tool returned incorrect artifact identities.",
                    ));
                }
                Some(expected)
            };
            redact(&mut envelope, &staged_paths);
            Ok(DocumentPlan {
                report: Report {
                    envelope,
                    exit_code: status as u8,
                },
                files,
                tool_digest: digest.into(),
            })
        },
    )
}

impl DocumentPlan {
    pub(crate) fn tool_digest(&self) -> &str {
        &self.tool_digest
    }

    pub(crate) fn publish(
        mut self,
        root: &InputDirectory,
        output: &Path,
        bind: impl FnOnce(Report) -> Report,
        verify: impl FnOnce() -> Result<(), Diagnostic>,
    ) -> Report {
        self.report = bind(self.report);
        if let Some(files) = self.files {
            let envelope = &mut self.report.envelope;
            envelope.result.as_mut().expect("validated result")["artifact_path"] =
                json!(output.to_string_lossy());
            if let Err(diagnostic) = qlidoc_engine::validate_generation_report(envelope)
                .and_then(|()| verify())
                .and_then(|()| qlidoc_engine::publish_at(root, output, &files))
            {
                envelope.result.as_mut().expect("validated result")["artifact_path"] = Value::Null;
                envelope.outcome = "error".into();
                envelope.diagnostics.push(diagnostic);
                self.report.exit_code = 1;
            }
        }
        self.report
    }
}

#[cfg(test)]
#[test]
fn rejected_effect_identity_leaves_managed_output_unpublished() {
    let directory = tempfile::tempdir().unwrap();
    let root = InputDirectory::open(directory.path()).unwrap();
    let response = DocumentPlan {
        report: Report::ok("qlidoc.result", "doc", json!({"artifact_path": null})),
        files: Some(qlidoc_engine::render_files(&Files::new(), false).unwrap()),
        tool_digest: String::new(),
    }
    .publish(
        &root,
        Path::new("target/qlidoc"),
        |report| report,
        || {
            Err(Diagnostic::error(
                "tool_identity",
                "tool",
                "Rejected executable identity.",
            ))
        },
    );
    assert_eq!(response.exit_code, 1);
    assert_eq!(response.envelope.diagnostics[0].id, "tool_identity");
    assert!(response.envelope.result.unwrap()["artifact_path"].is_null());
    assert!(!directory.path().join("target").exists());
}

#[cfg(test)]
#[test]
fn deployment_budget_counts_parent_binding_and_final_newline_before_publication() {
    let directory = tempfile::tempdir().unwrap();
    let root = InputDirectory::open(directory.path()).unwrap();
    let report = Report::ok(
        "qlidoc.result",
        "doc",
        json!({
            "artifact_path": null, "output_format": "html", "files": [], "input_id": ""
        }),
    );
    let response = DocumentPlan {
        report,
        files: Some(Files::new()),
        tool_digest: String::new(),
    }
    .publish(
        &root,
        Path::new("target/qlidoc"),
        |mut report| {
            report.envelope.format = "qlirgo.result".into();
            report.envelope.version = 2;
            report.envelope.result.as_mut().unwrap()["artifact_path"] = json!("target/qlidoc");
            let remaining =
                snapshot::FILE_BYTES as usize - serde_json::to_vec(&report.envelope).unwrap().len();
            report.envelope.result.as_mut().unwrap()["input_id"] = json!("x".repeat(remaining));
            report
        },
        || panic!("an oversized result must fail before publication"),
    );
    assert_eq!(response.exit_code, 1);
    assert_eq!(response.envelope.diagnostics[0].id, "limit");
    assert!(response.envelope.result.unwrap()["artifact_path"].is_null());
    assert!(!directory.path().join("target").exists());
}
