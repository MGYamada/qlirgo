//! Validate a formatter response completely before permitting source changes.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::qlifmt_engine::{self, FormatConfiguration, FormatMetadata, FormatStyle};
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{self, Files, FrozenSources, InputDirectory};

use super::response::{Step, Tool, redact, syntax_response, transport};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FormatResult {
    source_count: usize,
    source_id: String,
    qleisli_check: Step,
    tool: Tool,
    formatted_source_id: Option<String>,
    changed_files: Vec<String>,
    updated_files: Vec<String>,
    check: bool,
    diff: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format_config: Option<FormatMetadata>,
}

pub(crate) struct FormatterInvocation<'a> {
    pub style: Option<FormatStyle>,
    pub settings: &'a FormatConfiguration,
    pub overrides: &'a [String],
}

/// The candidate and its report are accepted together against these exact inputs.
pub(crate) struct FormatPlan<'a> {
    sources: &'a FrozenSources,
    candidate: Option<Files>,
    report: Report,
    check: bool,
}

pub(crate) fn prepare<'a>(
    sources: &'a FrozenSources,
    explicit: Option<&Path>,
    invocation: FormatterInvocation<'_>,
    check: bool,
    orchestrator: &ToolIdentity,
) -> Result<FormatPlan<'a>, Diagnostic> {
    // The child always writes to its disposable working copy.
    let FormatterInvocation {
        style,
        settings,
        overrides,
    } = invocation;
    let mut args: Vec<_> = style
        .map(|style| format!("--style={}", style.name()))
        .into_iter()
        .collect();
    args.extend(
        overrides
            .iter()
            .map(|setting| format!("--config-option={setting}")),
    );
    let configuration_stage = settings
        .file_bytes()
        .map(|bytes| snapshot::materialize(&Files::from([("qlifmt.toml".into(), bytes.to_vec())])))
        .transpose()?;
    if let Some(stage) = &configuration_stage {
        let path = stage.path().join("qlifmt.toml");
        let path = path
            .to_str()
            .ok_or_else(|| transport("Staged formatter configuration path must be UTF-8."))?;
        args.push(format!("--config={path}"));
    }
    let mut keys = vec![
        "source_count",
        "source_id",
        "qleisli_check",
        "tool",
        "formatted_source_id",
        "changed_files",
        "updated_files",
        "check",
        "diff",
    ];
    if style.is_some() {
        keys.push("style");
    }
    if settings.changed() {
        keys.push("format_config");
    }
    super::execute(
        "qlifmt",
        explicit,
        sources,
        super::Invocation::new(&args),
        orchestrator,
        |bytes, status, digest, stage| {
            let mut envelope = syntax_response::<FormatResult>(
                bytes, status, sources, "qlifmt", "fmt", digest, &keys,
            )?;
            redact(&mut envelope, &[stage]);
            if let Some(stage) = &configuration_stage {
                redact(&mut envelope, &[stage.path()]);
            }
            let result = envelope.result.as_mut().expect("validated result");
            if settings.changed() && result["format_config"] != settings.metadata() {
                return Err(transport(
                    "The formatter did not use the captured configuration.",
                ));
            }
            if result["check"] != false || result["diff"] != "" {
                return Err(transport(
                    "The formatter did not follow the requested write mode.",
                ));
            }
            if let Some(style) = style {
                if result["style"] != style.name() {
                    return Err(transport(
                        "The formatter did not report the requested style.",
                    ));
                }
            }
            for field in ["changed_files", "updated_files"] {
                let labels: Vec<_> = result[field]
                    .as_array()
                    .expect("typed array")
                    .iter()
                    .map(|value| value.as_str().expect("typed string"))
                    .collect();
                if labels.windows(2).any(|pair| pair[0] >= pair[1])
                    || labels
                        .iter()
                        .any(|label| !sources.files().contains_key(*label))
                {
                    return Err(transport(
                        "Formatter returned invalid or repeated source paths.",
                    ));
                }
            }
            result["check"] = json!(check);
            let candidate = if status != 0 {
                // Partial child writes belong only to its disposable working copy.
                result["changed_files"] = json!([]);
                result["updated_files"] = json!([]);
                result["formatted_source_id"] = Value::Null;
                None
            } else {
                let formatted = snapshot::collect_tree(stage, None)?;
                let mut diagnostics = Vec::new();
                let expected = settings
                    .candidates(sources.files(), &mut diagnostics)
                    .map_err(|_| {
                        transport("Cannot validate output for the requested formatter style.")
                    })?;
                if formatted != expected || envelope.diagnostics != diagnostics {
                    return Err(transport(
                        "Formatter output does not match the requested style.",
                    ));
                }
                let changed = qlifmt_engine::changed_files(sources.files(), &formatted);
                if result["formatted_source_id"]
                    != snapshot::digest_files("qleisli.source.v1", &formatted)
                    || result["changed_files"] != json!(changed)
                    || result["updated_files"] != json!(changed)
                {
                    return Err(transport(
                        "Formatter output differs from its reported source identity or changes.",
                    ));
                }
                result["updated_files"] = json!([]);
                Some(formatted)
            };
            Ok(FormatPlan {
                sources,
                candidate,
                check,
                report: Report {
                    envelope,
                    exit_code: status as u8,
                },
            })
        },
    )
}

impl FormatPlan<'_> {
    pub(crate) fn apply(
        mut self,
        original_root: &InputDirectory,
        backup: bool,
        verify: impl FnOnce() -> Result<(), Diagnostic>,
    ) -> Result<Report, Diagnostic> {
        let Some(formatted) = self.candidate else {
            return Ok(self.report);
        };
        let envelope = &mut self.report.envelope;
        let result = envelope.result.as_mut().expect("validated result");
        if self.check {
            result["diff"] = json!(qlifmt_engine::diff(self.sources.files(), &formatted));
            if !qlifmt_engine::changed_files(self.sources.files(), &formatted).is_empty() {
                envelope.outcome = "error".into();
                envelope.diagnostics.push(Diagnostic::error(
                    "formatting_required",
                    "qlirgo",
                    "Source files require formatting.",
                ));
            }
        } else if original_root.collect(Some("qli"))? != *self.sources.files() {
            envelope.outcome = "error".into();
            envelope.diagnostics.push(Diagnostic::error(
                "input_changed",
                "qlirgo",
                "Source inputs changed before formatting could be applied.",
            ));
        } else {
            match qlifmt_engine::apply_prepared(
                original_root,
                self.sources.files(),
                &formatted,
                None,
                backup,
                verify,
            ) {
                Ok(updated) => result["updated_files"] = json!(updated),
                Err(failure) => {
                    result["updated_files"] = json!(failure.updated_files);
                    envelope.outcome = "error".into();
                    envelope.diagnostics.push(failure.diagnostic);
                }
            }
        }
        self.report.exit_code = u8::from(envelope.outcome == "error");
        Ok(self.report)
    }
}

#[cfg(test)]
#[test]
fn rejected_effect_identity_leaves_managed_sources_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("main.qli");
    let source = "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    std::fs::write(&file, source).unwrap();
    let root = InputDirectory::open(directory.path()).unwrap();
    let sources = FrozenSources::capture(directory.path()).unwrap();
    let candidate = qlifmt_engine::format_files(sources.files()).unwrap();
    let response = FormatPlan {
        sources: &sources,
        candidate: Some(candidate),
        report: Report::ok("qlifmt.result", "fmt", json!({"updated_files": []})),
        check: false,
    }
    .apply(&root, false, || {
        Err(Diagnostic::error(
            "tool_identity",
            "tool",
            "Rejected executable identity.",
        ))
    })
    .unwrap();
    assert_eq!(response.exit_code, 1);
    assert_eq!(response.envelope.diagnostics[0].id, "tool_identity");
    assert_eq!(std::fs::read_to_string(file).unwrap(), source);
}
