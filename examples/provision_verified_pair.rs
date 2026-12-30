//! Private step of the cross-release rehearsal. The trusted caller
//! independently authenticates the policy, package bytes, clock and records,
//! pins the request and controls a fresh, protected work directory.
//! This example is excluded from the public package. It issues no approvals.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use qlirgo_tools::qlirgo::qualification::{
    AcquiredAssets, Acquisition, Installed, PairRecords, Route, provision_prebuilt_pair,
    provision_registry_pair,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// The workflow compiles this example in the selected, verified source.
// Only the selected source package can determine the installation layout.
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    stage: String,
    product_version: String,
    expires_at: u64,
    package: String,
    handoff: Handoff,
}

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
    clock: String,
    upstream_prefix: PathBuf,
    companion_bin: PathBuf,
}

fn record(path: &Path) -> Result<Vec<u8>> {
    let state = fs::symlink_metadata(path)?;
    if !state.is_file() || !(1..=1 << 20).contains(&state.len()) || path.canonicalize()? != path {
        return Err("invalid record path or size".into());
    }
    Ok(fs::read(path)?)
}

fn authorize(work: &Path, bytes: &[u8], pin: &str, now: u64) -> Result<Request> {
    if format!("sha256:{:x}", Sha256::digest(bytes)) != pin {
        return Err("unapproved provisioning request".into());
    }
    if !matches!(VERSION, "0.3.4" | "0.3.5" | "0.3.6") {
        return Err("unreviewed installer version".into());
    }
    let request: Request = serde_json::from_slice(bytes)?;
    let r = &request.handoff;
    let (suffix, upstream) = match r.target.as_str() {
        "x86_64-unknown-linux-gnu" => (".tar.gz", work.join("installed")),
        "aarch64-apple-darwin" | "x86_64-apple-darwin" => {
            (".pkg", PathBuf::from("/Library/Qleisli").join(VERSION))
        }
        _ => return Err("unknown upstream target".into()),
    };
    let bin = match r.route {
        Route::CratesIo => work.join("tracked/bin"),
        Route::Prebuilt => work.join("bundle/lib/qlirgo/paired/bin"),
        Route::Candidate => return Err("a candidate cannot be activated".into()),
    };
    let companion = match (r.target.as_str(), &r.route) {
        ("x86_64-unknown-linux-gnu", Route::Prebuilt) => "x86_64-unknown-linux-musl",
        (target, _) => target,
    };
    if !work.is_absolute()
        || r.companion_target != companion
        || request.stage != "installed"
        || request.product_version != VERSION
        || request.package != format!("qleisli-{VERSION}-{}{suffix}", r.target)
        || r.schema != 1
        || r.clock != "system_utc"
        || r.max_offline_seconds != 86_400
        || now < r.acquired_at
        || now >= request.expires_at
        || now - r.acquired_at >= r.max_offline_seconds
        || r.upstream_prefix != upstream
        || r.companion_bin != bin
    {
        return Err("invalid installation or authorization window".into());
    }
    Ok(request)
}

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [work, pin] = arguments.as_slice() else {
        return Err("expected work directory and approved installation request digest".into());
    };
    let work = Path::new(work);
    let bytes = record(&work.join("install-request.json"))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let request = authorize(work, &bytes, pin.to_str().ok_or("invalid digest")?, now)?;
    let r = request.handoff;
    if r.upstream_prefix.canonicalize()? != r.upstream_prefix
        || r.companion_bin.canonicalize()? != r.companion_bin
    {
        return Err("redirected installation".into());
    }
    let provision = match r.route {
        Route::CratesIo => provision_registry_pair,
        Route::Prebuilt => provision_prebuilt_pair,
        Route::Candidate => return Err("a candidate cannot be activated".into()),
    };
    let records = work.join("acquisition");
    let snapshot = record(&records.join("snapshot.json"))?;
    let revocations = record(&records.join("revocations.json"))?;
    let compatibility = record(&records.join("compatibility.json"))?;
    provision(
        &Acquisition {
            route: r.route,
            target: &r.target,
            companion_target: &r.companion_target,
            os_abi: &r.os_abi,
            snapshot_sha256: &r.snapshot_sha256,
            revocations_sha256: &r.revocations_sha256,
            acquired_at: r.acquired_at,
            verification_time: now,
            max_offline_seconds: r.max_offline_seconds,
        },
        PairRecords {
            snapshot: &snapshot,
            revocations: &revocations,
            compatibility: &compatibility,
        },
        AcquiredAssets {
            upstream_package: &work.join(request.package),
            companion_payload: &work.join("companion.archive"),
            support_crate: &work.join(format!("qleisli-tooling-{VERSION}.crate")),
        },
        Installed {
            upstream_prefix: &r.upstream_prefix,
            companion_bin: &r.companion_bin,
        },
    )
    .map_err(|err| err.message)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn request() -> Value {
        json!({
            "stage":"installed", "product_version":VERSION, "expires_at":200_000,
            "package":format!("qleisli-{VERSION}-x86_64-unknown-linux-gnu.tar.gz"),
            "handoff":{
                "schema":1, "route":"crates_io", "target":"x86_64-unknown-linux-gnu",
                "companion_target":"x86_64-unknown-linux-gnu", "os_abi":"test",
                "clock":"system_utc", "acquired_at":1, "max_offline_seconds":86_400,
                "snapshot_sha256":"snapshot pin checked by qlirgo",
                "revocations_sha256":"revocations pin checked by qlirgo",
                "upstream_prefix":"/work/installed","companion_bin":"/work/tracked/bin"
            }
        })
    }

    fn accepts(v: &Value, at: u64) -> bool {
        let raw = serde_json::to_vec(v).unwrap();
        let digest = format!("sha256:{:x}", Sha256::digest(&raw));
        authorize(Path::new("/work"), &raw, &digest, at).is_ok()
    }

    #[test]
    fn require_approved_installed_request() {
        let v = request();
        assert!(accepts(&v, 1));
        assert!(accepts(&v, 86_400));
        assert!(!accepts(&v, 0));
        assert!(!accepts(&v, 86_401));
        assert!(
            authorize(
                Path::new("/work"),
                &serde_json::to_vec(&v).unwrap(),
                "wrong",
                2
            )
            .is_err()
        );
        for (key, value) in [
            ("stage", json!("pair")),
            ("product_version", json!("0.3.3")),
            ("expires_at", json!(2)),
            ("package", json!("../other")),
            ("extra", json!(1)),
        ] {
            let mut other = v.clone();
            other[key] = value;
            assert!(!accepts(&other, 2));
        }
        for (key, value) in [
            ("schema", json!(2)),
            ("clock", json!("user")),
            ("route", json!("candidate")),
            ("route", json!("prebuilt")),
            ("target", json!("not-supported")),
            ("companion_target", json!("x86_64-unknown-linux-musl")),
            ("max_offline_seconds", json!(3_600)),
            ("companion_bin", json!("/x/bin")),
            ("upstream_prefix", json!("/tmp")),
            ("max_offline_seconds", json!(86_401)),
            ("extra", json!(true)),
        ] {
            let mut other = v.clone();
            other["handoff"][key] = value;
            assert!(!accepts(&other, 2));
        }
    }

    #[test]
    fn reject_a_coherent_request_for_the_other_release() {
        let mut v = request();
        let other = if VERSION == "0.3.5" { "0.3.4" } else { "0.3.5" };
        v["package"] = json!(format!("qleisli-{other}-x86_64-unknown-linux-gnu.tar.gz"));
        assert!(!accepts(&v, 2));
        v["product_version"] = json!(other);
        assert!(!accepts(&v, 2));
    }

    #[test]
    fn only_rehearsal_layouts() {
        let mut v = request();
        v["handoff"]["route"] = json!("prebuilt");
        v["handoff"]["companion_bin"] = json!("/work/bundle/lib/qlirgo/paired/bin");
        v["handoff"]["companion_target"] = json!("x86_64-unknown-linux-musl");
        assert!(accepts(&v, 3));
        for target in ["aarch64-apple-darwin", "x86_64-apple-darwin"] {
            v["handoff"]["target"] = json!(target);
            v["handoff"]["companion_target"] = json!(target);
            v["package"] = json!(format!("qleisli-{VERSION}-{target}.pkg"));
            v["handoff"]["upstream_prefix"] = json!("/work/installed");
            assert!(!accepts(&v, 3));
            v["handoff"]["upstream_prefix"] = json!(format!("/Library/Qleisli/{VERSION}"));
            assert!(accepts(&v, 3));
        }
    }
}
