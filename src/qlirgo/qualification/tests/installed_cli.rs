//! Exercise the shipped entry point, with and without a build-time binding.
//! All authorities and archive identities here are synthetic.

use super::*;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn broken_bindings_never_select_the_developer_checker() {
    for binding in ["", "unknown:/", "crates_io:relative", "prebuilt:/../etc"] {
        for request in [
            Request::Doctor,
            Request::Qrate {
                operation: QrateOperation::Check,
                manifest: None,
            },
        ] {
            let diagnostic = installed::execute(&request, Some(binding)).err().unwrap();
            assert_eq!(diagnostic.id, "pair_qualification");
        }
    }
}

#[test]
#[ignore = "builds a separate bound executable and needs a matching QLEISLI_KERNEL"]
fn installed_cli_uses_only_the_acquired_pair() {
    exercise_cli(Layout::Bound);
}

#[test]
#[ignore = "installs the four Cargo binaries and needs a matching QLEISLI_KERNEL"]
fn cargo_install_uses_registry_records_without_a_build_binding() {
    exercise_cli(Layout::Cargo);
}

#[test]
#[ignore = "requires the four release binaries on a supported prebuilt target and a native checker"]
fn prebuilt_install_uses_only_its_own_records() {
    exercise_cli(Layout::Prebuilt);
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Layout {
    Bound,
    Cargo,
    Prebuilt,
}

fn exercise_cli(layout: Layout) {
    let bound = layout == Layout::Bound;
    let prebuilt = layout == Layout::Prebuilt;
    let route = if prebuilt {
        Route::Prebuilt
    } else {
        Route::CratesIo
    };
    // Only the acquisition hierarchy and actual Cargo installation must be
    // under a protected prefix. The checker fixture stays in temporary storage.
    let state = tempfile::tempdir_in(std::env::var_os("HOME").unwrap()).unwrap();
    let prefix = state.path().canonicalize().unwrap();
    let installation = tempfile::tempdir().unwrap();
    let root = installation.path().canonicalize().unwrap();
    let output = root.join("target");
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .env("CARGO_PROFILE_DEV_OPT_LEVEL", "1")
        .env("CARGO_PROFILE_DEV_DEBUG", "0");
    let (directory, bin) = if prebuilt {
        let bundle = prefix.join("lib/qlirgo/paired");
        let bin = bundle.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let source =
            PathBuf::from(std::env::var_os("QLIRGO_QUALIFICATION_TEST_BUNDLE_BIN").unwrap());
        for name in ["qlirgo", "qlilint", "qlifmt", "qlidoc"] {
            fs::copy(source.join(name), bin.join(name)).unwrap();
        }
        (bundle.join("share/qlirgo/prebuilt"), bin)
    } else {
        let paths = if bound {
            cargo.arg("build").env(
                "QLIRGO_INSTALLED_PAIR",
                format!("crates_io:{}", prefix.display()),
            );
            (prefix.clone(), output.join("debug"))
        } else {
            cargo
                .args(["install", "--path", ".", "--debug", "--root"])
                .arg(&prefix)
                .env_remove("QLIRGO_INSTALLED_PAIR");
            (prefix.join("share/qlirgo/crates-io"), prefix.join("bin"))
        };
        // Cargo 1.85 install still tries to refresh the index with --frozen.
        let build = cargo
            .args(["--locked", "--offline", "--bins", "--target-dir"])
            .arg(&output)
            .status()
            .unwrap();
        assert!(build.success());
        if !bound {
            assert!(prefix.join(".crates2.json").is_file());
            fs::create_dir_all(paths.0.parent().unwrap()).unwrap();
        }
        paths
    };
    fixture_layout(&root);
    let checker = root.join("bin/qleisli-kernel");
    if let Some(prefix) = std::env::var_os(PAIRED_PREFIX).map(PathBuf::from) {
        for name in ["bin/qleisli", "bin/qleisli-kernel"] {
            fs::copy(prefix.join(name), root.join(name)).unwrap();
        }
    } else {
        fs::copy(std::env::var_os("QLEISLI_KERNEL").unwrap(), &checker).unwrap();
    }
    let (mut snapshot, mut revocations) = records(route);
    for name in ["qlirgo", "qlilint", "qlifmt", "qlidoc"] {
        snapshot["executables"][name] = file_id(&bin.join(name));
    }
    snapshot["executables"]["qleisli"] = file_id(&root.join("bin/qleisli"));
    snapshot["executables"]["kernel"] = file_id(&checker);
    let tool = ToolIdentity::capture("qlirgo", crate::VERSION)
        .unwrap()
        .to_value();
    snapshot["std_content_id"] =
        EffectiveStd::capture(&tool).unwrap().value()["std"]["content_id"].clone();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for record in [&mut snapshot, &mut revocations] {
        record["issued_at"] = json!(now);
        record["expires_at"] = json!(now + 3600);
    }
    let fixture = FixtureRecords::new(&snapshot, &revocations);
    let handoff = json!({
        "schema":1, "route":route, "target":snapshot["target"], "companion_target":snapshot["companion_target"],
        "os_abi":ABI, "clock":"system_utc", "acquired_at":now, "max_offline_seconds":3600,
        "snapshot_sha256":fixture.snapshot_sha256,"revocations_sha256":fixture.revocations_sha256,
        "upstream_prefix":root, "companion_bin":bin
    });
    let receipt = directory.join("acquisition.json");
    let project = root.join("first");
    let decoy = root.join("ambient");
    fs::create_dir(&decoy).unwrap();
    let substitute = decoy.join("qleisli-kernel");
    fs::write(
        &substitute,
        b"#!/bin/sh\necho invoked > \"$HOME/ran-substitute\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&substitute, fs::Permissions::from_mode(0o755)).unwrap();
    let invoke = |args: &[&str], exit: i32, poison: bool| {
        let mut command = Command::new(bin.join("qlirgo"));
        command
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("PATH", &decoy)
            .current_dir(if args[0] == "new" || args[0] == "doctor" {
                &root
            } else {
                &project
            })
            .args(args)
            .arg("--format=json");
        if poison {
            command
                .env("CARGO_HOME", &decoy)
                .env("CARGO_INSTALL_ROOT", &decoy)
                .env("QLIRGO_INSTALLED_PAIR", "")
                .env("QLEISLI_KERNEL", &substitute);
        }
        let output = command.output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(exit),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!root.join("ran-substitute").exists());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["version"], 2);
        if exit == 1 {
            let diagnostic = &report["diagnostics"][0];
            assert_eq!(diagnostic["id"], "pair_qualification", "{report}");
        }
        report
    };
    invoke(&["new", "first"], 0, false);
    let verifier = tempfile::tempdir_in(std::env::var_os("HOME").unwrap()).unwrap();
    let verifier = verifier.path().canonicalize().unwrap();
    let rejected_trial = |stage: &str, route: Route, reason: &str| {
        let mut control = handoff.clone();
        control["product_version"] = json!(crate::VERSION);
        control["stage"] = json!(stage);
        control["route"] = json!(route);
        control["pass"] = json!({"kind":"online"});
        control["environment_id"] = json!(hash(b"test host"));
        control["manifest"] = json!(project.join("Qlirgo.toml"));
        let bytes = encode(&control);
        fs::write(verifier.join("trial.json"), &bytes).unwrap();
        let report = invoke(
            &[
                "qualification-trial",
                verifier.to_str().unwrap(),
                &hash(&bytes),
            ],
            1,
            false,
        );
        assert!(
            report["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains(reason),
            "{report}"
        );
    };
    rejected_trial("candidate", Route::Candidate, "installed route");
    fs::write(project.join("acquisition.json"), encode(&handoff)).unwrap();
    for name in ["doctor", "check"] {
        let result = invoke(&[name], 1, true);
        assert!(
            result["diagnostics"][0]["suggestion"]
                .as_str()
                .unwrap()
                .contains(if prebuilt { "prebuilt" } else { "crates.io" })
        );
    }
    if bound {
        for (name, bytes) in [
            ("snapshot.json", &fixture.snapshot),
            ("revocations.json", &fixture.revocations),
            ("compatibility.json", &fixture.compatibility),
        ] {
            fs::write(directory.join(name), bytes).unwrap();
        }
        fs::write(&receipt, encode(&handoff)).unwrap();
    } else {
        activate(route, &fixture, &root, &bin, &directory, now);
    }
    let retained: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    assert_eq!(retained, handoff);
    rejected_trial("pair", route, "unprovisioned");
    for name in ["doctor", "check"] {
        for poison in [false, true] {
            let report = invoke(&[name], 0, poison);
            let qualified = &report["result"]["qualification"];
            assert_eq!(qualified["route"], json!(route));
            assert_eq!(qualified["checker_path"], json!(checker));
            assert_eq!(
                qualified["checker_sha256"],
                snapshot["executables"]["kernel"]["sha256"]
            );
            assert!(qualified["native_requests"].as_u64().unwrap() > 0);
            assert!(qualified["verification_time"].as_u64().unwrap() >= now);
            eprintln!(
                "{} {} kernel={} native_requests={} override={}",
                crate::VERSION,
                name,
                qualified["checker_sha256"],
                qualified["native_requests"],
                poison
            );
        }
    }
    // Local dependency selection uses the same acquired pair on every route.
    // An ambient override also must not be run by a trial or lock operation.
    for name in ["app", "gates"] {
        invoke(&["new", name], 0, true);
    }
    let graph = root.join("app/Qlirgo.toml");
    let mut manifest = fs::read_to_string(&graph).unwrap();
    manifest.push_str("\n[dependencies]\ngates = { path = \"../gates\" }\n");
    fs::write(&graph, manifest).unwrap();
    fs::write(
        root.join("gates/src/main.qli"),
        "pub unitary fn keep(q: Q<Bit>) -> Q<Bit> { q }",
    )
    .unwrap();
    fs::write(
        root.join("app/src/main.qli"),
        "pub unitary fn forward(q: Q<Bit>) -> Q<Bit> { @gates::main::keep(q) }",
    )
    .unwrap();
    let graph = graph.to_str().unwrap();
    let locked = invoke(&["lock", "--manifest-path", graph], 0, true);
    assert!(locked["result"]["native_decisions"].is_null());
    for trial in ["--trial", "--locked"] {
        let result = &invoke(&["check", trial, "--manifest-path", graph], 0, true)["result"];
        assert_eq!(result["graph"]["route"], json!(route));
        assert_eq!(
            result["graph"]["checker_sha256"],
            snapshot["executables"]["kernel"]["sha256"]
        );
        assert_eq!(result["qualification"]["checker_path"], json!(checker));
        assert!(result["qualification"]["native_requests"].as_u64().unwrap() > 0);
    }
    if !bound {
        // A second installation with byte-identical companions is still
        // not the physical installation of this executable.
        for name in ["qlirgo", "qlilint", "qlifmt", "qlidoc"] {
            fs::copy(bin.join(name), root.join(name)).unwrap();
        }
        let mut other = handoff.clone();
        other["companion_bin"] = json!(root);
        fs::write(&receipt, encode(&other)).unwrap();
        for name in ["doctor", "check"] {
            let rejected = invoke(&[name], 1, true);
            assert!(
                rejected["diagnostics"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains(if prebuilt {
                        "different prebuilt bin"
                    } else {
                        "different Cargo bin"
                    })
            );
        }
        fs::write(&receipt, encode(&handoff)).unwrap();
        if prebuilt {
            let share = bin.with_file_name("share");
            let removed = prefix.join("removed-share");
            fs::rename(&share, &removed).unwrap();
            for command in ["doctor", "check"] {
                invoke(&[command], 1, true);
            }
            fs::rename(&removed, &share).unwrap();
        }
        let original = prefix.join("retained");
        fs::rename(&directory, &original).unwrap();
        invoke(&["check"], 1, true);
        symlink(&original, &directory).unwrap();
        invoke(&["doctor"], 1, true);
        fs::remove_file(&directory).unwrap();
        fs::rename(&original, &directory).unwrap();
    }
    let starter = project.join("src/lib.qli");
    let source = fs::read(&starter).unwrap();
    // Trigger a real rejected clean computation in the implementation of an
    // observing contract. Even optional explanations must respect the pair.
    fs::write(
        &starter,
        r#"
classical fn flag(b:Bit) -> Bit { b }
unitary fn identity(q:Q<Bit>) -> Q<Bit> { q }
observe fn implementation(q:Q<Bit>)->Bit {
    let t = with_computed(q,flag,identity) { |d,a| (d,x(a)) };
    measure_z(t)
}
observe fn reference(q:Q<Bit>)->Bit {measure_z(q)}
pub observe fn main()->Bit{apply_contract(implementation,reference,init0())}
"#,
    )
    .unwrap();
    let rejected = Command::new(bin.join("qlirgo"))
        .env_clear()
        .env("HOME", &root)
        .env("TMPDIR", &root)
        .env("PATH", &decoy)
        .env("QLEISLI_KERNEL", &substitute)
        .current_dir(&project)
        .args(["check", "--format=json"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&rejected.stdout).unwrap();
    assert_eq!(rejected.status.code(), Some(1), "{report}");
    assert_eq!(report["diagnostics"][0]["category"], "compiler", "{report}");
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("contract"),
        "{report}"
    );
    assert!(
        !root.join("ran-substitute").exists(),
        "The ambient checker ran during rejection: {report}"
    );
    fs::remove_file(&starter).unwrap();
    let empty = invoke(&["check"], 0, true);
    assert_eq!(empty["result"]["source_count"], 0);
    assert!(empty["result"]["qualification"]["native_requests"].is_null());
    fs::write(starter, source).unwrap();
    for args in [&["build"][..], &["lint"], &["doc", "--test"]] {
        invoke(args, 1, true);
    }
    for (key, value) in [
        ("route", json!("candidate")),
        ("clock", json!("unspecified")),
        ("verification_time", json!(now)),
        ("max_offline_seconds", json!(0)),
        ("upstream_prefix", json!(".")),
    ] {
        let mut invalid = handoff.clone();
        invalid[key] = value;
        fs::write(&receipt, encode(&invalid)).unwrap();
        invoke(&["check"], 1, true);
    }
    fs::write(&receipt, encode(&handoff)).unwrap();
    let compatibility = directory.join("compatibility.json");
    fs::write(&compatibility, vec![0_u8; RECORD_LIMIT + 1]).unwrap();
    let oversized = invoke(&["check"], 1, true);
    assert!(
        oversized["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("bounded regular file")
    );
    fs::write(compatibility, &fixture.compatibility).unwrap();
    let snapshot_file = directory.join("snapshot.json");
    // A correct pin for trial bytes never activates the ordinary CLI.
    let mut test_snapshot: Value = serde_json::from_slice(&fixture.snapshot).unwrap();
    test_snapshot["schema"] = json!(2);
    test_snapshot["test_scope"] = json!({
        "stage":"pair","trust_root_id":hash(b"test authority"),"time_source_id":hash(b"test time"),
        "upstream_build_id":hash(b"upstream"),"companion_build_id":hash(b"companion"),
        "max_offline_seconds":3600,"previous_replay_id":hash(b"previous replay")
    });
    test_snapshot.as_object_mut().unwrap().remove("pair_id");
    let bytes = encode(&test_snapshot);
    let mut test_handoff = handoff.clone();
    test_handoff["snapshot_sha256"] = json!(hash(&bytes));
    fs::write(&receipt, encode(&test_handoff)).unwrap();
    fs::write(&snapshot_file, bytes).unwrap();
    for command in ["doctor", "check"] {
        let rejected = invoke(&[command], 1, false);
        assert!(
            rejected["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains("schema")
        );
    }
    fs::write(&receipt, encode(&handoff)).unwrap();
    fs::write(&snapshot_file, [&fixture.snapshot[..], b" "].concat()).unwrap();
    invoke(&["doctor"], 1, true);
    fs::write(&snapshot_file, &fixture.snapshot).unwrap();
    let file = directory.join("revocations.json");
    fs::remove_file(&file).unwrap();
    invoke(&["doctor"], 1, true);
    // A link to otherwise valid bytes must still fail.
    let alternate = directory.join("alternate");
    fs::write(&alternate, &fixture.revocations).unwrap();
    symlink(&alternate, &file).unwrap();
    invoke(&["doctor"], 1, true);
    fs::remove_file(&file).unwrap();
    fs::write(&file, &fixture.revocations).unwrap();
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o666)).unwrap();
    invoke(&["doctor"], 1, true);
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o600)).unwrap();
    for expired in [false, true] {
        let mut denied = revocations.clone();
        if expired {
            denied["expires_at"] = json!(now);
        } else {
            denied["revoked"] = json!([snapshot["pair_id"]]);
        }
        let bytes = encode(&denied);
        let mut updated = handoff.clone();
        updated["revocations_sha256"] = json!(hash(&bytes));
        fs::write(&file, &bytes).unwrap();
        fs::write(&receipt, encode(&updated)).unwrap();
        let denied = invoke(&["check"], 1, true);
        let reason = if expired { "validity" } else { "revoked" };
        assert!(
            denied["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains(reason)
        );
    }
    fs::write(&receipt, encode(&handoff)).unwrap();
    fs::write(&file, &fixture.revocations).unwrap();
    let original = root.join("original");
    fs::rename(&checker, &original).unwrap();
    for variant in ["missing", "wrong", "changed"] {
        match variant {
            "wrong" => {
                fs::copy(
                    std::env::var_os(WRONG_CHECKER)
                        .map(PathBuf::from)
                        .unwrap_or_else(|| substitute.clone()),
                    &checker,
                )
                .unwrap();
            }
            "changed" => {
                let mut bytes = fs::read(&original).unwrap();
                *bytes.last_mut().unwrap() ^= 1;
                fs::write(&checker, bytes).unwrap();
                fs::set_permissions(&checker, fs::Permissions::from_mode(0o755)).unwrap();
            }
            _ => {}
        }
        for name in ["doctor", "check"] {
            let report = invoke(&[name], 1, true);
            assert!(
                report["diagnostics"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("qleisli-kernel")
            );
        }
    }
}

fn activate(
    expected: Route,
    fixture: &FixtureRecords,
    root: &Path,
    bin: &Path,
    directory: &Path,
    now: u64,
) {
    let upstream = root.join("upstream.pkg");
    let companion = root.join("qlirgo.crate");
    let support = root.join("qleisli-tooling.crate");
    fs::write(&upstream, b"upstream").unwrap();
    fs::write(&companion, b"registry").unwrap();
    fs::write(&support, b"changed").unwrap();
    let provision = |route| {
        let acquisition = Acquisition {
            acquired_at: now,
            verification_time: now,
            max_offline_seconds: 3600,
            ..fixture.acquisition(route)
        };
        let install = if expected == Route::Prebuilt {
            provision_prebuilt_pair
        } else {
            provision_registry_pair
        };
        install(
            &acquisition,
            fixture.records(),
            AcquiredAssets {
                upstream_package: &upstream,
                companion_payload: &companion,
                support_crate: &support,
            },
            Installed {
                upstream_prefix: root,
                companion_bin: bin,
            },
        )
    };
    assert!(provision(expected).unwrap_err().message.contains("SHA-256"));
    fs::write(&support, b"support").unwrap();
    let other = if expected == Route::Prebuilt {
        Route::CratesIo
    } else {
        Route::Prebuilt
    };
    assert!(provision(other).is_err());
    let companion_tool = bin.join("qlilint");
    let moved = bin.join("retained");
    fs::rename(&companion_tool, &moved).unwrap();
    assert!(provision(expected).unwrap_err().message.contains("qlilint"));
    fs::rename(moved, companion_tool).unwrap();
    assert!(!directory.exists());
    provision(expected).unwrap();
    assert!(provision(expected).is_err());
    for path in [upstream, companion, support] {
        fs::remove_file(path).unwrap();
    }
}
