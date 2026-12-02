//! Syntax-only Qleisli formatting with byte-exact token and comment checks.

mod apply;
mod formatter;

pub use crate::support;

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::PathBuf;

use serde_json::json;
use support::report::{Diagnostic, Report, ToolIdentity};
use support::snapshot::{FILE_BYTES, Files, FrozenSources, digest_files};
use support::source::{capture_source, syntax_step};

pub use apply::{ApplyFailure, apply_captured, apply_captured_with_verifier, apply_files};
pub use formatter::{
    FormatStyle, changed_files, diff, format_files, format_files_with_style, validate_formatted,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMAT: &str = "qlifmt.result";
const BUFFER_COMMAND: &str = "fmt-buffer";
const HELP: &str = "qlifmt <file-or-source-root|-> [--style=legacy|standard] [--check] [--format=json]\nqlifmt --version [--format=json]\nqlifmt --help [--format=json]\n\nUse - to format a buffer from stdin and write the formatted source to stdout.\nThe default legacy style preserves v0.2.3 formatting. Use --style=standard for the new layout.\nBoth styles preserve source tokens and comments and use syntax parsing only.\n--check prints a diff without changing source and exits 1 if changes are needed.";
const BUFFER_LABEL: &str = "stdin.qli";

enum Input {
    Path(PathBuf),
    Stdin,
}

struct Options {
    input: Option<Input>,
    style: Option<FormatStyle>,
    check: bool,
    help: bool,
    version: bool,
}

fn usage(message: &str) -> Report {
    Report::fail(
        FORMAT,
        "fmt",
        Diagnostic::error("invalid_arguments", "usage", message),
        2,
    )
}

pub fn style_argument(
    argument: &str,
    remaining: &mut std::slice::Iter<'_, OsString>,
) -> Result<FormatStyle, &'static str> {
    let value = if argument == "--style" {
        remaining.next().and_then(|value| value.to_str())
    } else {
        argument.strip_prefix("--style=")
    };
    value
        .and_then(FormatStyle::parse)
        .ok_or("--style requires legacy or standard.")
}

fn options(args: &[OsString]) -> Result<Options, Box<Report>> {
    let mut options = Options {
        input: None,
        style: None,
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
    let input = match capture_source(root) {
        Ok(input) => input,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    let sources = &input.sources;
    let (mut report, formatted) = match prepare(sources, &options, &identity, "fmt") {
        Ok(prepared) => prepared,
        Err(report) => return *report,
    };
    if options.check {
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
    match apply_captured_with_verifier(&input.original_root, sources.files(), &formatted, || {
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
    let mut report = Report::ok(FORMAT, command, result);
    let formatted = match format_files_with_style(sources.files(), style) {
        Ok(files) => files,
        Err(error) => return Err(Box::new(bound_failure(report, error))),
    };
    let result = report.envelope.result.as_mut().expect("bound result");
    result["formatted_source_id"] = json!(digest_files("qleisli.source.v1", &formatted));
    result["changed_files"] = json!(changed_files(sources.files(), &formatted));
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
                "input",
                "qlirgo",
                "Standard input exceeds the 1 MiB source limit.",
            ),
            1,
        );
    }
    let sources = match FrozenSources::from_files(Files::from([(BUFFER_LABEL.into(), bytes)])) {
        Ok(sources) => sources,
        Err(error) => return Report::fail(FORMAT, BUFFER_COMMAND, error, 1),
    };
    let (mut report, formatted) = match prepare(&sources, options, identity, BUFFER_COMMAND) {
        Ok(prepared) => prepared,
        Err(report) => return *report,
    };
    if let Err(error) = verify(identity) {
        let result = report.envelope.result.as_mut().expect("bound result");
        result["formatted_source_id"] = serde_json::Value::Null;
        result["changed_files"] = json!([]);
        return bound_failure(report, error);
    }
    let text = std::str::from_utf8(&formatted[BUFFER_LABEL]).expect("validated UTF-8 candidate");
    report.envelope.result.as_mut().expect("bound result")["formatted"] = json!(text);
    if options.check {
        return check(report, sources.files(), &formatted);
    }
    report
}

fn check(mut report: Report, original: &Files, formatted: &Files) -> Report {
    if original != formatted {
        report.envelope.result.as_mut().expect("bound result")["diff"] =
            json!(diff(original, formatted));
        let message = if report.envelope.command == BUFFER_COMMAND {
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
