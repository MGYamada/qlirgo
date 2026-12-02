//! Syntax-only Qleisli formatting with byte-exact token and comment checks.

mod apply;
mod formatter;

pub use crate::support;

use std::ffi::OsString;
use std::path::PathBuf;

use serde_json::json;
use support::report::{Diagnostic, Report, ToolIdentity};
use support::snapshot::digest_files;
use support::source::{capture_source, syntax_step};

pub use apply::{ApplyFailure, apply_captured, apply_captured_with_verifier, apply_files};
pub use formatter::{changed_files, diff, format_files, validate_formatted};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMAT: &str = "qlifmt.result";
const HELP: &str = "qlifmt <file-or-source-root> [--check] [--format=json]\nqlifmt --version [--format=json]\nqlifmt --help [--format=json]\n\nFormat Qleisli syntax with four spaces and a target line width of 100.\nPreserve syntax tokens and comments; no type or quantum verification is implied.\n--check prints a diff without changing source and exits 1 if changes are needed.";

struct Options {
    root: Option<PathBuf>,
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

fn options(args: &[OsString]) -> Result<Options, Box<Report>> {
    let mut options = Options {
        root: None,
        check: false,
        help: false,
        version: false,
    };
    let mut json_seen = false;
    for arg in args {
        if arg.to_str().is_none() {
            return Err(Box::new(usage("Arguments must be UTF-8.")));
        }
        match arg.to_str() {
            Some("--format=json") if !json_seen => json_seen = true,
            Some("--check") if !options.check => options.check = true,
            Some("--help") if !options.help => options.help = true,
            Some("--version") if !options.version => options.version = true,
            _ if arg.to_string_lossy().starts_with('-') => {
                return Err(Box::new(usage("Unknown, repeated, or malformed option.")));
            }
            _ if arg.is_empty() => {
                return Err(Box::new(usage("The input path must not be empty.")));
            }
            _ if options.root.is_some() => {
                return Err(Box::new(usage("Only one input path may be supplied.")));
            }
            _ => options.root = Some(PathBuf::from(arg)),
        }
    }
    if options.help || options.version {
        if options.help && options.version || options.root.is_some() || options.check {
            return Err(Box::new(usage(
                "Help and version cannot be combined with formatting arguments.",
            )));
        }
    } else if options.root.is_none() {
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
    let identity = match ToolIdentity::capture("qlifmt", VERSION) {
        Ok(identity) => identity,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    let tool = identity.to_value();
    if options.version {
        return Report::ok(FORMAT, "version", json!({"tool": tool}));
    }
    let Some(root) = options.root else {
        return usage("An input path is required.");
    };
    let input = match capture_source(&root) {
        Ok(input) => input,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    let sources = &input.sources;
    let result = json!({
        "source_count": sources.count(),
        "source_id": sources.source_id(),
        "qleisli_check": syntax_step(sources.count()),
        "tool": tool,
        "formatted_source_id": null,
        "changed_files": [],
        "updated_files": [],
        "check": options.check,
        "diff": "",
    });
    let mut report = Report::ok(FORMAT, "fmt", result);
    let formatted = match format_files(sources.files()) {
        Ok(files) => files,
        Err(error) => return bound_failure(report, error),
    };
    let changed = changed_files(sources.files(), &formatted);
    let result = report.envelope.result.as_mut().expect("bound result");
    result["formatted_source_id"] = json!(digest_files("qleisli.source.v1", &formatted));
    result["changed_files"] = json!(changed);
    if options.check && !changed.is_empty() {
        result["diff"] = json!(diff(sources.files(), &formatted));
        return bound_failure(
            report,
            Diagnostic::error(
                "formatting_required",
                "qlirgo",
                "Source formatting is required; rerun without --check to apply changes.",
            ),
        );
    }
    if !options.check {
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
        match apply_captured_with_verifier(
            &input.original_root,
            sources.files(),
            &formatted,
            || verify(&identity),
        ) {
            Ok(updated) => result["updated_files"] = json!(updated),
            Err(failure) => {
                result["updated_files"] = json!(failure.updated_files);
                return bound_failure(report, failure.diagnostic);
            }
        }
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
