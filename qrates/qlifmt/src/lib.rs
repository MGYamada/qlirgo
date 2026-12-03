//! Syntax-only Qleisli formatting with byte-exact token and comment checks.

mod apply;
mod editor;
mod formatter;

pub use crate::support;

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::PathBuf;

use editor::{LineRange, SourceLines, byte_edit};
use serde_json::json;
use support::report::{Diagnostic, Report, ToolIdentity};
use support::snapshot::{FILE_BYTES, Files, FrozenSources, digest_files};
use support::source::{SourcePath, syntax_step};

pub use apply::{ApplyFailure, apply_captured, apply_captured_with_verifier, apply_files};
pub use formatter::{
    FormatStyle, changed_files, diff, format_files, format_files_with_style, validate_formatted,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMAT: &str = "qlifmt.result";
const BUFFER_COMMAND: &str = "fmt-buffer";
const HELP: &str = "\
qlifmt <file-or-source-root|-> [--style=legacy|standard] [--check] [--format=json]\n\
qlifmt <file|-> [--line-range=START:END] [--expect-source-id=SHA256] [--edits --format=json]\n\
qlifmt --version [--format=json]\n\
qlifmt --help [--format=json]\n\n\
Use - to format a buffer from stdin and write the formatted source to stdout.\n\
The default style is legacy. Use --style=standard for the newer layout.\n\
--line-range selects inclusive, one-based lines and expands to complete source items.\n\
--expect-source-id requires the captured sha256: source identity to match.\n\
--edits reports UTF-8 byte replacements without writing source files.\n\
--check prints a diff without changing source and exits 1 if changes are needed.";
const BUFFER_LABEL: &str = "stdin.qli";

enum Input {
    Path(PathBuf),
    Stdin,
}

struct Options {
    input: Option<Input>,
    style: Option<FormatStyle>,
    line_range: Option<LineRange>,
    expected_source_id: Option<String>,
    edits: bool,
    check: bool,
    help: bool,
    version: bool,
}

impl Options {
    fn single_source_options(&self) -> bool {
        self.line_range.is_some() || self.expected_source_id.is_some() || self.edits
    }
}

fn usage(message: &str) -> Report {
    Report::fail(
        FORMAT,
        "fmt",
        Diagnostic::error("invalid_arguments", "usage", message),
        2,
    )
}

pub fn style_argument<'a>(
    argument: &'a str,
    remaining: &mut std::slice::Iter<'a, OsString>,
) -> Result<FormatStyle, &'static str> {
    option_value("--style", argument, remaining)
        .and_then(FormatStyle::parse)
        .ok_or("--style requires legacy or standard.")
}

fn option_value<'a>(
    option: &str,
    argument: &'a str,
    remaining: &mut std::slice::Iter<'a, OsString>,
) -> Option<&'a str> {
    if argument == option {
        remaining.next().and_then(|value| value.to_str())
    } else {
        argument.strip_prefix(option)?.strip_prefix('=')
    }
}

fn is_source_id(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    })
}

fn options(args: &[OsString]) -> Result<Options, Box<Report>> {
    let mut options = Options {
        input: None,
        style: None,
        line_range: None,
        expected_source_id: None,
        edits: false,
        check: false,
        help: false,
        version: false,
    };
    let mut json_seen = false;
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let arg = arg
            .to_str()
            .ok_or_else(|| Box::new(usage("Arguments must be UTF-8.")))?;
        match arg {
            "--format=json" if !json_seen => json_seen = true,
            "--edits" if !options.edits => options.edits = true,
            "--check" if !options.check => options.check = true,
            "--help" if !options.help => options.help = true,
            "--version" if !options.version => options.version = true,
            _ if arg == "--style" || arg.starts_with("--style=") => {
                if options.style.is_some() {
                    return Err(Box::new(usage("--style may only be supplied once.")));
                }
                options.style = Some(
                    style_argument(arg, &mut remaining).map_err(|error| Box::new(usage(error)))?,
                );
            }
            _ if arg == "--line-range" || arg.starts_with("--line-range=") => {
                if options.line_range.is_some() {
                    return Err(Box::new(usage("--line-range may only be supplied once.")));
                }
                options.line_range = Some(
                    option_value("--line-range", arg, &mut remaining)
                        .and_then(LineRange::parse)
                        .ok_or_else(|| {
                            Box::new(usage(
                                "--line-range requires one-based START:END with START <= END.",
                            ))
                        })?,
                );
            }
            _ if arg == "--expect-source-id" || arg.starts_with("--expect-source-id=") => {
                if options.expected_source_id.is_some() {
                    return Err(Box::new(usage(
                        "--expect-source-id may only be supplied once.",
                    )));
                }
                options.expected_source_id = Some(
                    option_value("--expect-source-id", arg, &mut remaining)
                        .filter(|value| is_source_id(value))
                        .ok_or_else(|| Box::new(usage("--expect-source-id requires sha256: followed by 64 lowercase hexadecimal digits.")))?
                        .to_owned(),
                );
            }
            _ if arg.starts_with('-') && arg != "-" => {
                return Err(Box::new(usage("Unknown, repeated, or malformed option.")));
            }
            _ if arg.is_empty() => {
                return Err(Box::new(usage("The input path must not be empty.")));
            }
            _ if options.input.is_some() => {
                return Err(Box::new(usage("Only one input path may be supplied.")));
            }
            "-" => options.input = Some(Input::Stdin),
            _ => options.input = Some(Input::Path(PathBuf::from(arg))),
        }
    }
    if options.help || options.version {
        if options.help && options.version
            || options.input.is_some()
            || options.style.is_some()
            || options.single_source_options()
            || options.check
        {
            return Err(Box::new(usage(
                "Help and version cannot be combined with formatting arguments.",
            )));
        }
    } else if options.input.is_none() {
        return Err(Box::new(usage(
            "An input path is required. Use --help for usage.",
        )));
    }
    if options.edits && !json_seen {
        return Err(Box::new(usage("--edits requires --format=json.")));
    }
    Ok(options)
}

/// Run the CLI against one immutable capture, retaining its binding on failure.
pub fn run(args: &[OsString]) -> Report {
    run_with_verifier(args, ToolIdentity::verify)
}

fn run_with_verifier(
    args: &[OsString],
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Report {
    let options = match options(args) {
        Ok(options) => options,
        Err(report) => return *report,
    };
    if options.help {
        return Report::ok(FORMAT, "help", json!({"help": HELP}));
    }
    let command = if matches!(options.input, Some(Input::Stdin)) {
        BUFFER_COMMAND
    } else {
        "fmt"
    };
    let identity = match ToolIdentity::capture("qlifmt", VERSION) {
        Ok(identity) => identity,
        Err(error) => return Report::fail(FORMAT, command, error, 1),
    };
    if options.version {
        return Report::ok(FORMAT, "version", json!({"tool": identity.to_value()}));
    }
    let root = match &options.input {
        Some(Input::Path(root)) => root,
        Some(Input::Stdin) => return format_buffer(&options, &identity, verify),
        None => return usage("An input path is required."),
    };
    let selected = match SourcePath::inspect(root) {
        Ok(selected) => selected,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    if selected.is_directory() && options.single_source_options() {
        return usage(
            "--line-range, --expect-source-id, and --edits require one .qli file or stdin.",
        );
    }
    let input = match selected.capture() {
        Ok(input) => input,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    let sources = &input.sources;
    let (mut report, formatted) = match prepare(sources, &options, &identity, "fmt") {
        Ok(prepared) => prepared,
        Err(report) => return *report,
    };
    if options.check || options.edits {
        if options.single_source_options() {
            return preview(report, sources, &formatted, || verify(&identity));
        }
        return check(report, sources.files(), &formatted);
    }
    if input.directory_input {
        match input.original_root.collect(Some("qli")) {
            Ok(current) if current == *sources.files() => {}
            Ok(_) => {
                return bound_failure(
                    report,
                    Diagnostic::error(
                        "source_changed",
                        "qlirgo",
                        "Source file set or bytes changed after capture.",
                    ),
                );
            }
            Err(error) => return bound_failure(report, error),
        }
    }
    let result = report.envelope.result.as_mut().expect("bound result");
    match apply::apply_prepared(&input.original_root, sources.files(), &formatted, || {
        verify(&identity)
    }) {
        Ok(updated) => result["updated_files"] = json!(updated),
        Err(failure) => {
            result["updated_files"] = json!(failure.updated_files);
            return bound_failure(report, failure.diagnostic);
        }
    }
    report
}

fn prepare(
    sources: &FrozenSources,
    options: &Options,
    identity: &ToolIdentity,
    command: &str,
) -> Result<(Report, Files), Box<Report>> {
    let style = options.style.unwrap_or_default();
    let mut result = json!({
        "source_count": sources.count(),
        "source_id": sources.source_id(),
        "qleisli_check": syntax_step(sources.count()),
        "tool": identity.to_value(),
        "formatted_source_id": null,
        "changed_files": [],
        "updated_files": [],
        "check": options.check,
        "diff": "",
    });
    if options.style.is_some() || command == BUFFER_COMMAND {
        result["style"] = json!(style.name());
    }
    if command == BUFFER_COMMAND {
        result["formatted"] = serde_json::Value::Null;
    }
    if let Some(requested) = options.line_range {
        result["line_range"] = json!({"requested": requested, "expanded": null});
    }
    if options.edits {
        result["edits"] = serde_json::Value::Null;
    }
    let mut report = Report::ok(FORMAT, command, result);
    if let Some(expected) = &options.expected_source_id {
        if sources.source_id() != expected {
            return Err(Box::new(bound_failure(
                report,
                Diagnostic::error(
                    "source_changed",
                    "qlirgo",
                    "The captured source identity differs from --expect-source-id.",
                ),
            )));
        }
    }
    let prepared = if let Some(requested) = options.line_range {
        let (label, bytes) = sources.files().first_key_value().expect("single source");
        let allow_recovery = options.edits && !options.check;
        formatter::format_selected_lines(label, bytes, style, requested, allow_recovery).map(
            |selection| {
                if let Some(warning) = selection.recovery {
                    report.envelope.diagnostics.push(warning);
                }
                (
                    Files::from([(label.clone(), selection.candidate)]),
                    Some(selection.expanded),
                )
            },
        )
    } else {
        format_files_with_style(sources.files(), style).map(|files| (files, None))
    };
    let (formatted, expanded) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => return Err(Box::new(bound_failure(report, error))),
    };
    let result = report.envelope.result.as_mut().expect("bound result");
    result["formatted_source_id"] = json!(digest_files("qleisli.source.v1", &formatted));
    result["changed_files"] = json!(changed_files(sources.files(), &formatted));
    if let Some(expanded) = expanded {
        result["line_range"]["expanded"] = json!(expanded);
    }
    if options.edits {
        let (label, original) = sources.files().first_key_value().expect("single source");
        let before = std::str::from_utf8(original).expect("validated UTF-8 source");
        let after = std::str::from_utf8(&formatted[label]).expect("validated UTF-8 candidate");
        let (before, after, offset) = if let Some(expanded) = expanded {
            let range = SourceLines::new(before).bytes(expanded);
            let end = after.len() - (before.len() - range.end);
            (
                &before[range.clone()],
                &after[range.start..end],
                range.start,
            )
        } else {
            (before, after, 0)
        };
        result["edits"] = json!(
            byte_edit(before, after, offset)
                .into_iter()
                .collect::<Vec<_>>()
        );
    }
    Ok((report, formatted))
}

fn format_buffer(
    options: &Options,
    identity: &ToolIdentity,
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Report {
    let mut bytes = Vec::new();
    if let Err(error) = io::stdin()
        .lock()
        .take(FILE_BYTES + 1)
        .read_to_end(&mut bytes)
    {
        return Report::fail(
            FORMAT,
            BUFFER_COMMAND,
            Diagnostic::error(
                "input",
                "qlirgo",
                format!("Cannot read standard input: {error}"),
            ),
            1,
        );
    }
    if bytes.len() as u64 > FILE_BYTES {
        return Report::fail(
            FORMAT,
            BUFFER_COMMAND,
            Diagnostic::error(
                "limit",
                "qlirgo",
                format!(
                    "Standard input {BUFFER_LABEL:?} is at least {} bytes and exceeds the 1 MiB per-file limit ({FILE_BYTES} bytes).",
                    bytes.len()
                ),
            ),
            1,
        );
    }
    let sources = match FrozenSources::from_files(Files::from([(BUFFER_LABEL.into(), bytes)])) {
        Ok(sources) => sources,
        Err(error) => return Report::fail(FORMAT, BUFFER_COMMAND, error, 1),
    };
    let (report, formatted) = match prepare(&sources, options, identity, BUFFER_COMMAND) {
        Ok(prepared) => prepared,
        Err(report) => return *report,
    };
    preview(report, &sources, &formatted, || verify(identity))
}

fn preview(
    mut report: Report,
    sources: &FrozenSources,
    formatted: &Files,
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Report {
    if let Err(error) = verify() {
        let result = report.envelope.result.as_mut().expect("bound result");
        result["formatted_source_id"] = serde_json::Value::Null;
        result["changed_files"] = json!([]);
        if let Some(edits) = result.get_mut("edits") {
            *edits = serde_json::Value::Null;
        }
        return bound_failure(report, error);
    }
    let result = report.envelope.result.as_mut().expect("bound result");
    if report.envelope.command == BUFFER_COMMAND {
        let text =
            std::str::from_utf8(&formatted[BUFFER_LABEL]).expect("validated UTF-8 candidate");
        result["formatted"] = json!(text);
    }
    if result["check"] == true {
        return check(report, sources.files(), formatted);
    }
    report
}

fn check(mut report: Report, original: &Files, formatted: &Files) -> Report {
    if original != formatted {
        report.envelope.result.as_mut().expect("bound result")["diff"] =
            json!(diff(original, formatted));
        let message = if report
            .envelope
            .result
            .as_ref()
            .is_some_and(|result| result.get("edits").is_some())
        {
            "The captured source requires formatting. The result includes the proposed byte edits."
        } else if report.envelope.command == BUFFER_COMMAND {
            "Standard input requires formatting; rerun without --check to obtain the formatted source."
        } else {
            "Source formatting is required; rerun without --check to apply changes."
        };
        return bound_failure(
            report,
            Diagnostic::error("formatting_required", "qlirgo", message),
        );
    }
    report
}

#[cfg(test)]
#[test]
fn rejected_effect_identity_leaves_standalone_sources_unchanged() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("main.qli");
    let source = "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    std::fs::write(&path, source).unwrap();
    let mut captured = None;
    let report = run_with_verifier(&[path.clone().into_os_string()], |identity| {
        captured = Some(identity.to_value());
        Err(Diagnostic::error(
            "tool_identity",
            "tool",
            "Rejected executable identity.",
        ))
    });
    let result = report.envelope.result.unwrap();
    assert_eq!(report.exit_code, 1);
    assert_eq!(result["tool"], captured.unwrap());
    assert_eq!(result["changed_files"], json!(["main.qli"]));
    assert_eq!(result["updated_files"], json!([]));
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
}

fn bound_failure(mut report: Report, diagnostic: Diagnostic) -> Report {
    report.envelope.outcome = "error".into();
    report.envelope.diagnostics.push(diagnostic);
    report.exit_code = 1;
    report
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("format_validation", "qlirgo", message)
}

fn source_text<'a>(label: &str, bytes: &'a [u8]) -> Result<&'a str, Diagnostic> {
    std::str::from_utf8(bytes).map_err(|_| error(format!("Source is not UTF-8: {label}")))
}
