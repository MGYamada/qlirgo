//! Legal operations and input scopes, independent of argument spelling and I/O.

use std::path::PathBuf;

use crate::qlidoc_engine::OutputFormat;
use crate::qlifmt_engine::FormatStyle;

pub(super) enum SourceSelection {
    Qrate { manifest: Option<PathBuf> },
    Standalone(PathBuf),
}

#[derive(Clone, Copy)]
pub(super) enum QrateOperation {
    Check,
    Trial,
    Lock { update: bool },
    Build,
    Test,
}

impl QrateOperation {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Check | Self::Trial => "check",
            Self::Lock { .. } => "lock",
            Self::Build => "build",
            Self::Test => "test",
        }
    }
}

pub(super) enum DocumentTestSelection {
    File(PathBuf),
    Qrate { manifest: Option<PathBuf> },
}

#[derive(Clone, Copy)]
pub(super) enum Scaffold {
    New,
    Init,
}

impl Scaffold {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Init => "init",
        }
    }
}

pub(super) struct ReviewSelection {
    pub root_only: bool,
    pub baseline: Option<PathBuf>,
    pub deny_new_warnings: bool,
    pub action: ReviewAction,
}

pub(super) enum ReviewAction {
    Inspect,
    Preview,
    Apply {
        path: PathBuf,
        findings: Vec<String>,
    },
}

pub(super) enum Request {
    Help,
    Version,
    Doctor,
    #[cfg(unix)]
    QualificationTrial {
        directory: PathBuf,
        control_sha256: String,
    },
    SetVersion {
        manifest: Option<PathBuf>,
        version: String,
        dry_run: bool,
    },
    Scaffold {
        kind: Scaffold,
        path: PathBuf,
        name: Option<String>,
    },
    Metadata {
        manifest: Option<PathBuf>,
    },
    Qrate {
        operation: QrateOperation,
        manifest: Option<PathBuf>,
    },
    Lint {
        review: Option<ReviewSelection>,
        input: SourceSelection,
        executable: Option<PathBuf>,
        lint_config: Option<PathBuf>,
        scope_reporting: crate::qlilint_engine::policy::ScopeReporting,
        deny_warnings: bool,
    },
    Format {
        input: SourceSelection,
        executable: Option<PathBuf>,
        style: Option<FormatStyle>,
        config: Option<PathBuf>,
        overrides: Vec<String>,
        check: bool,
        backup: bool,
    },
    DocumentTest(DocumentTestSelection),
    Document {
        manifest: Option<PathBuf>,
        executable: Option<PathBuf>,
        include_private: bool,
        output_format: Option<OutputFormat>,
        include_source: bool,
        include_proofs: bool,
    },
}

impl Request {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Version => "version",
            Self::Doctor => "doctor",
            #[cfg(unix)]
            Self::QualificationTrial { .. } => "qualification-trial",
            Self::SetVersion { .. } => "set-version",
            Self::Scaffold { kind, .. } => kind.name(),
            Self::Metadata { .. } => "metadata",
            Self::Qrate { operation, .. } => operation.name(),
            Self::Lint {
                review: Some(_), ..
            } => "lint-review",
            Self::Lint { .. } => "lint",
            Self::Format { .. } => "fmt",
            Self::Document { .. } => "doc",
            Self::DocumentTest(_) => "doc-test",
        }
    }
}
