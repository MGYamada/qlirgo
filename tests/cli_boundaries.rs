use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const MANIFEST: &str = "schema-version = 2\n[qrate]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2026\"\n[source]\nroot = \"src\"\n[tests]\nroot = \"tests\"\n[docs]\nroot = \"docs\"\n";

fn qrate() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for directory in ["src", "tests", "docs"] {
        fs::create_dir(root.path().join(directory)).unwrap();
    }
    fs::write(root.path().join("Qlirgo.toml"), MANIFEST).unwrap();
    root
}

fn json(output: &Output) -> Value {
    assert!(
        output.stderr.is_empty(),
        "Unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.ends_with(b"\n"));
    assert_eq!(
        output.stdout.iter().filter(|byte| **byte == b'\n').count(),
        1
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn qlirgo(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .args(args)
        .arg("--format=json")
        .output()
        .unwrap()
}

#[test]
fn qrate_management_ignores_unrelated_cargo_identity_and_invalid_metadata() {
    let root = qrate();
    let manifest_path = root.path().join("Qlirgo.toml");
    let path = manifest_path.to_str().unwrap();
    let cargo_path = root.path().join("Cargo.toml");
    let cargo_variants = [
        None,
        Some(
            "[package]\nname = \"unrelated-rust-host\"\nversion = \"9.8.7\"\nedition = \"2024\"\n",
        ),
        Some("this is not valid TOML ["),
        Some("[package]\nname = false\nversion = { workspace = true }\nedition = \"1900\"\n"),
    ];
    for command in ["check", "build", "lint", "fmt", "doc", "test"] {
        let mut baseline = None;
        for cargo in cargo_variants {
            if let Some(contents) = cargo {
                fs::write(&cargo_path, contents).unwrap();
            } else if cargo_path.exists() {
                fs::remove_file(&cargo_path).unwrap();
            }
            let output = qlirgo(&[command, "--manifest-path", path]);
            assert_eq!(
                output.status.code(),
                Some(if command == "test" { 1 } else { 0 })
            );
            let report = json(&output);
            if let Some(expected) = &baseline {
                assert_eq!(&report, expected, "Cargo metadata influenced {command}");
            } else {
                baseline = Some(report);
            }
        }
    }
    // Coexisting Cargo metadata cannot fill in a missing Qleisli edition.
    fs::write(&manifest_path, MANIFEST.replace("edition = \"2026\"\n", "")).unwrap();
    let report = json(&qlirgo(&["check", "--manifest-path", path]));
    assert_eq!(report["outcome"], "error");
}

#[test]
fn space_separated_paths_match_equality_paths_for_all_qlirgo_commands() {
    let root = qrate();
    let manifest = root.path().join("Qlirgo with spaces.toml");
    fs::write(&manifest, MANIFEST).unwrap();
    let manifest = manifest.to_str().unwrap();
    let equal_manifest = format!("--manifest-path={manifest}");
    for (command, selected) in [
        ("check", None),
        ("build", None),
        ("test", None),
        ("lint", Some(("--qlilint", env!("CARGO_BIN_EXE_qlilint")))),
        ("fmt", Some(("--qlifmt", env!("CARGO_BIN_EXE_qlifmt")))),
        ("doc", Some(("--qlidoc", env!("CARGO_BIN_EXE_qlidoc")))),
    ] {
        let mut equal_args = vec![command, &equal_manifest];
        let mut spaced_args = vec![command, "--manifest-path", manifest];
        let equal_tool;
        if let Some((option, tool)) = selected {
            equal_tool = format!("{option}={tool}");
            equal_args.push(&equal_tool);
            spaced_args.extend([option, tool]);
        }
        let equal = qlirgo(&equal_args);
        let spaced = qlirgo(&spaced_args);
        let expected_exit = if command == "test" { 1 } else { 0 };
        assert_eq!(equal.status.code(), Some(expected_exit), "{command}");
        assert_eq!(spaced.status.code(), Some(expected_exit), "{command}");
        assert_eq!(json(&equal), json(&spaced), "{command}");
    }
}

#[test]
fn path_options_reject_missing_empty_repeated_and_incompatible_values() {
    for args in [
        vec!["check", "--manifest-path"],
        vec!["check", "--manifest-path", ""],
        vec!["check", "--manifest-path", "--format=json"],
        vec!["check", "--manifest-path=a", "--manifest-path", "b"],
        vec!["check", "--manifest-path", "a", "--manifest-path=b"],
        vec!["lint", "--qlilint"],
        vec!["lint", "--qlilint", "--deny-warnings"],
        vec!["lint", "--qlilint=a", "--qlilint", "b"],
        vec!["fmt", "--qlifmt", ""],
        vec!["fmt", "--qlifmt", "--check"],
        vec!["fmt", "--qlifmt", "a", "--qlifmt=b"],
        vec!["doc", "--qlidoc"],
        vec!["doc", "--qlidoc", "--document-private-items"],
        vec!["doc", "--qlidoc=a", "--qlidoc", "b"],
        vec!["check", "--qlilint", "a"],
        vec!["lint", "--qlifmt", "a"],
        vec!["fmt", "--qlidoc", "a"],
        vec!["--help", "--manifest-path", "a"],
    ] {
        let output = qlirgo(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(json(&output)["diagnostics"][0]["category"], "usage");
    }
}

#[test]
fn standalone_sources_and_manifest_paths_are_mutually_exclusive() {
    let root = qrate();
    let sources = tempfile::tempdir().unwrap();
    fs::write(sources.path().join("module.qli"), "invalid source").unwrap();
    let manifest = root.path().join("Qlirgo.toml");
    let equal = format!("--manifest-path={}", manifest.display());
    for command in ["lint", "fmt"] {
        for options in [
            vec![command, sources.path().to_str().unwrap(), &equal],
            vec![command, &equal, sources.path().to_str().unwrap()],
            vec![
                command,
                sources.path().to_str().unwrap(),
                "--manifest-path",
                manifest.to_str().unwrap(),
            ],
            vec![
                command,
                "--manifest-path",
                manifest.to_str().unwrap(),
                sources.path().to_str().unwrap(),
            ],
        ] {
            let output = qlirgo(&options);
            assert_eq!(output.status.code(), Some(2), "{options:?}");
            let report = json(&output);
            assert_eq!(report["diagnostics"][0]["category"], "usage");
            assert_eq!(report["diagnostics"][0]["id"], "invalid_arguments");
            assert!(report["result"].is_null());
        }
    }
    assert_eq!(
        fs::read_to_string(sources.path().join("module.qli")).unwrap(),
        "invalid source"
    );
    assert!(!root.path().join("target").exists());
}

#[test]
fn cargo_style_dependency_requests_include_actionable_diagnostics() {
    let output = qlirgo(&["add", "example"]);
    assert_eq!(output.status.code(), Some(2));
    let report = json(&output);
    assert_eq!(report["diagnostics"][0]["category"], "usage");
    assert!(
        report["diagnostics"][0]["suggestion"]
            .as_str()
            .unwrap()
            .contains("local Qlirgo.toml")
    );
    let install = json(&qlirgo(&["install"]));
    let suggestion = install["diagnostics"][0]["suggestion"].as_str().unwrap();
    assert!(suggestion.contains("prebuilt GitHub release"));
    assert!(suggestion.contains("#installation"));
    for table in ["dependencies", "dev-dependencies"] {
        let root = qrate();
        let manifest = root.path().join("Qlirgo.toml");
        fs::write(
            &manifest,
            format!("{MANIFEST}\n[{table}]\nexample=\"0.2.0\"\n"),
        )
        .unwrap();
        let output = qlirgo(&["check", "--manifest-path", manifest.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1));
        let report = json(&output);
        assert_eq!(report["diagnostics"][0]["id"], "invalid_manifest");
        assert!(
            report["diagnostics"][0]["suggestion"]
                .as_str()
                .unwrap()
                .contains("developer Cargo.toml")
        );
    }
}

#[test]
fn external_lint_cli_preserves_warnings_denial_and_source_locations() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("Qlirgo.toml"),
        "schema-version=2\n[qrate]\nname=\"standalone\"\nversion=\"7.4.0\"\nedition=\"2026\"\n",
    )
    .unwrap();
    let source = "// 日本語 🦀\r\nunitary fn had(q:Q<Bit>)->Q<Bit>{h(q)}\r\nuse std::gate::x;\r\nunitary fn once(q:Q<Bit>)->Q<Bit>{power(had,1)(q)}\r\n";
    fs::write(root.path().join("library.qli"), source).unwrap();
    let path = root.path().to_str().unwrap();
    let tool = format!("--qlilint={}", env!("CARGO_BIN_EXE_qlilint"));
    for denied in [false, true] {
        let mut args = vec!["lint", path, &tool];
        if denied {
            args.push("--deny-warnings");
        }
        let output = qlirgo(&args);
        assert_eq!(output.status.code(), Some(if denied { 1 } else { 0 }));
        let report = json(&output);
        assert_eq!(report["format"], "qlirgo.result");
        assert_eq!(report["outcome"], if denied { "error" } else { "ok" });
        assert_eq!(report["result"]["source_count"], 1);
        assert_eq!(report["result"]["qleisli_check"]["status"], "passed");
        assert_eq!(report["diagnostics"].as_array().unwrap().len(), 2);
        assert_eq!(report["diagnostics"][0]["id"], "unused_import");
        assert_eq!(report["diagnostics"][0]["primary"]["path"], "library.qli");
        assert_eq!(report["diagnostics"][0]["primary"]["line"], 3);
        let start = report["diagnostics"][1]["primary"]["start"]
            .as_u64()
            .unwrap() as usize;
        let end = report["diagnostics"][1]["primary"]["end"].as_u64().unwrap() as usize;
        assert_eq!(&source[start..end], "power(had,1)");
        assert!(report["diagnostics"][1]["suggestion"].is_string());
    }
    assert_eq!(
        fs::read_to_string(root.path().join("library.qli")).unwrap(),
        source
    );
    for (program, args) in [
        (env!("CARGO_BIN_EXE_qlilint"), vec![path]),
        (env!("CARGO_BIN_EXE_qlirgo"), vec!["lint", path, &tool]),
    ] {
        let output = Command::new(program)
            .args(args)
            .arg("--deny-warnings")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{:?}", output);
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("--deny-warnings rejected 2 warning")
        );
    }
}

#[test]
fn actual_compiler_rejection_survives_the_child_transport() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("Qlirgo.toml"),
        "schema-version=2\n[qrate]\nname=\"standalone\"\nversion=\"7.4.0\"\nedition=\"2026\"\n",
    )
    .unwrap();
    fs::write(
        root.path().join("library.qli"),
        "unitary fn bad(q:Q<Bit>)->Q<Bit>{let moved=q; q}",
    )
    .unwrap();
    let output = qlirgo(&[
        "lint",
        root.path().to_str().unwrap(),
        &format!("--qlilint={}", env!("CARGO_BIN_EXE_qlilint")),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let report = json(&output);
    assert_eq!(report["diagnostics"][0]["category"], "compiler");
    assert_eq!(report["diagnostics"][0]["id"], "ownership");
    assert_eq!(report["diagnostics"][0]["primary"]["path"], "library.qli");
    assert_eq!(report["result"]["qleisli_check"]["status"], "failed");
    assert_eq!(report["result"]["steps"][2]["status"], "not_run");
    assert_eq!(report["result"]["steps"][2]["reason"], "compiler_error");
    assert_eq!(report["result"]["tool"]["name"], "qlilint");
    assert_eq!(report["result"]["orchestrator"]["name"], "qlirgo");
}

#[test]
fn empty_qrate_builds_a_reusable_package_snapshot() {
    let root = qrate();
    let manifest = format!(
        "--manifest-path={}",
        root.path().join("Qlirgo.toml").display()
    );
    let first = qlirgo(&["build", &manifest]);
    assert_eq!(first.status.code(), Some(0));
    let report = json(&first);
    assert_eq!(report["result"]["source_count"], 0);
    assert_eq!(report["result"]["qleisli_check"]["status"], "not_run");
    let directory = root
        .path()
        .join(report["result"]["artifact_path"].as_str().unwrap());
    for part in ["src", "tests", "docs"] {
        assert!(
            directory.join("snapshot").join(part).is_dir(),
            "Missing empty declared root {part}"
        );
    }
    assert_eq!(
        fs::read_to_string(directory.join("snapshot/Qlirgo.toml")).unwrap(),
        MANIFEST
    );
    let second = qlirgo(&["build", &manifest]);
    assert_eq!(second.status.code(), Some(0));
    assert_eq!(first.stdout, second.stdout);
    let snapshot_manifest = format!(
        "--manifest-path={}",
        directory.join("snapshot/Qlirgo.toml").display()
    );
    let reused = json(&qlirgo(&["check", &snapshot_manifest]));
    assert_eq!(reused["result"]["input_id"], report["result"]["input_id"]);
}

#[test]
fn qlilint_qrate_checks_and_lints_its_trivial_language_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("qrates/qlilint");
    let sources = qlirgo_tools::snapshot::collect_tree(&root.join("src"), Some("qli")).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(
        sources["smoke.qli"],
        include_bytes!("../qrates/qlilint/src/smoke.qli")
    );
    assert!(
        qlirgo_tools::snapshot::collect_tree(&root.join("tests"), Some("qlt"))
            .unwrap()
            .is_empty()
    );
    let manifest = format!("--manifest-path={}", root.join("Qlirgo.toml").display());
    let output = qlirgo(&["check", &manifest]);
    assert_eq!(output.status.code(), Some(0));
    let report = json(&output);
    assert_eq!(report["result"]["source_count"], 1);
    assert_eq!(report["result"]["qleisli_check"]["status"], "passed");
    assert!(report["result"].get("verified").is_none());
    let linted = qlirgo(&["lint", &manifest, "--deny-warnings"]);
    assert_eq!(linted.status.code(), Some(0));
    let linted = json(&linted);
    assert_eq!(linted["result"]["source_count"], 1);
    assert_eq!(linted["result"]["qleisli_check"]["status"], "passed");
    assert_eq!(linted["result"]["input_id"], report["result"]["input_id"]);
    assert_eq!(linted["result"]["source_id"], report["result"]["source_id"]);
    assert!(linted["diagnostics"].as_array().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn every_qlirgo_operation_leaves_a_cargo_path_trap_untouched() {
    use std::os::unix::fs::PermissionsExt;
    let root = qrate();
    let bin = tempfile::tempdir().unwrap();
    let trap = bin.path().join("cargo");
    let marker = bin.path().join("cargo-was-started");
    fs::write(
        &trap,
        "#!/bin/sh\nprintf started > \"$QLIRGO_CARGO_TRAP\"\nexit 99\n",
    )
    .unwrap();
    fs::set_permissions(&trap, fs::Permissions::from_mode(0o755)).unwrap();
    let manifest = format!(
        "--manifest-path={}",
        root.path().join("Qlirgo.toml").display()
    );
    for command in ["check", "build", "lint", "fmt", "test", "doc"] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .args([command, &manifest, "--format=json"])
            .env("PATH", bin.path())
            .env("CARGO", &trap)
            .env("QLIRGO_CARGO_TRAP", &marker)
            .output()
            .unwrap();
        let report = json(&output);
        if command == "test" {
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(report["diagnostics"][0]["id"], "backend_unavailable");
        } else {
            assert_eq!(output.status.code(), Some(0), "{command}: {report}");
            assert_eq!(report["result"]["source_count"], 0);
        }
        assert!(!marker.exists(), "{command} invoked development Cargo");
    }
}

#[test]
fn qlilint_rust_and_language_sources_belong_to_the_qrate_identity_and_snapshot() {
    use qlirgo_tools::snapshot::{Files, collect_tree, materialize};
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("qrates/qlilint");
    let mut files = Files::new();
    files.insert(
        "Qlirgo.toml".into(),
        fs::read(original.join("Qlirgo.toml")).unwrap(),
    );
    for root in ["src", "tests", "docs"] {
        for (path, bytes) in collect_tree(&original.join(root), None).unwrap() {
            files.insert(format!("{root}/{path}"), bytes);
        }
    }
    for rust_file in [
        "src/lib.rs",
        "src/adapter.rs",
        "src/qlilint.rs",
        "src/rules.rs",
        "src/bin/qlilint.rs",
        "tests/engine.rs",
        "tests/snapshot.rs",
    ] {
        assert!(
            files.contains_key(rust_file),
            "qlilint Rust source missing from qrate: {rust_file}"
        );
    }
    let root = materialize(&files).unwrap();
    let manifest = format!(
        "--manifest-path={}",
        root.path().join("Qlirgo.toml").display()
    );
    let built = qlirgo(&["build", &manifest]);
    assert_eq!(built.status.code(), Some(0));
    let report = json(&built);
    assert_eq!(report["result"]["source_count"], 1);
    assert_eq!(report["result"]["qleisli_check"]["status"], "passed");
    let artifact = root
        .path()
        .join(report["result"]["artifact_path"].as_str().unwrap());
    let index: Value =
        serde_json::from_slice(&fs::read(artifact.join("module-index.json")).unwrap()).unwrap();
    assert_eq!(
        index,
        serde_json::json!([{"name":"smoke", "path":"smoke.qli", "declarations":[{"name":"identity", "kind":"unitary"}]}])
    );
    let snapshot = artifact.join("snapshot");
    assert_eq!(collect_tree(&snapshot, None).unwrap(), files);
    let engine = root.path().join("src/qlilint.rs");
    let mut changed = files["src/qlilint.rs"].clone();
    changed.extend_from_slice(b"\n// Changed qrate Rust source.\n");
    fs::write(&engine, changed).unwrap();
    let checked = qlirgo(&["check", &manifest]);
    assert_eq!(checked.status.code(), Some(0));
    let checked = json(&checked);
    assert_ne!(checked["result"]["input_id"], report["result"]["input_id"]);
    assert_eq!(
        checked["result"]["source_id"],
        report["result"]["source_id"]
    );
    assert_eq!(
        fs::read(snapshot.join("src/qlilint.rs")).unwrap(),
        files["src/qlilint.rs"]
    );
    let mut changed = files["src/smoke.qli"].clone();
    changed.extend_from_slice(b"\n// Changed Qleisli source.\n");
    fs::write(root.path().join("src/smoke.qli"), changed).unwrap();
    let source_changed = qlirgo(&["check", &manifest]);
    assert_eq!(source_changed.status.code(), Some(0));
    let source_changed = json(&source_changed);
    assert_ne!(
        source_changed["result"]["input_id"],
        checked["result"]["input_id"]
    );
    assert_ne!(
        source_changed["result"]["source_id"],
        checked["result"]["source_id"]
    );
    assert_eq!(
        fs::read(snapshot.join("src/smoke.qli")).unwrap(),
        files["src/smoke.qli"]
    );
}

#[test]
fn manifest_errors_and_suggestions_have_readable_locations_and_lines() {
    let root = qrate();
    let path = root.path().join("Qlirgo.toml");
    let human = || {
        let out = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(root.path())
            .arg("metadata")
            .output()
            .unwrap();
        assert!(!out.status.success());
        String::from_utf8(out.stderr).unwrap()
    };
    fs::write(&path, "# 測試\r\nbad = ]\n").unwrap();
    let text = human();
    assert!(
        text.starts_with("Qlirgo.toml:2:7: error[invalid_manifest]"),
        "{text}"
    );
    assert_eq!(text.lines().count(), 1);
    let report = json(&qlirgo(&[
        "metadata",
        "--manifest-path",
        path.to_str().unwrap(),
    ]));
    let d = &report["diagnostics"][0];
    assert_eq!(d["primary"]["path"], "Qlirgo.toml");
    assert_eq!(d["primary"]["line"], 2);
    assert_eq!(d["primary"]["column"], 7);
    assert!(!d["message"].as_str().unwrap().contains('\n'));
    fs::write(&path, "schema-version=2\n").unwrap();
    let text = human();
    assert!(
        text.contains("\n    [source]\n    root = \"src\""),
        "{text}"
    );
    assert!(!text.contains("\\n"));
}

#[test]
fn manifest_hints_follow_the_offending_field_or_argument() {
    let root = qrate();
    let path = root.path().join("Qlirgo.toml");
    let args = ["metadata", "--manifest-path", path.to_str().unwrap()];
    for control in ['\x01', '\r'] {
        fs::write(&path, format!("{MANIFEST}# a{control}b\n")).unwrap();
        let d = &json(&qlirgo(&args))["diagnostics"][0];
        assert_eq!(d["id"], "invalid_manifest");
        assert_eq!(d["primary"]["column"], 4);
        assert!(
            d["message"]
                .as_str()
                .unwrap()
                .contains(&format!("U+{:04X}", u32::from(control))),
            "{d}"
        );
    }
    for (src, hint) in [
        (
            format!(
                "{}\n[dependencies]\nlib={{path='../lib'}}\n",
                MANIFEST.replace("[qrate]", "[qrate]\nauthors=['a']")
            ),
            false,
        ),
        (
            format!("{MANIFEST}\n[dependencies]\nlib = {{path=false}}\n"),
            true,
        ),
        (
            format!("{MANIFEST}\n[dependencies.lib]\nversion='0.1.0'\n"),
            true,
        ),
    ] {
        fs::write(&path, src).unwrap();
        let d = &json(&qlirgo(&args))["diagnostics"][0];
        assert_eq!(d["id"], "invalid_manifest");
        assert_eq!(
            d["suggestion"]
                .as_str()
                .is_some_and(|s| s.contains("[dependencies]")),
            hint,
            "{d}"
        );
    }
    let out = qlirgo(&["check", "--manifest-path", root.path().to_str().unwrap()]);
    let msg = json(&out)["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        msg.contains("--manifest-path") && msg.contains("Qlirgo.toml") && !msg.contains("symlink"),
        "{msg}"
    );
}

#[test]
fn nested_formatter_options_fail_before_toml_decoding() {
    let root = qrate();
    let key = vec!["a"; 79].join(".");
    let value = (0..79).fold("1".to_owned(), |v, _| format!("{{{key}={v}}}"));
    let assignment = format!("x={value}");
    let config = root.path().join("src/qlifmt.toml");
    for file in [false, true] {
        if file {
            fs::write(&config, &assignment).unwrap();
        }
        for (bin, args) in [
            (env!("CARGO_BIN_EXE_qlirgo"), ["fmt", "--check"]),
            (env!("CARGO_BIN_EXE_qlifmt"), ["--check", "src"]),
        ] {
            let mut cmd = Command::new(bin);
            cmd.current_dir(root.path()).args(args).arg("--format=json");
            if !file {
                cmd.arg(format!("--config-option={assignment}"));
            }
            let out = cmd.output().unwrap();
            let d = &json(&out)["diagnostics"][0];
            assert_eq!(d["id"], "invalid_format_config", "{bin}: {d}");
            assert!(
                d["message"].as_str().unwrap().contains("nesting limit"),
                "{d}"
            );
            assert!(out.status.code().is_some_and(|v| v != 0));
        }
    }
}

#[test]
fn dependencies_diagnose_the_failed_rule() {
    let root = qrate();
    let path = root.path().join("Qlirgo.toml");
    for (entry, hint) in [
        ("gates = {path='../gates/'}", "trailing"),
        ("gates = {path='../a//b'}", "empty component"),
        ("gates = {path=''}", "empty path"),
        ("gates = {path='/gates'}", "absolute"),
        ("gates = {path='C:\u{5c}gates'}", "absolute"),
        ("gates = {path='../gates',version='^0.1'}", "exact version"),
        ("gates = {path='../gates',package='!'}", "package"),
        (
            "my-gates = {path='../my-gates'}",
            "my_gates = { package = \"my-gates\"",
        ),
        ("std = {path='../gates'}", "reserved"),
        ("gates = {path='../gates',package='std'}", "reserved"),
        ("fn = {path='../gates'}", "identifier"),
    ] {
        fs::write(&path, format!("{MANIFEST}[dependencies]\n{entry}\n")).unwrap();
        let r = json(&qlirgo(&[
            "metadata",
            "--manifest-path",
            path.to_str().unwrap(),
        ]));
        let d = &r["diagnostics"][0];
        assert_eq!(d["id"], "invalid_manifest", "{entry} {r}");
        assert!(d["message"].as_str().unwrap().contains(hint), "{entry} {d}");
    }
}

#[test]
fn deeply_nested_manifests_are_refused_before_deserialization() {
    let root = qrate();
    let key = vec!["a"; 79].join(".");
    let value = (0..79).fold("1".to_owned(), |value, _| format!("{{{key}={value}}}"));
    let source = format!("schema-version=2\nx={value}\n[qrate]\nedition='2026'\n");
    assert!(source.len() < 65_536);
    let path = root.path().join("Qlirgo.toml");
    for (label, command) in [
        ("src/Qlirgo.toml", "lock"),
        ("docs/Qargo.toml", "lock"),
        ("Qlirgo.toml", "metadata"),
    ] {
        let file = root.path().join(label);
        fs::write(&file, &source).unwrap();
        let output = qlirgo(&[command, "--manifest-path", path.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let report = json(&output);
        let d = &report["diagnostics"][0];
        assert!(
            d["message"]
                .as_str()
                .unwrap()
                .contains("manifest nesting limit of 64"),
            "{d}"
        );
        assert_eq!(d["primary"]["line"], 2);
        assert!(d["primary"]["column"].as_u64().unwrap() > 1);
        assert_eq!(d["primary"]["path"], label);
        fs::remove_file(file).unwrap();
    }
}

#[test]
fn command_suggestions_identify_the_supported_workflow() {
    for (args, hint) in [
        (&["add"][..], "[dependencies]"),
        (&["remove"], "[dependencies]"),
        (&["update"], "qlirgo lock --update"),
        (&["clippy"], "qlirgo lint"),
        (&["run"], "#347"),
        (&["sample"], "#347"),
        (&["clean"], "target/qlirgo"),
        (&["help", "check"], "qlirgo --help"),
        (&["check", "--help"], "qlirgo --help"),
        (&["-V"], "qlirgo --version"),
        (&["publish"], "lock"),
    ] {
        let r = json(&qlirgo(args));
        let d = &r["diagnostics"][0];
        assert!(d["suggestion"].as_str().unwrap().contains(hint), "{d}");
    }
    let root = qrate();
    let file = root.path().join("Qlirgo.toml");
    let r = json(&qlirgo(&[
        "test",
        "--manifest-path",
        file.to_str().unwrap(),
    ]));
    let suggestion = r["diagnostics"][0]["suggestion"].as_str().unwrap();
    assert!(
        suggestion.contains("qleisli test <root> --qrate")
            && suggestion.contains("qlirgo doc --test")
    );
}

#[test]
fn workspace_requests_name_the_single_root_lock_and_preserve_inputs() {
    let root = qrate();
    let file = root.path().join("Qlirgo.toml");
    let lock = root.path().join("Qlirgo.lock");
    fs::write(&lock, "unchanged").unwrap();
    for prefix in ["", MANIFEST] {
        let manifest = format!("{prefix}[workspace]\nmembers=['app','gates']\n");
        fs::write(&file, &manifest).unwrap();
        for args in [
            vec!["check"],
            vec!["lock", "--update"],
            vec!["check", "--workspace"],
            vec!["check", "-p", "app"],
        ] {
            let out = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
                .current_dir(root.path())
                .args(args)
                .arg("--format=json")
                .output()
                .unwrap();
            assert!(!out.status.success());
            let report = json(&out);
            let d = &report["diagnostics"][0];
            assert!(
                d["message"].as_str().unwrap().contains("workspace"),
                "{report}"
            );
            let hint = d["suggestion"].as_str().unwrap();
            assert!(
                hint.contains("Qlirgo.lock") && hint.contains("--manifest-path"),
                "{report}"
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), manifest);
            assert_eq!(fs::read_to_string(&lock).unwrap(), "unchanged");
        }
    }
}

#[test]
fn graph_root_tools_preserve_locations_and_scope_without_resolving_dependencies() {
    let root = qrate();
    let app = root.path();
    fs::write(
        app.join("Qlirgo.toml"),
        format!("{MANIFEST}\n[dependencies]\nlib={{path='../missing'}}\n"),
    )
    .unwrap();
    fs::write(app.join("Qlirgo.lock"), "unread lock").unwrap();
    let file = app.join("src/lib.qli");
    let source = "// 雪\r\npub unitary fn pass(q:Q<Bit>)->Q<Bit>{@lib::lib::identity(q)}";
    fs::write(&file, source).unwrap();
    let invoke = |args: &[&str], status| {
        let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .args(args)
            .arg("--format=json")
            .current_dir(app)
            .env("QLEISLI_KERNEL", app.join("absent-checker"))
            .output()
            .unwrap();
        let report = json(&output);
        assert_eq!(output.status.code(), Some(status), "{args:?}: {report}");
        report
    };
    let fmt = invoke(&["fmt", "--check"], 1);
    assert_eq!(fmt["diagnostics"][0]["id"], "formatting_required");
    assert_eq!(fs::read_to_string(&file).unwrap(), source);
    invoke(&["fmt"], 0);
    let formatted = fs::read_to_string(&file).unwrap();
    assert!(formatted.contains("@lib::lib::identity(q)"));
    let check = invoke(&["fmt", "--check"], 0);
    for args in [
        &["lint"][..],
        &["lint", "src"],
        &["fmt", "--check", "src"],
        &["doc"],
    ] {
        let report = invoke(args, 0);
        let result = &report["result"];
        assert_eq!(result["source_count"], 1);
        assert_eq!(result["source_id"], check["result"]["source_id"]);
        assert_eq!(
            result["qleisli_check"],
            serde_json::json!({"status":"not_run","reason":"syntax_only"})
        );
        if args.contains(&"src") {
            assert!(result.get("input_id").is_none());
        } else {
            assert_eq!(result["input_id"], check["result"]["input_id"]);
        }
    }
    assert_eq!(
        fs::read_to_string(app.join("Qlirgo.lock")).unwrap(),
        "unread lock"
    );
    for args in [&["build"][..], &["test"], &["doc", "--test"]] {
        let report = invoke(args, 1);
        let diagnostic = &report["diagnostics"][0];
        assert_eq!(diagnostic["id"], "graph_operation");
        assert!(diagnostic["message"].as_str().unwrap().contains("#347"));
    }
    assert!(!app.join("target/qlirgo").exists());
    let invalid = "// 雪\r\nfn f() -> Bit { @bad }";
    fs::write(&file, invalid).unwrap();
    for command in ["fmt", "lint", "doc"] {
        let report = invoke(&[command], 1);
        let diagnostic = &report["diagnostics"][0];
        assert_eq!(diagnostic["id"], "parse", "{report}");
        let at = &diagnostic["primary"];
        assert_eq!(at["path"], "src/lib.qli");
        assert_eq!(at["start"], invalid.find('@').unwrap());
        assert_eq!(at["line"], 2);
        assert_eq!(fs::read_to_string(&file).unwrap(), invalid);
    }
}

#[test]
fn graph_lint_applies_function_scopes_even_with_a_source_edition_manifest() {
    let root = qrate();
    let app = root.path();
    fs::write(
        app.join("Qlirgo.toml"),
        format!("{MANIFEST}\n[dependencies]\nlib={{path='../missing'}}\n"),
    )
    .unwrap();
    fs::write(
        app.join("src/Qlirgo.toml"),
        "schema-version=2\n[qrate]\nedition='2026'\n",
    )
    .unwrap();
    fs::write(
        app.join("src/lib.qli"),
        "fn use_lib(b: Bit) -> Bit { @lib::m::f(not not b) }",
    )
    .unwrap();
    fs::write(
        app.join("policy.json"),
        r#"{"version":1,"scopes":[{
        "module":"lib.qli","function":"use_lib","reason":"test",
        "settings":[{"kind":"rule","id":"double_negation","level":"deny"}]}]}"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .args([
            "lint",
            "--format=json",
            "--lint-config=policy.json",
            "--deny-unmatched-scopes",
        ])
        .current_dir(app)
        .output()
        .unwrap();
    let report = json(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert_eq!(
        report["diagnostics"][0]["id"], "double_negation",
        "{report}"
    );
    assert_eq!(report["diagnostics"][0]["primary"]["path"], "src/lib.qli");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(report["result"]["steps"][2]["reason"], "denied_lints");
}

#[cfg(unix)]
#[test]
fn tracked_installation_allows_graph_syntax_lint_but_refuses_native_lint() {
    let root = qrate();
    let app = root.path();
    let bin = app.join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(app.join(".crates2.json"), "{}").unwrap();
    fs::copy(env!("CARGO_BIN_EXE_qlirgo"), bin.join("qlirgo")).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_qlilint"), bin.join("qlilint")).unwrap();
    let lint = || {
        json(
            &Command::new(bin.join("qlirgo"))
                .args(["lint", "--format=json"])
                .current_dir(app)
                .output()
                .unwrap(),
        )
    };
    fs::write(app.join("src/lib.qli"), "fn f() -> Bit { 1 }").unwrap();
    assert_eq!(lint()["diagnostics"][0]["id"], "pair_qualification");
    fs::write(
        app.join("Qlirgo.toml"),
        format!("{MANIFEST}\n[dependencies]\nlib={{path='../missing'}}\n"),
    )
    .unwrap();
    let report = lint();
    assert_eq!(report["outcome"], "ok", "{report}");
    assert_eq!(report["result"]["qleisli_check"]["reason"], "syntax_only");
    assert!(report["result"].get("qualification").is_none());
}

#[test]
fn syntax_only_reports_configured_checked_rules_and_limits_large_results() {
    let home = qrate();
    let app = home.path();
    fs::write(
        app.join("Qlirgo.toml"),
        format!("{MANIFEST}\n[dependencies]\nlib={{path='../lib'}}\n"),
    )
    .unwrap();
    fs::write(
        app.join("src/lib.qli"),
        "pub unitary fn f(q: Q<Bit>) -> Q<Bit> { h(h(q)) }",
    )
    .unwrap();
    fs::write(
        app.join("policy.json"),
        r#"{"version":1,"settings":[
        {"kind":"rule","id":"repeated_hadamard","level":"forbid"}],
        "scopes":[{"module":"lib.qli","function":"f","reason":"required for f","settings":[
            {"kind":"rule","id":"absolute_paths","level":"deny"}]}]}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(app)
            .args(["lint", "--lint-config=policy.json"])
            .args(args)
            .output()
            .unwrap()
    };
    let report = json(&run(&["--format=json"]));
    assert_eq!(report["outcome"], "ok", "{report}");
    assert_eq!(
        report["result"]["skipped_rules"],
        serde_json::json!(["absolute_paths", "repeated_hadamard"])
    );
    let human = run(&[]);
    let output = String::from_utf8(human.stdout).unwrap();
    assert!(
        output.contains("absolute_paths, repeated_hadamard")
            && output.contains("qlirgo lint --review"),
        "{output}"
    );
    fs::write(app.join("src/lib.qli"), "use m::a;".repeat(20_000)).unwrap();
    let report = json(&run(&["--format=json"]));
    assert_eq!(report["outcome"], "error");
    assert_eq!(report["diagnostics"][0]["id"], "limit", "{report}");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
}
