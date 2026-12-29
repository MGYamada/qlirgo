//! Validate closed child-tool responses against frozen sources and tool identities.

use crate::support::syntax::parse_module;
use qleisli::frontend::ast::Span;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

use super::LintInput;
use crate::qlilint::LintMode;
use crate::qlilint_engine::policy::{CapturedPolicy, Policy};
use crate::report::{Diagnostic, Envelope, SourcePositions};
use crate::snapshot::{Files, FrozenSources};
use crate::{PROFILE, QLEISLI_VERSION, VERSION};

pub(super) const ENVELOPE_FIELDS: &[&str] = &[
    "format",
    "version",
    "command",
    "outcome",
    "diagnostics",
    "result",
];
pub(super) const DIAGNOSTIC_FIELDS: &[&str] = &[
    "id",
    "category",
    "severity",
    "primary",
    "message",
    "suggestion",
];

// Typed decoding rejects repeated fields and invalid types. Raw-object checks
// also require explicit nullable fields, which serde otherwise permits missing.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Response<R> {
    format: String,
    version: u32,
    command: String,
    outcome: String,
    diagnostics: Vec<Diagnostic>,
    result: R,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    status: String,
    reason: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tool {
    name: String,
    version: String,
    executable_sha256: String,
    qleisli_version: String,
    profile: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionTool {
    tool: Tool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum VersionResult {
    Direct(Tool),
    Wrapped(VersionTool),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LintResult {
    source_count: usize,
    source_id: String,
    qleisli_check: Step,
    tool: Tool,
    lint_config_id: Option<String>,
    skipped_rules: Option<Vec<String>>,
}

pub(super) fn closed_object(value: &Value, fields: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == fields.len() && fields.iter().all(|field| object.contains_key(*field))
    })
}

pub(super) fn tool_matches(tool: &Value, name: &str, digest: &str) -> bool {
    closed_object(
        tool,
        &[
            "name",
            "version",
            "executable_sha256",
            "qleisli_version",
            "profile",
        ],
    ) && tool["name"] == name
        && tool["version"] == VERSION
        && tool["qleisli_version"] == QLEISLI_VERSION
        && tool["profile"] == PROFILE
        && tool["executable_sha256"] == digest
}

pub(super) fn version_response(
    bytes: &[u8],
    status: i32,
    name: &str,
    digest: &str,
) -> Result<Value, Diagnostic> {
    if status != 0 {
        return Err(transport(
            "Selected tool did not run its version command successfully.",
        ));
    }
    let incompatible_shape = || {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|_| transport("Selected tool returned an invalid version report."))?;
        let result = &value["result"];
        let version = result["tool"]["version"]
            .as_str()
            .or_else(|| result["version"].as_str());
        let observed = version.map_or_else(String::new, |version| {
            let preview: String = version.chars().take(128).collect();
            format!(" Observed product version {preview:?}.")
        });
        Ok(Diagnostic::error(
            "tool_incompatible",
            "tool",
            format!("Selected tool returned an incompatible version report.{observed}"),
        ))
    };
    let Ok(report) = serde_json::from_slice::<Response<VersionResult>>(bytes) else {
        return Err(incompatible_shape()?);
    };
    let identity = match (name, report.result) {
        ("qlidoc", VersionResult::Direct(tool))
        | ("qlilint" | "qlifmt", VersionResult::Wrapped(VersionTool { tool })) => tool,
        _ => return Err(incompatible_shape()?),
    };
    let tool = serde_json::to_value(identity)
        .map_err(|_| transport("Selected tool version could not be decoded."))?;
    if report.format != format!("{name}.result")
        || report.version != 1
        || report.command != "version"
        || report.outcome != "ok"
        || !report.diagnostics.is_empty()
        || !tool_matches(&tool, name, digest)
    {
        return Err(Diagnostic::error(
            "tool_incompatible",
            "tool",
            format!(
                "Incompatible tool. Expected product {VERSION}, Qleisli {QLEISLI_VERSION}, profile {PROFILE} and executable identity {digest}; observed product {}, Qleisli {}, profile {} and identity {}.",
                tool["version"],
                tool["qleisli_version"],
                tool["profile"],
                tool["executable_sha256"],
            ),
        ));
    }
    Ok(tool)
}

fn lint_step_valid(step: &Value, mode: LintMode, count: usize, compiler_failed: bool) -> bool {
    if count == 0 || mode == LintMode::SyntaxOnly {
        return *step == crate::support::source::syntax_step(count)
            && (count != 0 || !compiler_failed);
    }
    closed_object(step, &["status", "reason"])
        && if compiler_failed {
            step["status"] == "failed" && step["reason"] == "compiler_error"
        } else {
            step["status"] == "passed" && step["reason"].is_null()
        }
}

pub(super) fn transport(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("invalid_tool_response", "tool", message)
}

fn bundled_sources() -> Option<&'static Files> {
    static BUNDLED: std::sync::OnceLock<Option<Files>> = std::sync::OnceLock::new();
    BUNDLED
        .get_or_init(|| {
            let bundle = qleisli::frontend::project::bundled_std().ok()?;
            let mut files = Files::new();
            for (name, source) in bundle.modules() {
                let suffix = name.strip_prefix("std::")?;
                let relative = format!("{}.qli", suffix.replace("::", "/"));
                if crate::snapshot::portable_relative(Path::new(&relative)).ok()? != relative {
                    return None;
                }
                if files
                    .insert(format!("std://{relative}"), source.as_bytes().to_vec())
                    .is_some()
                {
                    return None;
                }
            }
            Some(files)
        })
        .as_ref()
}

pub(super) fn location_valid(location: &Value, sources: &FrozenSources, compiler: bool) -> bool {
    location_valid_for(location, sources, compiler, None)
}

fn location_valid_for(
    location: &Value,
    sources: &FrozenSources,
    compiler: bool,
    configuration: Option<&Files>,
) -> bool {
    indexed_location_valid(
        location,
        sources,
        compiler,
        configuration,
        &mut BTreeMap::new(),
    )
}

fn indexed_location_valid<'a>(
    location: &'a Value,
    sources: &'a FrozenSources,
    compiler: bool,
    configuration: Option<&'a Files>,
    positions: &mut BTreeMap<(bool, &'a str), SourcePositions<'a>>,
) -> bool {
    if location.is_null() {
        return compiler;
    }
    if !closed_object(location, &["path", "start", "end", "line", "column"]) {
        return false;
    }
    let Some(path) = location["path"].as_str() else {
        return false;
    };
    let Some(start) = location["start"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
    else {
        return false;
    };
    let Some(end) = location["end"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
    else {
        return false;
    };
    let Some(line) = location["line"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
    else {
        return false;
    };
    let Some(column) = location["column"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
    else {
        return false;
    };
    if start > end || line == 0 || column == 0 {
        return false;
    }
    let key = (compiler, path);
    if let std::collections::btree_map::Entry::Vacant(entry) = positions.entry(key) {
        let bytes = if compiler && path.starts_with("std://") {
            bundled_sources().and_then(|sources| sources.get(path))
        } else if compiler && crate::support::manifest::is_manifest(Path::new(path)) {
            configuration.and_then(|files| files.get(path))
        } else {
            sources.files().get(path)
        };
        let Some(bytes) = bytes else {
            return false;
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return false;
        };
        entry.insert(SourcePositions::new(text));
    }
    let index = &positions[&key];
    let text = index.source();
    if end > text.len() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return false;
    }
    let (expected_line, expected_column) = index.coordinates(start);
    line == expected_line && column == expected_column
}

pub(super) fn lint_response(
    bytes: &[u8],
    status: i32,
    input: LintInput<'_>,
    digest: &str,
    deny: bool,
    configured: Option<&CapturedPolicy>,
) -> Result<Envelope, Diagnostic> {
    let LintInput {
        sources,
        configuration,
        mode,
    } = input;
    let _: Response<Option<LintResult>> = serde_json::from_slice(bytes).map_err(|_| {
        transport("qlilint returned repeated fields, unsupported fields or invalid field types.")
    })?;
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| transport("qlilint did not emit a complete JSON response."))?;
    if !closed_object(&value, ENVELOPE_FIELDS)
        || value["format"] != "qlilint.result"
        || value["version"] != 1
        || value["command"] != "lint"
        || !["ok", "error"].contains(&value["outcome"].as_str().unwrap_or(""))
    {
        return Err(transport(
            "qlilint returned an unsupported or malformed envelope.",
        ));
    }
    let Some(diagnostics) = value["diagnostics"].as_array() else {
        return Err(transport("qlilint diagnostics must be an array."));
    };
    let defaults = Policy::default();
    let policy = configured.map(CapturedPolicy::policy).unwrap_or(&defaults);
    let mut modules = BTreeMap::new();
    let mut positions = BTreeMap::new();
    let mut compiler_failed = false;
    let mut lint_errors = false;
    let mut warnings = false;
    for diagnostic in diagnostics {
        if !closed_object(diagnostic, DIAGNOSTIC_FIELDS)
            || !diagnostic["message"].is_string()
            || !(diagnostic["suggestion"].is_null() || diagnostic["suggestion"].is_string())
        {
            return Err(transport("qlilint returned a malformed diagnostic."));
        }
        let category = diagnostic["category"].as_str().unwrap_or("");
        let id = diagnostic["id"].as_str().unwrap_or("");
        let severity = diagnostic["severity"].as_str().unwrap_or("");
        let primary = &diagnostic["primary"];
        if !indexed_location_valid(
            primary,
            sources,
            category == "compiler",
            Some(configuration),
            &mut positions,
        ) {
            return Err(transport(
                "qlilint diagnostic locations do not match the captured source bytes.",
            ));
        }
        if category == "lint" {
            let rule = crate::rules::find(id)
                .ok_or_else(|| transport("qlilint returned an unknown lint rule."))?;
            if mode == LintMode::SyntaxOnly && rule.requires_check() {
                return Err(transport(
                    "qlilint reported a checked rule during syntax-only lint.",
                ));
            }
            let path = primary["path"].as_str().expect("validated path");
            let span = Span::new(
                primary["start"].as_u64().expect("validated start") as usize,
                primary["end"].as_u64().expect("validated end") as usize,
            );
            if policy.uses_function_scopes(path) && !modules.contains_key(path) {
                let source = std::str::from_utf8(&sources.files()[path])
                    .map_err(|_| transport("qlilint returned a finding in non-UTF-8 input."))?;
                let ast = parse_module(source)
                    .map_err(|_| transport("qlilint returned a finding in unparsable input."))?;
                modules.insert(path, ast);
            }
            if policy.level(rule, path, span, modules.get(path)).severity() != Some(severity) {
                return Err(transport(
                    "qlilint returned a severity outside the selected lint policy.",
                ));
            }
            lint_errors |= severity == "error";
            warnings |= severity == "warning";
        } else if category != "compiler"
            || (mode == LintMode::SyntaxOnly && !matches!(id, "project" | "parse" | "limit"))
            || ![
                "project",
                "parse",
                "unknown_name",
                "recursive_call",
                "type_mismatch",
                "arity",
                "ownership",
                "effect",
                "invalid_entry",
                "unsupported",
                "limit",
                "invalid_ir",
                "capability",
                "contract",
            ]
            .contains(&id)
            || severity != "error"
        {
            return Err(transport(
                "qlilint returned an unexpected diagnostic category.",
            ));
        } else {
            compiler_failed = true;
        }
    }
    let result = &value["result"];
    if result.is_null() {
        return Err(transport(
            "qlilint omitted the captured source and tool identity binding.",
        ));
    }
    let mut fields = vec!["source_count", "source_id", "qleisli_check", "tool"];
    if mode == LintMode::SyntaxOnly && sources.count() != 0 && !compiler_failed {
        fields.push("skipped_rules");
        if result["skipped_rules"] != serde_json::json!(policy.skipped_rules()) {
            return Err(transport(
                "qlilint returned inconsistent syntax-only rule coverage.",
            ));
        }
    }
    if let Some(configured) = configured {
        fields.push("lint_config_id");
        if result["lint_config_id"] != configured.id() {
            return Err(transport(
                "qlilint returned an unrelated lint configuration identity.",
            ));
        }
    }
    if !closed_object(result, &fields)
        || result["source_count"].as_u64() != Some(sources.count() as u64)
        || result["source_id"] != sources.source_id()
        || !lint_step_valid(
            &result["qleisli_check"],
            mode,
            sources.count(),
            compiler_failed,
        )
    {
        return Err(transport(
            "qlilint results are not bound to the captured sources.",
        ));
    }
    let tool = &result["tool"];
    if !tool_matches(tool, "qlilint", digest) {
        return Err(transport(
            "qlilint tool identity or profile is incompatible.",
        ));
    }
    let failed = compiler_failed || lint_errors || deny && warnings;
    if value["outcome"] != if failed { "error" } else { "ok" }
        || status != i32::from(failed)
        || (compiler_failed && (lint_errors || warnings))
    {
        return Err(transport(
            "qlilint exit status, outcome and diagnostics are inconsistent.",
        ));
    }
    serde_json::from_value(value)
        .map_err(|_| transport("qlilint returned malformed typed diagnostics."))
}

pub(super) fn redact(envelope: &mut Envelope, paths: &[&Path]) {
    for diagnostic in &mut envelope.diagnostics {
        for path in paths {
            let prefix = path.to_string_lossy();
            diagnostic.message = diagnostic.message.replace(prefix.as_ref(), "<private>");
            if let Some(suggestion) = diagnostic.suggestion.as_mut() {
                *suggestion = suggestion
                    .replace(prefix.as_ref(), "<private>")
                    .into_boxed_str();
            }
        }
    }
}

pub(super) fn valid_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

pub(super) fn syntax_response<R: DeserializeOwned + Serialize>(
    bytes: &[u8],
    status: i32,
    sources: &FrozenSources,
    name: &str,
    command: &str,
    digest: &str,
    fields: &[&str],
) -> Result<Envelope, Diagnostic> {
    // The typed pass also rejects duplicate keys throughout the closed schema.
    let typed: Response<R> = serde_json::from_slice(bytes).map_err(|_| {
        transport("Source tool returned repeated fields, unsupported fields or invalid types.")
    })?;
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| transport("Source tool returned incomplete JSON."))?;
    let _typed_shape = serde_json::to_value(typed)
        .map_err(|_| transport("Invalid typed source-tool response."))?;
    if !closed_object(&value, ENVELOPE_FIELDS)
        || value["format"] != format!("{name}.result")
        || value["version"] != 1
        || value["command"] != command
    {
        return Err(transport("Source tool returned an incompatible envelope."));
    }
    let result = &value["result"];
    if !closed_object(result, fields)
        || result["source_count"].as_u64() != Some(sources.count() as u64)
        || result["source_id"] != sources.source_id()
        || result["qleisli_check"] != crate::support::source::syntax_step(sources.count())
    {
        return Err(transport(
            "Source tool did not bind its result to the captured inputs and syntax-only processing.",
        ));
    }
    let tool = &result["tool"];
    if !tool_matches(tool, name, digest) {
        return Err(transport(
            "Source tool identity or profile is incompatible.",
        ));
    }
    let diagnostics = value["diagnostics"]
        .as_array()
        .ok_or_else(|| transport("Invalid source-tool diagnostics."))?;
    let mut has_error = false;
    for diagnostic in diagnostics {
        let transform_warning = name == "qlifmt"
            && fields.contains(&"format_config")
            && diagnostic["severity"] == "warning"
            && diagnostic["id"] == "format_transform_skipped"
            && diagnostic["category"] == "qlifmt"
            && diagnostic["primary"].is_null();
        let document_warning = status == 0
            && name == "qlidoc"
            && fields.contains(&"documentation_input_id")
            && diagnostic["severity"] == "warning"
            && matches!(
                diagnostic["id"].as_str(),
                Some("doc_link_rejected" | "doc_example_annotation")
            )
            && diagnostic["category"] == "qlidoc"
            && diagnostic["primary"].is_null();
        has_error |= diagnostic["severity"] == "error";
        if !closed_object(diagnostic, DIAGNOSTIC_FIELDS)
            || (!transform_warning
                && !document_warning
                && (diagnostic["severity"] != "error"
                    || !["qlirgo", "compiler", "tool"]
                        .contains(&diagnostic["category"].as_str().unwrap_or(""))))
            || diagnostic["id"].as_str().is_none_or(str::is_empty)
            || !diagnostic["primary"].is_null()
                && !location_valid(&diagnostic["primary"], sources, false)
        {
            return Err(transport(
                "Source-tool diagnostics do not match the original source bytes.",
            ));
        }
    }
    if !(status == 0 && value["outcome"] == "ok" && !has_error
        || status == 1 && value["outcome"] == "error" && has_error)
    {
        return Err(transport(
            "Source-tool exit code, outcome and diagnostics are inconsistent.",
        ));
    }
    let mut envelope: Envelope =
        serde_json::from_value(value).map_err(|_| transport("Invalid source-tool envelope."))?;
    envelope.format = "qlirgo.result".into();
    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;

    #[test]
    fn configured_lint_checks_severity_scope_and_policy_identity() {
        let text = "fn exempt(b:Bit)->Bit{not not b}\nfn reported(b:Bit)->Bit{not not b}";
        let sources =
            FrozenSources::from_files(Files::from([("rules.qli".into(), text.as_bytes().into())]))
                .unwrap();
        let path = tempfile::tempdir().unwrap();
        let config = path.path().join("rules.json");
        std::fs::write(
            &config,
            br#"{
            "version": 1,
            "settings": [{"kind":"rule","id":"double_negation","level":"deny"}],
            "scopes": [{"module":"rules.qli","function":"exempt","reason":"demonstration",
                        "settings":[{"kind":"group","id":"complexity","level":"allow"}]}]
        }"#,
        )
        .unwrap();
        let policy = CapturedPolicy::capture(&config).unwrap();
        let diagnostic = |start: usize, line: usize| {
            let column = text.lines().nth(line - 1).unwrap().find("not").unwrap() + 1;
            json!({
                "id":"double_negation", "category":"lint", "severity":"error",
                "primary":{"path":"rules.qli","start":start,"end":start + 9,"line":line,"column":column},
                "message":"advice", "suggestion":null
            })
        };
        let mut response = json!({
            "format":"qlilint.result","version":1,"command":"lint","outcome":"error",
            "diagnostics":[diagnostic(text.rfind("not not").unwrap(), 2)],
            "result":{"source_count":1,"source_id":sources.source_id(),
                      "lint_config_id":policy.id(),"qleisli_check":{"status":"passed","reason":null},
                      "tool":{"name":"qlilint","version":VERSION,"executable_sha256":"digest",
                              "qleisli_version":QLEISLI_VERSION,"profile":PROFILE}}
        });
        let parse = |value: &Value, configured| {
            lint_response(
                &serde_json::to_vec(value).unwrap(),
                1,
                LintInput {
                    sources: &sources,
                    configuration: &Files::new(),
                    mode: LintMode::Checked,
                },
                "digest",
                false,
                configured,
            )
        };
        assert!(parse(&response, Some(&policy)).is_ok());
        assert!(parse(&response, None).is_err());
        response["result"]["lint_config_id"] = json!("sha256:stale");
        assert!(parse(&response, Some(&policy)).is_err());
        response["result"]["lint_config_id"] = json!(policy.id());
        response["diagnostics"][0]["severity"] = json!("warning");
        assert!(parse(&response, Some(&policy)).is_err());
        response["diagnostics"][0] = diagnostic(text.find("not not").unwrap(), 1);
        assert!(parse(&response, Some(&policy)).is_err());
    }

    #[test]
    fn lint_responses_must_match_the_requested_checking_mode() {
        let sources = FrozenSources::from_files(Files::from([(
            "lib.qli".into(),
            b"fn call() -> Bit { @lib::api::bit() }".to_vec(),
        )]))
        .unwrap();
        let configuration = Files::new();
        let accepts = |mode, step: Value| {
            let response = json!({
                "format":"qlilint.result", "version":1, "command":"lint",
                "outcome":"ok", "diagnostics":[],
                "result":{"source_count":1, "source_id":sources.source_id(),
                    "skipped_rules":[], "qleisli_check":step,
                    "tool":{"name":"qlilint","version":VERSION,"executable_sha256":"digest",
                        "qleisli_version":QLEISLI_VERSION,"profile":PROFILE}}
            });
            lint_response(
                &serde_json::to_vec(&response).unwrap(),
                0,
                LintInput {
                    sources: &sources,
                    configuration: &configuration,
                    mode,
                },
                "digest",
                false,
                None,
            )
            .is_ok()
        };
        let syntax = crate::support::source::syntax_step(1);
        assert!(accepts(LintMode::SyntaxOnly, syntax.clone()));
        assert!(!accepts(LintMode::Checked, syntax));
        assert!(!accepts(
            LintMode::SyntaxOnly,
            json!({"status":"passed","reason":null})
        ));
        assert!(!accepts(
            LintMode::SyntaxOnly,
            crate::support::source::syntax_step(0)
        ));
    }

    #[test]
    fn failed_compiler_steps_cannot_carry_lint_warnings() {
        let sources = FrozenSources::from_files(BTreeMap::from([(
            "module.qli".into(),
            b"unitary fn identity(q:Q<Bit>)->Q<Bit>{q}".to_vec(),
        )]))
        .unwrap();
        let configuration = Files::new();
        let input = LintInput {
            sources: &sources,
            configuration: &configuration,
            mode: LintMode::Checked,
        };
        let warning = json!({"id":"unused_import","category":"lint","severity":"warning", "primary":{"path":"module.qli","start":0,"end":1,"line":1,"column":1},"message":"advice","suggestion":null});
        let compiler = json!({"id":"type_mismatch","category":"compiler","severity":"error","primary":null,"message":"rejected","suggestion":null});
        let mut response = json!({"format":"qlilint.result","version":1,"command":"lint","outcome":"error","diagnostics":[warning],
            "result":{"source_count":1,"source_id":sources.source_id(),"qleisli_check":{"status":"failed","reason":"compiler_error"},
            "tool":{"name":"qlilint","version":VERSION,"executable_sha256":"digest","qleisli_version":QLEISLI_VERSION,"profile":PROFILE}}});
        assert!(
            lint_response(
                &serde_json::to_vec(&response).unwrap(),
                1,
                input,
                "digest",
                true,
                None,
            )
            .is_err()
        );
        response["diagnostics"] = json!([compiler.clone(), warning]);
        assert!(
            lint_response(
                &serde_json::to_vec(&response).unwrap(),
                1,
                input,
                "digest",
                true,
                None,
            )
            .is_err()
        );
        response["diagnostics"] = json!([compiler]);
        assert!(
            lint_response(
                &serde_json::to_vec(&response).unwrap(),
                1,
                input,
                "digest",
                true,
                None,
            )
            .is_ok()
        );
        for legacy in ["qlinty.result", "qlippy.result"] {
            let mut old = response.clone();
            old["format"] = json!(legacy);
            let bytes = serde_json::to_vec(&old).unwrap();
            assert!(lint_response(&bytes, 1, input, "digest", true, None).is_err());
        }
        for reason in [Value::Null, json!("other"), json!("no_sources"), json!(42)] {
            response["result"]["qleisli_check"]["reason"] = reason;
            assert!(
                lint_response(
                    &serde_json::to_vec(&response).unwrap(),
                    1,
                    input,
                    "digest",
                    true,
                    None,
                )
                .is_err()
            );
        }
        response["result"]["qleisli_check"]["reason"] = json!("compiler_error");
        let repeated = serde_json::to_string(&response)
            .unwrap()
            .replace("\"version\":1", "\"version\":1,\"version\":1");
        assert!(lint_response(repeated.as_bytes(), 1, input, "digest", true, None).is_err());
        response["result"] = Value::Null;
        assert!(
            lint_response(
                &serde_json::to_vec(&response).unwrap(),
                1,
                input,
                "digest",
                true,
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn only_compiler_locations_in_the_frozen_configuration_are_accepted() {
        let sources = FrozenSources::from_files(Files::new()).unwrap();
        let config = Files::from([(
            "nested/Qlirgo.toml".into(),
            b"schema-version=2\n[qrate\n".to_vec(),
        )]);
        let mut location =
            json!({"path":"nested/Qlirgo.toml","start":23,"end":24,"line":2,"column":7});
        assert!(location_valid_for(&location, &sources, true, Some(&config)));
        assert!(!location_valid_for(
            &location,
            &sources,
            false,
            Some(&config)
        ));
        assert!(!location_valid_for(&location, &sources, true, None));
        location["column"] = json!(8);
        assert!(!location_valid_for(
            &location,
            &sources,
            true,
            Some(&config)
        ));
        location["column"] = json!(7);
        location["path"] = json!("Qlirgo.toml");
        assert!(!location_valid_for(
            &location,
            &sources,
            true,
            Some(&config)
        ));
    }

    #[test]
    fn bundled_locations_are_bound_to_actual_linked_source_bytes() {
        let sources = FrozenSources::from_files(Files::new()).unwrap();
        let bundle = qleisli::frontend::project::bundled_std().unwrap();
        let (_, text) = bundle
            .modules()
            .find(|(name, _)| *name == "std::gate")
            .unwrap();
        let end = text.chars().next().unwrap().len_utf8();
        let valid = json!({"path":"std://gate.qli","start":0,"end":end,"line":1,"column":1});
        assert!(location_valid(&valid, &sources, true));
        let mut invalid = valid.clone();
        invalid["end"] = json!(usize::MAX);
        assert!(!location_valid(&invalid, &sources, true));
        let mut invalid = valid.clone();
        invalid["line"] = json!(2);
        assert!(!location_valid(&invalid, &sources, true));
        let mut invalid = valid.clone();
        invalid["path"] = json!("std://missing.qli");
        assert!(!location_valid(&invalid, &sources, true));
        let mut stale = valid;
        stale["path"] = json!("std://arithmetic.qli");
        assert!(!location_valid(&stale, &sources, true));
    }
}
