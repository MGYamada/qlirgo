//! Collect one test pass from the release image. Only the independent
//! verifier can authenticate the control, environment and observed results.
use super::installed::{Clock, authority, read, trial_route};
use super::trial::{self, Pass, Pin, Stage, Trial};
use super::{
    AcquiredAssets, Acquisition, Diagnostic, FORMAT, Installed, PairRecords, RECORD_LIMIT, Report,
    Route, failure, hash, pinned, verify_for,
};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    schema: u32,
    product_version: String,
    stage: Stage,
    route: Route,
    target: String,
    companion_target: String,
    os_abi: String,
    snapshot_sha256: String,
    revocations_sha256: String,
    clock: Clock,
    acquired_at: u64,
    max_offline_seconds: u64,
    upstream_prefix: PathBuf,
    companion_bin: PathBuf,
    manifest: PathBuf,
    environment_id: String,
    pass: Operation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
enum Operation {
    Online {},
    FreshOffline {},
    Replay { issued_sha256: String },
}

impl Control {
    fn validate(&self) -> Result<(), Diagnostic> {
        if self.schema != 1 || self.product_version != crate::VERSION {
            return Err(failure("invalid trial control schema or product version"));
        }
        for path in [&self.upstream_prefix, &self.companion_bin, &self.manifest] {
            if !path.is_absolute()
                || !path
                    .canonicalize()
                    .is_ok_and(|p| p.as_os_str() == path.as_os_str())
            {
                return Err(failure("expected absolute canonical trial paths"));
            }
        }
        if !self.manifest.ends_with("Qlirgo.toml") || !self.manifest.is_file() {
            return Err(failure("expected an explicit trial Qlirgo.toml"));
        }
        let image = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map_err(|e| failure(format!("cannot locate the running trial image: {e}")))?;
        if image != self.companion_bin.join("qlirgo") {
            return Err(failure(
                "trial requires the running qlirgo in the selected bin directory",
            ));
        }
        trial_route(self.route, &self.companion_bin)
    }
}

fn payload(bytes: Vec<u8>) -> Result<String, Diagnostic> {
    if bytes.len() > RECORD_LIMIT {
        return Err(failure("trial result exceeds the review limit"));
    }
    String::from_utf8(bytes).map_err(|_| failure("invalid trial result encoding"))
}

pub(in crate::qlirgo) fn run(directory: &Path, control_sha256: &str) -> Result<Report, Diagnostic> {
    let root = authority(directory)?;
    let control: Control = pinned(&read(&root, "trial.json")?, control_sha256, "trial control")?;
    control.validate()?;
    let records = PairRecords {
        snapshot: &read(&root, "snapshot.json")?,
        revocations: &read(&root, "revocations.json")?,
        compatibility: &read(&root, "compatibility.json")?,
    };
    let previous = match control.stage {
        Stage::Candidate => None,
        Stage::Public | Stage::Pair => Some(read(&root, "previous-replay.json")?),
    };
    let issued;
    let pass = match &control.pass {
        Operation::Online {} => Pass::Online,
        Operation::FreshOffline {} => Pass::FreshOffline,
        Operation::Replay { issued_sha256 } => {
            issued = read(&root, "issued.json")?;
            Pass::Replay(Pin {
                bytes: &issued,
                sha256: issued_sha256,
            })
        }
    };
    let trial = || Trial {
        stage: control.stage,
        pass,
        environment_id: &control.environment_id,
        previous_replay: previous.as_deref(),
    };
    let acquisition = Acquisition {
        route: control.route,
        target: &control.target,
        companion_target: &control.companion_target,
        os_abi: &control.os_abi,
        snapshot_sha256: &control.snapshot_sha256,
        revocations_sha256: &control.revocations_sha256,
        acquired_at: control.acquired_at,
        verification_time: control.clock.now()?,
        max_offline_seconds: control.max_offline_seconds,
    };
    let acquired = trial::acquire(
        trial(),
        &acquisition,
        records,
        AcquiredAssets {
            upstream_package: &directory.join("upstream.archive"),
            companion_payload: &directory.join("companion.archive"),
            support_crate: &directory.join("support.crate"),
        },
    )?;
    let verified_at = control.clock.now()?;
    let evidence = acquired.run(
        verified_at,
        Installed {
            upstream_prefix: &control.upstream_prefix,
            companion_bin: &control.companion_bin,
        },
        &control.manifest,
    )?;
    // Refuse a pass that outlived its authenticated window or installation.
    control.validate()?;
    let finished = control.clock.now()?;
    if finished < verified_at {
        return Err(failure("trial verification clock moved backwards"));
    }
    verify_for(
        &Acquisition {
            verification_time: finished,
            ..acquisition
        },
        records,
        Some(&trial()),
    )?;
    let receipt_sha256 = hash(&evidence.receipt);
    Ok(Report::ok(
        FORMAT,
        "qualification-trial",
        json!({
            "trial_only": true, "release_authority": false,
            "control_sha256": control_sha256, "receipt_sha256": receipt_sha256,
            "receipt": payload(evidence.receipt)?,
            "doctor": payload(evidence.doctor)?,
            "check": payload(evidence.check)?,
        }),
    ))
}
