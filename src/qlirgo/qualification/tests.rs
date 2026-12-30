use super::*;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

const ABI: &str = "test-baseline";
const CHILD_ROOT: &str = "QLIRGO_QUALIFICATION_PROBE_TEST_ROOT";
const PAIRED_PREFIX: &str = "QLIRGO_QUALIFICATION_TEST_PAIRED_PREFIX";
const WRONG_CHECKER: &str = "QLIRGO_QUALIFICATION_TEST_WRONG_CHECKER";

fn targets(route: Route) -> (&'static str, &'static str) {
    match running_companion_target() {
        Some(target @ (MACOS_ARM | MACOS_INTEL)) => (target, target),
        Some(LINUX_MUSL) => (LINUX_GNU, LINUX_MUSL),
        _ if route == Route::Prebuilt => (LINUX_GNU, LINUX_MUSL),
        _ => (LINUX_GNU, LINUX_GNU),
    }
}

fn id(bytes: &[u8]) -> Value {
    json!({"sha256":hash(bytes),"bytes":bytes.len()})
}

fn records(route: Route) -> (Value, Value) {
    let file = id(b"component");
    let product = crate::VERSION;
    let (upstream, companion) = targets(route);
    let mut snapshot = json!({
        "schema":1,
        "route":route,
        "target":upstream,
        "companion_target":companion,
        "os_abi":ABI,
        "issued_at":100,
        "expires_at":200,
        "product_version":product,
        "profile":crate::PROFILE,
        "edition":"2026",
        "qrate_schema":2,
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
        "target":upstream,
        "companion_target":companion,
        "issued_at":102,
        "expires_at":195,
        "revoked":[hash(b"other candidate")]
    });
    (snapshot, revocations)
}

fn acquisition<'a>(route: Route, snapshot: &'a str, revocations: &'a str) -> Acquisition<'a> {
    let (target, companion_target) = targets(route);
    Acquisition {
        route,
        target,
        companion_target,
        os_abi: ABI,
        snapshot_sha256: snapshot,
        revocations_sha256: revocations,
        acquired_at: 110,
        verification_time: 111,
        max_offline_seconds: 60,
    }
}

#[test]
fn qualified_commands_report_repair_for_the_selected_route() {
    for (route, repair) in [
        (Route::Candidate, "pinned candidate"),
        (Route::CratesIo, "from crates.io"),
        (Route::Prebuilt, "verified prebuilt qlirgo bundle"),
    ] {
        let (snapshot, revocations) = records(route);
        let fixture = FixtureRecords::new(&snapshot, &revocations);
        let mut retained = fixture.records();
        retained.snapshot = b"";
        for operation in ["doctor", "check"] {
            let report = run_qualified(
                &[OsString::from(operation)],
                &fixture.acquisition(route),
                retained,
                layout(Path::new("/absent")),
            );
            assert_eq!(report.exit_code, 1);
            assert!(report.envelope.result.is_none());
            let diagnostic = &report.envelope.diagnostics[0];
            assert_eq!(diagnostic.id, "pair_qualification");
            assert!(diagnostic.message.contains("qualification record"));
            assert!(diagnostic.suggestion.as_deref().unwrap().contains(repair));
        }
    }
}

#[test]
fn the_linux_prebuilt_route_pairs_a_gnu_checker_with_musl_tools() {
    let route = Route::Prebuilt;
    let (mut snapshot, mut revocations) = records(route);
    for record in [&mut snapshot, &mut revocations] {
        record["target"] = json!(LINUX_GNU);
        record["companion_target"] = json!(LINUX_MUSL);
    }
    let verify = |snapshot: &Value, revocations: &Value, companion_target| {
        let fixture = FixtureRecords::new(snapshot, revocations);
        let anchor = Acquisition {
            target: LINUX_GNU,
            companion_target,
            ..fixture.acquisition(route)
        };
        verify_records(&anchor, fixture.records())
    };
    verify(&snapshot, &revocations, LINUX_MUSL).unwrap();
    assert!(
        verify(&snapshot, &revocations, LINUX_GNU)
            .unwrap_err()
            .message
            .contains("different route, target or ABI")
    );
    revocations["companion_target"] = json!(LINUX_GNU);
    assert!(verify(&snapshot, &revocations, LINUX_MUSL).is_err());
    snapshot["companion_target"] = json!(LINUX_GNU);
    assert!(
        verify(&snapshot, &revocations, LINUX_GNU)
            .unwrap_err()
            .message
            .contains("incompatible for the acquisition route")
    );
    assert!(compatible_targets(Route::CratesIo, LINUX_GNU, LINUX_GNU));
    assert!(!compatible_targets(
        Route::Candidate,
        MACOS_INTEL,
        MACOS_ARM
    ));
}

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn declaration(snapshot: &Value) -> Value {
    let runtime_profile = matches!(
        snapshot["product_version"].as_str(),
        Some("0.3.3" | "0.3.4" | "0.3.5" | "0.3.6")
    );
    let (read, write) = if snapshot["product_version"] == "0.3.2" || runtime_profile {
        (json!(["word_u64", "wide_gmp"]), "wide_gmp")
    } else {
        (json!(["word_u64"]), "word_u64")
    };
    let mut result = json!({
        "format": "qlirgo.pair-compatibility", "schema": 1,
        "qleisli_version": snapshot["product_version"], "qlirgo_version": snapshot["product_version"],
        "edition": snapshot["edition"], "qrate_schema": snapshot["qrate_schema"], "profile": snapshot["profile"],
        "std_content_id": snapshot["std_content_id"], "support_crate_sha256": snapshot["support_crate"]["sha256"],
        "native": {"request": "QLR1", "response": "qleisli.native-result 4"},
        "rinfty": {"format": "rinfty-sparse-v1", "read": read, "write": write,
            "max_wire_bytes": 256 * 1024, "max_terms": 4096, "max_exponent": 1_000_000}
    });
    if runtime_profile {
        result["schema"] = json!(2);
        result["runtime"] = json!({
            "finite_matrix": {"format": "qleisli.finite-matrix", "domain": "rinfty-dyadic",
                "read": [2], "write": 2, "max_dimension": 256},
            "gmp": if snapshot.get("upstream_gmp").is_some() { "bundled" } else { "static" },
            "tooling_requires_gmp": false,
        });
    }
    result
}

struct FixtureRecords {
    snapshot: Vec<u8>,
    revocations: Vec<u8>,
    compatibility: Vec<u8>,
    snapshot_sha256: String,
    revocations_sha256: String,
}

impl FixtureRecords {
    fn new(snapshot: &Value, revocations: &Value) -> Self {
        Self::with_declaration(snapshot, revocations, &declaration(snapshot))
    }

    fn with_declaration(snapshot: &Value, revocations: &Value, declaration: &Value) -> Self {
        let mut snapshot = snapshot.clone();
        let compatibility = encode(declaration);
        snapshot["compatibility_id"] = json!(hash(&compatibility));
        let snapshot = encode(&snapshot);
        let revocations = encode(revocations);
        Self {
            snapshot_sha256: hash(&snapshot),
            revocations_sha256: hash(&revocations),
            snapshot,
            revocations,
            compatibility,
        }
    }

    fn records(&self) -> PairRecords<'_> {
        PairRecords {
            snapshot: &self.snapshot,
            revocations: &self.revocations,
            compatibility: &self.compatibility,
        }
    }

    fn acquisition(&self, route: Route) -> Acquisition<'_> {
        acquisition(route, &self.snapshot_sha256, &self.revocations_sha256)
    }
}

#[test]
fn only_the_exact_independently_pinned_records_are_accepted() {
    for route in [Route::Candidate, Route::CratesIo, Route::Prebuilt] {
        let (snapshot, revocations) = records(route);
        let fixture = FixtureRecords::new(&snapshot, &revocations);
        let anchor = fixture.acquisition(route);
        let bound = fixture.records();
        assert!(verify_records(&anchor, bound).is_ok());

        let mut alternate = fixture.snapshot.clone();
        alternate.push(b' ');
        let mut changed_compatibility = fixture.compatibility.clone();
        changed_compatibility.push(b' ');
        for missing_or_changed in [
            PairRecords {
                snapshot: &alternate,
                ..bound
            },
            PairRecords {
                revocations: b"",
                ..bound
            },
            PairRecords {
                snapshot: b"",
                ..bound
            },
            PairRecords {
                revocations: bound.snapshot,
                ..bound
            },
            PairRecords {
                compatibility: b"",
                ..bound
            },
            PairRecords {
                compatibility: &changed_compatibility,
                ..bound
            },
        ] {
            assert!(
                verify_records(&anchor, missing_or_changed)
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
    let fixture = FixtureRecords::new(&snapshot, &revocations);
    let anchor = fixture.acquisition(Route::CratesIo);
    let assets = || AcquiredAssets {
        upstream_package: &upstream,
        companion_payload: &companion,
        support_crate: &support,
    };
    verify_acquired_assets(&anchor, fixture.records(), assets()).unwrap();
    fs::write(&companion, b"prebuilt").unwrap();
    let error = verify_acquired_assets(&anchor, fixture.records(), assets()).unwrap_err();
    assert!(error.message.contains("qlirgo.crate"), "{}", error.message);
    assert!(error.message.contains("SHA-256"), "{}", error.message);
}

#[test]
fn reviewed_bytes_still_need_the_correct_route_window_and_lineage() {
    let (snapshot, revocations) = records(Route::CratesIo);
    let check = |snapshot: &Value, revocations: &Value, change: fn(&mut Acquisition<'_>)| {
        let fixture = FixtureRecords::new(snapshot, revocations);
        let mut anchor = fixture.acquisition(Route::CratesIo);
        change(&mut anchor);
        verify_records(&anchor, fixture.records())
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

#[test]
fn pinned_compatibility_must_match_the_pair_and_supported_protocols() {
    let (snapshot, revocations) = records(Route::CratesIo);
    let original = declaration(&snapshot);
    for (pointer, value, diagnostic) in [
        ("/schema", json!(99), "unsupported pair compatibility"),
        ("/qleisli_version", json!("0.3.0"), "qualified product pair"),
        ("/qlirgo_version", json!("0.3.0"), "qualified product pair"),
        ("/edition", json!("2030"), "qualified product pair"),
        ("/qrate_schema", json!(3), "qualified product pair"),
        (
            "/profile",
            json!("different-profile"),
            "qualified product pair",
        ),
        (
            "/std_content_id",
            json!(hash(b"mixed std")),
            "different standard library",
        ),
        (
            "/support_crate_sha256",
            json!(hash(b"mixed library")),
            "different standard library",
        ),
        ("/native/request", json!("QLR0"), "ordinary native protocol"),
        (
            "/native/response",
            json!("qleisli.native-result 3"),
            "ordinary native protocol",
        ),
        (
            "/rinfty/format",
            json!("rinfty-sparse-v0"),
            "R∞ wire format",
        ),
        (
            "/rinfty/read",
            json!(["word_u64", "word_u64"]),
            "R∞ wire format",
        ),
        ("/rinfty/max_wire_bytes", json!(256 * 1024 + 1), "or limits"),
        ("/rinfty/max_terms", json!(4097), "or limits"),
        ("/rinfty/max_exponent", json!(1_000_001), "or limits"),
    ] {
        let mut altered = original.clone();
        *altered.pointer_mut(pointer).unwrap() = value;
        let fixture = FixtureRecords::with_declaration(&snapshot, &revocations, &altered);
        let anchor = fixture.acquisition(Route::CratesIo);
        let error = verify_records(&anchor, fixture.records()).unwrap_err();
        assert!(
            error.message.contains(diagnostic),
            "{pointer}: {}",
            error.message
        );
    }
}

#[test]
fn v032_requires_wide_writes_and_both_wide_and_legacy_reads() {
    let (mut snapshot, revocations) = records(Route::Candidate);
    snapshot["product_version"] = json!("0.3.2");
    let wide = declaration(&snapshot);
    let verify = |declaration: &Value| {
        let fixture = FixtureRecords::with_declaration(&snapshot, &revocations, declaration);
        let parsed: Snapshot = serde_json::from_slice(&fixture.snapshot).unwrap();
        compatibility::verify(&parsed, &fixture.compatibility)
    };
    assert_eq!(verify(&wide).unwrap(), RinfProfile::WideGmp);
    for (reads, writes) in [
        (json!(["word_u64"]), "word_u64"),
        (json!(["wide_gmp"]), "wide_gmp"),
        (json!(["word_u64", "wide_gmp"]), "word_u64"),
    ] {
        let mut unsupported = wide.clone();
        unsupported["rinfty"]["read"] = reads;
        unsupported["rinfty"]["write"] = json!(writes);
        assert!(
            verify(&unsupported)
                .unwrap_err()
                .message
                .contains("R∞ wire format")
        );
    }
}

fn verify_profile(snapshot: &Value, profile: &Value) -> Result<RinfProfile, Diagnostic> {
    let fixture = FixtureRecords::with_declaration(snapshot, &json!({}), profile);
    let parsed: Snapshot = serde_json::from_slice(&fixture.snapshot).unwrap();
    compatibility::verify(&parsed, &fixture.compatibility)
}

#[test]
fn matrix_cutover_is_pinned_independently_of_the_scalar_wire() {
    for version in ["0.3.3", "0.3.4", "0.3.5", "0.3.6"] {
        check_matrix_profile(version);
    }
}

fn check_matrix_profile(version: &str) {
    let (mut snapshot, _) = records(Route::Candidate);
    snapshot["product_version"] = json!(version);
    let profile = declaration(&snapshot);
    assert_eq!(
        verify_profile(&snapshot, &profile).unwrap(),
        RinfProfile::WideGmp
    );
    for (pointer, bad) in [
        ("/schema", json!(1)),
        ("/runtime", Value::Null),
        ("/runtime/finite_matrix/format", json!("rinfty-sparse-v1")),
        ("/runtime/finite_matrix/domain", json!("zeta8-dyadic-v1")),
        ("/runtime/finite_matrix/read", json!([1, 2])),
        ("/runtime/finite_matrix/read", json!([2, 2])),
        ("/runtime/finite_matrix/write", json!(1)),
        ("/runtime/finite_matrix/max_dimension", json!(257)),
        ("/runtime/gmp", json!("bundled")),
        ("/runtime/gmp", json!("system")),
        ("/runtime/tooling_requires_gmp", json!(true)),
        ("/rinfty/read", json!(["wide_gmp"])),
        ("/rinfty/write", json!("word_u64")),
    ] {
        let mut changed = profile.clone();
        *changed.pointer_mut(pointer).unwrap() = bad;
        assert!(verify_profile(&snapshot, &changed).is_err(), "{pointer}");
    }
    let mut absent = profile;
    absent.as_object_mut().unwrap().remove("runtime");
    for schema in [1, 2] {
        absent["schema"] = json!(schema);
        assert!(verify_profile(&snapshot, &absent).is_err());
    }
}

#[test]
fn bundled_gmp_must_match_the_upstream_platform() {
    for version in ["0.3.3", "0.3.4", "0.3.5", "0.3.6"] {
        check_bundled_gmp(version);
    }
}

fn check_bundled_gmp(version: &str) {
    let (mut snapshot, _) = records(Route::CratesIo);
    snapshot["product_version"] = json!(version);
    for (target, name) in [
        (LINUX_GNU, "libgmp.so.10"),
        (MACOS_ARM, "libgmp.10.dylib"),
        (MACOS_INTEL, "libgmp.10.dylib"),
    ] {
        snapshot["target"] = json!(target);
        snapshot["upstream_gmp"] = json!({"name":name,"identity":id(b"gmp")});
        let mut profile = declaration(&snapshot);
        assert!(verify_profile(&snapshot, &profile).is_ok());
        profile["runtime"]["gmp"] = json!("static");
        assert!(verify_profile(&snapshot, &profile).is_err());
        snapshot["upstream_gmp"]["name"] = json!(if target == LINUX_GNU {
            "libgmp.10.dylib"
        } else {
            "libgmp.so.10"
        });
        assert!(verify_profile(&snapshot, &declaration(&snapshot)).is_err());
    }
}

#[test]
fn schema_one_is_closed_and_future_versions_cannot_inherit_a_profile() {
    let (mut snapshot, _) = records(Route::Candidate);
    snapshot["product_version"] = json!("0.3.3");
    let runtime = declaration(&snapshot)["runtime"].clone();
    for version in ["0.3.1", "0.3.2"] {
        snapshot["product_version"] = json!(version);
        let mut profile = declaration(&snapshot);
        assert!(verify_profile(&snapshot, &profile).is_ok());
        for field in [Value::Null, runtime.clone()] {
            profile["runtime"] = field;
            assert!(verify_profile(&snapshot, &profile).is_err());
        }
        profile["schema"] = json!(2);
        assert!(verify_profile(&snapshot, &profile).is_err());
    }
    snapshot["product_version"] = json!("0.3.7");
    let mut future = declaration(&snapshot);
    future["schema"] = json!(2);
    future["runtime"] = runtime;
    assert!(
        verify_profile(&snapshot, &future)
            .unwrap_err()
            .message
            .contains("no reviewed")
    );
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
    let (snapshot, revocations) = records(Route::Candidate);
    let fixture = FixtureRecords::new(&snapshot, &revocations);
    let snapshot = serde_json::from_slice::<Snapshot>(&fixture.snapshot).unwrap();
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
#[ignore = "native candidate rehearsal requires built companions and a Qleisli installation or checker"]
fn doctor_and_nonempty_qrate_use_the_qualified_checker() {
    rehearse_qualified_pair(
        Route::Candidate,
        "qlirgo::qualification::tests::doctor_and_nonempty_qrate_use_the_qualified_checker",
    );
}

#[test]
#[ignore = "native prebuilt rehearsal requires built companions, a Qleisli installation or checker, and a distribution target"]
fn doctor_and_nonempty_qrate_use_the_prebuilt_pair() {
    rehearse_qualified_pair(
        Route::Prebuilt,
        "qlirgo::qualification::tests::doctor_and_nonempty_qrate_use_the_prebuilt_pair",
    );
}

fn rehearse_qualified_pair(route: Route, test_name: &str) {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let (mut snapshot, revocations) = records(route);
        snapshot["executables"]["qleisli"] = file_id(&root.join("bin/qleisli"));
        snapshot["executables"]["kernel"] = file_id(&root.join("bin/qleisli-kernel"));
        for name in ["qlirgo", "qlilint", "qlifmt", "qlidoc"] {
            snapshot["executables"][name] = file_id(&root.join(name));
        }
        let tool = ToolIdentity::capture("qlirgo", crate::VERSION)
            .unwrap()
            .to_value();
        let std = EffectiveStd::capture(&tool).unwrap();
        snapshot["std_content_id"] = std.value()["std"]["content_id"].clone();
        let fixture = FixtureRecords::new(&snapshot, &revocations);
        let anchor = fixture.acquisition(route);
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
        let doctor = [OsString::from("doctor"), OsString::from("--format=json")];
        let check = [
            OsString::from("check"),
            OsString::from("--manifest-path"),
            manifest.clone().into_os_string(),
            OsString::from("--format=json"),
        ];
        for (subject, is_qrate) in [
            (Subject::DoctorProbe, false),
            (Subject::Qrate(&manifest), true),
        ] {
            let observation =
                check_installed_pair(&anchor, fixture.records(), layout(&root), subject).unwrap();
            assert_eq!(observation.route, route);
            assert_eq!(observation.upstream_target, anchor.target);
            assert_eq!(observation.companion_target, anchor.companion_target);
            assert_eq!(observation.checker_path, root.join("bin/qleisli-kernel"));
            assert!(observation.native_requests > 0);
            assert_eq!(observation.source_count, 1);
            assert_eq!(observation.qrate_input_id.is_some(), is_qrate);
            assert_eq!(
                observation.compatibility_sha256,
                hash(&fixture.compatibility)
            );
            assert_eq!(
                json!(observation.declared_rinfty_write_profile),
                declaration(&snapshot)["rinfty"]["write"]
            );
            let args: &[OsString] = if is_qrate { &check } else { &doctor };
            let report = run_qualified(args, &anchor, fixture.records(), layout(&root));
            assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
            assert_eq!(report.envelope.version, 2);
            let result = report.envelope.result.unwrap();
            let qualified = &result["qualification"];
            assert_eq!(qualified["route"], json!(route));
            assert_eq!(qualified["checker_path"], json!(observation.checker_path));
            assert_eq!(
                qualified["checker_sha256"],
                json!(observation.checker_sha256)
            );
            assert_eq!(
                qualified["native_requests"],
                json!(observation.native_requests)
            );
            if is_qrate {
                assert_eq!(result["input_id"], json!(observation.qrate_input_id));
                assert_eq!(result["qleisli_check"]["status"], "passed");
            } else {
                for (row, name) in result["checks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .zip(["qlilint", "qlifmt", "qlidoc"])
                {
                    assert_eq!(row["name"], name);
                    assert_eq!(
                        row["tool"]["executable_sha256"],
                        snapshot["executables"][name]["sha256"]
                    );
                }
            }
        }

        trials::exercise(&root, &manifest, &snapshot, route);
        fs::remove_file(qrate.join("src/main.qli")).unwrap();
        let empty = run_qualified(&check, &anchor, fixture.records(), layout(&root));
        assert_eq!(empty.exit_code, 0, "{:?}", empty.envelope.diagnostics);
        let empty = empty.envelope.result.unwrap();
        assert_eq!(empty["qleisli_check"]["reason"], "no_sources");
        assert!(empty["qualification"]["native_requests"].is_null());
        assert!(empty["native_decisions"].is_null());
        fs::write(qrate.join("src/main.qli"), super::super::project::STARTER).unwrap();

        let expired = Acquisition {
            verification_time: 200,
            ..fixture.acquisition(route)
        };
        let error = run_qualified(&doctor, &expired, fixture.records(), layout(&root));
        assert_eq!(error.exit_code, 1);
        assert_eq!(error.envelope.diagnostics[0].id, "pair_qualification");
        assert!(error.envelope.result.is_none());

        let selected = root.join("bin/qleisli-kernel");
        let fallback = root.join("qleisli-kernel");
        fs::rename(&selected, &fallback).unwrap();
        let repair = match route {
            Route::Candidate => "pinned candidate",
            Route::CratesIo => "from crates.io",
            Route::Prebuilt => "verified prebuilt qlirgo bundle",
        };
        let assert_refused = |expected| {
            for command in [&doctor[..], &check[..]] {
                let refused = run_qualified(command, &anchor, fixture.records(), layout(&root));
                assert_eq!(refused.exit_code, 1);
                let diagnostic = &refused.envelope.diagnostics[0];
                assert_eq!(diagnostic.id, "pair_qualification");
                assert!(diagnostic.message.contains("bin/qleisli-kernel"));
                assert!(
                    diagnostic.message.contains(expected),
                    "{}",
                    diagnostic.message
                );
                assert!(diagnostic.suggestion.as_deref().unwrap().contains(repair));
                assert!(refused.envelope.result.is_none());
            }
        };
        assert_refused("cannot open qualified component");
        let substitute = if root.join("wrong-release-kernel").is_file() {
            root.join("wrong-release-kernel")
        } else {
            root.join("qlidoc")
        };
        fs::copy(substitute, &selected).unwrap();
        assert_refused("differs from the qualification");
        fs::copy(&fallback, &selected).unwrap();
        let mut amended = fs::read(&selected).unwrap();
        amended[0] ^= 1;
        fs::write(&selected, amended).unwrap();
        assert_refused("SHA-256 differs");
        fs::copy(&fallback, &selected).unwrap();

        let other_target = match running_companion_target() {
            Some(MACOS_ARM) => MACOS_INTEL,
            _ => MACOS_ARM,
        };
        let mut revocations = revocations;
        for record in [&mut snapshot, &mut revocations] {
            record["target"] = json!(other_target);
            record["companion_target"] = json!(other_target);
        }
        let fixture = FixtureRecords::new(&snapshot, &revocations);
        let anchor = Acquisition {
            target: other_target,
            companion_target: other_target,
            ..fixture.acquisition(route)
        };
        let error = check_installed_pair(
            &anchor,
            fixture.records(),
            layout(&root),
            Subject::DoctorProbe,
        )
        .unwrap_err();
        assert!(error.message.contains("running qlirgo target"));
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    fixture_layout(&root);
    if let Some(prefix) = std::env::var_os(PAIRED_PREFIX).map(PathBuf::from) {
        for name in ["bin/qleisli", "bin/qleisli-kernel"] {
            fs::copy(prefix.join(name), root.join(name)).unwrap();
        }
    } else {
        fs::copy(
            PathBuf::from(std::env::var_os("QLEISLI_KERNEL").expect("test kernel")),
            root.join("bin/qleisli-kernel"),
        )
        .unwrap();
    }
    if let Some(checker) = std::env::var_os(WRONG_CHECKER) {
        fs::copy(checker, root.join("wrong-release-kernel")).unwrap();
    }
    let test_binary = std::env::current_exe().unwrap();
    let built_bin = test_binary.parent().unwrap().parent().unwrap();
    for name in ["qlilint", "qlifmt", "qlidoc"] {
        let compiled = built_bin.join(name);
        fs::copy(&compiled, root.join(name))
            .unwrap_or_else(|error| panic!("Build {} first: {error}", compiled.display()));
    }
    fs::copy(test_binary, root.join("qlirgo")).unwrap();
    let result = std::process::Command::new(root.join("qlirgo"))
        .env_clear()
        .env("HOME", &root)
        .env("TMPDIR", &root)
        .env("PATH", &root)
        .env(CHILD_ROOT, &root)
        .current_dir(&root)
        .args(["--exact", test_name, "--ignored"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let output = String::from_utf8(result.stdout).unwrap();
    assert!(output.contains("1 passed"), "{output}");
}

mod installed_cli;
mod operator;
mod trials;
