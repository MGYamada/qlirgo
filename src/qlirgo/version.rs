use std::ffi::OsStr;
use std::path::Path;

use serde_json::json;

use crate::report::{Diagnostic, Report, ToolIdentity};
use crate::snapshot::{Files, InputDirectory};

use super::{FORMAT, error, manifest};

pub(super) fn set(
    explicit: Option<&Path>,
    version: &str,
    dry_run: bool,
) -> Result<Report, Diagnostic> {
    let (directory, selected, original) =
        manifest::with_selected_manifest(explicit, |_, directory, selected| {
            let original = directory.read_regular_with_identity(OsStr::new(&selected.name))?;
            if original.0 != selected.files[&selected.name] {
                return Err(changed());
            }
            Ok((directory.clone(), selected, original))
        })?;
    let previous = &selected.manifest.qrate.version;
    if previous != version {
        if selected.files.len() != 1 {
            let mut diagnostic = error(
                "manifest_write_conflict",
                "qlirgo",
                "Version editing requires a single qrate manifest.",
            );
            diagnostic.suggestion = Some(
                "Choose one qrate manifest, preferably Qlirgo.toml, before retrying set-version."
                    .into(),
            );
            return Err(diagnostic);
        }
        let raw = crate::support::manifest::text(&selected.name, &original.0)?;
        let replacement = replace_version(raw, version)?;
        let (validated, _) = manifest::parse_manifest(&selected.name, replacement.as_bytes())?;
        if validated.qrate.version != version {
            return Err(edit_error(
                "The replacement did not produce the requested version.",
            ));
        }
        if !dry_run {
            install(
                &directory,
                &selected.name,
                &original,
                replacement.as_bytes(),
            )?;
        }
    }
    Ok(Report::ok(
        FORMAT,
        "set-version",
        json!({
            "manifest": selected.name,
            "previous_version": previous,
            "version": version,
            "written": !dry_run && previous != version,
            "dry_run": dry_run,
        }),
    ))
}

fn replace_version(raw: &str, version: &str) -> Result<String, Diagnostic> {
    let document = toml_edit::ImDocument::parse(raw)
        .map_err(|_| edit_error("Cannot locate the version in the original TOML."))?;
    let range = document
        .get("qrate")
        .and_then(toml_edit::Item::as_table_like)
        .and_then(|table| table.get("version"))
        .and_then(toml_edit::Item::span)
        .ok_or_else(|| edit_error("Cannot locate the version value."))?;
    let token = &raw[range.clone()];
    let delimiter = if token.starts_with("\"\"\"") || token.starts_with("'''") {
        3
    } else {
        1
    };
    let opening = &token[delimiter..];
    let newline = if delimiter == 3 && opening.starts_with("\r\n") {
        2
    } else if delimiter == 3 && opening.starts_with('\n') {
        1
    } else {
        0
    };
    let mut edited = raw.to_owned();
    edited.replace_range(
        range.start + delimiter + newline..range.end - delimiter,
        version,
    );
    Ok(edited)
}

fn changed() -> Diagnostic {
    error(
        "manifest_changed",
        "qlirgo",
        "The manifest changed after capture. Retry set-version.",
    )
}

fn edit_error(message: &str) -> Diagnostic {
    error("manifest_edit", "qlirgo", message)
}

#[cfg(unix)]
fn install(
    directory: &InputDirectory,
    name: &str,
    original: &(Vec<u8>, (u64, u64)),
    bytes: &[u8],
) -> Result<(), Diagnostic> {
    use rustix::fs::{AtFlags, FlockOperation, flock, statat};

    use crate::publication::{self, FileInstallError};

    let held = directory.held_file()?;
    flock(&held, FlockOperation::NonBlockingLockExclusive).map_err(|error| {
        super::error(
            "manifest_write_lock",
            "qlirgo",
            format!("Cannot acquire the qrate directory lock: {error}"),
        )
    })?;
    let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    let expected = if crate::support::manifest::NAMES.contains(&name) {
        Files::from([(name.to_owned(), original.0.clone())])
    } else {
        Files::new()
    };
    let mode = statat(&held, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|_| changed())?
        .st_mode
        & 0o777;
    #[allow(clippy::unnecessary_cast)] // Unix hosts use different st_mode types.
    let replacement_mode = mode as u32;
    publication::install_file_at(directory, name, bytes, Some(replacement_mode), || {
        if directory.read_manifests()? != expected
            || &directory.read_regular_with_identity(OsStr::new(name))? != original
            || statat(&held, name, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|_| changed())?
                .st_mode
                & 0o777
                != mode
        {
            return Err(changed());
        }
        orchestrator.verify()
    })
    .map_err(|failure| match failure {
        FileInstallError::BeforeInstall(diagnostic) => diagnostic,
        FileInstallError::Publication(failure) => {
            error("project_write", "qlirgo", failure.to_string())
        }
    })
}

#[cfg(not(unix))]
fn install(
    _: &InputDirectory,
    _: &str,
    _: &(Vec<u8>, (u64, u64)),
    _: &[u8],
) -> Result<(), Diagnostic> {
    Err(edit_error(
        "Version editing is unavailable on this platform.",
    ))
}
