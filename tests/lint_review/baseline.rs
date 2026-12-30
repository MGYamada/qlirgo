use super::{Value, cli, fs, json, policy, qrate, review};
use std::path::Path;

const OLD: &str = "fn sample(b: Bit) -> Bit { not not b }";
const CONFIG: &str = "--lint-config=rules.json";
const BASELINE: &str = "--baseline=baseline.json";
const GATE: &str = "--deny-new-warnings";

fn save(path: &Path, expected: i32) -> Value {
    let report = review(path, &[CONFIG], expected);
    fs::write(path.join("app/baseline.json"), report.to_string()).unwrap();
    report
}

#[test]
fn every_selected_source_manifest_binds_the_scope_without_dependency_source_bytes() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(
        path,
        "app",
        OLD,
        "[dependencies]\nkit = {path = \"../kit\"}",
    );
    qrate(path, "kit", "", "");
    policy(path, &["double_negation"]);
    let source = path.join("kit/src/nested/helper.qli");
    fs::create_dir(source.parent().unwrap()).unwrap();
    fs::write(&source, "fn sample(b: Bit) -> Bit { b }").unwrap();
    let config = "schema-version = 2\n[qrate]\nedition = \"2026\"\n";
    let manifests = [
        path.join("app/src/Qlirgo.toml"),
        path.join("kit/src/nested/Qlirgo.toml"),
    ];
    for file in &manifests {
        fs::write(file, config).unwrap();
    }
    let saved = save(path, 0);
    let flags = [CONFIG, BASELINE, GATE];
    let incompatible = || {
        let changed = review(path, &flags, 1);
        let record = &changed["result"]["review"];
        assert_eq!(record["comparison"]["status"], "incompatible_scope");
        assert_eq!(record["findings"][0]["comparison"]["status"], "uncompared");
        assert_eq!(changed["diagnostics"], saved["diagnostics"]);
    };
    for file in &manifests {
        fs::write(file, format!("{config}# changed\n")).unwrap();
        incompatible();
        fs::write(file, config).unwrap();
        let legacy = file.with_file_name("Qargo.toml");
        fs::rename(file, &legacy).unwrap();
        incompatible();
        fs::rename(legacy, file).unwrap();
    }
    fs::write(source, "fn sample(b: Bit) -> Bit { not b }").unwrap();
    let compatible = review(path, &flags, 0);
    let summary = &compatible["result"]["review"]["comparison"];
    assert_eq!(summary["status"], "compared");
    assert_eq!(summary["existing"], 1);
}

#[test]
fn the_root_can_share_a_prefix_with_its_dependency_source_directory() {
    let home = tempfile::tempdir().unwrap();
    qrate(home.path(), "kit", OLD, "");
    let kit = home.path().join("kit");
    let shared = kit.join("shared");
    fs::create_dir(&shared).unwrap();
    fs::rename(kit.join("src"), shared.join("code")).unwrap();
    let manifest = kit.join("Qlirgo.toml");
    let contents = fs::read_to_string(&manifest).unwrap();
    fs::write(manifest, contents.replace("\"src\"", "\"shared/code\"")).unwrap();
    qrate(
        &shared,
        "app",
        "",
        "[dependencies]\nkit = { path = \"../..\" }",
    );
    policy(&shared, &["double_negation"]);
    let saved = save(&shared, 0);
    let record = &saved["result"]["review"];
    assert_eq!(
        record["findings"][0]["primary"]["path"],
        "shared/code/lib.qli"
    );
    assert_eq!(record["diagnostic_paths"]["kit"]["lib"], "../code/lib.qli");
    let compared = review(&shared, &[CONFIG, BASELINE, GATE], 0);
    assert_eq!(compared["result"]["review"]["comparison"]["existing"], 1);
}

#[test]
fn line_moves_are_existing_but_a_new_instance_and_another_qrate_are_new() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(
        path,
        "app",
        OLD,
        "[dependencies]\nkit = { path = \"../kit\" }",
    );
    qrate(path, "kit", "fn sample(b: Bit) -> Bit { b }", "");
    policy(path, &["double_negation"]);
    let saved = save(path, 0);
    let record = &saved["result"]["review"];
    assert_eq!(record["baseline"]["format"], "qlilint.baseline");
    assert_eq!(record["baseline"]["version"], 1);
    let id = &record["findings"][0]["finding_id"];
    let flags = [CONFIG, BASELINE, GATE];
    let same = review(path, &flags, 0);
    assert_eq!(same["result"]["review"]["comparison"]["existing"], 1);
    let changed = format!("// 新しい行\r\n{OLD}\r\nfn extra(b: Bit) -> Bit {{ not not b }}");
    fs::write(path.join("app/src/lib.qli"), &changed).unwrap();
    let output = review(path, &flags, 1);
    let current = &output["result"]["review"];
    assert_eq!(current["comparison"]["status"], "compared");
    assert_eq!(current["comparison"]["baseline_id"], record["baseline_id"]);
    assert_eq!(current["comparison"]["existing"], 1);
    assert_eq!(current["comparison"]["new"], 1);
    assert_eq!(current["comparison"]["minimum_new"], 1);
    assert_eq!(current["comparison"]["ambiguous"], 0);
    assert_eq!(
        current["findings"][0]["comparison"]["previous_finding_id"],
        *id
    );
    assert_ne!(current["findings"][0]["finding_id"], *id);
    assert_eq!(current["findings"][0]["primary"]["line"], 2);
    assert_eq!(current["findings"][1]["comparison"]["status"], "new");
    assert_eq!(current["findings"][1]["enclosing"], "extra");
    assert_eq!(output["diagnostics"].as_array().unwrap().len(), 2);
    fs::write(
        path.join("app/src/lib.qli"),
        "fn sample(b: Bit) -> Bit { b }",
    )
    .unwrap();
    fs::write(path.join("kit/src/lib.qli"), OLD).unwrap();
    let moved = review(path, &[CONFIG, "--baseline", "baseline.json"], 0);
    let record = &moved["result"]["review"];
    assert_eq!(record["comparison"]["new"], 1);
    assert_eq!(record["comparison"]["unmatched_previous"], 1);
    assert_eq!(record["findings"][0]["owner"], "kit");
    assert_eq!(record["findings"][0]["comparison"]["status"], "new");
    let human = cli(path, &["--review", CONFIG, BASELINE, GATE]);
    assert_eq!(human.status.code(), Some(1));
    let stdout = String::from_utf8(human.stdout).unwrap();
    for fragment in [
        "1 new, 0 existing",
        "Baseline  new",
        record["findings"][0]["finding_id"].as_str().unwrap(),
    ] {
        assert!(stdout.contains(fragment), "{stdout}");
    }
    assert_eq!(
        fs::read_to_string(path.join("app/baseline.json")).unwrap(),
        saved.to_string()
    );
}

#[test]
fn matching_never_spends_an_occurrence_twice_or_hides_ambiguous_duplicates() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let single = "fn sample(b: Bit) -> Bit {\n    not not b\n}";
    qrate(path, "app", single, "");
    policy(path, &["double_negation"]);
    save(path, 0);
    let changed = "fn sample(b: Bit) -> Bit {\n    if b {\n        not not b\n    } else {\n        not not b\n    }\n}";
    fs::write(path.join("app/src/lib.qli"), changed).unwrap();
    let report = review(path, &[CONFIG, BASELINE, GATE], 1);
    let record = &report["result"]["review"];
    assert_eq!(record["comparison"]["ambiguous"], 2, "{report}");
    assert_eq!(record["comparison"]["minimum_new"], 1);
    assert_eq!(record["comparison"]["existing"], 0);
    assert!(
        record["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["comparison"]["status"] == "ambiguous")
    );
    save(path, 0);
    fs::write(path.join("app/src/lib.qli"), format!("\n\n{changed}")).unwrap();
    let shifted = review(path, &[CONFIG, BASELINE, GATE], 0);
    assert_eq!(shifted["result"]["review"]["comparison"]["existing"], 2);
}

#[test]
fn policy_and_scope_changes_are_visible_and_malformed_reports_cannot_suppress_findings() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", OLD, "");
    policy(path, &["double_negation"]);
    let saved = save(path, 0);
    let flags = [CONFIG, BASELINE];
    policy(path, &["double_negation", "absolute_paths"]);
    let changed = review(path, &flags, 1);
    assert_eq!(
        changed["result"]["review"]["comparison"]["status"],
        "policy_changed"
    );
    assert_eq!(
        changed["result"]["review"]["findings"][0]["comparison"]["status"],
        "uncompared"
    );
    policy(path, &["double_negation"]);
    let manifest = path.join("app/Qlirgo.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, original.replace("0.1.0", "0.1.1")).unwrap();
    let changed = review(path, &flags, 1);
    assert_eq!(
        changed["result"]["review"]["comparison"]["status"],
        "incompatible_scope"
    );
    fs::write(&manifest, original).unwrap();
    let mut unsupported = saved.clone();
    unsupported["result"]["review"]["baseline"]["version"] = json!(2);
    let mut tampered = saved.clone();
    tampered["result"]["review"]["baseline"]["entries"][0]["anchor"] = json!("tampered");
    let mut lost = saved.clone();
    lost["result"]["review"]["findings"] = json!([]);
    let mut wrong_checker = saved.clone();
    wrong_checker["result"]["graph"]["checker_sha256"] = json!("sha256:other");
    let mut edited_range = saved.clone();
    edited_range["result"]["review"]["findings"][0]["primary"]["start"] = json!(0);
    let mut missing = saved.clone();
    missing.as_object_mut().unwrap().remove("diagnostics");
    let mut bad_result = saved.clone();
    bad_result["result"] = json!("no review");
    let mut failed = saved.clone();
    failed["result"]["qleisli_check"] = json!({"status":"failed","reason":"compiler_error"});
    let mut wrong_root = saved.clone();
    wrong_root["result"]["graph"]["root"] = json!("elsewhere");
    let mut inconsistent = saved.clone();
    inconsistent["diagnostics"][0]["primary"]["start"] = json!(0);
    let mut wrong_instance = saved.clone();
    wrong_instance["result"]["graph"]["instances"]["app"]["instance_id"] = json!("unrelated");
    let rebound = |value: Value| {
        let mut envelope = serde_json::from_value(value).unwrap();
        qlirgo_tools::qlilint::review::baseline::Baseline::bind_report(&mut envelope).unwrap();
        serde_json::to_string(&envelope).unwrap()
    };
    for invalid in [
        "{}".to_owned(),
        unsupported.to_string(),
        tampered.to_string(),
        lost.to_string(),
        wrong_checker.to_string(),
        edited_range.to_string(),
        missing.to_string(),
        bad_result.to_string(),
        failed.to_string(),
        rebound(failed),
        rebound(wrong_root),
        rebound(inconsistent),
        rebound(wrong_instance),
        saved
            .to_string()
            .replace("\"entries\":", "\"entries\":[],\"entries\":"),
    ] {
        fs::write(path.join("app/baseline.json"), invalid).unwrap();
        let rejected = review(path, &flags, 1);
        assert_eq!(rejected["diagnostics"][0]["id"], "invalid_lint_baseline");
        assert!(rejected["result"].is_null());
    }
    for args in [
        vec![BASELINE],
        vec!["--review", BASELINE, BASELINE],
        vec!["--review", GATE],
        vec!["--review", BASELINE, GATE, "--deny-warnings"],
    ] {
        assert_eq!(cli(path, &args).status.code(), Some(2));
    }
}

#[cfg(unix)]
#[test]
fn tool_records_use_their_own_bound_and_refuse_a_leaf_symlink() {
    use qlirgo_tools::snapshot::{FILE_BYTES, TOTAL_BYTES, read_record, read_regular};
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("record.json");
    let file = fs::File::create(&path).unwrap();
    file.set_len(FILE_BYTES + 1).unwrap();
    assert!(read_regular(&path).is_err());
    assert_eq!(read_record(&path).unwrap().len(), FILE_BYTES as usize + 1);
    let link = home.path().join("link");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(read_record(&link).is_err());
    file.set_len(TOTAL_BYTES as u64 + 1).unwrap();
    assert!(read_record(&path).is_err());
}

#[test]
fn an_existing_explicit_denial_keeps_its_failure() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", OLD, "");
    fs::write(
        path.join("app/rules.json"),
        r#"{"version":1,"settings":[{"kind":"rule","id":"double_negation","level":"deny"}]}"#,
    )
    .unwrap();
    save(path, 1);
    let denied = review(path, &[CONFIG, BASELINE, GATE], 1);
    assert_eq!(denied["result"]["review"]["comparison"]["existing"], 1);
    assert_eq!(denied["diagnostics"][0]["severity"], "error");
}
#[test]
fn the_same_spelling_in_a_branch_with_different_semantics_is_new() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let source = |then: &str, otherwise: &str| {
        format!(
            "fn sample(a: Bit, b: Bit) -> Bit {{ if a {{\n {then}\n }} else {{\n {otherwise}\n }} }}"
        )
    };
    qrate(path, "app", &source("a", "b"), "");
    policy(path, &["if_known_bit_branch"]);
    let original = save(path, 0);
    fs::write(path.join("app/src/lib.qli"), source("b", "a")).unwrap();
    let changed = review(path, &[CONFIG, BASELINE, GATE], 1);
    assert_ne!(
        original["diagnostics"][0]["message"],
        changed["diagnostics"][0]["message"]
    );
    let comparison = &changed["result"]["review"]["comparison"];
    assert_eq!(comparison["existing"], 0);
    assert_eq!(comparison["new"], 1);
    assert_eq!(comparison["unmatched_previous"], 1);
}

#[test]
fn an_empty_graph_can_compare_its_explicit_no_sources_record() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", "", "");
    policy(path, &["double_negation"]);
    save(path, 0);
    let same = review(path, &[CONFIG, BASELINE, GATE], 0);
    assert_eq!(same["result"]["review"]["comparison"]["status"], "compared");
    assert_eq!(same["result"]["qleisli_check"]["reason"], "no_sources");
}

#[test]
fn layout_changes_keep_an_occurrence_but_the_opposite_branch_does_not() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", "fn sample(b: Bit) -> Bit { not  not b }", "");
    policy(path, &["double_negation"]);
    save(path, 0);
    let file = path.join("app/src/lib.qli");
    fs::write(
        &file,
        "pub fn sample(b: Bit) -> Bit {\r\n\r\n    not not b\r\n}\r\n",
    )
    .unwrap();
    let shifted = review(path, &[CONFIG, BASELINE, GATE], 0);
    assert_eq!(shifted["result"]["review"]["comparison"]["existing"], 1);

    let branch = |before, after| {
        format!(
            "fn sample(a: Bit, b: Bit) -> Bit {{\n    if a {{\n        {before}\n    }} else {{\n        {after}\n    }}\n}}"
        )
    };
    fs::write(&file, branch("not not b", "b")).unwrap();
    save(path, 0);
    fs::write(&file, branch("\n        not not b", "b")).unwrap();
    let same = review(path, &[CONFIG, BASELINE, GATE], 0);
    assert_eq!(same["result"]["review"]["comparison"]["existing"], 1);
    fs::write(&file, branch("b", "not not b")).unwrap();
    let moved = review(path, &[CONFIG, BASELINE, GATE], 1);
    let result = &moved["result"]["review"]["comparison"];
    assert_eq!(result["existing"], 0);
    assert_eq!(result["ambiguous"], 1);
    assert_eq!(result["unmatched_previous"], 1);
}
