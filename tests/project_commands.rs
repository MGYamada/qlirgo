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
    assert_eq!(fs::read(&path).unwrap(), original);
    drop(held);
    let external = home.path().join("external");
    fs::rename(&path, &external).unwrap();
    symlink(&external, &path).unwrap();
    report(&project, &["set-version", "1.0.0"], 1);
    assert_eq!(fs::read(&external).unwrap(), original);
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
