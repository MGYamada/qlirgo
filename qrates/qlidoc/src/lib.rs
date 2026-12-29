//! Syntax-only Qleisli documentation. Generated pages are not verification evidence.

#![forbid(unsafe_code)]

mod deploy;
pub(crate) mod examples;
mod render;

pub use crate::support;
pub use render::OutputFormat;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use qleisli::frontend::project::bundled_std;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::report::{Diagnostic, Report, ToolIdentity, path_argument, tool_info};
use support::snapshot::{Files, FrozenSources, InputDirectory, digest_files, portable_relative};
use support::source::{SourcePath, capture_markdown, capture_source, syntax_step};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMAT: &str = "qlidoc.result";
const HELP: &str = "\
qlidoc <file.qli|file.md|source-root|--stdlib> [--output=PATH] [--output-format=markdown|html|both] [--document-private-items] [--include-source] [--proofs=PATH] [--format=json]\n\
qlidoc --example-lines FILE.md --format=json\n\
qlidoc deploy SITE --target=github-pages --report=PATH --output=PATH [--format=json]\n\
qlidoc --help\n\
qlidoc --version\n\
--output and --proofs also accept space-separated paths. A .md file generates HTML.\n\
If the default output is inside the source root, use --output=PATH to write outside that root.\n\
--stdlib selects the standard library embedded in the linked Qleisli release. Markdown is the default.
\
--include-source includes complete QLI and QLT source, including private text.
\
--proofs selects a separate directory of Lean declarations.";

fn output_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("doc_output", "tool", message)
}

fn usage(message: impl Into<String>) -> Report {
    Report::fail(FORMAT, "doc", usage_error(message), 2)
}

fn usage_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("usage", "usage", message)
}

enum Input {
    Path(PathBuf),
    Markdown(PathBuf),
    Stdlib,
}

impl Input {
    fn path(&self) -> Option<&Path> {
        match self {
            Self::Path(path) | Self::Markdown(path) => Some(path),
            Self::Stdlib => None,
        }
    }
}

struct Options {
    input: Input,
    output: Option<PathBuf>,
    output_format: Option<OutputFormat>,
    include_private: bool,
    include_source: bool,
    proofs: Option<PathBuf>,
    qrate_tests: Option<PathBuf>,
    qrate_docs: Option<PathBuf>,
    qrate_name: Option<String>,
    qrate_link_roots: Option<[String; 2]>,
}

/// Extra HTML inputs and explicit source-listing selection.
#[derive(Clone, Copy)]
pub struct HtmlInputs<'a> {
    pub qlt: &'a Files,
    pub proofs: Option<&'a Files>,
    pub include_source: bool,
}

impl HtmlInputs<'_> {
    pub fn identity(&self, source_id: &str, include_private: bool, format: OutputFormat) -> String {
        ReferenceInputs {
            html: *self,
            qrate_tests: &Files::new(),
            markdown: &Files::new(),
            qrate_name: None,
            qrate_link_roots: None,
        }
        .identity(source_id, include_private, format)
    }
}

pub(crate) struct ReferenceInputs<'a> {
    pub html: HtmlInputs<'a>,
    pub qrate_tests: &'a Files,
    pub markdown: &'a Files,
    pub qrate_name: Option<&'a str>,
    // Source and documentation roots, relative to the owning qrate.
    pub qrate_link_roots: Option<[&'a str; 2]>,
}

impl ReferenceInputs<'_> {
    pub(crate) fn identity(
        &self,
        source_id: &str,
        include_private: bool,
        format: OutputFormat,
    ) -> String {
        self.identity_with_std(source_id, include_private, format, None)
    }

    pub(crate) fn render(
        &self,
        files: &Files,
        include_private: bool,
        format: OutputFormat,
    ) -> Result<render::Rendered, Diagnostic> {
        render::render(files, include_private, format, None, self)
    }

    fn identity_with_std(
        &self,
        source_id: &str,
        include_private: bool,
        format: OutputFormat,
        std: Option<&render::StdReference<'_>>,
    ) -> String {
        let mut roles = Files::from([
            ("qli".into(), source_id.as_bytes().to_vec()),
            (
                "qlt".into(),
                digest_files("qlidoc.qlt.v1", self.html.qlt).into_bytes(),
            ),
            ("format".into(), format.name().as_bytes().to_vec()),
            ("include_private".into(), vec![u8::from(include_private)]),
            (
                "include_source".into(),
                vec![u8::from(self.html.include_source)],
            ),
        ]);
        if !self.qrate_tests.is_empty() {
            roles.insert(
                "qrate_tests".into(),
                digest_files("qlidoc.qlt.v1", self.qrate_tests).into_bytes(),
            );
        }
        if !self.markdown.is_empty() {
            roles.insert(
                "markdown".into(),
                digest_files("qlidoc.markdown.v1", self.markdown).into_bytes(),
            );
        }
        if let Some(name) = self.qrate_name.filter(|_| format != OutputFormat::Markdown) {
            roles.insert("qrate_name".into(), name.as_bytes().to_vec());
        }
        if let Some([source, docs]) = self.qrate_link_roots {
            roles.insert("qrate_source_root".into(), source.as_bytes().to_vec());
            roles.insert("qrate_docs_root".into(), docs.as_bytes().to_vec());
        }
        if let Some(proofs) = self.html.proofs {
            roles.insert(
                "lean".into(),
                digest_files("qlidoc.lean.v1", proofs).into_bytes(),
            );
        }
        if let Some(std) = std {
            roles.insert(
                "bundled_std".into(),
                serde_json::to_vec(std.identity).expect("serializable std identity"),
            );
            roles.insert("stdlib_evidence".into(), std.evidence_id().into_bytes());
        }
        digest_files("qlidoc.documentation.v1", &roles)
    }
}

pub fn output_format_argument<'a>(
    argument: &'a str,
    remaining: &mut impl Iterator<Item = &'a OsString>,
) -> Result<OutputFormat, &'static str> {
    let value = if argument == "--output-format" {
        remaining.next().and_then(|value| value.to_str())
    } else {
        argument.strip_prefix("--output-format=")
    };
    value
        .and_then(OutputFormat::parse)
        .ok_or("--output-format requires markdown, html, or both.")
}

fn options(args: &[OsString]) -> Result<Options, Diagnostic> {
    let mut input = None;
    let mut output = None;
    let mut output_format = None;
    let mut include_private = false;
    let mut include_source = false;
    let mut proofs = None;
    let mut qrate_tests = None;
    let mut qrate_docs = None;
    let mut qrate_name = None;
    let mut qrate_link_roots = None;
    let mut json_mode = false;
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        if arg.to_str().is_none() {
            return Err(usage_error("Arguments must be UTF-8."));
        }
        if arg.is_empty() {
            return Err(usage_error("The input path must not be empty."));
        }
        if arg == "--format=json" {
            if json_mode {
                return Err(usage_error("--format=json may only be specified once."));
            }
            json_mode = true;
        } else if arg == "--stdlib" {
            if input.is_some() {
                return Err(usage_error("Select --stdlib or one source file or root."));
            }
            input = Some(Input::Stdlib);
        } else if let Some(value) = arg
            .to_str()
            .filter(|value| *value == "--output-format" || value.starts_with("--output-format="))
        {
            if output_format.is_some() {
                return Err(usage_error("--output-format may only be specified once."));
            }
            output_format =
                Some(output_format_argument(value, &mut remaining).map_err(usage_error)?);
        } else if arg == "--document-private-items" {
            if include_private {
                return Err(usage_error(
                    "--document-private-items may only be specified once.",
                ));
            }
            include_private = true;
        } else if arg == "--include-source" {
            if std::mem::replace(&mut include_source, true) {
                return Err(usage_error("--include-source may only be specified once."));
            }
        } else if arg == "--proofs"
            || arg
                .to_str()
                .is_some_and(|value| value.starts_with("--proofs="))
        {
            if proofs.is_some() {
                return Err(usage_error("--proofs may only be specified once."));
            }
            proofs = Some(
                path_argument(
                    "--proofs",
                    arg.to_str().expect("UTF-8 argument"),
                    &mut remaining,
                )
                .map_err(usage_error)?,
            );
        } else if let Some(arg) = arg
            .to_str()
            .filter(|arg| *arg == "--qrate-tests" || arg.starts_with("--qrate-tests="))
        {
            if qrate_tests.is_some() {
                return Err(usage_error("--qrate-tests may only be specified once."));
            }
            qrate_tests =
                Some(path_argument("--qrate-tests", arg, &mut remaining).map_err(usage_error)?);
        } else if let Some(arg) = arg
            .to_str()
            .filter(|arg| *arg == "--qrate-docs" || arg.starts_with("--qrate-docs="))
        {
            if qrate_docs.is_some() {
                return Err(usage_error("--qrate-docs may only be specified once."));
            }
            qrate_docs =
                Some(path_argument("--qrate-docs", arg, &mut remaining).map_err(usage_error)?);
        } else if let Some(name) = arg
            .to_str()
            .and_then(|arg| arg.strip_prefix("--qrate-name="))
        {
            if name.is_empty() || qrate_name.replace(name.to_owned()).is_some() {
                return Err(usage_error("--qrate-name requires one nonempty name."));
            }
        } else if let Some(roots) = arg
            .to_str()
            .and_then(|arg| arg.strip_prefix("--qrate-link-roots="))
        {
            let roots: [String; 2] = serde_json::from_str(roots).map_err(|_| {
                usage_error("--qrate-link-roots requires two qrate-relative paths.")
            })?;
            if qrate_link_roots.is_some()
                || roots.iter().any(|root| {
                    portable_relative(Path::new(root)).ok().as_deref() != Some(root.as_str())
                })
            {
                return Err(usage_error(
                    "--qrate-link-roots requires one pair of canonical paths.",
                ));
            }
            qrate_link_roots = Some(roots);
        } else if arg == "--output"
            || arg
                .to_str()
                .is_some_and(|value| value.starts_with("--output="))
        {
            if output.is_some() {
                return Err(usage_error("--output requires one nonempty path."));
            }
            output = Some(
                path_argument(
                    "--output",
                    arg.to_str().expect("UTF-8 argument"),
                    &mut remaining,
                )
                .map_err(usage_error)?,
            );
        } else if arg.to_str().is_some_and(|s| s.starts_with('-')) {
            return Err(usage_error("Unknown option; see qlidoc --help."));
        } else if input.is_some() {
            return Err(usage_error("Select --stdlib or one source file or root."));
        } else {
            let path = PathBuf::from(arg);
            input = Some(
                if path.extension().is_some_and(|extension| extension == "md") && !path.is_dir() {
                    Input::Markdown(path)
                } else {
                    Input::Path(path)
                },
            );
        }
    }
    let input = input.ok_or_else(|| usage_error("Select --stdlib or one source file or root."))?;
    if matches!(input, Input::Markdown(_)) {
        if output_format.is_some_and(|format| format != OutputFormat::Html) {
            return Err(usage_error("Markdown file inputs require HTML output."));
        }
        if include_private
            || include_source
            || proofs.is_some()
            || qrate_tests.is_some()
            || qrate_docs.is_some()
        {
            return Err(usage_error(
                "Source and qrate reference options require a QLI input.",
            ));
        }
        output_format = Some(OutputFormat::Html);
    }
    if output_format.unwrap_or_default() == OutputFormat::Markdown
        && (include_source || proofs.is_some())
    {
        return Err(usage_error(
            "--include-source and --proofs require HTML output.",
        ));
    }
    if matches!(input, Input::Stdlib) && proofs.is_some() {
        return Err(usage_error("--proofs cannot be combined with --stdlib."));
    }
    if qrate_tests.is_some()
        && (matches!(input, Input::Stdlib)
            || output_format.unwrap_or_default() == OutputFormat::Markdown)
    {
        return Err(usage_error(
            "--qrate-tests requires HTML output for a path input.",
        ));
    }
    if (qrate_docs.is_some() || qrate_name.is_some() || qrate_link_roots.is_some())
        && (!matches!(input, Input::Path(_))
            || output_format.unwrap_or_default() == OutputFormat::Markdown)
    {
        return Err(usage_error(
            "Qrate documentation options require HTML output for a QLI input.",
        ));
    }
    Ok(Options {
        input,
        output,
        output_format,
        include_private,
        include_source,
        proofs,
        qrate_tests,
        qrate_docs,
        qrate_name,
        qrate_link_roots,
    })
}

/// Execute the CLI against captured source bytes; no Qleisli checker or host backend runs.
pub fn run(args: &[OsString]) -> Report {
    run_with_verifier(args, ToolIdentity::verify)
}

fn run_with_verifier(
    args: &[OsString],
    verify: impl FnOnce(&ToolIdentity) -> Result<(), Diagnostic>,
) -> Report {
    let special: Vec<_> = args.iter().filter(|arg| *arg != "--format=json").collect();
    if special.first().is_some_and(|arg| *arg == "--example-lines") {
        if special.len() != 2 || args.len() != 3 || !support::report::json_requested(args) {
            return usage("Use qlidoc --example-lines FILE.md --format=json.");
        }
        let capture = || -> Result<Value, Diagnostic> {
            let tool = ToolIdentity::capture("qlidoc", VERSION)?;
            let files = capture_markdown(Path::new(special[1]))?;
            let bytes = files
                .values()
                .next()
                .ok_or_else(|| output_error("Missing Markdown input."))?;
            let source = std::str::from_utf8(bytes)
                .map_err(|_| output_error("Markdown input must be UTF-8."))?;
            let lines = examples::annotation_lines(source);
            verify(&tool)?;
            Ok(
                json!({"tool":tool.to_value(), "lines":lines, "markdown_id":digest_files("qlidoc.markdown.v1", &files)}),
            )
        };
        return match capture() {
            Ok(result) => Report::ok(FORMAT, "example-lines", result),
            Err(error) => Report::fail(FORMAT, "example-lines", error, 1),
        };
    }
    if special.first().is_some_and(|arg| *arg == "deploy")
        && (!Path::new("deploy").exists()
            || special[1..].iter().any(|arg| {
                arg.to_str().is_some_and(|arg| {
                    matches!(arg.split('=').next(), Some("--target" | "--report"))
                })
            }))
    {
        return deploy::run(args, verify);
    }
    if special.len() == 1 && (special[0] == "--help" || special[0] == "--version") {
        if args.iter().filter(|arg| *arg == "--format=json").count() > 1 {
            return usage("--format=json may only be specified once.");
        }
        if special[0] == "--help" {
            return Report::ok(FORMAT, "help", json!({"help":HELP}));
        }
        return match tool_info("qlidoc", VERSION) {
            Ok(tool) => Report::ok(FORMAT, "version", tool),
            Err(error) => Report::fail(FORMAT, "version", error, 1),
        };
    }
    let opts = match options(args) {
        Ok(opts) => opts,
        Err(error) => return Report::fail(FORMAT, "doc", error, 2),
    };
    let output_format = opts.output_format.unwrap_or_default();
    let captured = match &opts.input {
        Input::Path(path) => {
            capture_document_sources(path, output_format).map(|(sources, qlt)| (sources, qlt, None))
        }
        Input::Markdown(_) => {
            FrozenSources::from_files(Files::new()).map(|sources| (sources, Files::new(), None))
        }
        Input::Stdlib => capture_stdlib().map(|(sources, std)| (sources, Files::new(), Some(std))),
    };
    let (sources, qlt, std) = match captured {
        Ok(input) => input,
        Err(error) => return Report::fail(FORMAT, "doc", error, 1),
    };
    let captured_supplemental = (|| {
        let roots = [&opts.proofs, &opts.qrate_tests, &opts.qrate_docs];
        for (index, left) in roots.iter().enumerate() {
            if let Some(left) = left {
                for right in roots[index + 1..].iter().filter_map(|path| path.as_deref()) {
                    reject_input_overlap(left, right)?;
                }
            }
        }
        let markdown = match &opts.input {
            Input::Markdown(path) => capture_markdown(path)?,
            _ => capture_reference_root(&opts.input, opts.qrate_docs.as_deref(), "md")?
                .unwrap_or_default(),
        };
        Ok((
            capture_reference_root(&opts.input, opts.proofs.as_deref(), "lean")?,
            capture_reference_root(&opts.input, opts.qrate_tests.as_deref(), "qlt")?
                .unwrap_or_default(),
            markdown,
        ))
    })();
    let (proofs, qrate_tests, markdown) = match captured_supplemental {
        Ok(inputs) => inputs,
        Err(error) => return Report::fail(FORMAT, "doc", error, 1),
    };
    let html = HtmlInputs {
        qlt: &qlt,
        proofs: proofs.as_ref(),
        include_source: opts.include_source,
    };
    let reference = ReferenceInputs {
        html,
        qrate_tests: &qrate_tests,
        markdown: &markdown,
        qrate_name: opts.qrate_name.as_deref(),
        qrate_link_roots: opts
            .qrate_link_roots
            .as_ref()
            .map(|roots| [roots[0].as_str(), roots[1].as_str()]),
    };
    let std_reference = std.as_ref().map(render::StdReference::bundled);
    let documentation_id = (output_format != OutputFormat::Markdown).then(|| {
        reference.identity_with_std(
            sources.source_id(),
            opts.include_private,
            output_format,
            std_reference.as_ref(),
        )
    });
    let identity = match ToolIdentity::capture("qlidoc", VERSION) {
        Ok(identity) => identity,
        Err(error) => return Report::fail(FORMAT, "doc", error, 1),
    };
    let tool = identity.to_value();
    let mut result = json!({
        "source_count":sources.count(),
        "source_id":sources.source_id(),
        "qleisli_check":syntax_step(sources.count()),
        "tool":tool,
        "document_private_items":opts.include_private,
        "artifact_path":null,
        "files":[],
    });
    if let Some(id) = &documentation_id {
        result["documentation_input_id"] = json!(id);
        result["include_source"] = json!(html.include_source);
        result["include_proofs"] = json!(html.proofs.is_some());
    }
    if let Some(format) = opts.output_format {
        result["output_format"] = json!(format);
    }
    if let Some(std) = &std {
        result["bundled_std"] = json!(std);
    }
    let rendered = match render::render(
        sources.files(),
        opts.include_private,
        output_format,
        std_reference.as_ref(),
        &reference,
    ) {
        Ok(files) => files,
        Err(error) => return bound_failure(error, result),
    };
    let render::Rendered {
        files: rendered,
        diagnostics,
    } = rendered;
    if output_format == OutputFormat::Html {
        if let Err(error) = deploy::validate_generated(&rendered) {
            return bound_failure(error, result);
        }
    }
    let destination = if let Some(path) = &opts.output {
        resolved_output(path)
    } else {
        std::env::current_dir().map_err(|error| output_error(error.to_string()))
    };
    if let Err(error) = destination.and_then(|path| support::snapshot::require_editable_path(&path))
    {
        return bound_failure(error, result);
    }
    let output = opts.output.unwrap_or_else(|| {
        let leaf = output_format.output_leaf(opts.include_private);
        let leaf = if std.is_some() {
            format!("stdlib-{leaf}")
        } else {
            leaf
        };
        PathBuf::from("target")
            .join("qlidoc")
            .join(
                documentation_id
                    .as_deref()
                    .unwrap_or(sources.source_id())
                    .trim_start_matches("sha256:"),
            )
            .join(
                tool["executable_sha256"]
                    .as_str()
                    .unwrap_or("")
                    .trim_start_matches("sha256:"),
            )
            .join(leaf)
    });
    let output_label = match display_path(&output) {
        Ok(label) => label,
        Err(error) => return bound_failure(error, result),
    };
    result["files"] = json!(
        rendered
            .iter()
            .map(|(path, bytes)| {
                json!({"path":path,"sha256":format!("sha256:{:x}",Sha256::digest(bytes))})
            })
            .collect::<Vec<_>>()
    );
    if let Some(path) = opts.input.path() {
        if let Err(error) = reject_input_overlap(path, &output) {
            return bound_failure(error, result);
        }
    }
    for path in [
        opts.proofs.as_deref(),
        opts.qrate_tests.as_deref(),
        opts.qrate_docs.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if let Err(error) = reject_input_overlap(path, &output) {
            return bound_failure(error, result);
        }
    }
    result["artifact_path"] = json!(output_label);
    let mut report = Report::ok(FORMAT, "doc", result);
    report.envelope.diagnostics = diagnostics;
    if let Err(error) = validate_generation_report(&mut report.envelope)
        .and_then(|()| verify(&identity))
        .and_then(|()| publish(&output, &rendered))
    {
        let mut result = report.envelope.result.expect("bound documentation result");
        result["artifact_path"] = Value::Null;
        return bound_failure(error, result);
    }
    report
}

// Count the exact envelope emitted on stdout, including the final LF.
// A managed run binds its own path, tool and input before this check.
pub(crate) fn validate_generation_report(
    envelope: &mut support::report::Envelope,
) -> Result<(), Diagnostic> {
    use support::snapshot::FILE_BYTES;

    if !envelope
        .result
        .as_ref()
        .is_some_and(|value| value["output_format"] == "html")
    {
        return Ok(());
    }
    struct Remaining(u64);
    impl std::io::Write for Remaining {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len() as u64)
                .ok_or_else(|| std::io::Error::other("report size exceeded"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Remaining(FILE_BYTES - 1), &*envelope).map_err(|_| {
        // Keep the failure report bounded as well.
        envelope.result.as_mut().expect("bound result")["files"] = json!([]);
        Diagnostic::error(
            "limit",
            "tool",
            format!(
                "The generated HTML report exceeds the {FILE_BYTES}-byte deployment report limit."
            ),
        )
    })
}

fn capture_reference_root(
    input: &Input,
    path: Option<&Path>,
    extension: &str,
) -> Result<Option<Files>, Diagnostic> {
    path.map(|path| {
        if let Some(source) = input.path() {
            reject_input_overlap(source, path)?;
        }
        InputDirectory::open(path)?.collect(Some(extension))
    })
    .transpose()
}

fn capture_document_sources(
    path: &Path,
    format: OutputFormat,
) -> Result<(FrozenSources, Files), Diagnostic> {
    if format != OutputFormat::Markdown {
        let selected = SourcePath::inspect(path)?;
        if selected.is_directory() {
            let files = selected
                .input_directory()?
                .collect_extensions(&["qli", "qlt"])?;
            let (qli, qlt) = files
                .into_iter()
                .partition(|(label, _)| label.ends_with(".qli"));
            return Ok((FrozenSources::from_files(qli)?, qlt));
        }
    }
    Ok((capture_source(path)?.sources, Files::new()))
}

fn bound_failure(error: Diagnostic, result: Value) -> Report {
    let mut report = Report::fail(FORMAT, "doc", error, 1);
    report.envelope.result = Some(result);
    report
}

fn capture_stdlib() -> Result<(FrozenSources, render::StdIdentity), Diagnostic> {
    let bundle =
        bundled_std().map_err(|error| Diagnostic::error("std_identity", "tool", error.message))?;
    let mut sources = Files::new();
    for (name, source) in bundle.modules() {
        let label = format!("{}.qli", name.replace("::", "/"));
        if sources.insert(label, source.as_bytes().to_vec()).is_some() {
            return Err(Diagnostic::error(
                "std_identity",
                "tool",
                "The linked standard library has duplicate module names.",
            ));
        }
    }
    let identity = render::StdIdentity {
        version: bundle.version(),
        edition: bundle.edition(),
        manifest_sha256: format!("sha256:{:x}", Sha256::digest(bundle.manifest().as_bytes())),
    };
    Ok((FrozenSources::from_files(sources)?, identity))
}

/// Render deterministic Markdown from source syntax, including an index for empty inputs.
pub fn render_files(files: &Files, include_private: bool) -> Result<Files, Diagnostic> {
    render_files_with_format(files, include_private, OutputFormat::Markdown)
}

/// Render the requested format from ordinary source syntax.
pub fn render_files_with_format(
    files: &Files,
    include_private: bool,
    format: OutputFormat,
) -> Result<Files, Diagnostic> {
    render_reference(
        files,
        include_private,
        format,
        &HtmlInputs {
            qlt: &Files::new(),
            proofs: None,
            include_source: false,
        },
    )
}

/// Render the chosen reference from frozen inputs.
pub fn render_reference(
    files: &Files,
    include_private: bool,
    format: OutputFormat,
    html: &HtmlInputs<'_>,
) -> Result<Files, Diagnostic> {
    ReferenceInputs {
        html: *html,
        qrate_tests: &Files::new(),
        markdown: &Files::new(),
        qrate_name: None,
        qrate_link_roots: None,
    }
    .render(files, include_private, format)
    .map(|rendered| rendered.files)
}

fn absolute_normalized(path: &Path) -> Result<PathBuf, Diagnostic> {
    support::publication::absolute_normalized(path).map_err(|error| output_error(error.to_string()))
}

fn display_path(path: &Path) -> Result<String, Diagnostic> {
    let path = absolute_normalized(path)?;
    let cwd = std::env::current_dir()
        .map_err(|error| output_error(format!("Cannot locate working directory: {error}")))?;
    if let Ok(relative) = path.strip_prefix(&cwd) {
        if !relative.as_os_str().is_empty() {
            return portable_relative(relative);
        }
    }
    let label = path
        .to_str()
        .ok_or_else(|| output_error("Output path must be UTF-8."))?;
    if label.contains('\\') {
        return Err(output_error("Output paths cannot contain backslashes."));
    }
    Ok(label.to_owned())
}

/// Resolve existing aliases before comparing an output with selected input paths.
fn resolved_output(path: &Path) -> Result<PathBuf, Diagnostic> {
    let absolute = absolute_normalized(path)?;
    let mut existing = absolute.as_path();
    let mut tail = Vec::new();
    while !existing.exists() {
        if let Ok(metadata) = fs::symlink_metadata(existing) {
            if metadata.file_type().is_symlink() {
                return Err(output_error(
                    "Documentation output cannot traverse symlinks.",
                ));
            }
        }
        tail.push(
            existing
                .file_name()
                .ok_or_else(|| output_error("Invalid output path."))?,
        );
        existing = existing
            .parent()
            .ok_or_else(|| output_error("Invalid output path."))?;
    }
    let mut resolved = fs::canonicalize(existing)
        .map_err(|error| output_error(format!("Cannot resolve output ancestor: {error}")))?;
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

fn reject_input_overlap(input: &Path, output: &Path) -> Result<(), Diagnostic> {
    let selected = fs::canonicalize(input)
        .map_err(|error| output_error(format!("Cannot resolve selected source: {error}")))?;
    let output = resolved_output(output)?;
    let is_directory = fs::metadata(&selected)
        .map_err(|error| output_error(format!("Cannot inspect selected source: {error}")))?
        .is_dir();
    if selected.starts_with(&output) || (is_directory && output.starts_with(&selected)) {
        let mut diagnostic =
            output_error("Documentation output must not overlap the selected source input.");
        diagnostic.suggestion =
            Some("Use --output=PATH to choose a separate output directory.".into());
        return Err(diagnostic);
    }
    Ok(())
}

/// Atomically publish a complete output directory, reusing only byte-identical artifacts.
pub fn publish(output: &Path, files: &Files) -> Result<(), Diagnostic> {
    support::publication::publish(output, files, &std::collections::BTreeSet::new())
        .map_err(publication_error)
}

/// Publish below the retained qrate directory, never a replacement at its old path.
pub fn publish_at(
    root: &support::snapshot::InputDirectory,
    output: &Path,
    files: &Files,
) -> Result<(), Diagnostic> {
    support::publication::publish_at(root, output, files, &std::collections::BTreeSet::new())
        .map_err(publication_error)
}

fn publication_error(error: support::publication::PublicationError) -> Diagnostic {
    match error {
        support::publication::PublicationError::Mismatch => Diagnostic::error(
            "artifact_mismatch",
            "tool",
            "Existing documentation artifacts are inconsistent; nothing was overwritten.",
        ),
        error => output_error(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_effect_identity_leaves_standalone_output_unpublished() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let output = root.path().join("output");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("main.qli"),
            "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}",
        )
        .unwrap();
        let mut captured = None;
        let report = run_with_verifier(
            &[
                source.into_os_string(),
                format!("--output={}", output.display()).into(),
            ],
            |identity| {
                captured = Some(identity.to_value());
                Err(Diagnostic::error(
                    "tool_identity",
                    "tool",
                    "Rejected executable identity.",
                ))
            },
        );
        let result = report.envelope.result.unwrap();
        assert_eq!(report.exit_code, 1);
        assert_eq!(result["tool"], captured.unwrap());
        assert!(result["artifact_path"].is_null());
        assert!(!output.exists());
    }

    #[test]
    fn current_body_forms_render_original_signatures_without_evaluation() {
        let source = r#"pub static fn width[const n: Nat]() -> Nat { n + 1 }
pub classical fn flip(x: Bit) -> Bit { not x }
pub meaning original: Bit = permutation_by(flip);
pub meaning reference_target: Bit = reference(provider);
pub meaning composition_target: Bit = compose(original, reference_target);
pub meaning tensor_target: (Bit, Bit) = tensor(original, reference_target);
fn hidden(q: Q<Bit>) -> Q<Bit> { q }
"#
        .replace('\n', "\r\n");
        let files = Files::from([("module.qli".into(), source.into_bytes())]);
        let pages = render_files(&files, false).unwrap();
        let page = std::str::from_utf8(&pages["modules/module.md"]).unwrap();
        for signature in [
            "pub static fn width[const n: Nat]() -> Nat",
            "pub classical fn flip(x: Bit) -> Bit",
            "pub meaning original: Bit = permutation_by(flip);",
            "pub meaning reference_target: Bit = reference(provider);",
            "pub meaning composition_target: Bit = compose(original, reference_target);",
            "pub meaning tensor_target: (Bit, Bit) = tensor(original, reference_target);",
        ] {
            assert!(
                page.contains(&format!("```qli\n{signature}\n```")),
                "{signature}"
            );
        }
        assert!(page.contains(render::DISCLAIMER));
        assert!(!page.contains("{ n + 1 }"));
        assert!(!page.contains("{ not x }"));
        assert!(!page.contains("hidden"));
        assert!(!page.contains('\r'));
        let all = render_files(&files, true).unwrap();
        let all_page = std::str::from_utf8(&all["modules/module.md"]).unwrap();
        assert!(all_page.contains("## hidden (private)"));
        assert!(all_page.contains("```qli\nfn hidden(q: Q<Bit>) -> Q<Bit>\n```"));
        // provider is intentionally unresolved: rendering is syntax-only.
    }
}
