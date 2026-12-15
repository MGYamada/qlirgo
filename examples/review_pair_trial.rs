//! Offline operator example for independently authenticated trial evidence.
//! Never acquires products, issues a qualification or provisions a CLI.
#![forbid(unsafe_code)]

use qlirgo_tools::qlirgo::qualification::{
    Acquisition, PairRecords, Route,
    trial::{self, Evidence, Pass, Pin, Stage, Trial},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: u64 = 1 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    schema: u32,
    product_version: String,
    stage: Stage,
    route: Route,
    target: String,
    companion_target: String,
    os_abi: String,
    snapshot_sha256: String,
    revocations_sha256: String,
    max_offline_seconds: u64,
    review: Request,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
enum Request {
    Draft {
        online: Observation,
        fresh_offline: Observation,
        issued_at: u64,
    },
    Replay {
        issued_sha256: String,
        replay: Observation,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    environment_id: String,
    acquired_at: u64,
    verified_at: u64,
    receipt_sha256: String,
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

// The reviewer supplies a private, fixed working directory. The packet has
// no file selectors. Each input is read once and checked from captured bytes.
fn read(root: &Path, name: &str) -> Result<Vec<u8>> {
    let path = root.join(name);
    if !path.symlink_metadata()?.is_file() {
        return Err(format!("expected regular {name}").into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > LIMIT {
        return Err(format!("empty or oversized {name}").into());
    }
    Ok(bytes)
}

fn evidence(root: &Path, pass: &str) -> Result<Evidence> {
    Ok(Evidence {
        receipt: read(root, &format!("{pass}-receipt.json"))?,
        doctor: read(root, &format!("{pass}-doctor.json"))?,
        check: read(root, &format!("{pass}-check.json"))?,
    })
}

struct Inputs<'a> {
    review: &'a Review,
    records: PairRecords<'a>,
    previous: Option<&'a [u8]>,
}

impl Inputs<'_> {
    fn check<'a>(
        &self,
        evidence: &'a Evidence,
        observed: &'a Observation,
        pass: Pass<'_>,
    ) -> Result<Pin<'a>> {
        let r = self.review;
        let trial = Trial {
            stage: r.stage,
            environment_id: &observed.environment_id,
            pass,
            previous_replay: self.previous,
        };
        let acquisition = Acquisition {
            route: r.route,
            target: &r.target,
            companion_target: &r.companion_target,
            os_abi: &r.os_abi,
            snapshot_sha256: &r.snapshot_sha256,
            revocations_sha256: &r.revocations_sha256,
            max_offline_seconds: r.max_offline_seconds,
            acquired_at: observed.acquired_at,
            verification_time: observed.verified_at,
        };
        Ok(evidence.review(&observed.receipt_sha256, &trial, &acquisition, self.records)?)
    }
}

fn review(root: &Path, trusted: &str) -> Result<Vec<u8>> {
    let control = read(root, "review.json")?;
    if digest(&control) != trusted {
        return Err("unexpected review input".into());
    }
    let r: Review = serde_json::from_slice(&control)?;
    if r.schema != 1 || r.product_version != qlirgo_tools::VERSION {
        return Err("unsupported review schema or different linked product".into());
    }
    let snapshot = read(root, "snapshot.json")?;
    let revocations = read(root, "revocations.json")?;
    let compatibility = read(root, "compatibility.json")?;
    let previous = match r.stage {
        Stage::Candidate => None,
        Stage::Public | Stage::Pair => Some(read(root, "previous-replay.json")?),
    };
    let inputs = Inputs {
        review: &r,
        records: PairRecords {
            snapshot: &snapshot,
            revocations: &revocations,
            compatibility: &compatibility,
        },
        previous: previous.as_deref(),
    };
    match &r.review {
        Request::Draft {
            online,
            fresh_offline,
            issued_at,
        } => {
            let first = evidence(root, "online")?;
            let second = evidence(root, "fresh-offline")?;
            let a = inputs.check(&first, online, Pass::Online)?;
            let b = inputs.check(&second, fresh_offline, Pass::FreshOffline)?;
            #[derive(Deserialize)]
            struct Window {
                expires_at: u64,
            }
            for bytes in [&snapshot, &revocations] {
                if *issued_at >= serde_json::from_slice::<Window>(bytes)?.expires_at {
                    return Err(
                        "proposed issuance outside the authenticated validity window".into(),
                    );
                }
            }
            Ok(trial::draft_record(a, b, *issued_at)?)
        }
        Request::Replay {
            issued_sha256,
            replay,
        } => {
            let issued = read(root, "issued.json")?;
            let pass = Pass::Replay(Pin {
                bytes: &issued,
                sha256: issued_sha256,
            });
            let third = evidence(root, "replay")?;
            inputs.check(&third, replay, pass)?;
            Ok(third.receipt)
        }
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [directory, pin] = args.as_slice() else {
        return Err("usage: review_pair_trial DIRECTORY sha256:REVIEW_DIGEST".into());
    };
    let result = review(Path::new(directory), pin.to_str().ok_or("invalid pin")?)?;
    std::io::stdout().lock().write_all(&result)?;
    Ok(())
}

#[cfg(test)]
#[path = "review_pair_trial/tests.rs"]
mod tests;
