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
        let conventional = crate::support::manifest::NAMES.contains(&selected.name.as_str());
        if conventional && selected.files.len() != 1 {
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
            directory.editable_root()?;
            let mut conventional_manifests = selected.files;
            if !conventional {
                conventional_manifests.remove(&selected.name);
            }
            install(
                &directory,
                &selected.name,
                &original,
                replacement.as_bytes(),
                &conventional_manifests,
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
    conventional_manifests: &Files,
) -> Result<(), Diagnostic> {
    use rustix::fs::{
        AtFlags, FileType, FlockOperation, Mode, OFlags, flock, fstat, openat, statat,
    };

    use crate::publication::{self, FileInstallError};

    let held = directory.held_file()?;
    flock(&held, FlockOperation::NonBlockingLockExclusive).map_err(lock_error)?;
    let orchestrator = ToolIdentity::capture("qlirgo", crate::VERSION)?;
    // Opening for write checks access without changing the captured file.
    let writable = openat(
        &held,
        name,
        OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|failure| {
        error(
            "project_write",
            "qlirgo",
            format!("Cannot write manifest {name:?}: {failure}."),
        )
    })?;
    let stat = fstat(&writable).map_err(|_| changed())?;
    #[allow(clippy::unnecessary_cast)] // Unix hosts use different device and inode types.
    let identity = (stat.st_dev as u64, stat.st_ino as u64);
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile || identity != original.1 {
        return Err(changed());
    }
    if stat.st_uid != rustix::process::geteuid().as_raw() {
        return Err(error(
            "project_write",
            "qlirgo",
            format!("Manifest {name:?} must be owned by the effective user for set-version."),
        ));
    }
    let mode = stat.st_mode & 0o777;
    if mode & 0o222 == 0 || stat.st_nlink != 1 {
        return Err(error(
            "project_write",
            "qlirgo",
            format!("Manifest {name:?} must be writable and have exactly one hard link."),
        ));
    }
    #[allow(clippy::unnecessary_cast)] // Unix hosts use different st_mode types.
    let replacement_mode = mode as u32;
    publication::install_file_at(directory, name, bytes, Some(replacement_mode), || {
        let current = statat(&held, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| changed())?;
        if &directory.read_manifests()? != conventional_manifests
            || &directory.read_regular_with_identity(OsStr::new(name))? != original
            || current.st_mode != stat.st_mode
            || current.st_uid != stat.st_uid
            || current.st_gid != stat.st_gid
            || current.st_nlink != 1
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

#[cfg(unix)]
fn lock_error(failure: rustix::io::Errno) -> Diagnostic {
    use rustix::io::Errno;

    let message = match failure {
        Errno::WOULDBLOCK => "Another set-version holds the qrate directory lock.".into(),
        Errno::BADF | Errno::NOLCK | Errno::NOTSUP | Errno::NOSYS | Errno::INVAL => format!(
            "This filesystem does not provide the exclusive directory lock required by set-version ({failure})."
        ),
        _ => format!("Cannot acquire the qrate directory lock: {failure}."),
    };
    error("manifest_write_lock", "qlirgo", message)
}

#[cfg(not(unix))]
fn install(
    _: &InputDirectory,
    _: &str,
    _: &(Vec<u8>, (u64, u64)),
    _: &[u8],
    _: &Files,
) -> Result<(), Diagnostic> {
    Err(edit_error(
        "Version editing is unavailable on this platform.",
    ))
}
