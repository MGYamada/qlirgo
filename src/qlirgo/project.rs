use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::publication::{self, FileInstallError, PublicationError};
use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{Files, InputDirectory};

use super::{FORMAT, error, manifest, request::Scaffold};

const MANIFEST: &str = "Qlirgo.toml";
const ROOTS: [&str; 3] = ["src", "tests", "docs"];
const KEEP: &str = ".gitkeep";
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
    let destination = match kind {
        Scaffold::New => {
            let basename = path.file_name().ok_or_else(|| {
                project_error("project_path", "Supply a new project directory name.")
            })?;
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            std::fs::canonicalize(parent)
                .map_err(|error| project_error(
                    "project_path",
                    format!("Cannot resolve project parent {parent:?}: {error}. Create the parent directory first."),
                ))?
                .join(basename)
        }
        Scaffold::Init => std::fs::canonicalize(path).map_err(|error| {
            project_error(
                "project_path",
                format!("Cannot resolve project directory {path:?}: {error}"),
            )
        })?,
    };
    crate::snapshot::require_editable_path(&destination)?;
    let existing_root = if matches!(kind, Scaffold::Init) {
        let root = InputDirectory::open(&destination).map_err(|error| {
            project_error(
                "project_path",
                format!(
                    "Cannot open project directory {destination:?}: {}",
                    error.message
                ),
            )
        })?;
        ensure_no_manifest(&root)?;
        Some(root)
    } else {
        None
    };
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
            format!(
                "{} Supply a different name with --name.",
                manifest::QRATE_NAME_RULE
            ),
        ));
    }
    let manifest = manifest_bytes(name);
    let tool = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    let mut loose_source = None;
    let (created, source_count) = match kind {
        Scaffold::New => {
            let parent_path = destination.parent().expect("project path has parent");
            let parent = InputDirectory::open(parent_path).map_err(|error| {
                project_error(
                    "project_path",
                    format!(
                        "Cannot open project parent {parent_path:?}: {}",
                        error.message
                    ),
                )
            })?;
            let files = Files::from([
                (MANIFEST.into(), manifest),
                ("src/lib.qli".into(), STARTER.as_bytes().to_vec()),
                ("docs/examples.md".into(), EXAMPLE.as_bytes().to_vec()),
                (".gitignore".into(), b"/target/\n".to_vec()),
                (format!("tests/{KEEP}"), Vec::new()),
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
                    PublicationError::NoReplaceUnavailable => {
                        let mut diagnostic = project_error("project_write", failure.to_string());
                        diagnostic.suggestion =
                            Some("Create the directory with mkdir, then run qlirgo init in it.".into());
                        diagnostic
                    }
                    other => project_error("project_write", other.to_string()),
                })?;
            let created = roots
                .iter()
                .map(|root| root.to_string_lossy().into_owned())
                .chain(files.keys().cloned())
                .collect::<Vec<_>>();
            (created, None)
        }
        Scaffold::Init => {
            let root = existing_root.expect("init captured an existing directory");
            let mut created = Vec::new();
            match initialize(&root, &manifest, &tool, &mut created) {
                Ok(count) => {
                    loose_source = direct_source(&root);
                    (created, Some(count))
                }
                Err(diagnostic) => {
                    if created.is_empty() {
                        return Err(diagnostic);
                    }
                    let mut report = Report::fail(FORMAT, kind.name(), diagnostic, 1);
                    report.envelope.result = Some(json!({"path": path, "created": created}));
                    return Ok(report);
                }
            }
        }
    };
    let mut result = json!({
        "path": path,
        "manifest": MANIFEST,
        "name": name,
        "created": created,
    });
    if let Some(count) = source_count {
        result["source_root"] = json!(ROOTS[0]);
        result["source_count"] = json!(count);
        if let Some(label) = loose_source {
            result["unselected_source"] = json!(label);
        }
    }
    Ok(Report::ok(FORMAT, kind.name(), result))
}

// Only inspect direct names. Do not open loose files, follow links or guess a root.
#[cfg(unix)]
fn direct_source(root: &InputDirectory) -> Option<String> {
    use rustix::fs::{AtFlags, Dir, FileType, statat};
    let directory = root.held_file().ok()?;
    let mut entries = Dir::read_from(&directory).ok()?;
    let mut first: Option<String> = None;
    while let Some(entry) = entries.read() {
        let entry = entry.ok()?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if !manifest::editor_artifact(name)
            && Path::new(name).extension().is_some_and(|ext| ext == "qli")
            && first.as_deref().is_none_or(|old| name < old)
            && statat(&directory, name, AtFlags::SYMLINK_NOFOLLOW)
                .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile)
        {
            first = Some(name.to_owned());
        }
    }
    first
}

#[cfg(not(unix))]
fn direct_source(_: &InputDirectory) -> Option<String> {
    None
}

fn ensure_no_manifest(root: &InputDirectory) -> Result<(), Diagnostic> {
    let manifests = root.read_manifests()?;
    let Some(name) = crate::support::manifest::selected_name(&manifests)? else {
        return Ok(());
    };
    if let Err(diagnostic) = manifest::parse_manifest(name, &manifests[name]) {
        if diagnostic.id == "edition_only_manifest" {
            return Err(diagnostic);
        }
    }
    Err(project_error(
        "project_exists",
        "This directory already contains a qrate manifest.",
    ))
}

#[cfg(unix)]
fn initialize(
    root: &InputDirectory,
    bytes: &[u8],
    tool: &ToolIdentity,
    created: &mut Vec<String>,
) -> Result<Option<usize>, Diagnostic> {
    use rustix::fs::{Mode, OFlags, mkdirat, openat};

    let directory = root.held_file()?;
    let mut captured = ROOTS
        .into_iter()
        .map(|name| root.child_if_exists(name.as_ref()))
        .collect::<Result<Vec<_>, _>>()?;
    tool.verify()?;
    publication::install_file_at(root, MANIFEST, bytes, None, || {
        ensure_no_manifest(root)?;
        for (name, child) in ROOTS.into_iter().zip(&mut captured) {
            if child.is_some() {
                continue;
            }
            root.verify()?;
            mkdirat(&directory, name, Mode::from_raw_mode(0o755)).map_err(|error| {
                project_error("project_write", format!("Cannot create {name}: {error}"))
            })?;
            created.push(name.into());
            let held = root.child(name.as_ref())?;
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            match openat(held.held_file()?, KEEP, flags, Mode::from_raw_mode(0o644)) {
                Ok(_) => created.push(format!("{name}/{KEEP}")),
                Err(rustix::io::Errno::EXIST) => {}
                Err(error) => {
                    return Err(project_error(
                        "project_write",
                        format!("Cannot create {name}/{KEEP}: {error}"),
                    ));
                }
            }
            *child = Some(held);
        }
        for directory in captured.iter().flatten() {
            directory.verify()?;
        }
        ensure_no_manifest(root)?;
        tool.verify()
    })
    .map_err(|failure| match failure {
        FileInstallError::BeforeInstall(error) => error,
        FileInstallError::Publication(PublicationError::Mismatch) => project_error(
            "project_exists",
            "This directory already contains a qrate manifest.",
        ),
        FileInstallError::Publication(error) => project_error("project_write", error.to_string()),
    })?;
    created.push(MANIFEST.into());
    Ok(captured[0]
        .as_ref()
        .and_then(|root| root.collect(Some("qli")).ok())
        .map(|files| files.len()))
}

#[cfg(not(unix))]
fn initialize(
    _: &InputDirectory,
    _: &[u8],
    _: &ToolIdentity,
    _: &mut Vec<String>,
) -> Result<Option<usize>, Diagnostic> {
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
                "dependencies": qrate.dependencies,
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
