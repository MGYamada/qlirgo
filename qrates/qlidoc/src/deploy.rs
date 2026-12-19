//! Prepare a captured HTML site for the explicit GitHub Pages workflow.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::support::report::{Diagnostic, Report, ToolIdentity, path_argument};
use super::support::snapshot::{
    DIRECTORY_DEPTH, FILE_BYTES, Files, SCANNED_ENTRY_COUNT, TOTAL_BYTES, digest_files,
    read_regular,
};
use super::{FORMAT, OutputFormat, VERSION, display_path, publish, reject_input_overlap};

const TARGET: &str = "github-pages";
const COMMAND: &str = "deploy";

struct Request {
    site: PathBuf,
    report: PathBuf,
    output: PathBuf,
}

impl Request {
    fn parse(args: &[OsString]) -> Result<Self, String> {
        let mut site = None;
        let mut output = None;
        let mut report = None;
        let mut target = false;
        let mut remaining = args.iter();
        let first = remaining.next().ok_or("Select the deploy command.")?;
        let mut json_mode = first == "--format=json";
        if json_mode && remaining.next().is_none_or(|arg| arg != COMMAND) {
            return Err("Invalid deployment arguments before deploy.".into());
        }
        while let Some(arg) = remaining.next() {
            let arg = arg.to_str().ok_or("Arguments must be UTF-8.")?;
            match arg.split('=').next().unwrap_or_default() {
                "--format" if arg == "--format=json" && !json_mode => json_mode = true,
                "--target" if arg == "--target=github-pages" && !target => target = true,
                "--report" if report.is_none() => {
                    report = Some(path_argument("--report", arg, &mut remaining)?);
                }
                "--output" if output.is_none() => {
                    output = Some(path_argument("--output", arg, &mut remaining)?);
                }
                _ if !arg.is_empty() && !arg.starts_with('-') && site.is_none() => {
                    site = Some(PathBuf::from(arg));
                }
                _ => return Err(format!("Invalid or repeated deployment argument {arg:?}.")),
            }
        }
        if !target {
            return Err("Select --target=github-pages to prepare a deployment. Use ./deploy to select a source path named deploy.".into());
        }
        Ok(Self {
            site: site.ok_or("Select the generated HTML site directory.")?,
            report: report.ok_or("Supply --report=PATH from successful HTML generation.")?,
            output: output.ok_or("Supply --output=PATH for the Pages artifact.")?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Generation {
    format: String,
    version: u32,
    command: String,
    outcome: String,
    diagnostics: Vec<Diagnostic>,
    result: GeneratedSite,
}

#[derive(Deserialize)]
struct GeneratedSite {
    output_format: OutputFormat,
    artifact_path: String,
    documentation_input_id: String,
    files: Vec<GeneratedFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GeneratedFile {
    path: String,
    sha256: String,
}

fn invalid_site(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("deploy_site", "tool", message)
}

/// Apply the deployment capture limits before a generated HTML site is published.
pub(super) fn validate_generated(files: &Files) -> Result<(), Diagnostic> {
    let mut bytes = 0;
    let mut entries = BTreeSet::new();
    for (label, file) in files {
        let size = file.len();
        if size as u64 > FILE_BYTES {
            return Err(Diagnostic::error(
                "limit",
                "tool",
                format!(
                    "Generated page {label:?} is {size} bytes and exceeds the {FILE_BYTES}-byte deployment file limit."
                ),
            ));
        }
        bytes += size;
        if bytes > TOTAL_BYTES {
            return Err(Diagnostic::error(
                "limit",
                "tool",
                format!(
                    "Generated site totals {bytes} bytes through {label:?} and exceeds the {TOTAL_BYTES}-byte deployment limit."
                ),
            ));
        }
        let path = Path::new(label);
        if path.components().count() > DIRECTORY_DEPTH + 1 {
            return Err(Diagnostic::error(
                "limit",
                "tool",
                format!(
                    "Generated page {label:?} exceeds the {DIRECTORY_DEPTH}-directory deployment depth limit."
                ),
            ));
        }
        for entry in path
            .ancestors()
            .take_while(|path| !path.as_os_str().is_empty())
        {
            entries.insert(entry);
        }
        if entries.len() > SCANNED_ENTRY_COUNT {
            return Err(Diagnostic::error(
                "limit",
                "tool",
                format!(
                    "Generated site exceeds the {SCANNED_ENTRY_COUNT}-entry deployment limit at {label:?}."
                ),
            ));
        }
    }
    Ok(())
}

pub(super) fn run(
    args: &[OsString],
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Report {
    let request = match Request::parse(args) {
        Ok(request) => request,
        Err(message) => return Report::fail(FORMAT, COMMAND, super::usage_error(message), 2),
    };
    match prepare(request, verify) {
        Ok(result) => Report::ok(FORMAT, COMMAND, result),
        Err(error) => Report::fail(FORMAT, COMMAND, error, 1),
    }
}

fn prepare(
    request: Request,
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Result<serde_json::Value, Diagnostic> {
    super::support::snapshot::require_editable_path(&super::resolved_output(&request.output)?)?;
    reject_input_overlap(&request.site, &request.output)?;
    reject_input_overlap(&request.report, &request.output)?;
    let report_bytes = read_regular(&request.report)?;
    let generation: Generation = serde_json::from_slice(&report_bytes).map_err(|error| {
        invalid_site(format!("Invalid documentation generation report: {error}"))
    })?;
    if !matches!(
        (generation.format.as_str(), generation.version),
        ("qlidoc.result", 1) | ("qlirgo.result", 2)
    ) || generation.command != "doc"
        || generation.outcome != "ok"
        || generation
            .diagnostics
            .iter()
            .any(|item| item.severity == "error")
        || generation.result.output_format != OutputFormat::Html
        || generation.result.artifact_path.is_empty()
    {
        return Err(invalid_site(
            "Use the report of a successful --output-format=html run.",
        ));
    }
    let input_id = &generation.result.documentation_input_id;
    if !input_id.strip_prefix("sha256:").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }) {
        return Err(invalid_site(
            "The report lacks a valid documentation input identity.",
        ));
    }
    let files = super::support::snapshot::collect_tree(&request.site, None)?;
    for path in [
        "index.html",
        "search.html",
        "assets/qlidoc.css",
        "assets/qlidoc.js",
    ] {
        if files.get(path).is_none_or(Vec::is_empty) {
            return Err(invalid_site(format!(
                "Missing or empty generated file {path:?}."
            )));
        }
    }
    if files.len() != generation.result.files.len() {
        return Err(invalid_site(
            "The site inventory differs from the generation report.",
        ));
    }
    for ((path, bytes), expected) in files.iter().zip(&generation.result.files) {
        if path != &expected.path || expected.sha256 != sha256(bytes) {
            return Err(invalid_site(format!(
                "Generated site file {path:?} differs from the report."
            )));
        }
        if path.split('/').any(|component| component.starts_with('.')) {
            return Err(invalid_site(format!(
                "The GitHub Pages upload excludes hidden artifact paths such as {path:?}."
            )));
        }
        if !matches!(path.as_str(), "assets/qlidoc.css" | "assets/qlidoc.js")
            && Path::new(path)
                .extension()
                .is_none_or(|extension| extension != "html")
        {
            return Err(invalid_site(format!(
                "Unexpected Pages artifact file {path:?}."
            )));
        }
    }
    let tool = ToolIdentity::capture("qlidoc", VERSION)?;
    let artifact_path = display_path(&request.output)?;
    verify(&tool)?;
    publish(&request.output, &files)?;
    Ok(json!({
        "target": TARGET,
        "deployment_status": "prepared",
        "artifact_path": artifact_path,
        "site_id": digest_files("qlidoc.pages-site.v1", &files),
        "file_count": files.len(),
        "documentation_input_id": input_id,
        "generation_report_sha256": sha256(&report_bytes),
        "tool": tool.to_value(),
    }))
}

fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}
