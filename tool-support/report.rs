//! Versioned diagnostic transport; human text never acts as acceptance evidence.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub primary: Option<Box<Location>>,
    pub message: String,
    pub suggestion: Option<Box<str>>,
}

impl Diagnostic {
    pub fn error(
        id: impl Into<String>,
        category: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            category: category.into(),
            severity: "error".into(),
            primary: None,
            message: message.into(),
            suggestion: None,
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.id, self.message)
    }
}

impl std::error::Error for Diagnostic {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub format: String,
    pub version: u32,
    pub command: String,
    pub outcome: String,
    pub diagnostics: Vec<Diagnostic>,
    pub result: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub envelope: Envelope,
    pub exit_code: u8,
}

impl Report {
    pub fn ok(format: &str, command: &str, result: Value) -> Self {
        Self {
            envelope: Envelope {
                format: format.into(),
                version: 1,
                command: command.into(),
                outcome: "ok".into(),
                diagnostics: Vec::new(),
                result: Some(result),
            },
            exit_code: 0,
        }
    }

    pub fn fail(format: &str, command: &str, diagnostic: Diagnostic, exit_code: u8) -> Self {
        Self {
            envelope: Envelope {
                format: format.into(),
                version: 1,
                command: command.into(),
                outcome: "error".into(),
                diagnostics: vec![diagnostic],
                result: None,
            },
            exit_code,
        }
    }
}

pub fn json_requested(args: &[OsString]) -> bool {
    args.iter().any(|arg| arg == "--format=json")
}

/// Read equality or space-separated path options, rejecting option-shaped values.
pub fn path_argument(
    option: &str,
    argument: &str,
    remaining: &mut std::slice::Iter<'_, OsString>,
) -> Result<PathBuf, String> {
    let value = if argument == option {
        remaining
            .next()
            .and_then(|value| value.to_str())
            .filter(|value| !value.starts_with('-'))
    } else {
        argument
            .strip_prefix(option)
            .and_then(|value| value.strip_prefix('='))
    };
    match value.filter(|value| !value.is_empty()) {
        Some(value) => Ok(PathBuf::from(value)),
        None => Err(format!(
            "{option} requires a nonempty UTF-8 path. Use {option}=PATH or {option} PATH."
        )),
    }
}

/// A captured running-image identity. Revalidate it before accepting tool effects.
#[derive(Serialize)]
pub struct ToolIdentity {
    name: String,
    version: &'static str,
    executable_sha256: String,
    qleisli_version: &'static str,
    profile: &'static str,
}

impl ToolIdentity {
    pub fn capture(name: &str, version: &'static str) -> Result<Self, Diagnostic> {
        Ok(Self {
            name: name.into(),
            version,
            executable_sha256: crate::support::executable::running_digest()?,
            qleisli_version: crate::support::QLEISLI_VERSION,
            profile: crate::support::PROFILE,
        })
    }

    pub fn verify(&self) -> Result<(), Diagnostic> {
        if crate::support::executable::running_digest()? != self.executable_sha256 {
            return Err(crate::support::executable::identity_error(
                "Running executable identity changed during the operation.",
            ));
        }
        Ok(())
    }

    pub fn to_value(&self) -> Value {
        json!(self)
    }
}

/// Bind metadata to the executable actually running, not to a path or timestamp.
pub fn tool_info(name: &str, version: &'static str) -> Result<Value, Diagnostic> {
    Ok(ToolIdentity::capture(name, version)?.to_value())
}

/// Reuse for batches of locations in one UTF-8 source. Both line and
/// scalar-column lookup remain logarithmic even on a single long line.
pub struct SourcePositions<'a> {
    source: &'a str,
    lines: Vec<usize>,
    continuations: Vec<usize>,
}

impl<'a> SourcePositions<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut lines = vec![0];
        let mut continuations = Vec::new();
        for (index, &byte) in source.as_bytes().iter().enumerate() {
            match byte {
                b'\r' => lines.push(index + 1),
                b'\n' if index > 0 && source.as_bytes()[index - 1] == b'\r' => {
                    *lines.last_mut().unwrap() = index + 1;
                }
                b'\n' => lines.push(index + 1),
                0x80..=0xbf => continuations.push(index),
                _ => {}
            }
        }
        Self {
            source,
            lines,
            continuations,
        }
    }

    pub fn source(&self) -> &'a str {
        self.source
    }

    pub fn coordinates(&self, offset: usize) -> (usize, usize) {
        if !self.source.is_char_boundary(offset) {
            return (1, 1);
        }
        let line = self.lines.partition_point(|&start| start <= offset);
        if offset > 0
            && self.source.as_bytes()[offset - 1] == b'\r'
            && self.source.as_bytes().get(offset) == Some(&b'\n')
        {
            return (line + 1, 1);
        }
        let start = self.lines[line - 1];
        let before = |n| self.continuations.partition_point(|&i| i < n);
        (line, offset - start - (before(offset) - before(start)) + 1)
    }
}

#[test]
fn indexed_positions_match_single_locations() {
    for source in ["", "a\r\nλ🙂\nb\rc", "\r\r\n\n\r", "ø\n\nβ\t"] {
        let index = SourcePositions::new(source);
        for offset in 0..=source.len() + 1 {
            assert_eq!(
                index.coordinates(offset),
                coordinates(source, offset),
                "{source:?} at {offset}"
            );
        }
    }
}

pub fn coordinates(source: &str, offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;
    let mut previous_cr = false;
    for ch in source.get(..offset).unwrap_or("").chars() {
        match ch {
            '\r' => {
                line += 1;
                column = 1;
            }
            '\n' => {
                if !previous_cr {
                    line += 1;
                }
                column = 1;
            }
            _ => column += 1,
        }
        previous_cr = ch == '\r';
    }
    (line, column)
}

pub fn emit(report: Report, json_mode: bool) -> ExitCode {
    emit_with_color(report, json_mode, false)
}

pub fn emit_with_color(report: Report, json_mode: bool, color: bool) -> ExitCode {
    let result = if json_mode {
        let mut output = io::stdout().lock();
        serde_json::to_writer(&mut output, &report.envelope)
            .map_err(io::Error::other)
            .and_then(|()| output.write_all(b"\n"))
    } else {
        emit_human(&report, color)
    };
    match result {
        Ok(()) => ExitCode::from(report.exit_code),
        Err(error) => {
            eprintln!("Could not write result: {error}");
            ExitCode::FAILURE
        }
    }
}

// Diagnostics can include path components and decoded JSON field names.
// Escape control characters only at the terminal boundary, keeping original
// strings in structured results and for parent/child validation.
struct TerminalText<'a> {
    text: &'a str,
    diff_body: bool,
}

impl<'a> TerminalText<'a> {
    fn field(text: &'a str) -> Self {
        Self {
            text,
            diff_body: false,
        }
    }
}

fn escape_terminal(c: char, allow_tab: bool) -> bool {
    let bidi = c == '\u{061C}'
        || c == '\u{200E}'
        || c == '\u{200F}'
        || ('\u{202A}'..='\u{202E}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c);
    bidi || (c.is_control() && !(allow_tab && c == '\t'))
}

impl std::fmt::Display for TerminalText<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut rest = self.text;
        while let Some(offset) = rest.find(|c| escape_terminal(c, self.diff_body)) {
            f.write_str(&rest[..offset])?;
            let control = rest[offset..].chars().next().unwrap();
            write!(f, "{}", control.escape_debug())?;
            rest = &rest[offset + control.len_utf8()..];
        }
        f.write_str(rest)
    }
}

fn diagnostic_text(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '\n' {
            result.push('\n');
            result.push_str("    ");
        } else if escape_terminal(c, true) {
            result.extend(c.escape_debug());
        } else {
            result.push(c);
        }
    }
    result
}

pub fn emit_diagnostics(diagnostics: &[Diagnostic]) -> io::Result<()> {
    let mut errors = io::stderr().lock();
    for diagnostic in diagnostics {
        if let Some(location) = &diagnostic.primary {
            write!(
                errors,
                "{}:{}:{}: ",
                TerminalText::field(&location.path),
                location.line,
                location.column
            )?;
        }
        writeln!(
            errors,
            "{}[{}]: {}",
            TerminalText::field(&diagnostic.severity),
            TerminalText::field(&diagnostic.id),
            diagnostic_text(&diagnostic.message)
        )?;
        if let Some(suggestion) = &diagnostic.suggestion {
            writeln!(errors, "  suggestion: {}", diagnostic_text(suggestion))?;
        }
    }
    Ok(())
}

/// Display validated differences in list mode, including a failed formatting check.
pub(crate) fn changed_file_list(report: &Report) -> Option<String> {
    if report.exit_code != 0
        && report
            .envelope
            .diagnostics
            .iter()
            .any(|item| item.severity == "error" && item.id != "formatting_required")
    {
        return None;
    }
    let files = report
        .envelope
        .result
        .as_ref()?
        .get("changed_files")?
        .as_array()?;
    let mut text = String::new();
    for file in files {
        text.push_str(&TerminalText::field(file.as_str()?).to_string());
        text.push('\n');
    }
    Some(text)
}

fn review_location(output: &mut impl Write, location: &Value) -> io::Result<()> {
    write!(
        output,
        "{}:{}:{} [{}..{})",
        TerminalText::field(location["path"].as_str().unwrap_or("")),
        location["line"],
        location["column"],
        location["start"],
        location["end"]
    )
}

fn emit_review(output: &mut impl Write, review: &Value) -> io::Result<()> {
    let text = |value: &Value| diagnostic_text(value.as_str().unwrap_or(""));
    if review["root_only"] == true {
        writeln!(
            output,
            "  Root only. Omitted {} dependency findings.",
            review["omitted_dependency_findings"]
        )?;
    }
    let comparison = &review["comparison"];
    if comparison.is_object() {
        writeln!(
            output,
            "  Baseline  {}  {}",
            text(&comparison["baseline_id"]),
            text(&comparison["status"])
        )?;
        if comparison["status"] == "compared" {
            writeln!(
                output,
                "  {} new, {} existing, {} ambiguous, at least {} new overall, {} unmatched previous",
                comparison["new"],
                comparison["existing"],
                comparison["ambiguous"],
                comparison["minimum_new"],
                comparison["unmatched_previous"]
            )?;
        }
    }
    if review["deny_warnings"] == true {
        writeln!(output, "  All warnings fail this review.")?;
    } else if review["deny_new_warnings"] == true {
        writeln!(output, "  New or ambiguous warnings fail this review.")?;
    }
    for key in ["findings", "suppressed"] {
        for (position, finding) in review[key].as_array().into_iter().flatten().enumerate() {
            let setting = &finding["setting"];
            write!(
                output,
                "\n{}[{}] in {} at ",
                text(&finding["severity"]),
                text(&finding["rule"]),
                text(&finding["owner"])
            )?;
            review_location(output, &finding["primary"])?;
            writeln!(output, "\n  ID  {}", text(&finding["finding_id"]))?;
            if let Some(status) = finding["comparison"]["status"].as_str() {
                writeln!(output, "  Baseline  {}", diagnostic_text(status))?;
            }
            let (selector, id) = if setting["group"].is_string() {
                ("group", &setting["group"])
            } else {
                ("rule", &setting["rule"])
            };
            write!(
                output,
                "  Level  {} from {} {} {}",
                text(&setting["level"]),
                text(&setting["source"]),
                selector,
                text(id)
            )?;
            for scope in ["module", "function"] {
                if let Some(name) = setting[scope].as_str() {
                    write!(output, " in {}", TerminalText::field(name))?;
                }
            }
            writeln!(output)?;
            if let Some(reason) = setting["reason"].as_str() {
                writeln!(output, "  Reason  {}", diagnostic_text(reason))?;
            }
            for site in finding["related"].as_array().into_iter().flatten() {
                write!(
                    output,
                    "  {} {} in {} at ",
                    text(&site["role"]),
                    text(&site["name"]),
                    text(&site["owner"])
                )?;
                review_location(output, &site["location"])?;
                writeln!(output)?;
            }
            writeln!(
                output,
                "  Why  {}\n  Review  {}\n  Example  {}",
                text(&finding["rationale"]),
                text(&finding["next_action"]),
                text(&finding["example"])
            )?;
            if let Some(corrected) = finding["corrected_example"].as_str() {
                writeln!(output, "  Correction  {}", diagnostic_text(corrected))?;
            }
            if key == "findings" {
                if let Some(proposal) = review["repair_plan"]["proposals"].get(position) {
                    if let Some(reason) = proposal["reason"].as_str() {
                        writeln!(output, "  Review only  {}", diagnostic_text(reason))?;
                    } else {
                        writeln!(
                            output,
                            "  Preview  {} -> {}",
                            TerminalText::field(&proposal["original"].to_string()),
                            TerminalText::field(&proposal["edit"]["replacement"].to_string())
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn emit_human(report: &Report, color: bool) -> io::Result<()> {
    emit_diagnostics(&report.envelope.diagnostics)?;
    if let Some(result) = &report.envelope.result {
        let mut output = io::stdout().lock();
        if report.envelope.format == "qlirgo.result"
            && report.envelope.command == "fmt"
            && result["format_config"]["settings"]["print_misformatted_file_names"] == true
        {
            if let Some(files) = changed_file_list(report) {
                return output.write_all(files.as_bytes());
            }
        }
        if let Some(help) = result.get("help").and_then(Value::as_str) {
            writeln!(output, "{help}")?;
        } else if let Some(explanation) = result.get("explanation") {
            writeln!(
                output,
                "{}\n{}\n\nWhy\n{}\n\nHow to address it\n{}",
                explanation["id"].as_str().unwrap_or(""),
                explanation["description"].as_str().unwrap_or(""),
                explanation["rationale"].as_str().unwrap_or(""),
                explanation["correction"].as_str().unwrap_or("")
            )?;
            if let Some(example) = explanation["example"].as_str() {
                writeln!(output, "\nExample\n{example}")?;
            }
            if let Some(corrected) = explanation["corrected_example"].as_str() {
                writeln!(output, "\nCorrected example\n{corrected}")?;
            }
        } else if report.envelope.command == "version" {
            writeln!(
                output,
                "{} {} (Qleisli {}, {})",
                result.get("tool").unwrap_or(result)["name"]
                    .as_str()
                    .unwrap_or(""),
                result.get("tool").unwrap_or(result)["version"]
                    .as_str()
                    .unwrap_or(""),
                result.get("tool").unwrap_or(result)["qleisli_version"]
                    .as_str()
                    .unwrap_or(""),
                result.get("tool").unwrap_or(result)["profile"]
                    .as_str()
                    .unwrap_or("")
            )?;
        } else if report.envelope.format == "qlirgo.result" && report.envelope.command == "metadata"
        {
            let qrate = &result["qrate"];
            writeln!(
                output,
                "{} {} (edition {})",
                TerminalText::field(qrate["name"].as_str().unwrap_or("")),
                TerminalText::field(qrate["version"].as_str().unwrap_or("")),
                TerminalText::field(qrate["edition"].as_str().unwrap_or(""))
            )?;
            writeln!(
                output,
                "  Manifest: {} (schema {})",
                TerminalText::field(result["manifest"].as_str().unwrap_or("")),
                result["schema_version"]
            )?;
            if let Some(deps) = result["dependencies"].as_object() {
                for (alias, dep) in deps {
                    let package = dep["package"].as_str().unwrap_or(alias);
                    let version = dep["version"].as_str().unwrap_or("local");
                    let path = TerminalText::field(dep["path"].as_str().unwrap_or(""));
                    writeln!(
                        output,
                        "  dependency {alias}: {package} ({version}) at {path}"
                    )?;
                }
            }
            for root in ["source", "tests", "docs"] {
                writeln!(
                    output,
                    "  {root}: {}",
                    TerminalText::field(result["roots"][root].as_str().unwrap_or(""))
                )?;
            }
        } else if report.envelope.format == "qlirgo.result"
            && matches!(report.envelope.command.as_str(), "new" | "init")
        {
            if let Some(name) = result["name"].as_str() {
                let name = TerminalText::field(name);
                writeln!(
                    output,
                    "Created qrate {name} at {}",
                    TerminalText::field(result["path"].as_str().unwrap_or(""))
                )?;
                if let Some(root) = result["source_root"].as_str() {
                    let root = TerminalText::field(root);
                    match result["source_count"].as_u64() {
                        Some(0) if result["unselected_source"].is_string() => {
                            writeln!(output, "  Source root: {root} (no QLI sources found).")?
                        }
                        Some(0) => writeln!(
                            output,
                            "  Source root: {root} (no QLI sources found). Set [source].root in Qlirgo.toml for another layout."
                        )?,
                        Some(1) => writeln!(output, "  Source root: {root} (1 QLI source)")?,
                        Some(count) => {
                            writeln!(output, "  Source root: {root} ({count} QLI sources)")?
                        }
                        None => writeln!(
                            output,
                            "  Source root: {root} (could not determine the QLI source count)"
                        )?,
                    }
                    if let Some(label) = result["unselected_source"].as_str() {
                        writeln!(
                            output,
                            "  {} is outside the source root. To include it, move it to {root}/.",
                            TerminalText::field(label)
                        )?;
                    }
                }
            } else {
                writeln!(
                    output,
                    "Initialization stopped at {}",
                    TerminalText::field(result["path"].as_str().unwrap_or(""))
                )?;
                for path in result["created"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    writeln!(output, "  Created: {}", TerminalText::field(path))?;
                }
            }
        } else if report.envelope.format == "qlirgo.result" && report.envelope.command == "doctor" {
            writeln!(output, "qlirgo doctor: {}", report.envelope.outcome)?;
            for check in result["checks"].as_array().into_iter().flatten() {
                writeln!(
                    output,
                    "  {}: {}",
                    check["name"].as_str().unwrap_or(""),
                    check["status"].as_str().unwrap_or("")
                )?;
            }
        } else if report.envelope.format == "qlirgo.result"
            && report.envelope.command == "set-version"
        {
            let name = TerminalText::field(result["manifest"].as_str().unwrap_or(""));
            let previous = result["previous_version"].as_str().unwrap_or("");
            let version = result["version"].as_str().unwrap_or("");
            if result["written"] == true {
                writeln!(output, "Updated {name}: {previous} → {version}")?;
            } else if result["dry_run"] == true && previous != version {
                writeln!(output, "Would update {name}: {previous} → {version}")?;
            } else {
                writeln!(output, "{name} already declares {version}")?;
            }
        } else if report.envelope.command == "list-rules" {
            writeln!(
                output,
                "{} rule catalog {}",
                report.envelope.format.trim_end_matches(".result"),
                result["catalog_version"]
            )?;
            for metadata in result["rules"].as_array().into_iter().flatten() {
                writeln!(
                    output,
                    "{} [{}; {}; default: {}]{}: {}",
                    metadata["id"].as_str().unwrap_or(""),
                    metadata["group"].as_str().unwrap_or(""),
                    metadata["promotion"].as_str().unwrap_or(""),
                    metadata["default_severity"].as_str().unwrap_or(""),
                    if metadata["requires_check"] == true {
                        " [requires check]"
                    } else {
                        ""
                    },
                    metadata["description"].as_str().unwrap_or("")
                )?;
            }
        } else {
            writeln!(
                output,
                "{} {}: {}",
                report.envelope.format.trim_end_matches(".result"),
                report.envelope.command,
                report.envelope.outcome
            )?;
            if let Some(count) = result.get("source_count").and_then(Value::as_u64) {
                writeln!(output, "  source_count: {count}")?;
            }
            if let Some(step) = result.get("qleisli_check") {
                if step.get("status").and_then(Value::as_str) == Some("not_run") {
                    let reason = step
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("unspecified");
                    writeln!(output, "  Qleisli check: not run ({reason})")?;
                } else if step.get("status").and_then(Value::as_str) == Some("passed") {
                    writeln!(output, "  Qleisli source/IR check: passed")?;
                }
            }
            if report.envelope.command == "lint-review" {
                if let Some(review) = result.get("review") {
                    emit_review(&mut output, review)?;
                }
                if let Some(path) = result["repair"]["path"].as_str() {
                    writeln!(
                        output,
                        "  Applied repairs to {}. {}",
                        TerminalText::field(path),
                        if result["repair"]["relint"] == "failed" {
                            "Ordinary checking passed. Unselected findings still fail the lint policy."
                        } else {
                            "Ordinary checking and linting passed again."
                        }
                    )?;
                }
            }
            if report.envelope.command == "lint" {
                let diagnostics = &report.envelope.diagnostics;
                let warnings = diagnostics
                    .iter()
                    .filter(|item| item.severity == "warning")
                    .count();
                let reason = result["steps"]
                    .as_array()
                    .and_then(|steps| {
                        steps
                            .iter()
                            .find(|step| step["name"] == "lint" && step["status"] == "failed")
                    })
                    .and_then(|step| step["reason"].as_str())
                    .or_else(|| {
                        (report.envelope.format == "qlilint.result"
                            && warnings != 0
                            && warnings == diagnostics.len())
                        .then_some("denied_warnings")
                    });
                match reason {
                    _ if report.exit_code == 0 && warnings != 0 => {
                        writeln!(output, "  Warnings: {warnings}")?
                    }
                    Some("denied_warnings") => writeln!(
                        output,
                        "  Lint failed because --deny-warnings rejected {warnings} warning(s)."
                    )?,
                    Some("denied_lints") => {
                        writeln!(output, "  Lint failed because lint policy denied findings.")?
                    }
                    Some("unmatched_scopes") => writeln!(
                        output,
                        "  Lint failed because lint policy scopes did not match."
                    )?,
                    _ => {}
                }
            }
            if let Some(summary) = result.get("summary") {
                if summary["status"] == "no_examples" {
                    writeln!(output, "  No executable documentation examples selected.")?;
                } else if let (Some(matched), Some(selected)) =
                    (summary["matched"].as_u64(), summary["selected"].as_u64())
                {
                    writeln!(
                        output,
                        "  Documentation examples matched: {matched}/{selected}"
                    )?;
                }
            }
            if let Some(path) = result.get("artifact_path").and_then(Value::as_str) {
                writeln!(output, "  artifacts: {}", TerminalText::field(path))?;
            }
            if let Some(skipped) = result.get("skipped_rules").and_then(Value::as_array) {
                if !skipped.is_empty() {
                    writeln!(
                        output,
                        "  Configured rules skipped in syntax-only mode: {}",
                        skipped
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )?;
                }
                writeln!(
                    output,
                    "  Run qlirgo lint --review for rules that require checked identities."
                )?;
            }
            if let Some(scopes) = result.get("unmatched_scopes").and_then(Value::as_array) {
                if scopes.is_empty() {
                    writeln!(output, "  All lint policy scopes matched.")?;
                }
                for scope in scopes {
                    let module = scope["module"].as_str().unwrap_or("");
                    let reason = if scope["reason"] == "missing_module" {
                        "module not found"
                    } else {
                        "function not found"
                    };
                    if let Some(function) = scope["function"].as_str() {
                        writeln!(
                            output,
                            "  unmatched lint scope {module:?}, function {function:?} ({reason})"
                        )?;
                    } else {
                        writeln!(output, "  unmatched lint scope {module:?} ({reason})")?;
                    }
                }
            }
            if let Some(diff) = result
                .get("diff")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                // Preserve tabs only in the source lines of a diff.
                // Consume whole path labels before splitting on LF.
                let mut remaining = diff;
                let mut labels = result["changed_files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .peekable();
                while !remaining.is_empty() {
                    if let Some(&label) = labels.peek() {
                        if let Some(rest) = remaining
                            .strip_prefix("--- a/")
                            .and_then(|s| s.strip_prefix(label))
                            .and_then(|s| s.strip_prefix("\n+++ b/"))
                            .and_then(|s| s.strip_prefix(label))
                            .and_then(|s| s.strip_prefix('\n'))
                        {
                            for prefix in ["--- a/", "+++ b/"] {
                                terminal_line(
                                    &mut output,
                                    TerminalText::field(&format!("{prefix}{label}")),
                                    color,
                                )?;
                            }
                            labels.next();
                            remaining = rest;
                            continue;
                        }
                    }
                    let (line, rest) = remaining.split_once('\n').unwrap_or((remaining, ""));
                    terminal_line(
                        &mut output,
                        TerminalText {
                            text: line,
                            diff_body: true,
                        },
                        color,
                    )?;
                    remaining = rest;
                }
            }
            if let Some(updated) = result.get("updated_files").and_then(Value::as_array) {
                for path in updated.iter().filter_map(Value::as_str) {
                    writeln!(output, "  formatted: {}", TerminalText::field(path))?;
                }
            }
        }
    }
    Ok(())
}

fn terminal_line(output: &mut impl Write, line: TerminalText<'_>, color: bool) -> io::Result<()> {
    let prefix = match (color, line.text.as_bytes().first()) {
        (true, Some(b'+')) => "\x1b[32m",
        (true, Some(b'-')) => "\x1b[31m",
        (true, Some(b'@')) => "\x1b[36m",
        _ => return writeln!(output, "{line}"),
    };
    writeln!(output, "{prefix}{line}\x1b[0m")
}

#[cfg(test)]
mod diagnostic_rendering {
    use super::*;

    #[test]
    fn continuations_preserve_tabs_only_in_prose() {
        assert_eq!(
            diagnostic_text("one\n\ttwo\n\u{1b}\u{85}\u{202e}\r"),
            "one\n    \ttwo\n    \\u{1b}\\u{85}\\u{202e}\\r"
        );
        assert_eq!(TerminalText::field("a\n\tb").to_string(), "a\\n\\tb");
    }
}
