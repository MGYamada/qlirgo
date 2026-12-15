//! Installer-selected entry point. No runtime option or qrate can select
//! the authority, change routes, or turn a bound build into a source build.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::{Mode, OFlags, open, openat};
use serde::{Deserialize, Serialize};

use super::{
    Acquisition, Diagnostic, Installed, PairRecords, QrateOperation, RECORD_LIMIT, Report, Request,
    Route, execute_qualified, failure, operations, repair,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Handoff {
    schema: u32,
    route: Route,
    target: String,
    companion_target: String,
    os_abi: String,
    snapshot_sha256: String,
    revocations_sha256: String,
    acquired_at: u64,
    max_offline_seconds: u64,
    clock: Clock,
    upstream_prefix: PathBuf,
    companion_bin: PathBuf,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Clock {
    SystemUtc,
}

impl Clock {
    pub(super) fn now(&self) -> Result<u64, Diagnostic> {
        match self {
            Self::SystemUtc => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| failure("cannot establish the verification time"))
                .map(|time| time.as_secs()),
        }
    }
}

/// Provision a fresh tracked Cargo installation after the caller has
/// authenticated both pins and approved the system UTC clock for offline use.
/// The caller controls writes to the physical installation during activation.
/// An existing record set is never replaced.
pub fn provision_registry_pair(
    acquisition: &Acquisition<'_>,
    records: PairRecords<'_>,
    assets: super::AcquiredAssets<'_>,
    installed: Installed<'_>,
) -> Result<(), Diagnostic> {
    use crate::snapshot::{Files, InputDirectory};
    use rustix::fs::mkdirat;

    let bin = installed.companion_bin;
    let upstream = installed.upstream_prefix;
    if acquisition.route != Route::CratesIo
        || super::running_companion_target() != Some(acquisition.companion_target)
        || !bin.is_absolute()
        || !bin.ends_with("bin")
        || !upstream.is_absolute()
    {
        return Err(failure(
            "expected a native crates.io pair and absolute installation paths",
        ));
    }
    authority(bin)?;
    let prefix = bin
        .parent()
        .ok_or_else(|| failure("missing Cargo prefix"))?;
    let verified = super::verified_assets(acquisition, records, assets)?;
    super::verify_installed(&verified.snapshot, installed)?;
    let handoff = Handoff {
        schema: 1,
        route: Route::CratesIo,
        target: acquisition.target.into(),
        companion_target: acquisition.companion_target.into(),
        os_abi: acquisition.os_abi.into(),
        snapshot_sha256: acquisition.snapshot_sha256.into(),
        revocations_sha256: acquisition.revocations_sha256.into(),
        acquired_at: acquisition.acquired_at,
        max_offline_seconds: acquisition.max_offline_seconds,
        clock: Clock::SystemUtc,
        upstream_prefix: upstream.to_owned(),
        companion_bin: bin.to_owned(),
    };
    let bytes = serde_json::to_vec(&handoff)
        .map_err(|err| failure(format!("cannot serialize acquisition.json: {err}")))?;
    if bytes.len() > RECORD_LIMIT {
        return Err(failure("acquisition.json exceeds the record limit"));
    }
    let files = Files::from([
        ("acquisition.json".into(), bytes),
        ("snapshot.json".into(), records.snapshot.to_vec()),
        ("revocations.json".into(), records.revocations.to_vec()),
        ("compatibility.json".into(), records.compatibility.to_vec()),
    ]);
    let mut parent = prefix.to_owned();
    for name in ["share", "qlirgo"] {
        let directory = authority(&parent)?;
        match mkdirat(&directory, name, Mode::from_raw_mode(0o755)) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(err) => return Err(failure(format!("cannot create {name}: {err}"))),
        }
        parent.push(name);
    }
    authority(&parent)?;
    let held = InputDirectory::open(&parent)
        .map_err(|err| failure(format!("cannot retain registry directory: {err}")))?;
    crate::publication::publish_new_at(&held, Path::new("crates-io"), &files, &Default::default())
        .map_err(|err| failure(format!("cannot install registry records: {err}")))
}

// Only the physical Cargo prefix may supply registry records. Tracking files
// indicate an installation, never an authority or a source of digests.
fn cargo_bin(image: &Path, version: &str) -> Result<Option<PathBuf>, Diagnostic> {
    let Some(bin) = image.parent().filter(|p| p.ends_with("bin")) else {
        return Ok(None);
    };
    let Some(root) = bin.parent() else {
        return Ok(None);
    };
    let present = |name: &str| match root.join(name).symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(failure(format!(
            "cannot inspect {name} in the Cargo prefix: {e}"
        ))),
    };
    // The published 0.3.1 contract predates acquisition records. Its source
    // rehearsal can opt in by provisioning the same protected directory.
    if present("share/qlirgo")?
        || (version != "0.3.1" && (present(".crates2.json")? || present(".crates.toml")?))
    {
        Ok(Some(bin.to_owned()))
    } else {
        Ok(None)
    }
}

fn installed_bin() -> Result<Option<PathBuf>, Diagnostic> {
    let image = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|err| failure(format!("cannot locate the running qlirgo: {err}")))?;
    cargo_bin(&image, crate::VERSION)
}

pub(in crate::qlirgo) fn qualified_cli() -> Result<bool, Diagnostic> {
    Ok(option_env!("QLIRGO_INSTALLED_PAIR").is_some() || installed_bin()?.is_some())
}

struct Selection {
    route: Route,
    directory: PathBuf,
    bin: Option<PathBuf>,
}

fn selection(binding: Option<&str>) -> Result<Option<Selection>, Diagnostic> {
    let (route, directory, bin) = if let Some(binding) = binding {
        let (route, path) = match binding.split_once(':') {
            Some(("candidate", path)) => (Route::Candidate, path),
            Some(("crates_io", path)) => (Route::CratesIo, path),
            Some(("prebuilt", path)) => (Route::Prebuilt, path),
            _ => return Err(failure("invalid installed pair build configuration")),
        };
        (route, PathBuf::from(path), None)
    } else {
        let Some(bin) = installed_bin()? else {
            return Ok(None);
        };
        let path = bin.with_file_name("share").join("qlirgo/crates-io");
        (Route::CratesIo, path, Some(bin))
    };
    Ok(Some(Selection {
        route,
        directory,
        bin,
    }))
}

// A trial cannot choose a different installer route or take the place of
// an ordinary handoff, including one with missing or unreadable records.
pub(super) fn trial_route(route: Route, companion_bin: &Path) -> Result<(), Diagnostic> {
    let Some(selected) = selection(option_env!("QLIRGO_INSTALLED_PAIR"))? else {
        return if route == Route::CratesIo {
            Err(failure("registry trial requires a tracked installation"))
        } else {
            Ok(())
        };
    };
    if route != selected.route {
        return Err(failure("trial route differs from the installed route"));
    }
    if let Some(bin) = selected.bin {
        authority(&bin)?;
        if companion_bin != bin
            || ![".crates2.json", ".crates.toml"].iter().any(|name| {
                bin.with_file_name(name)
                    .symlink_metadata()
                    .is_ok_and(|state| state.is_file())
            })
        {
            return Err(failure("trial requires the tracked Cargo bin directory"));
        }
        // Provisioning creates this directory as one unit. A partial
        // installation must not turn into a trial installation.
        match selected.directory.symlink_metadata() {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            _ => return Err(failure("expected an unprovisioned Cargo installation")),
        }
    }
    authority(&selected.directory)?;
    for name in [
        "acquisition.json",
        "snapshot.json",
        "revocations.json",
        "compatibility.json",
    ] {
        match selected.directory.join(name).symlink_metadata() {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(failure("expected an unprovisioned installer binding")),
        }
    }
    Ok(())
}

pub(in crate::qlirgo) fn execute(
    request: &Request,
    binding: Option<&str>,
) -> Result<Report, Diagnostic> {
    let supported = match request {
        Request::Doctor
        | Request::Qrate {
            operation: QrateOperation::Check,
            ..
        } => true,
        Request::Qrate {
            operation: QrateOperation::Build,
            ..
        }
        | Request::Lint { .. }
        | Request::DocumentTest(_) => false,
        Request::QualificationTrial { .. }
        | Request::Help
        | Request::Version
        | Request::Scaffold { .. }
        | Request::SetVersion { .. }
        | Request::Metadata { .. }
        | Request::Format { .. }
        | Request::Document { .. }
        | Request::Qrate {
            operation: QrateOperation::Test,
            ..
        } => return operations::execute(request),
    };
    let Some(Selection {
        route,
        directory,
        bin,
    }) = selection(binding)?
    else {
        return operations::execute(request);
    };
    if !supported {
        return Err(failure(
            "this installed pair supports native verification only for doctor and check",
        ));
    }
    run(request, route, &directory, bin.as_deref()).map_err(|error| repair(route, error))
}

fn run(
    request: &Request,
    route: Route,
    path: &Path,
    cargo_bin: Option<&Path>,
) -> Result<Report, Diagnostic> {
    let directory = authority(path)?;
    let handoff: Handoff = serde_json::from_slice(&read(&directory, "acquisition.json")?)
        .map_err(|err| failure(format!("invalid acquisition.json: {err}")))?;
    if handoff.schema != 1 || handoff.route != route {
        return Err(failure(
            "acquisition.json does not match the installed route or schema",
        ));
    }
    if !handoff.upstream_prefix.is_absolute() || !handoff.companion_bin.is_absolute() {
        return Err(failure(
            "acquisition.json requires absolute installation paths",
        ));
    }
    if let Some(bin) = cargo_bin {
        if handoff.companion_bin != bin {
            return Err(failure(
                "acquisition.json names a different Cargo bin directory",
            ));
        }
        authority(bin)?;
    }
    let snapshot = read(&directory, "snapshot.json")?;
    let revocations = read(&directory, "revocations.json")?;
    let compatibility = read(&directory, "compatibility.json")?;
    let verification_time = handoff.clock.now()?;
    let acquisition = Acquisition {
        route,
        target: &handoff.target,
        companion_target: &handoff.companion_target,
        os_abi: &handoff.os_abi,
        snapshot_sha256: &handoff.snapshot_sha256,
        revocations_sha256: &handoff.revocations_sha256,
        acquired_at: handoff.acquired_at,
        verification_time,
        max_offline_seconds: handoff.max_offline_seconds,
    };
    execute_qualified(
        request,
        &acquisition,
        PairRecords {
            snapshot: &snapshot,
            revocations: &revocations,
            compatibility: &compatibility,
        },
        Installed {
            upstream_prefix: &handoff.upstream_prefix,
            companion_bin: &handoff.companion_bin,
        },
    )
}

// The installer/operator controls this hierarchy independently of the project.
// Walk by handle so no symlink or intervening rename can redirect a child open.
pub(super) fn authority(path: &Path) -> Result<File, Diagnostic> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let problem = |err| {
        failure(format!(
            "cannot open acquisition directory {}: {err}",
            path.display()
        ))
    };
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) || path.parent().is_none() {
        return Err(failure("expected an absolute acquisition directory"));
    }
    let mut directory = File::from(open("/", flags, Mode::empty()).map_err(problem)?);
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(failure("invalid acquisition directory component"));
        };
        directory = File::from(openat(&directory, name, flags, Mode::empty()).map_err(problem)?);
        protected(&directory, "acquisition directory")?;
    }
    Ok(directory)
}

fn protected(file: &File, label: &str) -> Result<std::fs::Metadata, Diagnostic> {
    let state = file
        .metadata()
        .map_err(|err| failure(format!("cannot inspect {label}: {err}")))?;
    if (state.uid() != 0 && state.uid() != rustix::process::geteuid().as_raw())
        || state.mode() & 0o022 != 0
    {
        return Err(failure(format!("unprotected {label}")));
    }
    Ok(state)
}

pub(super) fn read(directory: &File, name: &str) -> Result<Vec<u8>, Diagnostic> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let file = File::from(
        openat(directory, name, flags, Mode::empty())
            .map_err(|err| failure(format!("cannot open {name}: {err}")))?,
    );
    let state = protected(&file, name)?;
    if !state.is_file() || !(1..=RECORD_LIMIT as u64).contains(&state.len()) {
        return Err(failure(format!(
            "expected a bounded regular file for {name}"
        )));
    }
    let mut bytes = Vec::new();
    (&file)
        .take(RECORD_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| failure(format!("cannot read {name}: {err}")))?;
    if bytes.len() as u64 != state.len()
        || !crate::executable::same_file_state(&state, &protected(&file, name)?)
    {
        return Err(failure(format!("{name} changed during capture")));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_selection_does_not_require_readable_records_or_cargo_metadata() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        let cli = bin.join("qlirgo");
        let selected = || cargo_bin(&cli, "0.3.2").unwrap();
        assert_eq!(selected(), None);
        for name in [".crates.toml", ".crates2.json"] {
            let marker = root.path().join(name);
            std::fs::write(&marker, b"not an authority").unwrap();
            assert_eq!(selected().as_deref(), Some(bin.as_path()));
            assert_eq!(cargo_bin(&cli, "0.3.1").unwrap(), None);
            std::fs::remove_file(&marker).unwrap();
        }
        std::fs::create_dir_all(root.path().join("share/qlirgo")).unwrap();
        assert_eq!(selected(), Some(bin));
        let dev = root.path().join("debug/qlirgo");
        assert_eq!(cargo_bin(&dev, "0.3.2").unwrap(), None);
    }
}
