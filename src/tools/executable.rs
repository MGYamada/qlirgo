//! Capture selected executables once so installation-path swaps cannot redirect launch.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
use std::{
    fs::{File, Metadata, OpenOptions, Permissions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
};

use crate::executable::identity_error;
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
use crate::executable::{digest_file, same_file_state};
use crate::report::Diagnostic;

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
const EXECUTABLE_BYTES: u64 = 256 << 20;

pub(crate) struct SelectedExecutable {
    digest: String,
    path: PathBuf,
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
    file: File,
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
    snapshot: Snapshot,
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
enum Snapshot {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Anonymous,
    Private(Box<PrivateStage>),
}

impl SelectedExecutable {
    pub(crate) fn capture(path: &Path) -> Result<Self, Diagnostic> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
            use std::os::fd::AsRawFd;

            let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
            let fd = match memfd_create("qlirgo-tool", flags | MemfdFlags::EXEC) {
                Ok(fd) => fd,
                Err(rustix::io::Errno::INVAL) => memfd_create("qlirgo-tool", flags)
                    .map_err(|error| identity_error(error.to_string()))?,
                Err(error) => {
                    return Err(identity_error(format!(
                        "Cannot create executable snapshot: {error}"
                    )));
                }
            };
            let mut file = File::from(fd);
            capture_into(path, &mut file)?;
            fcntl_add_seals(
                &file,
                SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL,
            )
            .map_err(|error| identity_error(format!("Cannot seal selected executable: {error}")))?;
            file.seek(SeekFrom::Start(0))
                .map_err(|error| identity_error(error.to_string()))?;
            let digest = digest_file(
                file.try_clone()
                    .map_err(|error| identity_error(error.to_string()))?,
            )?;
            // The descriptor belongs to the live parent. Shebang interpreters can
            // reopen it after the child's CLOEXEC descriptors close.
            let path = PathBuf::from(format!(
                "/proc/{}/fd/{}",
                std::process::id(),
                file.as_raw_fd()
            ));
            Ok(Self {
                digest,
                path,
                file,
                snapshot: Snapshot::Anonymous,
            })
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        Self::capture_reopenable(path)
    }

    /// Capture for a consumer that canonicalizes the executable path itself.
    pub(crate) fn capture_reopenable(path: &Path) -> Result<Self, Diagnostic> {
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
        {
            let root = tempfile::Builder::new()
                .prefix("qlirgo-tool-")
                .tempdir()
                .map_err(|error| identity_error(error.to_string()))?;
            let stage_path = std::fs::canonicalize(root.path())
                .map_err(|error| identity_error(error.to_string()))?;
            let executable = stage_path.join("tool");
            let mut captured_file = OpenOptions::new()
                .create_new(true)
                .read(true)
                .write(true)
                .mode(0o600)
                .open(&executable)
                .map_err(|error| identity_error(error.to_string()))?;
            capture_into(path, &mut captured_file)?;
            captured_file
                .sync_all()
                .map_err(|error| identity_error(error.to_string()))?;
            let file_state = captured_file
                .metadata()
                .map_err(|error| identity_error(error.to_string()))?;
            captured_file
                .seek(SeekFrom::Start(0))
                .map_err(|error| identity_error(error.to_string()))?;
            let digest = digest_file(
                captured_file
                    .try_clone()
                    .map_err(|error| identity_error(error.to_string()))?,
            )?;
            let directory = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(&stage_path)
                .map_err(|error| identity_error(error.to_string()))?;
            let directory_state = directory
                .metadata()
                .map_err(|error| identity_error(error.to_string()))?;
            let mut stage = PrivateStage {
                _root: root,
                directory,
                file_state,
                directory_state,
            };
            stage
                .directory
                .set_permissions(Permissions::from_mode(0o500))
                .map_err(|error| identity_error(error.to_string()))?;
            stage.directory_state = stage
                .directory
                .metadata()
                .map_err(|error| identity_error(error.to_string()))?;
            // Keep the identity of the file written above even though execution
            // requires dropping its writable descriptor.
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&executable)
                .map_err(|error| identity_error(error.to_string()))?;
            drop(captured_file);
            let captured = Self {
                digest,
                path: executable,
                file,
                snapshot: Snapshot::Private(Box::new(stage)),
            };
            captured.verify()?;
            Ok(captured)
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
        {
            let _ = path;
            Err(identity_error(
                "Object-bound executable launch is unavailable on this platform.",
            ))
        }
    }

    pub(crate) fn digest(&self) -> &str {
        &self.digest
    }

    pub(super) fn command(&self) -> Result<Command, Diagnostic> {
        Ok(Command::new(self.launch_path()?))
    }

    pub(crate) fn launch_path(&self) -> Result<&Path, Diagnostic> {
        self.verify()?;
        Ok(&self.path)
    }

    pub(crate) fn verify(&self) -> Result<(), Diagnostic> {
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
        match &self.snapshot {
            #[cfg(any(target_os = "linux", target_os = "android"))]
            Snapshot::Anonymous => {
                use rustix::fs::{SealFlags, fcntl_get_seals};
                let seals = fcntl_get_seals(&self.file)
                    .map_err(|error| identity_error(error.to_string()))?;
                if !seals.contains(
                    SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL,
                ) {
                    return Err(identity_error(
                        "Selected executable snapshot is not sealed.",
                    ));
                }
            }
            Snapshot::Private(stage) => stage.verify(&self.file, &self.path)?,
        }
        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn capture_into(path: &Path, destination: &mut File) -> Result<(), Diagnostic> {
    let mut source = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| identity_error(format!("Cannot open selected executable: {error}")))?;
    let before = source
        .metadata()
        .map_err(|error| identity_error(error.to_string()))?;
    if !before.is_file() || before.permissions().mode() & 0o111 == 0 {
        return Err(identity_error(
            "Selected executable must be an executable ordinary file.",
        ));
    }
    let count = std::io::copy(
        &mut Read::by_ref(&mut source).take(EXECUTABLE_BYTES + 1),
        destination,
    )
    .map_err(|error| identity_error(format!("Cannot capture selected executable: {error}")))?;
    if count > EXECUTABLE_BYTES {
        return Err(identity_error(
            "Selected executable exceeds the 256 MiB capture limit.",
        ));
    }
    let after = source
        .metadata()
        .map_err(|error| identity_error(error.to_string()))?;
    if !same_file_state(&before, &after) || count != before.len() {
        return Err(identity_error(
            "Selected executable changed during capture.",
        ));
    }
    destination
        .flush()
        .map_err(|error| identity_error(error.to_string()))?;
    destination
        .set_permissions(Permissions::from_mode(0o500))
        .map_err(|error| identity_error(error.to_string()))
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
struct PrivateStage {
    _root: tempfile::TempDir,
    directory: File,
    file_state: Metadata,
    directory_state: Metadata,
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
impl PrivateStage {
    fn verify(&self, file: &File, path: &Path) -> Result<(), Diagnostic> {
        for (held, path, expected) in [
            (file, path, &self.file_state),
            (
                &self.directory,
                path.parent().expect("private parent"),
                &self.directory_state,
            ),
        ] {
            let current = held
                .metadata()
                .map_err(|error| identity_error(error.to_string()))?;
            let named = std::fs::symlink_metadata(path)
                .map_err(|error| identity_error(error.to_string()))?;
            if !same_file_state(expected, &current) || !same_file_state(expected, &named) {
                return Err(identity_error(
                    "Private executable snapshot changed during execution.",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
impl Drop for PrivateStage {
    fn drop(&mut self) {
        // Restore write permission before TempDir cleanup.
        let _ = self
            .directory
            .set_permissions(Permissions::from_mode(0o700));
    }
}
#[cfg(all(
    test,
    any(target_os = "linux", target_os = "android", target_os = "macos")
))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn selected_path_aba_cannot_change_the_captured_executable() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("tool");
        fs::write(&original, "#!/bin/sh\nprintf 'A'\n").unwrap();
        fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();
        let expected = crate::snapshot::digest_path(&original).unwrap();
        let tool = SelectedExecutable::capture(&original).unwrap();
        assert_eq!(tool.digest(), expected);
        let mut command = tool.command().unwrap();
        // Deterministic process-creation boundary: A was hashed, B occupies its
        // installation path at spawn, and A is restored before validation.
        fs::rename(&original, root.path().join("A")).unwrap();
        fs::write(&original, "#!/bin/sh\nprintf 'B'\n").unwrap();
        fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();
        let output = crate::tools::process::bounded_output(
            &mut command,
            crate::tools::process::DEFAULT_STDOUT_LIMIT,
        )
        .unwrap();
        fs::remove_file(&original).unwrap();
        fs::rename(root.path().join("A"), &original).unwrap();
        tool.verify().unwrap();
        assert_eq!(output.stdout, b"A");
        assert_eq!(crate::snapshot::digest_path(&original).unwrap(), expected);
        output.accept();
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn anonymous_snapshot_cannot_be_modified_or_truncated() {
        use std::io::Write;
        let shell = fs::canonicalize("/bin/sh").unwrap();
        let tool = SelectedExecutable::capture(&shell).unwrap();
        let mut file = tool.file.try_clone().unwrap();
        assert!(file.write_all(b"modified").is_err());
        assert!(file.set_len(0).is_err());
        tool.verify().unwrap();
    }

    #[test]
    fn private_stage_aba_is_rejected_and_cleanup_restores_directory_access() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("tool");
        fs::write(&original, "#!/bin/sh\nprintf 'A'\n").unwrap();
        fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();
        let tool = SelectedExecutable::capture_reopenable(&original).unwrap();
        assert_eq!(
            fs::canonicalize(tool.launch_path().unwrap()).unwrap(),
            tool.path
        );
        let stage = tool.path.parent().unwrap().to_path_buf();
        let mut command = tool.command().unwrap();
        // Deliberate same-user tampering of qlirgo's private state is detected.
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(&tool.path, stage.join("A")).unwrap();
        fs::write(&tool.path, "#!/bin/sh\nprintf 'B'\n").unwrap();
        fs::set_permissions(&tool.path, fs::Permissions::from_mode(0o500)).unwrap();
        let output = crate::tools::process::bounded_output(
            &mut command,
            crate::tools::process::DEFAULT_STDOUT_LIMIT,
        )
        .unwrap();
        fs::remove_file(&tool.path).unwrap();
        fs::rename(stage.join("A"), &tool.path).unwrap();
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o500)).unwrap();
        assert!(tool.verify().is_err());
        assert_eq!(output.stdout, b"B");
        drop(output);
        drop(tool);
        assert!(!stage.exists());
    }
}
