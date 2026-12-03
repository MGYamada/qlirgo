//! Syntax-only Qleisli formatting with byte-exact token and comment checks.

mod apply;
mod editor;
mod formatter;
mod inputs;
mod settings;
mod transforms;

pub use crate::support;

use std::ffi::OsString;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use editor::{LineRange, SourceLines, byte_edit};
use serde_json::json;
use settings::Resolved;
use settings::Settings;
pub use settings::{FormatMetadata, Resolved as FormatConfiguration};
use support::report::{Diagnostic, Report, ToolIdentity};
use support::snapshot::{FILE_BYTES, Files, FrozenSources, digest_files};
use support::source::{SourcePath, syntax_step};

pub(crate) use apply::apply_prepared;
pub use apply::{ApplyFailure, apply_captured, apply_captured_with_verifier, apply_files};
pub use formatter::{
    FormatStyle, changed_files, diff, format_files, format_files_with_style, validate_formatted,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMAT: &str = "qlifmt.result";
const BUFFER_COMMAND: &str = "fmt-buffer";
const HELP: &str = "\
qlifmt <file...|source-root|-> [--style=standard|legacy] [--check] [--format=json]\n\
qlifmt <file|-> [--line-range=START:END] [--expect-source-id=SHA256] [--edits --format=json]\n\
qlifmt [file-or-source-root] --print-config=default|minimal|current [--format=json]\n\
qlifmt --version [--format=json]\n\
qlifmt --help [--format=json]\n\n\
Use - to format a buffer from stdin and write the formatted source to stdout.\n\
The default style is standard. Use --style=legacy for the previous layout.\n\
Use --config=PATH and --config-option=KEY=VALUE to select and override TOML settings.\n\
Use --emit=files|stdout|diff, --files-with-diff, --backup, --quiet, --verbose or --color=auto|always|never to control output.\n\
--line-range selects inclusive, one-based lines and expands to complete source items.\n\
--expect-source-id requires the captured sha256: source identity to match.\n\
--edits reports UTF-8 byte replacements without writing source files.\n\
--check prints a diff without changing source and exits 1 if changes are needed.";
const BUFFER_LABEL: &str = "stdin.qli";

enum Input {
    Paths(Vec<PathBuf>),
    Stdin,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum EmitMode {
    #[default]
    Files,
    Stdout,
    Diff,
}

#[derive(Clone, Copy)]
enum ConfigPrint {
    Default,
    Minimal,
    Current,
}

#[derive(Default)]
struct Options {
    input: Option<Input>,
    style: Option<FormatStyle>,
    line_range: Option<LineRange>,
    expected_source_id: Option<String>,
    edits: bool,
    check: bool,
    help: bool,
    version: bool,
    config: Option<PathBuf>,
    overrides: Vec<String>,
    print_config: Option<ConfigPrint>,
    emit: Option<EmitMode>,
    files_with_diff: bool,
    backup: bool,
    quiet: bool,
    verbose: bool,
    color: Option<String>,
    json: bool,
}

impl Options {
    fn single_source_options(&self) -> bool {
        self.line_range.is_some()
            || self.expected_source_id.is_some()
            || self.edits
            || self.emit == Some(EmitMode::Stdout)
    }

    fn preview_mode(&self) -> bool {
        self.check
            || self.edits
            || self.files_with_diff
            || self.emit.unwrap_or_default() != EmitMode::Files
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
    let mut options = Options::default();
    let mut remaining = args.iter();
    let mut literal_paths = false;
    while let Some(arg) = remaining.next() {
        let arg = arg
            .to_str()
            .ok_or_else(|| Box::new(usage("Arguments must be UTF-8.")))?;
        match arg {
            "--" if !literal_paths => literal_paths = true,
            _ if literal_paths => add_path(&mut options.input, arg)?,
            "--format=json" if !options.json => options.json = true,
            "--edits" if !options.edits => options.edits = true,
            "--check" if !options.check => options.check = true,
            "--help" if !options.help => options.help = true,
            "--version" if !options.version => options.version = true,
            "--backup" if !options.backup => options.backup = true,
            "--files-with-diff" | "-l" if !options.files_with_diff => {
                options.files_with_diff = true
            }
            "--quiet" | "-q" if !options.quiet => options.quiet = true,
            "--verbose" | "-v" if !options.verbose => options.verbose = true,
            _ if options.config.is_none()
                && (arg == "--config" || arg.starts_with("--config=")) =>
            {
                options.config = Some(
                    support::report::path_argument("--config", arg, &mut remaining)
                        .map_err(|message| Box::new(usage(&message)))?,
                );
            }
            _ if arg == "--config-option" || arg.starts_with("--config-option=") => {
                options.overrides.push(
                    option_value("--config-option", arg, &mut remaining)
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| Box::new(usage("--config-option requires KEY=VALUE.")))?
                        .to_owned(),
                );
            }
            _ if options.emit.is_none() && (arg == "--emit" || arg.starts_with("--emit=")) => {
                options.emit = Some(match option_value("--emit", arg, &mut remaining) {
                    Some("files") => EmitMode::Files,
                    Some("stdout") => EmitMode::Stdout,
                    Some("diff") => EmitMode::Diff,
                    _ => return Err(Box::new(usage("--emit requires files, stdout, or diff."))),
                });
            }
            _ if options.print_config.is_none()
                && (arg == "--print-config" || arg.starts_with("--print-config=")) =>
            {
                options.print_config =
                    Some(match option_value("--print-config", arg, &mut remaining) {
                        Some("default") => ConfigPrint::Default,
                        Some("minimal") => ConfigPrint::Minimal,
                        Some("current") => ConfigPrint::Current,
                        _ => {
                            return Err(Box::new(usage(
                                "--print-config requires default, minimal, or current.",
                            )));
                        }
                    });
            }
            _ if options.color.is_none() && (arg == "--color" || arg.starts_with("--color=")) => {
                options.color = Some(match option_value("--color", arg, &mut remaining) {
                    Some(color @ ("auto" | "always" | "never")) => color.to_owned(),
                    _ => return Err(Box::new(usage("--color requires auto, always, or never."))),
                });
            }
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
            "-" if options.input.is_none() => options.input = Some(Input::Stdin),
            "-" => return Err(Box::new(usage("Stdin must be the only input."))),
            _ => add_path(&mut options.input, arg)?,
        }
    }
    if options.help || options.version {
        if options.help && options.version
            || options.input.is_some()
            || options.style.is_some()
            || options.single_source_options()
            || options.preview_mode()
            || options.config.is_some()
            || options.print_config.is_some()
            || !options.overrides.is_empty()
            || options.emit.is_some()
            || options.backup
            || options.quiet
            || options.verbose
            || options.color.is_some()
        {
            return Err(Box::new(usage(
                "Help and version cannot be combined with formatting arguments.",
            )));
        }
    } else if options.input.is_none() && options.print_config.is_none() {
        return Err(Box::new(usage(
            "An input path is required. Use --help for usage.",
        )));
    }
    if options.edits && !options.json {
        return Err(Box::new(usage("--edits requires --format=json.")));
    }
    if options.quiet && options.verbose {
        return Err(Box::new(usage("Choose either --quiet or --verbose.")));
    }
    if options.backup
        && (options.preview_mode()
            || options.print_config.is_some()
            || matches!(options.input, Some(Input::Stdin)))
    {
        return Err(Box::new(usage("--backup applies only to file writes.")));
    }
    if options.print_config.is_some() && (options.preview_mode() || options.emit.is_some()) {
        return Err(Box::new(usage(
            "--print-config cannot be combined with formatting modes.",
        )));
    }
    if options.emit == Some(EmitMode::Files) && matches!(options.input, Some(Input::Stdin)) {
        return Err(Box::new(usage("--emit=files requires filesystem input.")));
    }
    if options.emit == Some(EmitMode::Stdout) && (options.check || options.files_with_diff) {
        return Err(Box::new(usage(
            "--emit=stdout cannot be combined with --check or --files-with-diff.",
        )));
    }
    Ok(options)
}

fn add_path(input: &mut Option<Input>, arg: &str) -> Result<(), Box<Report>> {
    if arg.is_empty() {
        return Err(Box::new(usage("The input path must not be empty.")));
    }
    match input {
        Some(Input::Stdin) => return Err(Box::new(usage("Stdin must be the only input."))),
        Some(Input::Paths(paths)) => paths.push(arg.into()),
        None => *input = Some(Input::Paths(vec![arg.into()])),
    }
    Ok(())
}

fn print_config(options: &Options, mode: ConfigPrint, identity: &ToolIdentity) -> Report {
    let configuration = (|| -> Result<Resolved, Diagnostic> {
        if matches!(mode, ConfigPrint::Default) {
            return Resolved::capture(None, None, &[], None);
        }
        let input = match (&options.config, &options.input) {
            (None, Some(Input::Paths(paths))) => Some(match paths.as_slice() {
                [path] => SourcePath::inspect(path)?.input_directory()?,
                _ => inputs::select_files(paths)?.0,
            }),
            _ => None,
        };
        Resolved::capture(
            options.config.as_deref(),
            input.as_ref(),
            &options.overrides,
            options.style,
        )
    })();
    let configuration = match configuration {
        Ok(configuration) => configuration,
        Err(error) => return Report::fail(FORMAT, "fmt-config", error, 1),
    };
    let mut values = toml::Table::try_from(configuration.layout).expect("serializable settings");
    if matches!(mode, ConfigPrint::Minimal) {
        let defaults = toml::Table::try_from(Settings::default()).expect("serializable defaults");
        values.retain(|key, value| defaults.get(key) != Some(value));
    }
    Report::ok(
        FORMAT,
        "fmt-config",
        json!({
            "toml": toml::to_string_pretty(&values).expect("serializable table"),
            "format_config": configuration.metadata(),
            "tool": identity.to_value(),
        }),
    )
}

pub fn cli(args: &[OsString]) -> ExitCode {
    use support::report::{emit, json_requested};
    let options = match options(args) {
        Ok(options) => options,
        Err(report) => return emit(*report, json_requested(args)),
    };
    let mut report = execute(&options, ToolIdentity::verify);
    if options.json {
        return emit(report, true);
    }
    if let Some(result) = report.envelope.result.as_ref() {
        if report.envelope.command == "fmt-config" {
            return emit_text(
                result["toml"]
                    .as_str()
                    .expect("configuration text")
                    .as_bytes(),
            );
        }
        if options.verbose {
            eprintln!(
                "qlifmt processed {} source file(s).",
                result["source_count"].as_u64().unwrap_or(0)
            );
        }
        let configured_file_list = report.envelope.command == "fmt"
            && options.emit.unwrap_or_default() == EmitMode::Files
            && result["format_config"]["settings"]["print_misformatted_file_names"] == true;
        if (options.files_with_diff || configured_file_list)
            && (report.exit_code == 0
                || report
                    .envelope
                    .diagnostics
                    .iter()
                    .all(|item| item.severity != "error" || item.id == "formatting_required"))
        {
            let files = result["changed_files"].as_array().expect("changed paths");
            let mut text = String::new();
            for file in files {
                text.push_str(file.as_str().expect("changed path"));
                text.push('\n');
            }
            return emit_preview(text.as_bytes(), &report);
        }
        if !options.check && options.emit != Some(EmitMode::Diff) {
            if let Some(text) = result.get("formatted").and_then(|value| value.as_str()) {
                return emit_preview(text.as_bytes(), &report);
            }
        }
        let color = match options.color.as_deref() {
            Some("always") => true,
            Some("never") => false,
            _ => io::stdout().is_terminal(),
        };
        if color {
            if let Some(diff) = result["diff"].as_str().filter(|diff| !diff.is_empty()) {
                let mut colored = String::with_capacity(diff.len());
                for line in diff.split_inclusive('\n') {
                    let prefix = match line.as_bytes().first() {
                        Some(b'+') => "\x1b[32m",
                        Some(b'-') => "\x1b[31m",
                        Some(b'@') => "\x1b[36m",
                        _ => {
                            colored.push_str(line);
                            continue;
                        }
                    };
                    colored.push_str(prefix);
                    colored.push_str(line.trim_end_matches('\n'));
                    colored.push_str("\x1b[0m\n");
                }
                report.envelope.result.as_mut().expect("formatted result")["diff"] = json!(colored);
            }
        }
    }
    if options.emit == Some(EmitMode::Diff) && !options.check && report.exit_code == 0 {
        let text = report
            .envelope
            .result
            .as_ref()
            .and_then(|result| result["diff"].as_str())
            .unwrap_or_default();
        return emit_preview(text.as_bytes(), &report);
    }
    if !options.check
        && (report.envelope.command == BUFFER_COMMAND
            || options.emit.is_some_and(|mode| mode != EmitMode::Files)
            || options.files_with_diff)
    {
        report.envelope.result = None;
    }
    if options.quiet && report.exit_code == 0 {
        report.envelope.result = None;
    }
    emit(report, false)
}

fn emit_preview(text: &[u8], report: &Report) -> ExitCode {
    if let Err(error) = support::report::emit_diagnostics(&report.envelope.diagnostics) {
        eprintln!("Could not write formatter diagnostics: {error}");
        return ExitCode::FAILURE;
    }
    let written = emit_text(text);
    if written == ExitCode::SUCCESS {
        ExitCode::from(report.exit_code)
    } else {
        written
    }
}

fn emit_text(text: &[u8]) -> ExitCode {
    match io::stdout().lock().write_all(text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Could not write formatter output: {error}");
            ExitCode::FAILURE
        }
    }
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
    execute(&options, verify)
}

fn execute(
    options: &Options,
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Report {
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
    if let Some(mode) = options.print_config {
        return print_config(options, mode, &identity);
    }
    let paths = match &options.input {
        Some(Input::Paths(paths)) => paths,
        Some(Input::Stdin) => return format_buffer(options, &identity, verify),
        None => return usage("An input path is required."),
    };
    let input = if let [root] = paths.as_slice() {
        let selected = match SourcePath::inspect(root) {
            Ok(selected) => selected,
            Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
        };
        if selected.is_directory() && options.single_source_options() {
            return usage("Editor options and --emit=stdout require one .qli file or stdin.");
        }
        selected.capture()
    } else if options.single_source_options() {
        return usage("Editor options and --emit=stdout require one .qli file or stdin.");
    } else {
        inputs::capture_files(paths)
    };
    let input = match input {
        Ok(input) => input,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    let settings = match Resolved::capture(
        options.config.as_deref(),
        Some(&input.original_root),
        &options.overrides,
        options.style,
    ) {
        Ok(settings) => settings,
        Err(error) => return Report::fail(FORMAT, "fmt", error, 1),
    };
    let sources = &input.sources;
    let (mut report, formatted) = match prepare(sources, options, &settings, &identity, "fmt") {
        Ok(prepared) => prepared,
        Err(report) => return *report,
    };
    if options.preview_mode() {
        return preview(report, sources, &formatted, options, || verify(&identity));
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
    match apply_prepared(
        &input.original_root,
        sources.files(),
        &formatted,
        options.backup,
        || verify(&identity),
    ) {
        Ok(updated) => result["updated_files"] = json!(updated),
        Err(failure) => {
            result["updated_files"] = json!(failure.updated_files);
            return bound_failure(report, failure.diagnostic);
        }
    }
    report
}

impl FormatConfiguration {
    pub fn candidates(
        &self,
        original: &Files,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Files, Diagnostic> {
        format_candidates(original, self.layout, diagnostics)
    }
}

fn prepare(
    sources: &FrozenSources,
    options: &Options,
    settings: &Resolved,
    identity: &ToolIdentity,
    command: &str,
) -> Result<(Report, Files), Box<Report>> {
    let style = settings.layout.style;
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
    if command == BUFFER_COMMAND || options.emit == Some(EmitMode::Stdout) {
        result["formatted"] = serde_json::Value::Null;
    }
    if settings.changed() || options.edits || options.line_range.is_some() {
        result["format_config"] = settings.metadata();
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
        if settings.layout.transforms_tokens() {
            report.envelope.diagnostics.push(transforms::skipped(
                "Token-changing operations require a whole-file selection.".into(),
            ));
        }
        let (label, bytes) = sources.files().first_key_value().expect("single source");
        let allow_recovery = options.edits && !options.check;
        formatter::format_selected_lines(label, bytes, settings.layout, requested, allow_recovery)
            .map(|selection| {
                if let Some(warning) = selection.recovery {
                    report.envelope.diagnostics.push(warning);
                }
                (
                    Files::from([(label.clone(), selection.candidate)]),
                    Some(selection.expanded),
                )
            })
    } else {
        settings
            .candidates(sources.files(), &mut report.envelope.diagnostics)
            .map(|files| (files, None))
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

fn format_candidates(
    original: &Files,
    settings: Settings,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Files, Diagnostic> {
    if settings.disable_all_formatting || !settings.transforms_tokens() {
        return formatter::format_files_with_settings(original, settings);
    }
    let mut rewritten = Files::new();
    for (label, bytes) in original {
        let source = source_text(label, bytes)?;
        let candidate = transforms::rewrite(label, source, settings, diagnostics)?;
        rewritten.insert(label.clone(), candidate.into_bytes());
    }
    formatter::format_files_with_settings(&rewritten, settings)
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
    let settings = match Resolved::capture(
        options.config.as_deref(),
        None,
        &options.overrides,
        options.style,
    ) {
        Ok(settings) => settings,
        Err(error) => return Report::fail(FORMAT, BUFFER_COMMAND, error, 1),
    };
    let (report, formatted) = match prepare(&sources, options, &settings, identity, BUFFER_COMMAND)
    {
        Ok(prepared) => prepared,
        Err(report) => return *report,
    };
    preview(report, &sources, &formatted, options, || verify(identity))
}

fn preview(
    mut report: Report,
    sources: &FrozenSources,
    formatted: &Files,
    options: &Options,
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
    if result.get("formatted").is_some() {
        let text = std::str::from_utf8(formatted.first_key_value().expect("single candidate").1)
            .expect("validated UTF-8 candidate");
        result["formatted"] = json!(text);
    }
    if result["check"] == true {
        return check(report, sources.files(), formatted);
    }
    if options.emit == Some(EmitMode::Diff) {
        result["diff"] = json!(diff(sources.files(), formatted));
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
