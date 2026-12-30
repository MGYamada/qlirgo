//! Per-file atomic replacement through held directories, without following links.

// The public failure contract carries a diagnostic and the completed update list.
#![allow(clippy::result_large_err)]

use std::path::Path;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{Files, InputDirectory};

#[cfg(unix)]
use super::inputs::DirectoryIdentity;
use super::{changed_files, inputs::ParentIdentities, validate_formatted};

#[derive(Debug)]
pub struct ApplyFailure {
    pub diagnostic: Diagnostic,
    pub updated_files: Vec<String>,
}

fn failure(diagnostic: Diagnostic, updated_files: &[String]) -> ApplyFailure {
    ApplyFailure {
        diagnostic,
        updated_files: updated_files.to_vec(),
    }
}

fn changed(label: &str) -> Diagnostic {
    Diagnostic::error(
        "source_changed",
        "qlirgo",
        format!("Source changed after capture: {label}. Read it again and repeat the preview."),
    )
}

fn io_error(label: &str, error: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::error(
        "format_write",
        "qlirgo",
        format!("Cannot safely update source {label}: {error}"),
    )
}

/// Validate all candidates and all captured current bytes before the first write.
/// Each replacement is atomic; a later failure reports the already updated prefix.
pub fn apply_files(
    root: &Path,
    original: &Files,
    formatted: &Files,
) -> Result<Vec<String>, ApplyFailure> {
    let root = InputDirectory::open(root).map_err(|error| failure(error, &[]))?;
    apply_captured(&root, original, formatted)
}

/// Apply only through the directory object retained when the inputs were captured.
pub fn apply_captured(
    root: &InputDirectory,
    original: &Files,
    formatted: &Files,
) -> Result<Vec<String>, ApplyFailure> {
    apply_captured_with_verifier(root, original, formatted, || Ok(()))
}

/// Revalidate the effecting executable after preparation and before source replacement.
pub fn apply_captured_with_verifier(
    root: &InputDirectory,
    original: &Files,
    formatted: &Files,
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Vec<String>, ApplyFailure> {
    root.verify().map_err(|error| failure(error, &[]))?;
    validate_formatted(original, formatted).map_err(|diagnostic| failure(diagnostic, &[]))?;
    apply_prepared(root, original, formatted, None, false, verify)
}

/// Apply a candidate validated by this formatter invocation.
pub(crate) fn apply_prepared(
    root: &InputDirectory,
    original: &Files,
    formatted: &Files,
    parents: Option<&ParentIdentities>,
    backup: bool,
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Vec<String>, ApplyFailure> {
    root.verify().map_err(|error| failure(error, &[]))?;
    if original.is_empty() {
        return Ok(Vec::new());
    }
    apply(root, original, formatted, parents, backup, verify)
}

#[cfg(unix)]
struct StageDirectory {
    parent: std::fs::File,
    directory: std::fs::File,
    name: String,
}

#[cfg(unix)]
impl StageDirectory {
    fn create(parent: std::fs::File) -> std::io::Result<Self> {
        use rustix::fs::{Mode, OFlags, fstat, mkdirat, openat};
        use std::sync::atomic::{AtomicU64, Ordering};

        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            ".qlifmt-{}-{}.tmp",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        );
        mkdirat(&parent, name.as_str(), Mode::RWXU)?;
        let directory = std::fs::File::from(openat(
            &parent,
            name.as_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let stat = fstat(&directory)?;
        if stat.st_uid != rustix::process::geteuid().as_raw() || stat.st_mode & 0o077 != 0 {
            return Err(std::io::Error::other(
                "Formatter staging requires an owner-only directory.",
            ));
        }
        Ok(Self {
            parent,
            directory,
            name,
        })
    }

    fn still_named(&self) -> std::io::Result<bool> {
        crate::support::snapshot::still_named(&self.parent, self.name.as_ref(), &self.directory)
    }
}

#[cfg(unix)]
impl Drop for StageDirectory {
    fn drop(&mut self) {
        if self.still_named().unwrap_or(false) {
            let _ = rustix::fs::unlinkat(
                &self.parent,
                self.name.as_str(),
                rustix::fs::AtFlags::REMOVEDIR,
            );
        }
    }
}

#[cfg(unix)]
struct Staged<'a> {
    stage: &'a StageDirectory,
    output: std::fs::File,
    temporary: String,
    name: String,
    label: String,
    installed: bool,
}

#[cfg(unix)]
impl Staged<'_> {
    fn still_named(&self) -> std::io::Result<bool> {
        crate::support::snapshot::still_named(
            &self.stage.directory,
            self.temporary.as_ref(),
            &self.output,
        )
    }

    fn install(&mut self) -> Result<(), Diagnostic> {
        if !self
            .stage
            .still_named()
            .map_err(|error| io_error(&self.label, error))?
            || !self
                .still_named()
                .map_err(|error| io_error(&self.label, error))?
        {
            return Err(io_error(&self.label, "Staged file identity changed."));
        }
        // Resolve the candidate inside the held private directory throughout the rename.
        rustix::fs::renameat(
            &self.stage.directory,
            self.temporary.as_str(),
            &self.stage.parent,
            self.name.as_str(),
        )
        .map_err(|error| io_error(&self.label, error))?;
        self.installed = true;
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if !self.installed && self.still_named().unwrap_or(false) {
            let _ = rustix::fs::unlinkat(
                &self.stage.directory,
                self.temporary.as_str(),
                rustix::fs::AtFlags::empty(),
            );
        }
    }
}

#[cfg(unix)]
fn apply(
    root: &InputDirectory,
    original: &Files,
    formatted: &Files,
    parents: Option<&ParentIdentities>,
    backup: bool,
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Vec<String>, ApplyFailure> {
    apply_inner(
        root,
        original,
        formatted,
        parents,
        backup,
        |_, _| {},
        verify,
    )
}

#[cfg(all(unix, test))]
fn apply_with_hook(
    root: &InputDirectory,
    original: &Files,
    formatted: &Files,
    before_replace: impl FnMut(&str, usize),
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Vec<String>, ApplyFailure> {
    apply_inner(
        root,
        original,
        formatted,
        None,
        false,
        before_replace,
        verify,
    )
}

#[cfg(unix)]
fn apply_inner(
    root: &InputDirectory,
    original: &Files,
    formatted: &Files,
    parents: Option<&ParentIdentities>,
    backup: bool,
    mut before_replace: impl FnMut(&str, usize),
    verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Vec<String>, ApplyFailure> {
    use std::fs::File;
    use std::io::{Read, Write};

    use rustix::fs::{AtFlags, Mode, OFlags, fstat, openat, statat};

    let directory_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root_file = root.held_file().map_err(|error| failure(error, &[]))?;

    fn parent(
        root: &File,
        label: &str,
        flags: OFlags,
        ancestry: Option<&[DirectoryIdentity]>,
    ) -> Result<(File, String), Diagnostic> {
        let mut directory = root.try_clone().map_err(|error| io_error(label, error))?;
        let mut components = label.split('/').enumerate().peekable();
        while let Some((index, component)) = components.next() {
            if components.peek().is_none() {
                return Ok((directory, component.to_owned()));
            }
            directory = File::from(
                openat(&directory, component, flags, Mode::empty())
                    .map_err(|error| io_error(label, error))?,
            );
            if let Some(ancestry) = ancestry {
                let actual =
                    DirectoryIdentity::read(&directory).map_err(|error| io_error(label, error))?;
                if ancestry.get(index) != Some(&actual) {
                    return Err(changed(label));
                }
            }
        }
        Err(io_error(label, "Invalid empty source path."))
    }

    let open_parent = |label: &str| {
        parent(
            &root_file,
            label,
            directory_flags,
            parents.map(|parents| parents[label].as_slice()),
        )
    };

    fn current(
        directory: &File,
        name: &str,
        label: &str,
        replacing: bool,
        expected: &[u8],
        staged_from: Option<&std::fs::Metadata>,
    ) -> Result<(), Diagnostic> {
        use crate::support::executable::same_file_state;
        use std::os::unix::fs::MetadataExt;

        // Opening an update target without truncation also checks ACL access.
        let access = if replacing {
            OFlags::RDWR
        } else {
            OFlags::RDONLY
        };
        let fd = openat(
            directory,
            name,
            access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| io_error(label, error))?;
        let file = File::from(fd);
        let stat = file.metadata().map_err(|error| io_error(label, error))?;
        if !stat.is_file() {
            return Err(io_error(label, "Source must be an ordinary file."));
        }
        if replacing
            && (stat.nlink() != 1
                || stat.uid() != rustix::process::geteuid().as_raw()
                || stat.mode() & 0o200 == 0)
        {
            return Err(io_error(
                label,
                "Replacing a source requires a single hard link, effective-user ownership and owner write permission.",
            ));
        }
        let mut bytes = Vec::new();
        (&file)
            .take(crate::support::snapshot::FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| io_error(label, error))?;
        let after = file.metadata().map_err(|error| io_error(label, error))?;
        if bytes != expected
            || !same_file_state(&stat, &after)
            || staged_from.is_some_and(|captured| !same_file_state(captured, &after))
            || !crate::support::snapshot::still_named(directory, name.as_ref(), &file)
                .map_err(|error| io_error(label, error))?
        {
            return Err(changed(label));
        }
        Ok(())
    }

    // Explicit file lists and standalone roots can span an output tree.
    let editable_root = root.editable_root().map_err(|error| failure(error, &[]))?;
    // All selected source paths are checked, including files with no changes.
    for (label, expected) in original {
        let (directory, name) = open_parent(label).map_err(|error| failure(error, &[]))?;
        let replacing = original[label] != formatted[label];
        current(&directory, &name, label, replacing, expected, None)
            .map_err(|error| failure(error, &[]))?;
        if replacing {
            crate::support::snapshot::require_editable_path(&editable_root.join(label))
                .map_err(|error| failure(error, &[]))?;
        }
        if backup && replacing {
            let backup_name = format!("{name}.bk");
            match statat(&directory, backup_name.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
                Err(rustix::io::Errno::NOENT) => {}
                Err(error) => return Err(failure(io_error(label, error), &[])),
                Ok(_) => {
                    return Err(failure(
                        io_error(label, "The requested .bk backup already exists."),
                        &[],
                    ));
                }
            }
        }
    }
    // Keep only the directory and file descriptors for the next update.
    let mut updated = Vec::new();
    let mut verify = Some(verify);
    for label in changed_files(original, formatted) {
        let (directory, name) = open_parent(&label).map_err(|error| failure(error, &updated))?;
        let input = File::from(
            openat(
                &directory,
                name.as_str(),
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| failure(io_error(&label, error), &updated))?,
        );
        let metadata = input
            .metadata()
            .map_err(|error| failure(io_error(&label, error), &updated))?;
        if !metadata.is_file() {
            return Err(failure(
                io_error(&label, "Source must be an ordinary file."),
                &updated,
            ));
        }
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(metadata.permissions().mode() & 0o777);
        let stage = StageDirectory::create(directory)
            .map_err(|error| failure(io_error(&label, error), &updated))?;
        let temporary = "candidate.tmp".to_owned();
        let fd = openat(
            &stage.directory,
            temporary.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|error| failure(io_error(&label, error), &updated))?;
        let mut candidate = Staged {
            stage: &stage,
            output: File::from(fd),
            temporary,
            installed: false,
            name,
            label,
        };
        candidate
            .output
            .write_all(&formatted[&candidate.label])
            .and_then(|()| candidate.output.set_permissions(permissions.clone()))
            .and_then(|()| candidate.output.sync_all())
            .map_err(|error| failure(io_error(&candidate.label, error), &updated))?;

        before_replace(&candidate.label, updated.len());
        let revalidate = || -> Result<(), ApplyFailure> {
            root.verify().map_err(|error| failure(error, &updated))?;
            let (fresh_parent, _) =
                open_parent(&candidate.label).map_err(|error| failure(error, &updated))?;
            let old_parent = fstat(&candidate.stage.parent)
                .map_err(|error| failure(io_error(&candidate.label, error), &updated))?;
            let new_parent = fstat(&fresh_parent)
                .map_err(|error| failure(io_error(&candidate.label, error), &updated))?;
            if old_parent.st_dev != new_parent.st_dev || old_parent.st_ino != new_parent.st_ino {
                return Err(failure(changed(&candidate.label), &updated));
            }
            current(
                &candidate.stage.parent,
                &candidate.name,
                &candidate.label,
                true,
                &original[&candidate.label],
                Some(&metadata),
            )
            .map_err(|error| failure(error, &updated))
        };
        if let Some(verify) = verify.take() {
            verify().map_err(|error| failure(error, &updated))?;
        }
        if backup {
            revalidate()?;
            backup_original(&candidate, &original[&candidate.label], permissions)
                .map_err(|error| failure(error, &updated))?;
        }
        // Reopen and compare after both the executable hash and backup fsync.
        revalidate()?;
        candidate
            .install()
            .map_err(|error| failure(error, &updated))?;
        updated.push(candidate.label.clone());
    }
    Ok(updated)
}

#[cfg(unix)]
fn backup_original(
    candidate: &Staged<'_>,
    bytes: &[u8],
    permissions: std::fs::Permissions,
) -> Result<(), Diagnostic> {
    use rustix::fs::{AtFlags, Mode, OFlags, linkat, openat};
    use std::io::Write;
    let stage = candidate.stage;
    let fd = openat(
        &stage.directory,
        "backup.tmp",
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|error| io_error(&candidate.label, error))?;
    let mut backup = Staged {
        stage,
        output: std::fs::File::from(fd),
        temporary: "backup.tmp".into(),
        name: format!("{}.bk", candidate.name),
        label: candidate.label.clone(),
        installed: false,
    };
    backup
        .output
        .write_all(bytes)
        .and_then(|()| backup.output.set_permissions(permissions))
        .and_then(|()| backup.output.sync_all())
        .map_err(|error| io_error(&backup.label, error))?;
    if !stage
        .still_named()
        .map_err(|error| io_error(&backup.label, error))?
        || !backup
            .still_named()
            .map_err(|error| io_error(&backup.label, error))?
    {
        return Err(io_error(&backup.label, "Staged backup identity changed."));
    }
    linkat(
        &stage.directory,
        backup.temporary.as_str(),
        &stage.parent,
        backup.name.as_str(),
        AtFlags::empty(),
    )
    .map_err(|error| io_error(&backup.label, error))
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::format_files;
    use super::*;

    #[test]
    fn saves_during_executable_verification_survive_with_or_without_backup() {
        use std::fs;
        for backup in [false, true] {
            let home = tempfile::tempdir().unwrap();
            let source = home.path().join("edited.qli");
            fs::write(&source, "fn f(b:Bit)->Bit{b}").unwrap();
            let root = InputDirectory::open(home.path()).unwrap();
            let original = root.collect(Some("qli")).unwrap();
            let formatted = format_files(&original).unwrap();
            let edit = "fn saved(b:Bit)->Bit{b}";
            let failed = apply_inner(
                &root,
                &original,
                &formatted,
                None,
                backup,
                |_, _| {},
                || {
                    fs::write(&source, edit).unwrap();
                    Ok(())
                },
            )
            .unwrap_err();
            assert_eq!(failed.diagnostic.id, "source_changed");
            assert!(failed.updated_files.is_empty());
            assert_eq!(fs::read_to_string(source).unwrap(), edit);
            assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn explicit_file_updates_reject_replaced_directory_ancestry() {
        use std::fs;

        for during_staging in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let first = root.path().join("a.qli");
            let ancestor = root.path().join("nested");
            let moved = root.path().join("moved");
            let second = ancestor.join("child/z.qli");
            fs::create_dir_all(second.parent().unwrap()).unwrap();
            let original = "fn f(b:Bit)->Bit{b}\n";
            let first_source = if during_staging {
                "fn f(b: Bit) -> Bit {\n    b\n}\n"
            } else {
                original
            };
            fs::write(&first, first_source).unwrap();
            fs::write(&second, original).unwrap();
            let (input, parents) =
                super::super::inputs::capture_files(&[first.clone(), second.clone()]).unwrap();
            let formatted = format_files(input.sources.files()).unwrap();
            let replace = || {
                fs::rename(&ancestor, &moved).unwrap();
                fs::create_dir(&ancestor).unwrap();
                if during_staging {
                    // Reattach the original immediate parent under a different ancestor.
                    fs::rename(moved.join("child"), ancestor.join("child")).unwrap();
                } else {
                    fs::create_dir(ancestor.join("child")).unwrap();
                    fs::write(&second, original).unwrap();
                }
            };
            if !during_staging {
                replace();
            }
            let failure = apply_inner(
                &input.original_root,
                input.sources.files(),
                &formatted,
                Some(&parents),
                true,
                |_, _| {
                    if during_staging {
                        replace();
                    }
                },
                || Ok(()),
            )
            .unwrap_err();
            assert_eq!(failure.diagnostic.id, "source_changed");
            assert!(failure.updated_files.is_empty());
            assert_eq!(fs::read_to_string(&first).unwrap(), first_source);
            assert_eq!(fs::read_to_string(&second).unwrap(), original);
            assert!(!root.path().join("a.qli.bk").exists());
            assert!(!ancestor.join("child/z.qli.bk").exists());
            if !during_staging {
                assert_eq!(
                    fs::read_to_string(moved.join("child/z.qli")).unwrap(),
                    original
                );
            }
        }
    }

    #[test]
    fn mismatched_staging_entries_are_neither_installed_nor_cleaned_up() {
        use std::fs::{self, File};
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let stage = StageDirectory::create(File::open(root).unwrap()).unwrap();
        let staging = root.join(&stage.name);
        fs::write(staging.join("held"), b"formatted").unwrap();
        fs::write(staging.join("other"), b"formatted").unwrap();
        symlink("held", staging.join("link")).unwrap();
        for name in ["other", "link", "absent"] {
            fs::write(root.join(name), b"original").unwrap();
            let mut staged = Staged {
                stage: &stage,
                output: File::open(staging.join("held")).unwrap(),
                temporary: name.to_owned(),
                name: name.to_owned(),
                label: name.to_owned(),
                installed: false,
            };
            assert_eq!(staged.install().unwrap_err().id, "format_write");
            drop(staged);
            assert_eq!(fs::read(root.join(name)).unwrap(), b"original");
            assert_eq!(fs::read(staging.join("other")).unwrap(), b"formatted");
            assert_eq!(
                fs::read_link(staging.join("link")).unwrap(),
                Path::new("held")
            );
            assert!(!staging.join("absent").exists());
        }
    }

    #[test]
    fn a_different_empty_directory_is_preserved_during_staging_cleanup() {
        use std::fs::{self, File};
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        fs::create_dir(root.join("held")).unwrap();
        fs::create_dir(root.join("other")).unwrap();
        let stage = StageDirectory {
            parent: File::open(root).unwrap(),
            directory: File::open(root.join("held")).unwrap(),
            name: "other".to_owned(),
        };
        assert!(!stage.still_named().unwrap());
        drop(stage);
        assert!(root.join("other").is_dir());
    }

    #[test]
    fn staged_candidates_are_excluded_from_source_discovery() {
        let home = tempfile::tempdir().unwrap();
        let source = b"pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
        std::fs::write(home.path().join("module.qli"), source).unwrap();
        let root = InputDirectory::open(home.path()).unwrap();
        let original = root.collect(Some("qli")).unwrap();
        let formatted = format_files(&original).unwrap();
        let updated = apply_with_hook(
            &root,
            &original,
            &formatted,
            |_, _| assert_eq!(root.collect(Some("qli")).unwrap(), original),
            || Ok(()),
        )
        .unwrap();
        assert_eq!(updated, ["module.qli"]);
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 1);
    }

    #[test]
    fn byte_identical_directory_replacement_is_rejected_before_any_write() {
        for single_file in [false, true] {
            let home = tempfile::tempdir().unwrap();
            let root = home.path().join("src");
            let old = home.path().join("old");
            let source = b"pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
            std::fs::create_dir(&root).unwrap();
            std::fs::write(root.join("module.qli"), source).unwrap();
            let selected = if single_file {
                root.join("module.qli")
            } else {
                root.clone()
            };
            let input = crate::support::source::capture_source(&selected).unwrap();
            let formatted = format_files(input.sources.files()).unwrap();
            std::fs::rename(&root, &old).unwrap();
            std::fs::create_dir(&root).unwrap();
            std::fs::write(root.join("module.qli"), source).unwrap();
            let failed = apply_captured(&input.original_root, input.sources.files(), &formatted)
                .unwrap_err();
            assert!(failed.updated_files.is_empty());
            for directory in [&root, &old] {
                assert_eq!(std::fs::read(directory.join("module.qli")).unwrap(), source);
                assert_eq!(std::fs::read_dir(directory).unwrap().count(), 1);
            }
        }
    }

    #[test]
    fn later_io_failure_reports_the_atomic_update_prefix_and_cleans_staging() {
        let directory = tempfile::tempdir().unwrap();
        let source = b"pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
        let original = Files::from([
            ("a.qli".into(), source.to_vec()),
            ("b.qli".into(), source.to_vec()),
        ]);
        for (label, bytes) in &original {
            std::fs::write(directory.path().join(label), bytes).unwrap();
        }
        let formatted = format_files(&original).unwrap();
        let failed = apply_with_hook(
            &InputDirectory::open(directory.path()).unwrap(),
            &original,
            &formatted,
            |label, count| {
                if count == 1 {
                    std::fs::remove_file(directory.path().join(label)).unwrap();
                }
            },
            || Ok(()),
        )
        .unwrap_err();
        assert_eq!(failed.updated_files, ["a.qli"]);
        assert_eq!(failed.diagnostic.id, "format_write");
        assert_eq!(
            std::fs::read(directory.path().join("a.qli")).unwrap(),
            formatted["a.qli"]
        );
        assert!(std::fs::read_dir(directory.path()).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".qlifmt-")
        }));
    }
}

#[cfg(not(unix))]
fn apply(
    _root: &InputDirectory,
    _original: &Files,
    _formatted: &Files,
    _parents: Option<&ParentIdentities>,
    _backup: bool,
    _verify: impl FnOnce() -> Result<(), Diagnostic>,
) -> Result<Vec<String>, ApplyFailure> {
    Err(failure(
        io_error(
            "root",
            "Atomic formatter updates are supported only on Linux and macOS.",
        ),
        &[],
    ))
}
