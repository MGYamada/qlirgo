use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn invoke(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(directory)
        .args(args)
        .arg("--format=json")
        .output()
        .unwrap()
}

fn report(directory: &Path, args: &[&str], exit: i32) -> Value {
    let output = invoke(directory, args);
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout.iter().filter(|&&byte| byte == b'\n').count(),
        1
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["format"], "qlirgo.result");
    assert_eq!(report["version"], 2);
    report
}

#[test]
fn new_project_supports_the_documented_local_workflow() {
    let home = tempfile::tempdir().unwrap();
    report(home.path(), &["new", "first qrate", "--name", "first"], 0);
    let project = home.path().join("first qrate");
    let manifest = fs::read(project.join("Qlirgo.toml")).unwrap();
    let metadata = report(&project.join("src"), &["metadata"], 0);
    assert_eq!(
        metadata["result"],
        serde_json::json!({
            "manifest": "Qlirgo.toml",
            "schema_version": 2,
            "dependencies": {},
            "qrate": {"name": "first", "version": "0.1.0", "edition": "2026"},
            "roots": {"source": "src", "tests": "tests", "docs": "docs"}
        })
    );
    assert_eq!(
        report(&project, &["check"], 0)["result"]["qleisli_check"]["status"],
        "passed"
    );
    assert!(report(&project, &["build"], 0)["result"]["artifact_path"].is_string());
    report(&project, &["lint"], 0);
    report(&project, &["fmt", "--check"], 0);
    report(&project, &["doc", "--output-format=html"], 0);
    let examples = report(&project, &["doc", "--test"], 0);
    assert_eq!(examples["command"], "doc-test");
    assert_eq!(examples["result"]["examples"].as_array().unwrap().len(), 1);
    assert_eq!(
        report(home.path(), &["new", "first qrate", "--name=first"], 1)["diagnostics"][0]["id"],
        "project_exists"
    );
    assert_eq!(fs::read(project.join("Qlirgo.toml")).unwrap(), manifest);
}

#[test]
fn init_preserves_files_and_has_no_effect_on_preflight_conflict() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("adopted");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("tests"), b"existing").unwrap();
    report(&project, &["init"], 1);
    assert!(!project.join("src").exists());
    assert!(!project.join("Qlirgo.toml").exists());
    assert_eq!(fs::read(project.join("tests")).unwrap(), b"existing");
    fs::remove_file(project.join("tests")).unwrap();
    fs::create_dir(project.join("src")).unwrap();
    fs::write(
        project.join("src/existing.qli"),
        b"pub classical fn example() -> Bit { 1 }\n",
    )
    .unwrap();
    let result = report(&project, &["init"], 0);
    assert_eq!(
        result["result"]["created"],
        serde_json::json!([
            "tests",
            "tests/.gitkeep",
            "docs",
            "docs/.gitkeep",
            "Qlirgo.toml"
        ])
    );
    assert_eq!(result["result"]["source_root"], "src");
    assert_eq!(result["result"]["source_count"], 1);
    assert_eq!(
        fs::read(project.join("src/existing.qli")).unwrap(),
        b"pub classical fn example() -> Bit { 1 }\n"
    );
    report(&project, &["init"], 1);
    for args in [
        &["new"][..],
        &["metadata", "--name=invalid"],
        &["new", "x", "--manifest-path=y"],
    ] {
        report(&project, args, 2);
    }
}

#[cfg(unix)]
#[test]
fn project_paths_follow_external_aliases_and_parent_components() {
    use std::os::unix::fs::symlink;

    let home = tempfile::tempdir().unwrap();
    fs::create_dir_all(home.path().join("real/adopted")).unwrap();
    symlink("real/adopted", home.path().join("alias")).unwrap();
    report(home.path(), &["new", "alias/child"], 0);
    assert!(home.path().join("real/adopted/child/Qlirgo.toml").is_file());
    report(home.path(), &["init", "alias"], 0);
    report(home.path(), &["new", "alias/../sibling"], 0);
    fs::create_dir(home.path().join("real/other")).unwrap();
    report(&home.path().join("real/adopted"), &["init", "../other"], 0);
    assert!(home.path().join("real/sibling/Qlirgo.toml").is_file());
    assert!(home.path().join("real/other/Qlirgo.toml").is_file());
}

#[cfg(unix)]
#[test]
fn new_project_root_obeys_umask() {
    use std::os::unix::fs::PermissionsExt;

    let home = tempfile::tempdir().unwrap();
    for (mask, project, mode) in [("022", "shared", 0o755), ("077", "private", 0o700)] {
        let output = Command::new("sh")
            .current_dir(home.path())
            .args([
                "-c",
                "umask \"$1\" && exec \"$2\" new \"$3\"",
                "qlirgo-new",
                mask,
                env!("CARGO_BIN_EXE_qlirgo"),
                project,
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output);
        for relative in [project.to_owned(), format!("{project}/tests")] {
            let permissions = fs::metadata(home.path().join(relative))
                .unwrap()
                .permissions();
            assert_eq!(permissions.mode() & 0o777, mode);
        }
    }
}

#[test]
fn scaffold_diagnostics_name_the_missing_parent_and_name_option() {
    let home = tempfile::tempdir().unwrap();
    let missing = report(home.path(), &["new", "missing/child"], 1);
    assert_eq!(missing["diagnostics"][0]["id"], "project_path");
    let message = missing["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("\"missing\"") && message.contains("Create the parent directory"));

    let name = report(home.path(), &["new", "project", "--name"], 2);
    let message = name["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("qrate name") && message.contains("--name=NAME"));
}

#[test]
fn init_reports_empty_sources_without_searching_other_roots() {
    let empty = tempfile::tempdir().unwrap();
    let result = report(empty.path(), &["init", "--name=empty"], 0);
    assert_eq!(result["result"]["source_root"], "src");
    assert_eq!(result["result"]["source_count"], 0);
    assert_eq!(
        report(empty.path(), &["check"], 0)["result"]["source_count"],
        0
    );

    let custom = tempfile::tempdir().unwrap();
    fs::create_dir(custom.path().join("quantum")).unwrap();
    fs::write(
        custom.path().join("quantum/module.qli"),
        "pub fn unfinished(",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(custom.path())
        .env_remove("QLEISLI_KERNEL")
        .args(["init", "--name=custom"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("src (no QLI sources found)") && text.contains("[source].root"));
    assert_eq!(
        report(custom.path(), &["check"], 0)["result"]["source_count"],
        0
    );
}

#[test]
fn cloned_starter_retains_declared_roots_and_missing_roots_are_reported() {
    fn git(directory: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(directory)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {:?}", output);
    }

    let home = tempfile::tempdir().unwrap();
    report(home.path(), &["new", "demo"], 0);
    let demo = home.path().join("demo");
    git(&demo, &["init", "-q"]);
    git(&demo, &["add", "-A"]);
    git(
        &demo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "starter",
        ],
    );
    git(home.path(), &["clone", "-q", "demo", "clone"]);
    let clone = home.path().join("clone");
    report(&clone, &["check"], 0);
    fs::remove_dir_all(clone.join("tests")).unwrap();
    let result = report(&clone, &["check"], 1);
    let diagnostic = &result["diagnostics"][0];
    assert_eq!(diagnostic["id"], "invalid_manifest");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains("root \"tests\" is missing") && message.contains("Create the directory")
    );
}

#[test]
fn metadata_reads_a_legacy_manifest_without_roots_or_checker() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("legacy");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("Qargo.toml"), b"schema-version=2\n[qrate]\nname='legacy'\nversion='0.2.9'\nedition='2026'\n[source]\nroot='src'\n[tests]\nroot='tests'\n[docs]\nroot='docs'\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(&project)
        .env_remove("QLEISLI_KERNEL")
        .args(["metadata", "--format=json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"]["manifest"], "Qargo.toml");
    assert!(!project.join("src").exists());
}

#[test]
fn set_version_previews_and_preserves_every_other_manifest_byte() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("editable");
    fs::create_dir(&project).unwrap();
    report(&project, &["init"], 0);
    let primary = project.join("Qlirgo.toml");
    let legacy = project.join("Qargo.toml");
    let original = fs::read_to_string(&primary)
        .unwrap()
        .replace(
            "version = \"0.1.0\"",
            "version   =  '0.1.0'   # package version",
        )
        .replace('\n', "\r\n");
    fs::write(&primary, &original).unwrap();
    let preview = report(&project, &["set-version", "0.2.0-alpha.1", "--dry-run"], 0);
    assert_eq!(preview["result"]["written"], false);
    assert_eq!(fs::read_to_string(&primary).unwrap(), original);
    fs::copy(&primary, &legacy).unwrap();
    let duplicate = report(&project, &["set-version", "0.2.0-alpha.1"], 1);
    assert_eq!(duplicate["diagnostics"][0]["id"], "manifest_write_conflict");
    assert_eq!(fs::read_to_string(&primary).unwrap(), original);
    fs::remove_file(&primary).unwrap();
    let applied = report(&project, &["set-version", "0.2.0-alpha.1"], 0);
    assert_eq!(applied["result"]["manifest"], "Qargo.toml");
    assert_eq!(applied["result"]["written"], true);
    assert_eq!(
        fs::read_to_string(&legacy).unwrap(),
        original.replace("'0.1.0'", "'0.2.0-alpha.1'")
    );
    let repeat = report(&project, &["set-version", "0.2.0-alpha.1"], 0);
    assert_eq!(repeat["result"]["written"], false);
    report(&project, &["set-version", "0.2.0-alpha.01"], 2);
    report(&project, &["metadata", "--dry-run"], 2);
}

#[cfg(unix)]
#[test]
fn set_version_cannot_edit_through_a_concurrent_writer_or_symlink() {
    use rustix::fs::{FlockOperation, flock};
    use std::os::unix::fs::symlink;

    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("locked");
    fs::create_dir(&project).unwrap();
    report(&project, &["init"], 0);
    let path = project.join("Qlirgo.toml");
    let original = fs::read(&path).unwrap();
    let held = fs::File::open(&project).unwrap();
    flock(&held, FlockOperation::NonBlockingLockExclusive).unwrap();
    let failed = report(&project, &["set-version", "1.0.0"], 1);
    assert_eq!(failed["diagnostics"][0]["id"], "manifest_write_lock");
    assert!(
        failed["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Another set-version")
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    drop(held);
    let external = home.path().join("external");
    fs::rename(&path, &external).unwrap();
    symlink(&external, &path).unwrap();
    report(&project, &["set-version", "1.0.0"], 1);
    assert_eq!(fs::read(&external).unwrap(), original);
}

#[cfg(unix)]
#[test]
fn version_edit_refuses_read_only_and_hard_linked_manifests_and_allows_custom_names() {
    use std::os::unix::fs::PermissionsExt;

    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    report(root, &["init", "--name=sample"], 0);
    let original = root.join("Qlirgo.toml");
    let candidate = root.join("custom.toml");
    let bytes = fs::read(&original).unwrap();
    fs::set_permissions(&original, fs::Permissions::from_mode(0o444)).unwrap();
    let failure = report(root, &["set-version", "0.2.0"], 1);
    assert_eq!(failure["diagnostics"][0]["id"], "project_write");
    assert_eq!(fs::read(&original).unwrap(), bytes);

    fs::set_permissions(&original, fs::Permissions::from_mode(0o644)).unwrap();
    fs::hard_link(&original, &candidate).unwrap();
    let failure = report(
        root,
        &["set-version", "0.2.0", "--manifest-path=custom.toml"],
        1,
    );
    assert_eq!(failure["diagnostics"][0]["id"], "project_write");
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert_eq!(fs::read(&candidate).unwrap(), bytes);

    fs::remove_file(&candidate).unwrap();
    fs::write(&candidate, &bytes).unwrap();
    let preview = report(
        root,
        &[
            "set-version",
            "0.2.0",
            "--manifest-path=custom.toml",
            "--dry-run",
        ],
        0,
    );
    assert_eq!(preview["result"]["written"], false);
    let written = report(
        root,
        &["set-version", "0.2.0", "--manifest-path=custom.toml"],
        0,
    );
    assert_eq!(written["result"]["written"], true);
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert!(
        fs::read_to_string(&candidate)
            .unwrap()
            .contains("version = \"0.2.0\"")
    );
}

#[test]
fn reports_every_missing_manifest_root_and_explains_edition_only_manifests() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let path = root.join("Qlirgo.toml");
    fs::write(&path, "schema-version=2\n[qrate]\nname='local'\nversion='0.1.0'\nedition='2026'\n[source]\nroot='src'\n").unwrap();
    let report_missing = report(root, &["check"], 1);
    let diagnostic = &report_missing["diagnostics"][0];
    assert_eq!(diagnostic["id"], "invalid_manifest");
    assert_eq!(diagnostic["primary"], Value::Null);
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("[tests], [docs]")
    );
    assert!(
        diagnostic["suggestion"]
            .as_str()
            .unwrap()
            .contains("[tests]\nroot = \"tests\"")
    );
    assert!(
        !diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("TOML parse error")
    );

    fs::write(&path, "schema-version=2\n[qrate]\nedition='2026'\n").unwrap();
    for command in ["check", "init"] {
        let result = report(root, &[command], 1);
        let diagnostic = &result["diagnostics"][0];
        assert_eq!(diagnostic["id"], "edition_only_manifest");
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("[qrate].name, [qrate].version")
        );
        assert!(
            diagnostic["suggestion"]
                .as_str()
                .unwrap()
                .contains("[source]")
        );
        assert!(!root.join("src").exists());
    }
}

#[test]
fn init_counts_one_qli_source_in_the_singular() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(home.path().join("src")).unwrap();
    fs::write(
        home.path().join("src/lib.qli"),
        b"fn f(b: Bit) -> Bit { b }\n",
    )
    .unwrap();
    let response = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(home.path())
        .args(["init", "--name=sample"])
        .output()
        .unwrap();
    assert!(response.status.success());
    let text = String::from_utf8(response.stdout).unwrap();
    assert!(text.contains("(1 QLI source)"), "{text}");
}

#[test]
fn passing_lint_summaries_include_the_warning_count() {
    let home = tempfile::tempdir().unwrap();
    report(home.path(), &["init", "--name=sample"], 0);
    let source = home.path().join("src/lib.qli");
    for (text, expected) in [
        ("use std::gate::s;\nfn keep(b: Bit) -> Bit { b }\n", true),
        ("fn keep(b: Bit) -> Bit { b }\n", false),
    ] {
        fs::write(&source, text).unwrap();
        for (binary, argument) in [
            (env!("CARGO_BIN_EXE_qlirgo"), "lint"),
            (env!("CARGO_BIN_EXE_qlilint"), "src"),
        ] {
            let output = Command::new(binary)
                .current_dir(home.path())
                .arg(argument)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let summary = String::from_utf8(output.stdout).unwrap();
            assert_eq!(summary.contains("Warnings: 1"), expected, "{summary}");
        }
    }
}

#[cfg(unix)]
fn isolated_doctor() -> (tempfile::TempDir, std::path::PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let isolated = home.path().join("qlirgo");
    // Keep the writable executable descriptor out of the parallel test process.
    let copy = Command::new("/bin/cp")
        .arg(env!("CARGO_BIN_EXE_qlirgo"))
        .arg(&isolated)
        .status()
        .unwrap();
    assert!(copy.success(), "{copy}");
    (home, isolated)
}

#[cfg(unix)]
#[test]
fn doctor_advice_names_installation_without_command_specific_overrides() {
    let (home, isolated) = isolated_doctor();
    let output = Command::new(&isolated)
        .current_dir(home.path())
        .env_remove("PATH")
        .env_remove("QLEISLI_KERNEL")
        .args(["doctor", "--format=json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    for (check, diagnostic) in response["result"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .zip(response["diagnostics"].as_array().unwrap())
        .take(3)
    {
        assert_eq!(check["status"], "missing");
        assert!(!diagnostic["message"].as_str().unwrap().contains("--"));
        assert!(
            diagnostic["suggestion"]
                .as_str()
                .unwrap()
                .contains("same qlirgo release")
        );
    }
}

#[test]
fn doctor_checks_the_installed_bundle_and_reports_an_unset_checker() {
    let home = tempfile::tempdir().unwrap();
    let ready = report(home.path(), &["doctor"], 0);
    assert_eq!(ready["result"]["checks"].as_array().unwrap().len(), 4);
    assert!(
        ready["result"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|check| check["status"] == "ready")
    );
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(home.path())
        .env_remove("QLEISLI_KERNEL")
        .args(["doctor", "--format=json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let missing: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(missing["result"]["checks"][3]["status"], "missing");
    assert!(
        missing["diagnostics"][0]["suggestion"]
            .as_str()
            .unwrap()
            .contains("QLEISLI_KERNEL")
    );
}

#[cfg(unix)]
#[test]
fn doctor_distinguishes_incompatible_version_json_from_a_failed_probe() {
    use std::os::unix::fs::PermissionsExt;

    let (home, isolated) = isolated_doctor();
    let formatter = home.path().join("qlifmt");
    let run = |body: &str| {
        fs::write(&formatter, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&formatter, fs::Permissions::from_mode(0o755)).unwrap();
        let output = Command::new(&isolated)
            .current_dir(home.path())
            .env_remove("QLEISLI_KERNEL")
            .env_remove("PATH")
            .args(["doctor", "--format=json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let report = run(concat!(
        "printf '%s\\n' '{\"format\":\"qlifmt.result\",\"version\":1,\"command\":\"version\",",
        "\"outcome\":\"ok\",\"diagnostics\":[],\"result\":{\"tool\":{\"name\":\"qlifmt\",",
        "\"version\":\"0.4.0\",\"executable_sha256\":\"digest\",\"qleisli_version\":\"0.4.0\",",
        "\"profile\":\"finite-v0\",\"edition\":\"2026\"}}}'",
    ));
    assert_eq!(report["result"]["checks"][1]["status"], "incompatible");
    assert!(report["result"]["checks"][1]["tool"].is_null());
    assert!(
        report["diagnostics"][1]["message"]
            .as_str()
            .unwrap()
            .contains("0.4.0")
    );

    let failed = run("exit 1");
    assert_eq!(failed["result"]["checks"][1]["status"], "failed");
    let invalid = run("printf '%s\\n' 'not json'");
    assert_eq!(invalid["result"]["checks"][1]["status"], "failed");
}

#[test]
fn build_addresses_include_native_observations_and_reuse_exact_records() {
    use sha2::{Digest, Sha256};

    let Some(checker) = std::env::var_os("QLEISLI_KERNEL").filter(|path| !path.is_empty()) else {
        return;
    };

    let home = tempfile::tempdir().unwrap();
    report(home.path(), &["new", "demo"], 0);
    let root = home.path().join("demo");
    let original = fs::canonicalize(checker).unwrap();
    let copy = home.path().canonicalize().unwrap().join("checker-copy");
    fs::copy(&original, &copy).unwrap();
    let build = |checker: &Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(&root)
            .env("QLEISLI_KERNEL", checker)
            .args(["build", "--format=json"])
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{value}");
        let result = &value["result"];
        assert!(
            result["native_decisions"]["checker_paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|path| path == checker.to_str().unwrap()),
            "{result}"
        );
        let artifact = root.join(result["artifact_path"].as_str().unwrap());
        let record = fs::read(artifact.join("build-record.json")).unwrap();
        assert_eq!(
            artifact.file_name().unwrap().to_str().unwrap(),
            format!("{:x}", Sha256::digest(&record))
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&record).unwrap()["native_decisions"],
            result["native_decisions"]
        );
        (result.clone(), artifact, record)
    };
    let first = build(&original);
    let moved = build(&copy);
    assert_eq!(first.0["input_id"], moved.0["input_id"]);
    assert_ne!(first.1, moved.1);
    assert_eq!(
        fs::read(first.1.join("build-record.json")).unwrap(),
        first.2
    );
    assert_eq!(first, build(&original));
}

#[test]
fn manifest_aliases_follow_file_identity_before_conventional_pair_selection() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    report(root, &["init", "--name=sample"], 0);
    let manifest = root.join("Qlirgo.toml");
    let bytes = fs::read(&manifest).unwrap();
    let variant = root.join("qlirgo.toml");
    if !variant.exists() {
        fs::write(&variant, &bytes).unwrap();
        assert_eq!(
            report(root, &["metadata", "--manifest-path=qlirgo.toml"], 0)["result"]["manifest"],
            "qlirgo.toml"
        );
        fs::remove_file(&variant).unwrap();
        // Exercise the same object comparison on case-sensitive file systems.
        fs::hard_link(&manifest, &variant).unwrap();
    }
    let legacy = root.join("Qargo.toml");
    fs::write(&legacy, &bytes).unwrap();
    let alias = "--manifest-path=qlirgo.toml";
    let plain = report(root, &["check"], 0);
    let explicit = report(root, &["check", alias], 0);
    assert_eq!(plain["result"]["input_id"], explicit["result"]["input_id"]);
    report(root, &["build", alias], 0);
    assert_eq!(
        report(root, &["set-version", "0.2.0", alias], 1)["diagnostics"][0]["id"],
        "manifest_write_conflict"
    );
    assert_eq!(fs::read(&manifest).unwrap(), bytes);
    assert_eq!(fs::read(&legacy).unwrap(), bytes);
}

#[test]
fn schema_selection_precedes_checks_specific_to_schema_two() {
    let home = tempfile::tempdir().unwrap();
    for body in [
        "[qrate]\nname='a'\nversion='0.1.0'\nedition='2026'\n[source]\nroot='src'\n",
        "[dependencies]\n",
        "[unknown]\n[source]\n[tests]\n[docs]\n",
    ] {
        fs::write(
            home.path().join("Qlirgo.toml"),
            format!("schema-version = 3\n{body}"),
        )
        .unwrap();
        let error = &report(home.path(), &["metadata"], 1)["diagnostics"][0];
        assert_eq!(error["id"], "unsupported_manifest_version");
        assert!(
            error["suggestion"]
                .as_str()
                .unwrap()
                .contains("schema-version = 2")
        );
    }
}

#[test]
fn published_snapshots_allow_inspection_without_nested_writes() {
    if std::env::var_os("QLEISLI_KERNEL").is_none_or(|path| path.is_empty()) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    report(root, &["init", "--name=demo"], 0);
    fs::write(
        root.join("src/lib.qli"),
        "pub unitary fn flip(q:Q<Bit>)->Q<Bit>{x(q)}",
    )
    .unwrap();
    let build = report(root, &["build"], 0);
    let snapshot = root
        .join(build["result"]["artifact_path"].as_str().unwrap())
        .join("snapshot");
    report(&snapshot, &["check"], 0);
    report(&snapshot, &["set-version", "0.2.0", "--dry-run"], 0);
    assert_eq!(
        report(&snapshot, &["fmt", "--check"], 1)["diagnostics"][0]["id"],
        "formatting_required"
    );
    for args in [
        &["doc"][..],
        &["build"],
        &["fmt"],
        &["fmt", "src"],
        &["set-version", "0.2.0"],
        &["new", "nested"],
        &["init", "src"],
    ] {
        let refusal = report(&snapshot, args, 1);
        assert_eq!(
            refusal["diagnostics"][0]["id"], "read_only_artifact",
            "{args:?}: {refusal}"
        );
    }
    for (command, args) in [
        (env!("CARGO_BIN_EXE_qlifmt"), ["src", "--format=json"]),
        (env!("CARGO_BIN_EXE_qlidoc"), ["src", "--format=json"]),
    ] {
        let output = Command::new(command)
            .current_dir(&snapshot)
            .args(args)
            .output()
            .unwrap();
        let failure: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            failure["diagnostics"][0]["id"], "read_only_artifact",
            "{failure}"
        );
    }
    assert!(!snapshot.join("target").exists());
    assert_eq!(build, report(root, &["build"], 0));
    let reference = root.join("target/qlidoc/example");
    fs::create_dir_all(&reference).unwrap();
    assert_eq!(
        report(&reference, &["init"], 1)["diagnostics"][0]["id"],
        "read_only_artifact"
    );
    assert!(!reference.join("Qlirgo.toml").exists());
}

#[cfg(unix)]
#[test]
fn terminal_paths_are_escaped_in_creation_diffs_lists_and_updates() {
    let home = tempfile::tempdir().unwrap();
    let label = "\x1b]0;TITLE\x07\x1b[2J\x1b[31mFAKE\nline";
    let human = |dir: &Path, args: &[&str], status: i32| {
        let out = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(!text.contains(['\x1b', '\x07']), "{text:?}");
        assert!(
            text.contains(r"\u{1b}]0;TITLE\u{7}") && text.contains(r"FAKE\nline"),
            "{text:?}"
        );
    };
    human(home.path(), &["new", label, "--name", "demo"], 0);
    let path = home.path().join(label);
    let file = format!("{label}.qli");
    fs::write(
        path.join("src").join(&file),
        "fn f(b: Bit) -> Bit {    b }\n",
    )
    .unwrap();
    let tool = format!("--qlifmt={}", env!("CARGO_BIN_EXE_qlifmt"));
    human(&path, &["fmt", "--check", &tool], 1);
    human(
        &path,
        &[
            "fmt",
            "--check",
            "--config-option=print_misformatted_file_names=true",
            &tool,
        ],
        1,
    );
    let json = report(&path, &["fmt", "--check", &tool], 1);
    assert!(json["result"]["diff"].as_str().unwrap().contains(&file));
    human(&path, &["fmt", &tool], 0);
}

#[cfg(unix)]
#[test]
fn published_tree_aliases_follow_the_volume_case_rules() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("Target/Qlidoc/id/public");
    fs::create_dir_all(&nested).unwrap();
    let same_tree = dir.path().join("target/qlidoc/id/public").is_dir();
    let response = report(&nested, &["init", "--name=demo"], i32::from(same_tree));
    if same_tree {
        assert_eq!(response["diagnostics"][0]["id"], "read_only_artifact");
        assert!(!nested.join("Qlirgo.toml").exists());
    }
}

#[test]
fn reserved_standard_library_name_is_rejected_before_creation_and_check() {
    let home = tempfile::tempdir().unwrap();
    let check_message = |report: Value| {
        let message = report["diagnostics"][0]["message"].as_str().unwrap();
        assert!(
            message.contains("std") && message.contains("reserved"),
            "{message}"
        );
    };
    check_message(report(home.path(), &["new", "std"], 1));
    assert!(!home.path().join("std").exists());
    check_message(report(home.path(), &["init", "--name=std"], 2));
    assert!(!home.path().join("src").exists());
    report(home.path(), &["init", "--name=std_lib"], 0);
    let manifest = home.path().join("Qlirgo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("std_lib", "std"),
    )
    .unwrap();
    for cmd in ["check", "lock"] {
        check_message(report(home.path(), &[cmd], 1));
    }
    assert!(!home.path().join("Qlirgo.lock").exists());
}

#[cfg(unix)]
#[test]
fn human_diff_keeps_source_tabs_but_escapes_path_tabs_and_bidi() {
    let home = tempfile::tempdir().unwrap();
    report(home.path(), &["init", "--name=demo"], 0);
    let file = "a\t\u{202e}x\u{2066}.qli";
    fs::write(
        home.path().join("src").join(file),
        "fn f(b: Bit) -> Bit {\n\t   b\n}\n",
    )
    .unwrap();
    let tool = format!("--qlifmt={}", env!("CARGO_BIN_EXE_qlifmt"));
    for (exe, args) in [
        (env!("CARGO_BIN_EXE_qlirgo"), vec!["fmt", &tool]),
        (env!("CARGO_BIN_EXE_qlifmt"), vec!["src"]),
    ] {
        let run = |extra: &[&str]| {
            let out = Command::new(exe)
                .current_dir(home.path())
                .args(&args)
                .args(["--check", "--config-option=hard_tabs=true"])
                .args(extra)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        let text = run(&[]);
        assert!(
            text.contains("+\tb") && text.contains("-\t   b"),
            "{text:?}"
        );
        assert!(text.contains(r"a\t\u{202e}x\u{2066}.qli"), "{text:?}");
        assert!(!text.contains(['\u{202e}', '\u{2066}']));
        let json: Value = serde_json::from_str(&run(&["--format=json"])).unwrap();
        assert!(json["result"]["diff"].as_str().unwrap().contains(file));
    }
}

#[test]
fn dependency_manifest_locations_are_relative_to_the_starting_qrate() {
    let home = tempfile::tempdir().unwrap();
    for name in ["app", "kit", "lib"] {
        report(home.path(), &["new", name], 0);
    }
    for (name, dep) in [("app", "kit"), ("kit", "lib")] {
        let file = home.path().join(name).join("Qlirgo.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(
            &file,
            format!("{text}\n[dependencies]\n{dep} = {{path='../{dep}'}}\n"),
        )
        .unwrap();
    }
    let app = home.path().join("app");
    fs::write(
        home.path().join("lib/Qlirgo.toml"),
        "schema-version = 2\nbad = ]\n",
    )
    .unwrap();
    let d = &report(&app, &["check", "--trial"], 1)["diagnostics"][0];
    assert_eq!(d["primary"]["path"], "../lib/Qlirgo.toml");
    assert_eq!(d["primary"]["line"], 2);
    assert_eq!(d["primary"]["column"], 7);
    let human = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(app)
        .args(["check", "--trial"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8(human.stderr)
            .unwrap()
            .starts_with("../lib/Qlirgo.toml:2:7:")
    );
}

#[test]
fn init_reports_loose_sources_without_moving_them() {
    let home = tempfile::tempdir().unwrap();
    let main = home.path().join("main.qli");
    fs::write(&main, "unfinished").unwrap();
    fs::write(home.path().join("._main.qli"), "metadata").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(home.path())
        .args(["init", "--name=legacy"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("main.qli") && text.contains("move") && text.contains("src/"),
        "{text}"
    );
    assert!(!text.contains("Set [source].root"));
    assert!(!text.contains("._main.qli"));
    assert_eq!(fs::read_to_string(main).unwrap(), "unfinished");
    assert!(!home.path().join("src/main.qli").exists());
}
