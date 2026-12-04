//! Syntax-only tools share bounded capture and original-source coordinates.

use std::fs;
use std::path::Path;

use qleisli::frontend::parser::ParseError;
use serde_json::{Value, json};

use crate::support::report::{Diagnostic, Location, coordinates};
use crate::support::snapshot::{Files, FrozenSources, InputDirectory, portable_relative};

pub struct SourceInput {
    pub sources: FrozenSources,
    pub original_root: InputDirectory,
    pub directory_input: bool,
}

pub struct SourcePath<'a> {
    path: &'a Path,
    directory: bool,
}

impl<'a> SourcePath<'a> {
    /// Inspect the selected path without walking a directory or reading file bytes.
    pub fn inspect(path: &'a Path) -> Result<Self, Diagnostic> {
        let metadata = fs::symlink_metadata(path).map_err(|error| {
            Diagnostic::error(
                "input",
                "qlirgo",
                format!("Cannot inspect source input: {error}"),
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(Diagnostic::error(
                "input",
                "qlirgo",
                "Source inputs cannot be symlinks.",
            ));
        }
        let directory = metadata.is_dir();
        if !directory
            && (!metadata.is_file()
                || path.extension().and_then(|value| value.to_str()) != Some("qli"))
        {
            return Err(Diagnostic::error(
                "input",
                "qlirgo",
                "Expected a .qli file or a source directory.",
            ));
        }
        Ok(Self { path, directory })
    }

    pub fn is_directory(&self) -> bool {
        self.directory
    }

    pub fn input_directory(&self) -> Result<InputDirectory, Diagnostic> {
        if self.directory {
            return InputDirectory::open(self.path);
        }
        InputDirectory::open(&source_parent(self.path)?)
    }

    pub fn capture(self) -> Result<SourceInput, Diagnostic> {
        let original_root = self.input_directory()?;
        if self.directory {
            let sources = FrozenSources::from_files(original_root.collect(Some("qli"))?)?;
            return Ok(SourceInput {
                sources,
                original_root,
                directory_input: true,
            });
        }
        let path = self.path;
        let name = path
            .file_name()
            .ok_or_else(|| Diagnostic::error("input", "qlirgo", "Source file has no name."))?;
        let label = portable_relative(Path::new(name))?;
        let mut files = Files::new();
        files.insert(label, original_root.read_regular(name)?);
        Ok(SourceInput {
            sources: FrozenSources::from_files(files)?,
            original_root,
            directory_input: false,
        })
    }
}

pub fn source_parent(path: &Path) -> Result<std::path::PathBuf, Diagnostic> {
    let parent = path
        .parent()
        .filter(|value| !value.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::canonicalize(parent).map_err(|error| {
        Diagnostic::error(
            "input",
            "qlirgo",
            format!("Cannot resolve source parent: {error}"),
        )
    })
}

/// Capture a selected .qli file or source directory without resolving file links.
pub fn capture_source(path: &Path) -> Result<SourceInput, Diagnostic> {
    SourcePath::inspect(path)?.capture()
}

/// Capture one explicitly selected Markdown file without following a file link.
pub fn capture_markdown(path: &Path) -> Result<Files, Diagnostic> {
    let name = path
        .file_name()
        .filter(|_| path.extension().is_some_and(|extension| extension == "md"))
        .ok_or_else(|| Diagnostic::error("input", "qlirgo", "Expected a .md file."))?;
    let label = portable_relative(Path::new(name))?;
    Ok(Files::from([(
        label,
        crate::support::snapshot::read_regular(path)?,
    )]))
}

pub fn parse_diagnostic(label: &str, source: &str, error: &ParseError) -> Diagnostic {
    let (line, column) = coordinates(source, error.span.start);
    Diagnostic {
        id: "parse".into(),
        category: "compiler".into(),
        severity: "error".into(),
        primary: Some(Box::new(Location {
            path: label.into(),
            start: error.span.start,
            end: error.span.end,
            line,
            column,
        })),
        message: error.message.clone(),
        suggestion: None,
    }
}

/// Syntax processing does not run the source/IR checker or establish evidence.
pub fn syntax_step(count: usize) -> Value {
    json!({"status":"not_run", "reason":if count == 0 { "no_sources" } else { "syntax_only" }})
}
