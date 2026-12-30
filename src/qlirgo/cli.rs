//! Parse qlirgo command arguments without loading manifests or sources.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::qlidoc_engine::{OutputFormat, output_format_argument};
use crate::qlifmt_engine::{FormatStyle, style_argument};
use crate::qlilint_engine::policy::ScopeReporting;
use crate::report::{Diagnostic, path_argument};

use super::request::{DocumentTestSelection, QrateOperation, Request, Scaffold, SourceSelection};

pub(super) const HELP: &str = "qlirgo new PATH [--name NAME] [--format=json]\nqlirgo init [PATH] [--name NAME] [--format=json]\nqlirgo metadata [--manifest-path=PATH] [--format=json]\nqlirgo doctor [--format=json]\nqlirgo qualification-trial ABSOLUTE_DIRECTORY sha256:DIGEST --format=json (Unix release verifier only)\nqlirgo set-version VERSION [--dry-run] [--manifest-path=PATH] [--format=json]\nqlirgo check [--locked|--trial] [--manifest-path=PATH] [--format=json]\nqlirgo lock [--update] [--manifest-path=PATH] [--format=json]\nqlirgo build|test [--manifest-path=PATH] [--format=json]\nqlirgo lint [source-root] [--manifest-path=PATH] [--qlilint=PATH] [--lint-config=PATH] [--report-unmatched-scopes|--deny-unmatched-scopes] [--deny-warnings] [--format=json]\nqlirgo lint --review [--root-only] [--manifest-path=PATH] [--lint-config=PATH] [--baseline=PATH|--preview|--apply=PATH --finding=ID ...] [--deny-warnings|--deny-new-warnings] [--format=json]\nqlirgo fmt [source-root] [--manifest-path=PATH] [--qlifmt=PATH] [--style=standard|legacy] [--config=PATH] [--config-option=KEY=VALUE] [--backup|--check] [--format=json]\nqlirgo doc [--manifest-path=PATH] [--qlidoc=PATH] [--output-format=markdown|html|both] [--document-private-items] [--include-source] [--include-proofs] [--format=json]\nqlirgo doc --test [file.md|--manifest-path=PATH] [--format=json]\nqlirgo --help|--version [--format=json]\nPath options also accept --option PATH.\nStandalone source roots and --manifest-path are mutually exclusive.\nUse qlilint --list-rules to inspect advisory rule policy.\nQlirgo manages Qleisli qrates. Install the Rust tools from a prebuilt GitHub release or with Cargo outside qlirgo commands.";

#[derive(Default)]
struct Options {
    command: String,
    manifest: Option<PathBuf>,
    source: Option<PathBuf>,
    project_name: Option<String>,
    project_version: Option<String>,
    dry_run: bool,
    graph_mode: Option<String>,
    review: bool,
    root_only: bool,
    preview: bool,
    apply: Option<PathBuf>,
    findings: Vec<String>,
    baseline: Option<PathBuf>,
    deny_new_warnings: bool,
    qlilint: Option<PathBuf>,
    lint_config: Option<PathBuf>,
    scope_reporting: ScopeReporting,
    qlifmt: Option<PathBuf>,
    style: Option<FormatStyle>,
    config: Option<PathBuf>,
    format_overrides: Vec<String>,
    backup: bool,
    qlidoc: Option<PathBuf>,
    deny_warnings: bool,
    check: bool,
    document_private_items: bool,
    doc_format: Option<OutputFormat>,
    include_source: bool,
    include_proofs: bool,
    doc_test: bool,
}

fn usage(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("invalid_arguments", "usage", message)
}

pub(super) fn parse(args: &[OsString]) -> Result<Request, Diagnostic> {
    #[cfg(unix)]
    if args.first().is_some_and(|arg| arg == "qualification-trial") {
        let invalid = || {
            usage("Expected qualification-trial ABSOLUTE_DIRECTORY sha256:DIGEST --format=json.")
        };
        let [_, directory, pin, format] = args else {
            return Err(invalid());
        };
        let directory = PathBuf::from(directory.to_str().ok_or_else(invalid)?);
        let pin = pin.to_str().ok_or_else(invalid)?;
        if !directory.is_absolute()
            || !super::qualification::digest_text(pin)
            || format != "--format=json"
        {
            return Err(invalid());
        }
        return Ok(Request::QualificationTrial {
            directory,
            control_sha256: pin.into(),
        });
    }
    let mut options = Options::default();
    let mut format_seen = false;
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let arg = arg
            .to_str()
            .ok_or_else(|| usage("Arguments must be UTF-8."))?;
        if arg == "--format=json" {
            if format_seen {
                return Err(usage("--format=json may only be supplied once."));
            }
            format_seen = true;
        } else if arg == "--help" || arg == "--version" {
            if !options.command.is_empty() {
                let mut d = usage("--help and --version must be used without a command.");
                d.suggestion = Some("Use qlirgo --help or qlirgo --version.".into());
                return Err(d);
            }
            options.command = arg[2..].into();
        } else if arg == "--manifest-path" || arg.starts_with("--manifest-path=") {
            if options.manifest.is_some() {
                return Err(usage("--manifest-path requires one nonempty path."));
            }
            options.manifest =
                Some(path_argument("--manifest-path", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--dry-run" {
            if std::mem::replace(&mut options.dry_run, true) {
                return Err(usage("--dry-run may only be supplied once."));
            }
        } else if arg == "--name" || arg.starts_with("--name=") {
            if options.project_name.is_some() {
                return Err(usage("--name may only be supplied once."));
            }
            let name = if arg == "--name" {
                remaining
                    .next()
                    .and_then(|value| value.to_str())
                    .filter(|value| !value.starts_with('-'))
            } else {
                arg.strip_prefix("--name=")
            }
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                usage(
                    "--name requires a nonempty UTF-8 qrate name. Use --name=NAME or --name NAME.",
                )
            })?;
            if !super::manifest::valid_qrate_name(name) {
                return Err(usage(super::manifest::QRATE_NAME_RULE));
            }
            options.project_name = Some(name.into());
        } else if arg == "--qlilint" || arg.starts_with("--qlilint=") {
            if options.qlilint.is_some() {
                return Err(usage("--qlilint requires one nonempty path."));
            }
            options.qlilint = Some(path_argument("--qlilint", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--lint-config" || arg.starts_with("--lint-config=") {
            if options.lint_config.is_some() {
                return Err(usage("--lint-config requires one nonempty path."));
            }
            options.lint_config =
                Some(path_argument("--lint-config", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--qlifmt" || arg.starts_with("--qlifmt=") {
            if options.qlifmt.is_some() {
                return Err(usage("--qlifmt requires one nonempty path."));
            }
            options.qlifmt = Some(path_argument("--qlifmt", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--qlidoc" || arg.starts_with("--qlidoc=") {
            if options.qlidoc.is_some() {
                return Err(usage("--qlidoc requires one nonempty path."));
            }
            options.qlidoc = Some(path_argument("--qlidoc", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--config" || arg.starts_with("--config=") {
            if options.config.is_some() {
                return Err(usage("--config may only be supplied once."));
            }
            options.config = Some(path_argument("--config", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--config-option" || arg.starts_with("--config-option=") {
            let value = if arg == "--config-option" {
                remaining
                    .next()
                    .and_then(|value| value.to_str())
                    .filter(|value| !value.starts_with('-'))
            } else {
                arg.strip_prefix("--config-option=")
            };
            options.format_overrides.push(
                value
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| usage("--config-option requires KEY=VALUE."))?
                    .into(),
            );
        } else if arg == "--backup" {
            if options.backup {
                return Err(usage("--backup may only be supplied once."));
            }
            options.backup = true;
        } else if arg == "--style" || arg.starts_with("--style=") {
            if options.style.is_some() {
                return Err(usage("--style may only be supplied once."));
            }
            options.style = Some(style_argument(arg, &mut remaining).map_err(usage)?);
        } else if matches!(arg, "--trial" | "--locked" | "--update") {
            if options.graph_mode.replace(arg.to_owned()).is_some() {
                return Err(usage(
                    "Select at most one of --locked, --trial or --update.",
                ));
            }
        } else if arg == "--check" {
            if options.check {
                return Err(usage("--check may only be supplied once."));
            }
            options.check = true;
        } else if arg == "--output-format" || arg.starts_with("--output-format=") {
            if options.doc_format.is_some() {
                return Err(usage("--output-format may only be supplied once."));
            }
            options.doc_format = Some(output_format_argument(arg, &mut remaining).map_err(usage)?);
        } else if arg == "--include-source" {
            if std::mem::replace(&mut options.include_source, true) {
                return Err(usage("--include-source may only be supplied once."));
            }
        } else if arg == "--test" {
            if std::mem::replace(&mut options.doc_test, true) {
                return Err(usage("--test may only be supplied once."));
            }
        } else if arg == "--include-proofs" {
            if std::mem::replace(&mut options.include_proofs, true) {
                return Err(usage("--include-proofs may only be supplied once."));
            }
        } else if arg == "--document-private-items" {
            if options.document_private_items {
                return Err(usage("--document-private-items may only be supplied once."));
            }
            options.document_private_items = true;
        } else if matches!(arg, "--report-unmatched-scopes" | "--deny-unmatched-scopes") {
            if options.scope_reporting != ScopeReporting::Ignore {
                return Err(usage("Select one unmatched-scope option only once."));
            }
            options.scope_reporting = if arg == "--deny-unmatched-scopes" {
                ScopeReporting::Deny
            } else {
                ScopeReporting::Report
            };
        } else if arg == "--root-only" {
            if std::mem::replace(&mut options.root_only, true) {
                return Err(usage("--root-only may only be supplied once."));
            }
        } else if arg == "--review" {
            if std::mem::replace(&mut options.review, true) {
                return Err(usage("--review may only be supplied once."));
            }
        } else if arg == "--preview" {
            if std::mem::replace(&mut options.preview, true) {
                return Err(usage("--preview may only be supplied once."));
            }
        } else if arg == "--apply" || arg.starts_with("--apply=") {
            if options.apply.is_some() {
                return Err(usage("--apply requires one saved review path."));
            }
            options.apply = Some(path_argument("--apply", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--finding" || arg.starts_with("--finding=") {
            let id = arg
                .strip_prefix("--finding=")
                .or_else(|| remaining.next()?.to_str())
                .unwrap_or_default();
            if !id.strip_prefix("sha256:").is_some_and(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }) || options.findings.iter().any(|seen| seen == id)
            {
                return Err(usage(
                    "--finding requires a distinct finding ID from the preview.",
                ));
            }
            options.findings.push(id.into());
        } else if arg == "--baseline" || arg.starts_with("--baseline=") {
            if options.baseline.is_some() {
                return Err(usage("--baseline requires one nonempty path."));
            }
            options.baseline =
                Some(path_argument("--baseline", arg, &mut remaining).map_err(usage)?);
        } else if arg == "--deny-new-warnings" {
            if std::mem::replace(&mut options.deny_new_warnings, true) {
                return Err(usage("--deny-new-warnings may only be supplied once."));
            }
        } else if arg == "--deny-warnings" {
            if options.deny_warnings {
                return Err(usage("--deny-warnings may only be supplied once."));
            }
            options.deny_warnings = true;
        } else if matches!(arg, "--workspace" | "-p" | "--package") || arg.starts_with("--package=")
        {
            let mut diagnostic = usage(format!("Unsupported workspace option: {arg}"));
            diagnostic.suggestion = Some(super::manifest::WORKSPACE_HINT.into());
            return Err(diagnostic);
        } else if arg.starts_with('-') {
            let mut diagnostic = usage(format!("Unknown option: {arg}"));
            if arg == "-V" {
                diagnostic.suggestion = Some("Use qlirgo --version.".into());
            }
            return Err(diagnostic);
        } else if options.command.is_empty() {
            if ![
                "check",
                "lock",
                "build",
                "lint",
                "fmt",
                "test",
                "doc",
                "new",
                "init",
                "metadata",
                "doctor",
                "set-version",
            ]
            .contains(&arg)
            {
                let mut diagnostic = usage(format!("Unknown command: {arg}"));
                diagnostic.suggestion = Some(match arg {
                    "add" => "Edit [dependencies] in the local Qlirgo.toml, for example gates = { path = \"../gates\" }. Run qlirgo check --trial, then qlirgo lock --update.",
                    "remove" => "Remove the entry from [dependencies] in Qlirgo.toml, then run qlirgo check --trial and qlirgo lock --update.",
                    "update" => "Review local changes with qlirgo check --trial, then run qlirgo lock --update.",
                    "clippy" => "Use qlirgo lint.",
                    "run" | "sample" => "Use qleisli run or qleisli sample for a single qrate without dependencies. Graph execution is tracked in qlirgo #347 (v0.4.4).",
                    "clean" => "To clean generated output, remove target/qlirgo and target/qlidoc.",
                    "install" | "publish" => "Qlirgo supports local path dependencies only. Use a local Qlirgo.toml with check, lock, build, lint, fmt, doc, or test. Install the Rust tools from a prebuilt GitHub release or with Cargo outside qlirgo operations. See https://github.com/MGYamada/qlirgo#installation.",
                    _ => "Use qlirgo --help to see supported commands.",
                }.into());
                return Err(diagnostic);
            }
            options.command = arg.into();
        } else if options.command == "set-version" && options.project_version.is_none() {
            if !super::manifest::valid_qrate_version(arg) {
                return Err(usage(
                    "Expected a canonical MAJOR.MINOR.PATCH qrate version with an optional prerelease suffix.",
                ));
            }
            options.project_version = Some(arg.into());
        } else if ["lint", "fmt", "doc", "new", "init"].contains(&options.command.as_str())
            && options.source.is_none()
            && !arg.is_empty()
        {
            options.source = Some(PathBuf::from(arg));
        } else {
            return Err(usage(format!("Unexpected argument: {arg}")));
        }
    }
    if options.command.is_empty() {
        return Err(usage("A command is required. Use qlirgo --help."));
    }
    match (options.command.as_str(), options.graph_mode.as_deref()) {
        (_, None) | ("check", Some("--locked" | "--trial")) | ("lock", Some("--update")) => {}
        _ => {
            return Err(usage(
                "Use --locked or --trial with check, and --update with lock.",
            ));
        }
    }
    if options.dry_run && options.command != "set-version" {
        return Err(usage("--dry-run applies only to set-version."));
    }
    if options.project_name.is_some() && !matches!(options.command.as_str(), "new" | "init") {
        return Err(usage("--name applies only to new and init."));
    }
    if matches!(options.command.as_str(), "new" | "init") && options.manifest.is_some() {
        return Err(usage(
            "new and init take a project directory, not --manifest-path.",
        ));
    }
    if options.source.is_some() && options.manifest.is_some() {
        let message = if options.command == "doc" {
            "A standalone Markdown file cannot be combined with --manifest-path."
        } else {
            "A standalone source root cannot be combined with --manifest-path; select either a source root or a qrate manifest."
        };
        return Err(usage(message));
    }
    if options.root_only && !options.review {
        return Err(usage("--root-only requires lint --review."));
    }
    if options.baseline.is_some() && !options.review {
        return Err(usage("--baseline requires lint --review."));
    }
    if (options.preview || options.apply.is_some())
        && (!options.review || options.baseline.is_some())
    {
        return Err(usage(
            "Use --preview or --apply with lint --review and without --baseline.",
        ));
    }
    if (options.preview && options.apply.is_some())
        || options.apply.is_some() == options.findings.is_empty()
    {
        return Err(usage(
            "Choose --preview, or use --apply PATH with one or more --finding IDs.",
        ));
    }
    if options.deny_new_warnings && (options.baseline.is_none() || options.deny_warnings) {
        return Err(usage(
            "Use --deny-new-warnings with --baseline and without --deny-warnings.",
        ));
    }
    if options.review
        && (options.command != "lint"
            || options.source.is_some()
            || options.qlilint.is_some()
            || options.scope_reporting != ScopeReporting::Ignore)
    {
        return Err(usage(
            "Use lint --review on a managed qrate without --qlilint or unmatched-scope flags.",
        ));
    }
    if options.command != "lint"
        && (options.qlilint.is_some()
            || options.lint_config.is_some()
            || options.scope_reporting != ScopeReporting::Ignore
            || options.deny_warnings)
    {
        return Err(usage(
            "--qlilint, --lint-config, --report-unmatched-scopes, --deny-unmatched-scopes, and --deny-warnings apply only to lint.",
        ));
    }
    if options.scope_reporting != ScopeReporting::Ignore && options.lint_config.is_none() {
        return Err(usage(format!(
            "{} requires --lint-config.",
            options.scope_reporting.flag()
        )));
    }
    if options.command != "fmt"
        && (options.qlifmt.is_some()
            || options.style.is_some()
            || options.check
            || options.config.is_some()
            || !options.format_overrides.is_empty()
            || options.backup)
    {
        return Err(usage("Formatter options apply only to fmt."));
    }
    if options.backup && options.check {
        return Err(usage("--backup cannot be combined with --check."));
    }
    if options.command == "doc" {
        if options.source.is_some() && !options.doc_test {
            return Err(usage("qlirgo doc accepts a Markdown path with --test."));
        }
        if options.doc_test
            && options
                .source
                .as_ref()
                .is_some_and(|path| path.extension().is_none_or(|extension| extension != "md"))
        {
            return Err(usage("qlirgo doc --test expects a .md file."));
        }
        if options.doc_test
            && (options.qlidoc.is_some()
                || options.document_private_items
                || options.doc_format.is_some()
                || options.include_source
                || options.include_proofs)
        {
            return Err(usage(
                "--test cannot be combined with documentation rendering options.",
            ));
        }
    }
    if options.command != "doc"
        && (options.qlidoc.is_some()
            || options.document_private_items
            || options.doc_format.is_some()
            || options.include_source
            || options.include_proofs
            || options.doc_test)
    {
        return Err(usage("Documentation options apply only to doc."));
    }
    if (options.include_source || options.include_proofs)
        && options.doc_format.unwrap_or_default() == OutputFormat::Markdown
    {
        return Err(usage(
            "--include-source and --include-proofs require HTML output.",
        ));
    }
    if ["help", "version", "doctor"].contains(&options.command.as_str())
        && options.manifest.is_some()
    {
        return Err(usage("--manifest-path requires a qrate command."));
    }
    if matches!(options.command.as_str(), "new" | "init") {
        let kind = if options.command == "new" {
            Scaffold::New
        } else {
            Scaffold::Init
        };
        let path = match options.source {
            Some(path) => path,
            None if matches!(kind, Scaffold::Init) => PathBuf::from("."),
            None => return Err(usage("new requires a project directory.")),
        };
        return Ok(Request::Scaffold {
            kind,
            path,
            name: options.project_name,
        });
    }
    let input = match options.source {
        Some(root) => SourceSelection::Standalone(root),
        None => SourceSelection::Qrate {
            manifest: options.manifest.clone(),
        },
    };
    Ok(match options.command.as_str() {
        "help" => Request::Help,
        "version" => Request::Version,
        "doctor" => Request::Doctor,
        "set-version" => Request::SetVersion {
            manifest: options.manifest,
            version: options
                .project_version
                .ok_or_else(|| usage("set-version requires VERSION."))?,
            dry_run: options.dry_run,
        },
        "metadata" => Request::Metadata {
            manifest: options.manifest,
        },
        "check" | "lock" | "build" | "test" => Request::Qrate {
            operation: match options.command.as_str() {
                "check" if options.graph_mode.as_deref() == Some("--trial") => {
                    QrateOperation::Trial
                }
                "check" => QrateOperation::Check,
                "lock" => QrateOperation::Lock {
                    update: options.graph_mode.is_some(),
                },
                "build" => QrateOperation::Build,
                _ => QrateOperation::Test,
            },
            manifest: options.manifest,
        },
        "lint" => Request::Lint {
            review: options.review.then_some(super::request::ReviewSelection {
                root_only: options.root_only,
                baseline: options.baseline,
                deny_new_warnings: options.deny_new_warnings,
                action: if let Some(path) = options.apply {
                    super::request::ReviewAction::Apply {
                        path,
                        findings: options.findings,
                    }
                } else if options.preview {
                    super::request::ReviewAction::Preview
                } else {
                    super::request::ReviewAction::Inspect
                },
            }),
            input,
            executable: options.qlilint,
            lint_config: options.lint_config,
            scope_reporting: options.scope_reporting,
            deny_warnings: options.deny_warnings,
        },
        "fmt" => Request::Format {
            input,
            executable: options.qlifmt,
            style: options.style,
            config: options.config,
            overrides: options.format_overrides,
            check: options.check,
            backup: options.backup,
        },
        "doc" if options.doc_test => Request::DocumentTest(match input {
            SourceSelection::Standalone(path) => DocumentTestSelection::File(path),
            SourceSelection::Qrate { manifest } => DocumentTestSelection::Qrate { manifest },
        }),
        "doc" => Request::Document {
            manifest: options.manifest,
            executable: options.qlidoc,
            include_private: options.document_private_items,
            output_format: options.doc_format,
            include_source: options.include_source,
            include_proofs: options.include_proofs,
        },
        _ => return Err(usage("Unsupported command.")),
    })
}
