use super::*;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

const ABI: &str = "test-baseline";
const CHILD_ROOT: &str = "QLIRGO_QUALIFICATION_PROBE_TEST_ROOT";

fn target() -> &'static str {
    [
        "aarch64-apple-darwin",
        "x86_64-apple-darwin",
        "x86_64-unknown-linux-gnu",
    ]
    .into_iter()
    .find(|target| running_target(target))
    .unwrap_or("test-target")
}

fn id(bytes: &[u8]) -> Value {
    json!({"sha256":hash(bytes),"bytes":bytes.len()})
}

fn records(route: Route) -> (Value, Value) {
    let file = id(b"component");
    let product = crate::VERSION;
    let mut snapshot = json!({
        "schema":1,
        "route":route,
        "target":target(),
        "os_abi":ABI,
        "issued_at":100,
        "expires_at":200,
        "product_version":product,
        "profile":crate::PROFILE,
        "edition":"2026",
        "qrate_schema":2,
        "compatibility_id":hash(b"compatibility"),
        "std_content_id":hash(b"stdlib"),
        "candidate_id":hash(b"candidate"),
        "upstream_asset":id(b"upstream"),
        "companion_asset":id(b"registry"),
        "support_crate":id(b"support"),
        "executables":{
            "qleisli":file,
            "kernel":file,
            "qlirgo":file,
            "qlilint":file,
            "qlifmt":file,
            "qlidoc":file
        }
    });
    if route != Route::Candidate {
        snapshot["public_id"] = json!(hash(b"public"));
        snapshot["pair_id"] = json!(hash(b"pair"));
    }
    let revocations = json!({
        "schema":1,
        "route":route,
        "target":target(),
        "issued_at":102,
        "expires_at":195,
        "revoked":[hash(b"other candidate")]
    });
    (snapshot, revocations)
}

fn acquisition<'a>(route: Route, snapshot: &'a str, revocations: &'a str) -> Acquisition<'a> {
    Acquisition {
        route,
        target: target(),
        os_abi: ABI,
        snapshot_sha256: snapshot,
        revocations_sha256: revocations,
        acquired_at: 110,
        verification_time: 111,
        max_offline_seconds: 60,
    }
}

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn only_the_exact_independently_pinned_records_are_accepted() {
    for route in [Route::Candidate, Route::CratesIo, Route::Prebuilt] {
        let (snapshot, revocations) = records(route);
        let snapshot = encode(&snapshot);
        let revocations = encode(&revocations);
        let snapshot_digest = hash(&snapshot);
        let revocations_digest = hash(&revocations);
        let anchor = acquisition(route, &snapshot_digest, &revocations_digest);
        assert!(verify_records(&anchor, &snapshot, &revocations).is_ok());

        let mut alternate = snapshot.clone();
        alternate.push(b' ');
        for (left, right) in [
            (&alternate[..], &revocations[..]),
            (&snapshot, b""),
            (b"", &revocations),
            (&snapshot, &snapshot),
        ] {
            assert!(
                verify_records(&anchor, left, right)
                    .unwrap_err()
                    .message
                    .contains("missing or mismatched")
            );
        }
    }
}

#[test]
fn acquired_payloads_must_match_the_same_route_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let upstream = root.path().join("upstream.pkg");
    let companion = root.path().join("qlirgo.crate");
    let support = root.path().join("qleisli-tooling.crate");
    fs::write(&upstream, b"upstream").unwrap();
    fs::write(&companion, b"registry").unwrap();
    fs::write(&support, b"support").unwrap();
    let (snapshot, revocations) = records(Route::CratesIo);
    let snapshot = encode(&snapshot);
    let revocations = encode(&revocations);
    let snapshot_digest = hash(&snapshot);
    let revocations_digest = hash(&revocations);
    let anchor = acquisition(Route::CratesIo, &snapshot_digest, &revocations_digest);
    let assets = || AcquiredAssets {
        upstream_package: &upstream,
        companion_payload: &companion,
        support_crate: &support,
    };
    verify_acquired_assets(&anchor, &snapshot, &revocations, assets()).unwrap();
    fs::write(&companion, b"prebuilt").unwrap();
    let error = verify_acquired_assets(&anchor, &snapshot, &revocations, assets()).unwrap_err();
    assert!(error.message.contains("qlirgo.crate"), "{}", error.message);
    assert!(error.message.contains("SHA-256"), "{}", error.message);
}

#[test]
fn reviewed_bytes_still_need_the_correct_route_window_and_lineage() {
    let (snapshot, revocations) = records(Route::CratesIo);
    let check = |snapshot: &Value, revocations: &Value, change: fn(&mut Acquisition<'_>)| {
        let snapshot = encode(snapshot);
        let revocations = encode(revocations);
        let snapshot_digest = hash(&snapshot);
        let revocations_digest = hash(&revocations);
        let mut anchor = acquisition(Route::CratesIo, &snapshot_digest, &revocations_digest);
        change(&mut anchor);
        verify_records(&anchor, &snapshot, &revocations)
            .unwrap_err()
            .message
    };

    assert!(
        check(&snapshot, &revocations, |a| a.route = Route::Prebuilt).contains("different route")
    );
    assert!(check(&snapshot, &revocations, |a| a.target = "other").contains("different route"));
    assert!(check(&snapshot, &revocations, |a| a.os_abi = "other").contains("different route"));
    assert!(check(&snapshot, &revocations, |a| a.verification_time = 109).contains("validity"));
    assert!(check(&snapshot, &revocations, |a| a.verification_time = 171).contains("validity"));
    assert!(
        check(&snapshot, &revocations, |a| {
            a.verification_time = 195;
            a.max_offline_seconds = 100;
        })
        .contains("validity")
    );

    let mut changed = snapshot.clone();
    changed["pair_id"] = Value::Null;
    assert!(check(&changed, &revocations, |_| {}).contains("lineage"));
    changed["pair_id"] = snapshot["candidate_id"].clone();
    assert!(check(&changed, &revocations, |_| {}).contains("invalid qualification"));
    changed = snapshot.clone();
    changed["default_route"] = json!("prebuilt");
    assert!(check(&changed, &revocations, |_| {}).contains("unknown field"));
    changed = snapshot.clone();
    changed["issued_at"] = json!(112);
    assert!(check(&changed, &revocations, |_| {}).contains("validity"));
    changed = snapshot.clone();
    changed["product_version"] = json!("0.3.0");
    assert!(check(&changed, &revocations, |_| {}).contains("different Qleisli and qlirgo"));
    changed = snapshot.clone();
    changed["qrate_schema"] = json!(3);
    assert!(check(&changed, &revocations, |_| {}).contains("different linked profile"));

    let mut changed = revocations.clone();
    changed["route"] = json!(Route::Prebuilt);
    assert!(check(&snapshot, &changed, |_| {}).contains("different route"));
    for subject in ["candidate_id", "public_id", "pair_id"] {
        changed = revocations.clone();
        changed["revoked"] = json!([snapshot[subject]]);
        assert!(check(&snapshot, &changed, |_| {}).contains("revoked"));
    }
}

fn layout(root: &Path) -> Installed<'_> {
    Installed {
        upstream_prefix: root,
        companion_bin: root,
    }
}

fn fixture_layout(root: &Path) {
    fs::create_dir(root.join("bin")).unwrap();
    for name in [
        "bin/qleisli",
        "bin/qleisli-kernel",
        "qlirgo",
        "qlilint",
        "qlifmt",
        "qlidoc",
    ] {
        fs::write(root.join(name), b"component").unwrap();
        fs::set_permissions(root.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn a_missing_altered_or_linked_component_does_not_bind() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    fixture_layout(&root);
    let (snapshot, _) = records(Route::Candidate);
    let snapshot = serde_json::from_value::<Snapshot>(snapshot).unwrap();
    let (checked, _) = verify_installed(&snapshot, layout(&root)).unwrap();
    let checker = root.join("bin/qleisli-kernel");
    assert_eq!(checked.path, checker);
    fs::remove_file(&checker).unwrap();
    assert!(verify_installed(&snapshot, layout(&root)).is_err());
    fs::write(&checker, b"DIFFERENT").unwrap();
    fs::set_permissions(&checker, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        verify_installed(&snapshot, layout(&root))
            .err()
            .unwrap()
            .message
            .contains("SHA-256")
    );
    assert!(checked.verify().is_err());
    fs::remove_file(&checker).unwrap();
    symlink(root.join("qlirgo"), &checker).unwrap();
    assert!(verify_installed(&snapshot, layout(&root)).is_err());
}

fn file_id(path: &Path) -> Value {
    let file = File::open(path).unwrap();
    let bytes = file.metadata().unwrap().len();
    json!({"bytes":bytes,"sha256":digest_file(file).unwrap()})
}

#[test]
#[ignore = "native candidate rehearsal requires QLEISLI_KERNEL"]
fn doctor_and_nonempty_qrate_use_the_qualified_checker() {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let (mut snapshot, revocations) = records(Route::Candidate);
        snapshot["executables"]["kernel"] = file_id(&root.join("bin/qleisli-kernel"));
        snapshot["executables"]["qlirgo"] = file_id(&root.join("qlirgo"));
        let tool = ToolIdentity::capture("qlirgo", crate::VERSION)
            .unwrap()
            .to_value();
        let std = EffectiveStd::capture(&tool).unwrap();
        snapshot["std_content_id"] = std.value()["std"]["content_id"].clone();
        let snapshot = encode(&snapshot);
        let revocations = encode(&revocations);
        let snapshot_digest = hash(&snapshot);
        let revocations_digest = hash(&revocations);
        let anchor = acquisition(Route::Candidate, &snapshot_digest, &revocations_digest);
        let qrate = root.join("first-qrate");
        for directory in ["src", "tests", "docs"] {
            fs::create_dir_all(qrate.join(directory)).unwrap();
        }
        let manifest = qrate.join("Qlirgo.toml");
        fs::write(
            &manifest,
            super::super::project::manifest_bytes("first-qrate"),
        )
        .unwrap();
        fs::write(qrate.join("src/main.qli"), super::super::project::STARTER).unwrap();
        for (subject, is_qrate) in [
            (Subject::DoctorProbe, false),
            (Subject::Qrate(&manifest), true),
        ] {
            let observation =
                check_installed_pair(&anchor, &snapshot, &revocations, layout(&root), subject)
                    .unwrap();
            assert_eq!(observation.checker_path, root.join("bin/qleisli-kernel"));
            assert!(observation.native_requests > 0);
            assert_eq!(observation.source_count, 1);
            assert_eq!(observation.qrate_input_id.is_some(), is_qrate);
        }
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    fixture_layout(&root);
    fs::copy(
        PathBuf::from(std::env::var_os("QLEISLI_KERNEL").expect("test kernel")),
        root.join("bin/qleisli-kernel"),
    )
    .unwrap();
    fs::copy(std::env::current_exe().unwrap(), root.join("qlirgo")).unwrap();
    let result = std::process::Command::new(root.join("qlirgo"))
        .env_clear()
        .env("HOME", &root)
        .env("TMPDIR", &root)
        .env("PATH", &root)
        .env("QLEISLI_KERNEL", root.join("missing-checker"))
        .env(CHILD_ROOT, &root)
        .current_dir(&root)
        .args([
            "--exact",
            "qlirgo::qualification::tests::doctor_and_nonempty_qrate_use_the_qualified_checker",
            "--ignored",
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let output = String::from_utf8(result.stdout).unwrap();
    assert!(output.contains("1 passed"), "{output}");
}
