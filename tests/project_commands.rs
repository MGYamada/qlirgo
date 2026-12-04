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
        serde_json::json!(["tests", "docs", "Qlirgo.toml"])
    );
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
