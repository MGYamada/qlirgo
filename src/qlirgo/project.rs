use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::publication::{self, PublicationError};
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{Files, InputDirectory};

use super::{FORMAT, error, manifest, request::Scaffold};

const MANIFEST: &str = "Qlirgo.toml";
const ROOTS: [&str; 3] = ["src", "tests", "docs"];
pub(super) const STARTER: &str = "pub unitary fn identity(q: Q<Bit>) -> Q<Bit> {\n    q\n}\n";
const EXAMPLE: &str = r#"# Example

Run this example with `qlirgo doc --test`.

<!-- qlirgo-example {"id":"measure-zero","edition":"2026","expect":"run","files":["example.qli"],"entry":"example::emit_bit","bits":"0"} -->
```qli
pub observe fn emit_bit() -> Bit { measure_z(init0()) }
```
"#;

fn project_error(id: &str, message: impl Into<String>) -> Diagnostic {
    error(id, "qlirgo", message)
}

pub(super) fn manifest_bytes(name: &str) -> Vec<u8> {
    format!(
        "schema-version = {}\n\n[qrate]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"{}\"\n\n[source]\nroot = \"src\"\n\n[tests]\nroot = \"tests\"\n\n[docs]\nroot = \"docs\"\n",
        manifest::MANIFEST_SCHEMA_VERSION,
        manifest::QLEISLI_EDITION
    )
    .into_bytes()
}

pub(super) fn scaffold(
    kind: Scaffold,
    path: &Path,
    name: Option<&str>,
) -> Result<Report, Diagnostic> {
    let destination = publication::absolute_normalized(path)
        .map_err(|error| project_error("project_path", error.to_string()))?;
    let basename = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            project_error("project_path", "The project directory name must be UTF-8.")
        })?;
    let name = name.unwrap_or(basename);
    if !manifest::valid_qrate_name(name) {
        return Err(project_error(
            "invalid_qrate_name",
            "The directory name is not a valid qrate name. Supply --name with an ASCII letter followed by ASCII letters, digits, hyphens or underscores.",
        ));
    }
    let manifest = manifest_bytes(name);
    let tool = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    let created = match kind {
        Scaffold::New => {
            let parent_path = destination.parent().expect("normalized path has parent");
            let parent = InputDirectory::open(parent_path)?;
            let files = Files::from([
                (MANIFEST.into(), manifest),
                ("src/lib.qli".into(), STARTER.as_bytes().to_vec()),
                ("docs/examples.md".into(), EXAMPLE.as_bytes().to_vec()),
                (".gitignore".into(), b"/target/\n".to_vec()),
            ]);
            let roots = ROOTS
                .map(PathBuf::from)
                .into_iter()
                .collect::<BTreeSet<_>>();
            tool.verify()?;
            publication::publish_new_at(&parent, Path::new(basename), &files, &roots)
                .map_err(|failure| match failure {
                    PublicationError::Mismatch => project_error(
                        "project_exists",
                        "The destination already exists. Use qlirgo init to adopt an existing directory.",
                    ),
                    other => project_error("project_write", other.to_string()),
                })?;
            roots
                .iter()
                .map(|root| root.to_string_lossy().into_owned())
                .chain(files.keys().cloned())
                .collect()
        }
        Scaffold::Init => {
            let root = InputDirectory::open(&destination)?;
            let mut created = Vec::new();
            if let Err(diagnostic) = initialize(&root, &manifest, &tool, &mut created) {
                if created.is_empty() {
                    return Err(diagnostic);
                }
                let mut report = Report::fail(FORMAT, kind.name(), diagnostic, 1);
                report.envelope.result = Some(json!({"path": path, "created": created}));
                return Ok(report);
            }
            created
        }
    };
    Ok(Report::ok(
        FORMAT,
        kind.name(),
        json!({
            "path": path,
            "manifest": MANIFEST,
            "name": name,
            "created": created,
        }),
    ))
}

#[cfg(unix)]
fn initialize(
    root: &InputDirectory,
    bytes: &[u8],
    tool: &ToolIdentity,
    created: &mut Vec<String>,
) -> Result<(), Diagnostic> {
    use rustix::fs::{AtFlags, Mode, mkdirat, statat};

    let ensure_no_manifest = || {
        if !root.read_manifests()?.is_empty() {
            return Err(project_error(
                "project_exists",
                "This directory already contains a qrate manifest.",
            ));
        }
        Ok(())
    };
    ensure_no_manifest()?;
    let directory = root.held_file()?;
    let mut captured = Vec::new();
    for name in ROOTS {
        match statat(&directory, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => captured.push(Some(root.child(name.as_ref())?)),
            Err(rustix::io::Errno::NOENT) => captured.push(None),
            Err(error) => {
                return Err(project_error(
                    "project_path",
                    format!("Cannot inspect {name}: {error}"),
                ));
            }
        }
    }
    tool.verify()?;
    for (name, child) in ROOTS.into_iter().zip(&mut captured) {
        if child.is_none() {
            root.verify()?;
            mkdirat(&directory, name, Mode::from_raw_mode(0o755)).map_err(|error| {
                project_error("project_write", format!("Cannot create {name}: {error}"))
            })?;
            created.push(name.into());
            *child = Some(root.child(name.as_ref())?);
        }
    }
    publication::install_file_at(root, MANIFEST, bytes, None, || {
        for directory in captured.iter().flatten() {
            directory.verify()?;
        }
        ensure_no_manifest()?;
        tool.verify()
    })?;
    created.push(MANIFEST.into());
    Ok(())
}

#[cfg(not(unix))]
fn initialize(
    _: &InputDirectory,
    _: &[u8],
    _: &ToolIdentity,
    _: &mut Vec<String>,
) -> Result<(), Diagnostic> {
    Err(project_error(
        "project_write",
        "Project initialization is unavailable on this platform.",
    ))
}

pub(super) fn metadata(explicit: Option<&Path>) -> Result<Report, Diagnostic> {
    manifest::with_selected_manifest(explicit, |_, _, selected| {
        let qrate = &selected.manifest;
        Ok(Report::ok(
            FORMAT,
            "metadata",
            json!({
                "manifest": selected.name,
                "schema_version": qrate.schema_version,
                "qrate": {
                    "name": qrate.qrate.name,
                    "version": qrate.qrate.version,
                    "edition": qrate.qrate.edition,
                },
                "roots": {
                    "source": qrate.source.root,
                    "tests": qrate.tests.root,
                    "docs": qrate.docs.root,
                }
            }),
        ))
    })
}
