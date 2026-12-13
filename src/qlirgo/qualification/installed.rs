//! Installer-selected entry point. No runtime option or qrate can select
//! the authority, change routes, or turn a bound build into a source build.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::{Mode, OFlags, open, openat};
use serde::Deserialize;

use super::{
    Acquisition, Diagnostic, Installed, PairRecords, QrateOperation, RECORD_LIMIT, Report, Request,
    Route, execute_qualified, failure, operations, repair,
};

#[derive(Deserialize)]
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

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Clock {
    SystemUtc,
}

pub(in crate::qlirgo) fn execute(request: &Request, binding: &str) -> Result<Report, Diagnostic> {
    match request {
        Request::Doctor
        | Request::Qrate {
            operation: QrateOperation::Check,
            ..
        } => {}
        Request::Qrate {
            operation: QrateOperation::Build,
            ..
        }
        | Request::Lint { .. }
        | Request::DocumentTest(_) => {
            return Err(failure(
                "this installed pair supports native verification only for doctor and check",
            ));
        }
        Request::Help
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
    }
    let (route, directory) = match binding.split_once(':') {
        Some(("candidate", path)) => (Route::Candidate, path),
        Some(("crates_io", path)) => (Route::CratesIo, path),
        Some(("prebuilt", path)) => (Route::Prebuilt, path),
        _ => return Err(failure("invalid installed pair build configuration")),
    };
    run(request, route, Path::new(directory)).map_err(|error| repair(route, error))
}

fn run(request: &Request, route: Route, path: &Path) -> Result<Report, Diagnostic> {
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
    let snapshot = read(&directory, "snapshot.json")?;
    let revocations = read(&directory, "revocations.json")?;
    let compatibility = read(&directory, "compatibility.json")?;
    let verification_time = match handoff.clock {
        Clock::SystemUtc => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| failure("cannot establish the verification time"))?
            .as_secs(),
    };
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
fn authority(path: &Path) -> Result<File, Diagnostic> {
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

fn read(directory: &File, name: &str) -> Result<Vec<u8>, Diagnostic> {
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
