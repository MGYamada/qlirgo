//! Immutable subjects and their bound checking/reporting context.

use std::collections::BTreeMap;

use qleisli::interchange::native::Kernel;
use serde_json::{Value, json};

use crate::adapter::{self, CheckedSources};
use crate::report::{Diagnostic, Report};
use crate::snapshot::{Files, FrozenSources, InputDirectory};

use super::environment::EffectiveStd;
use super::manifest::{self, CapturedQrate};
use super::request::SourceSelection;

pub(super) enum CapturedSubject {
    Qrate(Box<CapturedQrate>),
    Standalone {
        sources: FrozenSources,
        original_root: InputDirectory,
        configuration: Option<Files>,
        manifest_paths: BTreeMap<String, String>,
    },
}

impl CapturedSubject {
    pub(super) fn capture(selection: &SourceSelection) -> Result<Self, Diagnostic> {
        match selection {
            SourceSelection::Qrate { manifest } => Ok(Self::Qrate(Box::new(
                manifest::capture_graph(manifest.as_deref())?,
            ))),
            SourceSelection::Standalone(root) => {
                let original_root = InputDirectory::open(root)?;
                let sources = FrozenSources::from_files(original_root.collect(Some("qli"))?)?;
                Ok(Self::Standalone {
                    sources,
                    original_root,
                    configuration: None,
                    manifest_paths: BTreeMap::new(),
                })
            }
        }
    }

    pub(super) fn capture_for_lint(selection: &SourceSelection) -> Result<Self, Diagnostic> {
        match selection {
            SourceSelection::Qrate { .. } => Self::capture(selection),
            SourceSelection::Standalone(root) => {
                let input = adapter::CapturedCheckInput::capture(root)?;
                let manifest_paths = input.manifest_paths().clone();
                let (sources, configuration, original_root) = input.into_parts();
                Ok(Self::Standalone {
                    sources,
                    original_root,
                    configuration: Some(configuration),
                    manifest_paths,
                })
            }
        }
    }

    pub(super) fn format_configuration(
        &self,
        path: Option<&std::path::Path>,
        overrides: &[String],
        style: Option<crate::qlifmt_engine::FormatStyle>,
    ) -> Result<crate::qlifmt_engine::FormatConfiguration, Diagnostic> {
        use crate::qlifmt_engine::FormatConfiguration;
        match (self, path) {
            (Self::Qrate(qrate), None) => FormatConfiguration::from_snapshot(
                qrate.files(),
                &qrate.manifest().source.root,
                overrides,
                style,
            ),
            (Self::Qrate(qrate), Some(path)) => {
                match qrate.declared_input(path).map_err(|failure| {
                    Diagnostic::error("invalid_format_config", "qlifmt", failure.message)
                })? {
                    Some(bytes) => FormatConfiguration::from_bytes(bytes, overrides, style),
                    None => FormatConfiguration::capture(Some(path), None, overrides, style),
                }
            }
            (Self::Standalone { .. }, _) => {
                FormatConfiguration::capture(path, Some(self.original_root()), overrides, style)
            }
        }
    }

    pub(super) fn lint_mode(&self, configuration: &Files) -> crate::qlilint::LintMode {
        use crate::qlilint::LintMode;
        // A source-root edition manifest can shadow the owning manifest
        // in the staged configuration, but cannot remove its dependencies.
        match self {
            Self::Qrate(qrate) if !qrate.manifest().dependencies.is_empty() => LintMode::SyntaxOnly,
            _ => LintMode::for_configuration(configuration),
        }
    }

    pub(super) fn lint_configuration(&self) -> Result<Files, Diagnostic> {
        match self {
            Self::Qrate(qrate) => Ok(qrate.source_configuration()),
            Self::Standalone {
                configuration: Some(configuration),
                ..
            } => Ok(configuration.clone()),
            Self::Standalone { .. } => Err(Diagnostic::error(
                "input",
                "qlirgo",
                "Lint source configuration was not captured.",
            )),
        }
    }

    /// Child coordinates have already been checked against the staged TOML bytes.
    pub(super) fn remap_lint_manifests(&self, report: &mut Report, configuration: &Files) {
        let managed;
        let paths = match self {
            Self::Qrate(qrate) => {
                managed = qrate.configuration_paths(configuration);
                &managed
            }
            Self::Standalone { manifest_paths, .. } => manifest_paths,
        };
        for diagnostic in &mut report.envelope.diagnostics {
            let Some(location) = diagnostic.primary.as_mut() else {
                continue;
            };
            let Some(actual) = paths.get(&location.path) else {
                continue;
            };
            if let Some(message) = diagnostic
                .message
                .strip_prefix(&format!("{}: ", location.path))
            {
                let name = actual.rsplit('/').next().unwrap_or(actual);
                diagnostic.message = format!(
                    "{actual}: {}",
                    message.replacen(crate::support::manifest::CANONICAL, name, 1)
                );
            }
            location.path.clone_from(actual);
        }
    }

    pub(super) fn sources(&self) -> &FrozenSources {
        match self {
            Self::Qrate(qrate) => qrate.sources(),
            Self::Standalone { sources, .. } => sources,
        }
    }

    pub(super) fn original_root(&self) -> &InputDirectory {
        match self {
            Self::Qrate(qrate) => qrate.held_source(),
            Self::Standalone { original_root, .. } => original_root,
        }
    }

    pub(super) fn bind_report(&self, report: Report, orchestrator: Value) -> Report {
        let qrate = match self {
            Self::Qrate(qrate) => Some(qrate.as_ref()),
            Self::Standalone { .. } => None,
        };
        bind_tool_report(qrate, report, orchestrator)
    }
}

pub(super) fn bind_tool_report(
    qrate: Option<&CapturedQrate>,
    mut report: Report,
    orchestrator: Value,
) -> Report {
    if let Some(qrate) = qrate {
        report.envelope.diagnostics = report
            .envelope
            .diagnostics
            .into_iter()
            .map(|diagnostic| qrate.remap(diagnostic))
            .collect();
    }
    if let Some(result) = report.envelope.result.as_mut() {
        result["orchestrator"] = orchestrator;
        if let Some(qrate) = qrate {
            result["input_id"] = json!(qrate.input_id());
        }
    }
    report.envelope.format = super::FORMAT.into();
    report.envelope.version = super::RESULT_VERSION;
    report
}

/// Only ordinary checking of this qrate can construct this binding.
pub(super) struct CheckedQrate<'a> {
    qrate: &'a CapturedQrate,
    checked: CheckedSources,
    effective_std: EffectiveStd,
}

impl CapturedQrate {
    pub(super) fn remap(&self, mut diagnostic: Diagnostic) -> Diagnostic {
        if let Some(location) = diagnostic.primary.as_mut() {
            if self.sources().files().contains_key(&location.path) {
                location.path = format!("{}/{}", self.manifest().source.root, location.path);
            }
        }
        diagnostic
    }

    pub(super) fn check(
        &self,
        effective_std: &EffectiveStd,
        configuration: &Files,
        kernel: Option<&Kernel>,
    ) -> Result<CheckedQrate<'_>, Diagnostic> {
        if configuration != &self.source_configuration() {
            return Err(Diagnostic::error(
                "snapshot_mismatch",
                "tool",
                "Source configuration differs from the captured qrate inputs.",
            ));
        }
        let paths = self.configuration_paths(configuration);
        let checked = match kernel {
            Some(kernel) => {
                adapter::check_qrate_with_kernel(self.sources(), configuration, &paths, kernel)?
            }
            None => adapter::check_qrate(self.sources(), configuration, &paths)?,
        };
        Ok(CheckedQrate {
            qrate: self,
            checked,
            effective_std: effective_std.clone(),
        })
    }
}

impl CheckedQrate<'_> {
    pub(super) fn qrate(&self) -> &CapturedQrate {
        self.qrate
    }

    pub(super) fn checked(&self) -> &CheckedSources {
        &self.checked
    }

    pub(super) fn effective_std(&self) -> &EffectiveStd {
        &self.effective_std
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatter_discovery_keeps_captured_bytes_and_absences() {
        use std::fs;
        for name in ["qlifmt.toml", ".qlifmt.toml"] {
            let home = tempfile::tempdir().unwrap();
            let root = home.path();
            for dir in ["src", "tests", "docs"] {
                fs::create_dir(root.join(dir)).unwrap();
            }
            let manifest = root.join("Qlirgo.toml");
            fs::write(&manifest, super::super::project::manifest_bytes("example")).unwrap();
            let input = SourceSelection::Qrate {
                manifest: Some(manifest),
            };
            let absent = CapturedSubject::capture(&input).unwrap();
            let path = root.join("src").join(name);
            fs::write(&path, b"max_width = 100\n").unwrap();
            let first = CapturedSubject::capture(&input).unwrap();
            let initial = first.format_configuration(None, &[], None).unwrap();
            fs::write(&path, b"max_width = 99\n").unwrap();
            let second = CapturedSubject::capture(&input).unwrap();
            assert!(absent.format_configuration(Some(&path), &[], None).is_err());
            assert_eq!(
                first
                    .format_configuration(Some(&path), &[], None)
                    .unwrap()
                    .metadata(),
                initial.metadata()
            );
            let external = root.join("elsewhere.toml");
            fs::write(&external, b"max_width = 103\n").unwrap();
            assert_eq!(
                first
                    .format_configuration(Some(&external), &[], None)
                    .unwrap()
                    .file_bytes(),
                Some(b"max_width = 103\n".as_slice())
            );
            let current = second.format_configuration(None, &[], None).unwrap();
            assert_ne!(
                current.metadata()["config_id"],
                initial.metadata()["config_id"]
            );
            fs::write(root.join("src/qlifmt.toml"), b"invalid").unwrap();
            fs::write(root.join("src/.qlifmt.toml"), b"invalid").unwrap();
            assert!(
                absent
                    .format_configuration(None, &[], None)
                    .unwrap()
                    .file_bytes()
                    .is_none()
            );
            assert_eq!(
                first
                    .format_configuration(None, &[], None)
                    .unwrap()
                    .metadata(),
                initial.metadata()
            );
            assert_eq!(
                second
                    .format_configuration(None, &[], None)
                    .unwrap()
                    .metadata(),
                current.metadata()
            );
            assert!(
                CapturedSubject::capture(&input)
                    .unwrap()
                    .format_configuration(None, &[], None)
                    .is_err()
            );
        }
    }

    #[test]
    fn unrelated_configuration_cannot_be_checked_under_the_qrate_input_id() {
        let root = tempfile::tempdir().unwrap();
        for name in ["src", "tests", "docs"] {
            std::fs::create_dir(root.path().join(name)).unwrap();
        }
        std::fs::write(root.path().join("Qlirgo.toml"), "schema-version=2\n[qrate]\nname=\"bound\"\nversion=\"2.1.0\"\nedition=\"2026\"\n[source]\nroot=\"src\"\n[tests]\nroot=\"tests\"\n[docs]\nroot=\"docs\"\n").unwrap();
        let qrate = manifest::capture(Some(&root.path().join("Qlirgo.toml"))).unwrap();
        let tool = crate::report::tool_info("qlirgo", crate::VERSION).unwrap();
        let environment = EffectiveStd::capture(&tool).unwrap();
        let mut configuration = qrate.source_configuration();
        configuration
            .get_mut("Qlirgo.toml")
            .unwrap()
            .extend_from_slice(b"# different captured bytes\n");
        let diagnostic = qrate
            .check(&environment, &configuration, None)
            .err()
            .unwrap();
        assert_eq!(diagnostic.id, "snapshot_mismatch");
        assert_eq!(qrate.sources().count(), 0);
    }
}
