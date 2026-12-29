use super::{Path, Value, cli, fs, json, policy, qrate, review};
use qlirgo_tools::qlilint::review::repair::preview_edits;
use sha2::{Digest, Sha256};

const CONFIG: &str = "--lint-config=rules.json";
const BIT: &str = "fn sample(b: Bit) -> Bit { not not b }";

fn vectors() -> Vec<Value> {
    let bytes = include_bytes!("../fixtures/source_edit_v1/cases.json");
    assert_eq!(
        format!("{:x}", Sha256::digest(bytes)),
        "df79197cd0f45245b1431d6bc31b0ad70a65314f77b74be6e6e6e64c8e186c2c"
    );
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn qleisli_source_edit_v1_conformance() {
    let cases = vectors();
    assert_eq!(cases.len(), 16);
    for case in cases {
        let result = preview_edits(
            case["path"].as_str().unwrap(),
            case["source"].as_str().unwrap(),
            &serde_json::to_vec(&case["edits"]).unwrap(),
        );
        assert_eq!(
            result.ok().as_deref(),
            case["expected"].as_str(),
            "{}",
            case["name"]
        );
    }
}

fn preview(path: &Path) -> Value {
    let response = review(path, &[CONFIG, "--preview"], 0);
    assert_eq!(
        response["result"]["review"]["repair_plan"]["format"],
        "qlilint.repairs"
    );
    response
}

fn proposals(output: &Value) -> &[Value] {
    output["result"]["review"]["repair_plan"]["proposals"]
        .as_array()
        .unwrap()
}

fn apply(path: &Path, plan: &Value, ids: &[&str], expected: i32) -> Value {
    fs::write(path.join("app/preview.json"), plan.to_string()).unwrap();
    let mut flags = vec![CONFIG, "--apply=preview.json"];
    for id in ids {
        flags.extend(["--finding", *id]);
    }
    review(path, &flags, expected)
}

#[test]
fn supported_edits_match_the_upstream_vectors_and_recheck_the_installed_bytes() {
    for case in vectors()
        .into_iter()
        .filter(|case| case["expected"].is_string())
    {
        let home = tempfile::tempdir().unwrap();
        let path = home.path();
        let original = case["source"].as_str().unwrap();
        qrate(path, "app", original, "");
        policy(path, &["double_negation"]);
        let file = path.join("app/src/lib.qli");
        let plan = preview(path);
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        assert_eq!(proposals(&plan).len(), 1, "{plan}");
        let proposal = &proposals(&plan)[0];
        assert_eq!(proposal["edit"], case["edits"][0], "{plan}");
        let id = proposal["finding_id"].as_str().unwrap();
        let after = apply(path, &plan, &[id], 0);
        let result = &after["result"];
        assert_eq!(result["repair"]["status"], "applied");
        assert_eq!(result["repair"]["recheck"], "passed");
        assert_eq!(result["repair"]["relint"], "passed");
        assert_eq!(result["repair"]["finding_ids"], json!([id]));
        assert_eq!(result["qleisli_check"]["status"], "passed");
        assert_eq!(result["review"]["findings"], json!([]));
        assert_ne!(result["input_id"], plan["result"]["input_id"]);
        assert_eq!(result["input_id"], result["repair"]["candidate_input_id"]);
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            case["expected"].as_str().unwrap()
        );
        assert!(!path.join("app/Qlirgo.lock").exists());
    }
}
#[test]
fn edit_objects_require_unique_fields_and_portable_relative_paths() {
    let case = vectors().remove(0);
    let source = case["source"].as_str().unwrap();
    let edits = &case["edits"];
    let duplicate = edits
        .to_string()
        .replace("\"start\":", "\"start\":0,\"start\":");
    assert!(preview_edits("src/lib.qli", source, duplicate.as_bytes()).is_err());
    for path in [
        "/src/lib.qli",
        "C:lib.qli",
        "X:/src/lib.qli",
        "src\\lib.qli",
        "src//lib.qli",
        "./src/lib.qli",
        "src/../lib.qli",
        "lib.txt",
        "src/\0.qli",
    ] {
        let mut edited = edits.clone();
        edited[0]["path"] = json!(path);
        assert!(preview_edits(path, source, edited.to_string().as_bytes()).is_err());
    }
    for bad in [
        json!([]),
        json!([[
            "qleisli.source-edit",
            1,
            "src/lib.qli",
            edits[0]["source_sha256"],
            0,
            17,
            "",
            "machine_applicable"
        ]]),
    ] {
        assert!(preview_edits("src/lib.qli", source, bad.to_string().as_bytes()).is_err());
    }
}

#[test]
fn reject_tampering_changed_inputs_and_stale_policy_before_writing() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let original = format!("use std::gate::z;\n{BIT}");
    let file = path.join("app/src/lib.qli");
    qrate(path, "app", &original, "");
    policy(path, &["double_negation"]);
    let plan = preview(path);
    let entries = proposals(&plan);
    assert_eq!(entries.len(), 2, "{plan}");
    let ids = entries
        .iter()
        .map(|p| p["finding_id"].as_str().unwrap())
        .collect::<Vec<_>>();
    for (field, bad) in [
        ("start", json!(0)),
        ("end", json!(99999)),
        ("replacement", json!("0")),
        ("applicability", json!("review_only")),
        ("source_sha256", json!("stale")),
        ("path", json!("../other.qli")),
        ("unknown", json!(true)),
    ] {
        let mut tampered = plan.clone();
        tampered["result"]["review"]["repair_plan"]["proposals"][1]["edit"][field] = bad;
        let refused = apply(path, &tampered, &ids, 1);
        assert!(
            matches!(
                refused["diagnostics"][0]["id"].as_str(),
                Some("invalid_lint_repair" | "stale_lint_repair")
            ),
            "{refused}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
    }
    // A valid outer digest does not grant authority to choose new bytes.
    let mut edited = plan.clone();
    edited["result"]["review"]["repair_plan"]["proposals"][1]["edit"]["replacement"] = json!("0");
    let mut envelope = serde_json::from_value(edited).unwrap();
    qlirgo_tools::qlilint::review::baseline::Baseline::bind_report(&mut envelope).unwrap();
    let forged = apply(path, &serde_json::to_value(envelope).unwrap(), &ids, 1);
    assert_eq!(forged["diagnostics"][0]["id"], "stale_lint_repair");
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    let later = format!("// inserted\n{original}");
    fs::write(&file, &later).unwrap();
    let stale = apply(path, &plan, &ids, 1);
    assert_eq!(stale["diagnostics"][0]["id"], "stale_lint_repair");
    assert_eq!(fs::read_to_string(&file).unwrap(), later);
    fs::write(&file, &original).unwrap();
    fs::write(path.join("app/docs/guide.md"), "edited documentation").unwrap();
    let stale = apply(path, &plan, &ids, 1);
    assert_eq!(stale["diagnostics"][0]["id"], "stale_lint_repair");
    fs::remove_file(path.join("app/docs/guide.md")).unwrap();
    policy(path, &["double_negation", "absolute_paths"]);
    assert_eq!(
        apply(path, &plan, &ids, 1)["diagnostics"][0]["id"],
        "stale_lint_repair"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    policy(path, &["double_negation"]);
    let applied = apply(path, &plan, &[ids[1], ids[0]], 0);
    assert_eq!(applied["result"]["repair"]["remaining_findings"], 0);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "\nfn sample(b: Bit) -> Bit { b }"
    );
}

#[test]
fn comments_conflicting_advice_grouped_imports_and_quantum_operations_remain_manual() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let app = "use std::gate::{z, t};\nuse std::gate::x;\nuse std::gate::s; // keep this here\n\
        pub use std::gate::sdg;\n\
        observe fn read(q: Q<Bit>) -> Bit { measure_z(h(std::gate::x(q))) }\n\
        fn sample(b: Bit) -> Bit { not /* keep this */ not b }\n\
        fn intermediary(b: Bit) -> Bit { let c = b; not not c }";
    qrate(
        path,
        "app",
        app,
        "[dependencies]\nkit = {path = \"../kit\"}",
    );
    qrate(path, "kit", BIT, "");
    policy(
        path,
        &[
            "absolute_paths",
            "double_negation",
            "x_before_x_measurement",
        ],
    );
    let plan = preview(path);
    let findings = plan["result"]["review"]["findings"].as_array().unwrap();
    for rule in [
        "unused_import",
        "absolute_paths",
        "double_negation",
        "x_before_x_measurement",
    ] {
        assert!(findings.iter().any(|f| f["rule"] == rule), "{plan}");
    }
    assert!(findings.iter().any(|f| f["owner"] == "kit"));
    assert!(
        !findings
            .iter()
            .any(|f| f["rule"] == "unused_import" && f["primary"]["line"] == 4)
    );
    assert!(
        proposals(&plan)
            .iter()
            .all(|p| p["applicability"] == "review_only" && p.get("edit").is_none()),
        "{plan}"
    );
    let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
    assert_eq!(
        apply(path, &plan, &[id], 1)["diagnostics"][0]["id"],
        "invalid_lint_repair"
    );
    assert_eq!(
        fs::read_to_string(path.join("app/src/lib.qli")).unwrap(),
        app
    );
    assert_eq!(
        fs::read_to_string(path.join("kit/src/lib.qli")).unwrap(),
        BIT
    );
}

#[test]
fn require_explicit_ids_in_one_file_and_never_change_the_other_file() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", BIT, "");
    policy(path, &["double_negation"]);
    fs::create_dir(path.join("app/src/nested")).unwrap();
    let other = path.join("app/src/nested/other.qli");
    fs::write(&other, BIT).unwrap();
    let plan = preview(path);
    let proposals = proposals(&plan);
    assert_eq!(proposals.len(), 2);
    let first = proposals[0]["finding_id"].as_str().unwrap();
    let second = proposals[1]["finding_id"].as_str().unwrap();
    for flags in [
        vec!["--preview"],
        vec!["--review", "--preview", "--preview"],
        vec!["--review", "--preview", "--baseline=preview.json"],
        vec!["--review", "--apply=preview.json"],
        vec!["--review", "--finding", first],
        vec![
            "--review",
            "--apply=preview.json",
            "--finding",
            first,
            "--finding",
            first,
        ],
        vec!["--review", "--apply=preview.json", "--finding", "bad"],
    ] {
        assert_eq!(cli(path, &flags).status.code(), Some(2));
    }
    let refused = apply(path, &plan, &[first, second], 1);
    assert_eq!(refused["diagnostics"][0]["id"], "invalid_lint_repair");
    assert_eq!(fs::read_to_string(&other).unwrap(), BIT);
    let applied = apply(path, &plan, &[second], 0);
    assert_eq!(applied["result"]["repair"]["remaining_findings"], 1);
    assert_eq!(
        fs::read_to_string(path.join("app/src/lib.qli")).unwrap(),
        BIT
    );
    assert_eq!(
        fs::read_to_string(other).unwrap(),
        BIT.replace("not not ", "")
    );
}

#[cfg(unix)]
#[test]
fn a_hard_link_or_read_only_source_cannot_be_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", BIT, "");
    policy(path, &["double_negation"]);
    let file = path.join("app/src/lib.qli");
    let plan = preview(path);
    let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
    let link = path.join("alias.qli");
    fs::hard_link(&file, &link).unwrap();
    let linked = apply(path, &plan, &[id], 1);
    assert!(
        linked["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("one hard link")
    );
    assert_eq!(fs::read_to_string(&link).unwrap(), BIT);
    fs::remove_file(link).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
    let readonly = apply(path, &plan, &[id], 1);
    assert!(
        readonly["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("writable")
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), BIT);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    apply(path, &plan, &[id], 0);
    assert_eq!(
        fs::metadata(file).unwrap().permissions().mode() & 0o777,
        0o640
    );
}
#[test]
fn an_unchanged_denial_remains_visible_after_a_selected_repair() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let source = format!("use std::gate::z;\n{BIT}");
    qrate(path, "app", &source, "");
    fs::write(
        path.join("app/rules.json"),
        json!({"version":1, "settings":[
            {"kind":"rule", "id":"unused_import","level":"deny"},
            {"kind":"rule", "id":"double_negation","level":"warn"}
        ]})
        .to_string(),
    )
    .unwrap();
    let plan = review(path, &[CONFIG, "--preview"], 1);
    let id = proposals(&plan)[1]["finding_id"].as_str().unwrap();
    let applied = apply(path, &plan, &[id], 1);
    assert_eq!(applied["diagnostics"][0]["id"], "unused_import");
    assert_eq!(applied["result"]["repair"]["status"], "applied");
    assert_eq!(applied["result"]["repair"]["relint"], "failed");
    assert_eq!(
        fs::read_to_string(path.join("app/src/lib.qli")).unwrap(),
        source.replace("not not ", "")
    );
}

#[test]
fn preview_is_read_only_and_a_dependency_change_invalidates_a_root_repair() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(
        path,
        "app",
        BIT,
        "[dependencies]\nkit = {path = \"../kit\"}",
    );
    qrate(path, "kit", "fn plain(b: Bit) -> Bit { b }", "");
    policy(path, &["double_negation"]);
    let root = path.join("app");
    let captured = || qlirgo_tools::snapshot::collect_tree(&root, None).unwrap();
    let original = captured();
    let plan = preview(path);
    let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
    let terminal = cli(path, &[CONFIG, "--review", "--preview"]);
    let text = String::from_utf8(terminal.stdout).unwrap();
    assert!(
        text.contains(id) && text.contains("Preview") && text.contains("not not b"),
        "{text}"
    );
    assert_eq!(captured(), original);
    fs::write(
        path.join("kit/src/lib.qli"),
        "fn plain(b: Bit) -> Bit { not b }",
    )
    .unwrap();
    let refused = apply(path, &plan, &[id], 1);
    assert_eq!(refused["diagnostics"][0]["id"], "stale_lint_repair");
    assert_eq!(fs::read_to_string(root.join("src/lib.qli")).unwrap(), BIT);
}
#[test]
fn a_selected_import_can_share_a_line_with_an_unselected_warning() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let source = "use std::gate::z; use std::gate::s; fn pass(b: Bit) -> Bit { b }";
    qrate(path, "app", source, "");
    policy(path, &["double_negation"]);
    let plan = preview(path);
    let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
    let after = apply(path, &plan, &[id], 0);
    assert_eq!(after["result"]["repair"]["remaining_findings"], 1);
    assert_eq!(after["diagnostics"][0]["primary"]["start"], 1);
    fs::write(path.join("app/after.json"), after.to_string()).unwrap();
    let compared = review(
        path,
        &[CONFIG, "--baseline=after.json", "--deny-new-warnings"],
        0,
    );
    assert_eq!(compared["result"]["review"]["comparison"]["existing"], 1);
    assert_eq!(
        fs::read_to_string(path.join("app/src/lib.qli")).unwrap(),
        &source[17..]
    );
}
#[test]
fn disjoint_repairs_relocate_a_surviving_import_and_call_independently() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let source = "use std::gate::z; use std::gate::x; use std::gate::s; unitary fn flip(q: Q<Bit>) -> Q<Bit> { std::gate::x(q) }";
    qrate(path, "app", source, "");
    policy(path, &["absolute_paths"]);
    let plan = preview(path);
    let selected = proposals(&plan)
        .iter()
        .rev()
        .filter(|p| p["applicability"] == "machine_applicable")
        .map(|p| p["finding_id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(selected.len(), 2, "{plan}");
    let after = apply(path, &plan, &selected, 0);
    let sites = |report: &Value| {
        let call = report["result"]["review"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["rule"] == "absolute_paths")
            .unwrap();
        let offset = |role: &str| {
            call["related"]
                .as_array()
                .unwrap()
                .iter()
                .find(|site| site["role"] == role)
                .unwrap()["location"]["start"]
                .as_u64()
                .unwrap()
        };
        (
            offset("import"),
            call["primary"]["start"].as_u64().unwrap(),
            offset("declaration"),
        )
    };
    let (import, call, declaration) = sites(&plan);
    assert_eq!(sites(&after), (import - 17, call - 34, declaration));
}

#[test]
fn unrelated_denials_can_be_repaired_one_file_at_a_time() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", BIT, "");
    fs::write(path.join("app/src/second.qli"), BIT).unwrap();
    fs::write(
        path.join("app/rules.json"),
        r#"{"version":1,"settings":[{"kind":"rule","id":"double_negation","level":"deny"}]}"#,
    )
    .unwrap();
    for remaining in [1, 0] {
        let plan = review(path, &[CONFIG, "--preview"], 1);
        let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
        let applied = apply(path, &plan, &[id], remaining);
        assert_eq!(applied["result"]["repair"]["status"], "applied");
        assert_eq!(applied["result"]["repair"]["remaining_findings"], remaining);
    }
}

#[test]
fn removing_an_import_can_also_resolve_its_merge_advice() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(
        path,
        "app",
        "use std::gate::s;\nuse std::gate::t;\nunitary fn f(q: Q<Bit>) -> Q<Bit> { t(q) }",
        "",
    );
    policy(path, &["merge_adjacent_imports"]);
    let plan = preview(path);
    assert_eq!(proposals(&plan).len(), 2);
    let id = proposals(&plan)
        .iter()
        .find(|p| p["applicability"] == "machine_applicable")
        .unwrap()["finding_id"]
        .as_str()
        .unwrap();
    let result = apply(path, &plan, &[id], 0);
    assert_eq!(result["result"]["repair"]["remaining_findings"], 0);
}

#[test]
fn import_repair_distinguishes_module_docs_and_detached_headers_from_attached_comments() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", "", "");
    policy(path, &[]);
    for (before, after, manual) in [
        ("", "", false),
        ("//! Module.\n", "", false),
        ("//! Module.\n\n", "", false),
        ("// License.\r\n\r\n", "", false),
        ("// Keep.\n", "", true),
        ("", " // Keep.", true),
        ("/* Keep. */ ", "", true),
    ] {
        let source = format!(
            "{before}use std::gate::s;{after}\npub unitary fn f(q: Q<Bit>) -> Q<Bit> {{ q }}\n"
        );
        fs::write(path.join("app/src/lib.qli"), &source).unwrap();
        let plan = preview(path);
        let proposal = &proposals(&plan)[0];
        assert_eq!(
            proposal["applicability"] == "review_only",
            manual,
            "{source} {proposal}"
        );
        if manual {
            assert!(proposal["reason"].as_str().unwrap().contains("comment"));
        }
    }
}

#[test]
fn preview_errors_identify_the_file_or_unknown_finding() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", BIT, "");
    policy(path, &["double_negation"]);
    let unknown = format!("sha256:{}", "0".repeat(64));
    let missing = review(
        path,
        &[CONFIG, "--apply=absent.json", "--finding", &unknown],
        1,
    );
    let message = missing["diagnostics"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("absent.json") && message.contains("No such file"),
        "{message}"
    );
    let plan = preview(path);
    let result = apply(path, &plan, &[&unknown], 1);
    assert!(
        result["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("not in this preview")
    );
    assert_eq!(
        fs::read_to_string(path.join("app/src/lib.qli")).unwrap(),
        BIT
    );
}

#[cfg(target_os = "macos")]
#[test]
fn replacement_preserves_a_different_source_group() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", BIT, "");
    policy(path, &["double_negation"]);
    let file = path.join("app/src/lib.qli");
    let original = fs::metadata(&file).unwrap().gid();
    let group = rustix::process::getgroups()
        .unwrap()
        .into_iter()
        .map(|g| g.as_raw())
        .find(|&g| g != original);
    let Some(group) = group else { return };
    chown(&file, None, Some(group)).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let plan = preview(path);
    let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
    apply(path, &plan, &[id], 0);
    let metadata = fs::metadata(&file).unwrap();
    assert_eq!(metadata.gid(), group);
    assert_eq!(metadata.mode() & 0o777, 0o640);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn first_interrupt_during_a_staged_repair_cleans_up_without_installing() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", BIT, "");
    policy(path, &["double_negation"]);
    let app = path.join("app");
    // Give the parent time to observe the stage while the graph is recaptured.
    for i in 0..4 {
        fs::write(app.join(format!("docs/{i}")), vec![0; 1 << 20]).unwrap();
    }
    let plan = preview(path);
    let id = proposals(&plan)[0]["finding_id"].as_str().unwrap();
    fs::write(app.join("preview.json"), plan.to_string()).unwrap();
    let stage = || {
        fs::read_dir(&app).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".qlirgo-stage-")
        })
    };
    for signal in [Signal::INT, Signal::TERM] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .current_dir(&app)
            .args([
                "lint",
                "--review",
                CONFIG,
                "--apply=preview.json",
                "--finding",
                id,
                "--format=json",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !stage() {
            assert!(
                child.try_wait().unwrap().is_none(),
                "repair finished before interruption"
            );
            if start.elapsed() > Duration::from_secs(90) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("missing repair stage");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        kill_process(Pid::from_child(&child), signal).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8(output.stdout)
                .unwrap()
                .contains("interrupted")
        );
        assert!(!stage());
        assert_eq!(fs::read_to_string(app.join("src/lib.qli")).unwrap(), BIT);
    }
}
