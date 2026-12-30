//! Black-box coverage of the managed review, including cross-qrate paths.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

#[path = "lint_review/baseline.rs"]
mod baseline;
#[path = "lint_review/repairs.rs"]
mod repairs;

fn qrate(home: &Path, name: &str, code: &str, dependencies: &str) {
    let root = home.join(name);
    for directory in ["src", "tests", "docs"] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }
    fs::write(root.join("Qlirgo.toml"), format!(
        "schema-version = 2\n[qrate]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2026\"\n\
        [source]\nroot = \"src\"\n[tests]\nroot = \"tests\"\n[docs]\nroot = \"docs\"\n{dependencies}"
    )).unwrap();
    if !code.is_empty() {
        fs::write(root.join("src/lib.qli"), code).unwrap();
    }
}

fn cli(home: &Path, flags: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(home.join("app"))
        .arg("lint")
        .args(flags)
        .output()
        .unwrap()
}

fn review(home: &Path, flags: &[&str], expected: i32) -> Value {
    let output = cli(home, &[&["--review", "--format=json"][..], flags].concat());
    let envelope: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"));
    assert_eq!(output.status.code(), Some(expected), "{envelope}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(envelope["format"], "qlirgo.result");
    assert_eq!(envelope["version"], 2);
    assert_eq!(envelope["command"], "lint-review");
    envelope
}

fn policy(home: &Path, names: &[&str]) {
    let settings = names
        .iter()
        .map(|name| json!({"kind":"rule","id":name,"level":"warn"}))
        .collect::<Vec<_>>();
    fs::write(
        home.join("app/rules.json"),
        json!({"version":1,"settings":settings}).to_string(),
    )
    .unwrap();
}

#[test]
fn review_traces_an_alias_and_public_reexport_to_the_original_ordinary_declaration() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let app = "// 雪\r\nuse @kit::lib::flip;\r\nunitary fn run(q: Q<Bit>) -> Q<Bit> { @kit::lib::flip(q) }";
    let api = "pub use @core::lib::flip;";
    let core = "pub unitary fn flip(q: Q<Bit>) -> Q<Bit> { h(q) }";
    qrate(
        path,
        "app",
        app,
        "[dependencies]\nkit = { package = \"facade\", path = \"../facade\" }",
    );
    qrate(
        path,
        "facade",
        api,
        "[dependencies]\ncore = { path = \"../core\" }",
    );
    qrate(path, "core", core, "");
    let lock = path.join("app/Qlirgo.lock");
    fs::write(&lock, b"unrelated lock").unwrap();
    policy(path, &["absolute_paths"]);
    let args = ["--lint-config=rules.json"];
    let envelope = review(path, &args, 0);
    let record = &envelope["result"]["review"];
    assert_eq!(record["format"], "qlilint.review");
    assert_eq!(record["version"], 1);
    let findings = record["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{record}");
    assert_eq!(findings[0]["rule"], "unused_import");
    let call = &findings[1];
    assert_eq!(call["rule"], "absolute_paths");
    assert_eq!(call["owner"], "app");
    assert_eq!(call["setting"]["source"], "global");
    assert_eq!(call["enclosing"], "run");
    let primary = &call["primary"];
    assert_eq!(
        &app[primary["start"].as_u64().unwrap() as usize
            ..primary["end"].as_u64().unwrap() as usize],
        "@kit::lib::flip"
    );
    assert_eq!(primary, &envelope["diagnostics"][1]["primary"]);
    let related = call["related"].as_array().unwrap();
    let sites = related
        .iter()
        .map(|site| (&site["owner"], &site["role"]))
        .collect::<Vec<_>>();
    assert_eq!(
        json!(sites),
        json!([
            ["app", "enclosing"],
            ["app", "reference"],
            ["app", "import"],
            ["facade", "reexport"],
            ["core", "declaration"]
        ])
    );
    let declaration = &related.last().unwrap()["location"];
    assert_eq!(
        &core[declaration["start"].as_u64().unwrap() as usize
            ..declaration["end"].as_u64().unwrap() as usize],
        "flip"
    );
    let human = cli(path, &["--review", "--lint-config=rules.json"]);
    assert!(human.status.success());
    let text = String::from_utf8(human.stdout).unwrap();
    for key in ["finding_id", "next_action", "corrected_example"] {
        assert!(
            text.contains(call[key].as_str().unwrap().lines().last().unwrap()),
            "{text}"
        );
    }
    assert!(text.contains("reexport @core::lib::flip in facade"));
    assert!(text.contains("declaration flip in core"));
    let ci = review(path, &["--lint-config=rules.json", "--deny-warnings"], 1);
    assert_eq!(&ci["result"]["review"]["findings"], &record["findings"]);
    assert_eq!(fs::read(lock).unwrap(), b"unrelated lock");
}

#[test]
fn review_explains_quantum_identity_and_local_suppression_without_losing_a_namesake() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let source = "use @kit::lib::x;\nobserve fn read(q: Q<Bit>) -> Bit { measure_z(h(x(q))) }\nfn old(b: Bit) -> Bit { not not b }";
    qrate(
        path,
        "app",
        source,
        "[dependencies]\nkit = { path = \"../kit\" }",
    );
    qrate(
        path,
        "kit",
        "pub use std::gate::x;\nfn old(b: Bit) -> Bit { not not b }",
        "",
    );
    fs::write(
        path.join("app/src/local.qli"),
        "unitary fn x(q:Q<Bit>)->Q<Bit>{q}\nobserve fn read(q:Q<Bit>)->Bit{measure_z(h(x(q)))}",
    )
    .unwrap();
    fs::write(
        path.join("app/rules.json"),
        json!({
            "version":1,
            "settings":[{"kind":"rule","id":"double_negation","level":"warn"}],
            "scopes":[
                {"module":"lib.qli","function":"read","reason":"Review the basis carefully.",
                 "settings":[{"kind":"rule","id":"x_before_x_measurement","level":"deny"}]},
                {"module":"lib.qli","function":"old","reason":"Legacy example.",
                 "settings":[{"kind":"rule","id":"double_negation","level":"allow"}]},
                {"module":"local.qli","reason":"Do not confuse a local function with std.",
                 "settings":[{"kind":"rule","id":"x_before_x_measurement","level":"deny"}]}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let envelope = review(path, &["--lint-config", "rules.json"], 1);
    let record = &envelope["result"]["review"];
    let findings = record["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{envelope}");
    let quantum = &findings[0];
    assert_eq!(quantum["rule"], "x_before_x_measurement");
    assert_eq!(quantum["setting"]["source"], "function");
    assert_eq!(quantum["setting"]["reason"], "Review the basis carefully.");
    assert_eq!(quantum["setting"]["level"], "deny");
    assert_eq!(quantum["severity"], "error");
    assert!(
        quantum["corrected_example"]
            .as_str()
            .unwrap()
            .contains("measure_z(h(q))")
    );
    assert!(
        quantum["related"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["role"] == "declaration"
                && s["location"]["path"] == "std://gate.qli"
                && s["name"] == "x")
    );
    assert_eq!(findings[1]["owner"], "kit");
    assert_eq!(
        envelope["diagnostics"][1]["primary"]["path"],
        "../kit/src/lib.qli"
    );
    assert_eq!(record["suppressed"][0]["owner"], "app");
    assert_eq!(
        record["suppressed"][0]["setting"]["reason"],
        "Legacy example."
    );
    assert_eq!(envelope["result"]["qleisli_check"]["status"], "passed");
    assert!(!path.join("app/Qlirgo.lock").exists());
}

#[test]
fn reset_and_parity_policy_distinguishes_syntax_from_checked_reexports() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let source = r#"
fn masked(a: Bit, b: Bit) -> Bit { (a and b) and (b xor a) }
observe fn read(q: Q<Bit>) -> Bit { measure_z(@kit::lib::reset(q)) }
observe fn other(q: Q<Bit>) -> Bit { measure_z(@kit::lib::keep(q)) }
"#;
    qrate(
        path,
        "app",
        source,
        "[dependencies]\nkit = { path = \"../kit\" }",
    );
    qrate(
        path,
        "kit",
        "pub use std::state::reset;\npub unitary fn keep(q: Q<Bit>) -> Q<Bit> { q }",
        "",
    );
    fs::write(
        path.join("app/rules.json"),
        include_str!("../docs/qlilint-reset-and-parity.json"),
    )
    .unwrap();
    let policy = "--lint-config=rules.json";
    let output = cli(path, &[policy, "--format=json"]);
    let syntax: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{syntax}");
    assert_eq!(syntax["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(syntax["diagnostics"][0]["id"], "bit_masked_parity");
    assert_eq!(
        syntax["result"]["skipped_rules"],
        json!([
            "discard_after_reset",
            "gate_before_reset",
            "hadamard_between_paulis",
            "measure_after_reset",
            "pauli_before_y_measurement",
            "repeated_reset",
            "reset_on_fresh_zero",
            "scalar_before_observation"
        ])
    );

    let checked = review(path, &[policy, "--preview", "--deny-warnings"], 1);
    assert_eq!(checked["result"]["qleisli_check"]["status"], "passed");
    let record = &checked["result"]["review"];
    let findings = record["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{record}");
    assert_eq!(findings[0]["rule"], "bit_masked_parity");
    assert_eq!(findings[1]["rule"], "measure_after_reset");
    assert_eq!(findings[1]["enclosing"], "read");
    assert_eq!(findings[1]["owner"], "app");
    let proposals = record["repair_plan"]["proposals"].as_array().unwrap();
    assert_eq!(proposals.len(), findings.len());
    for proposal in proposals {
        assert_eq!(proposal["applicability"], "review_only");
        assert!(proposal.get("edit").is_none());
        assert!(
            findings
                .iter()
                .any(|f| f["finding_id"] == proposal["finding_id"])
        );
    }
}

#[test]
fn qualified_operations_use_the_checked_origin_and_never_a_matching_module_suffix() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(
        path,
        "app",
        "use @kit::lib::flip;\nunitary fn run(q: Q<Bit>) -> Q<Bit> { kit::lib::flip(q) }\nobserve fn read(q: Q<Bit>) -> Bit { measure_z(h(@kit::lib::x(q))) }",
        "[dependencies]\nkit = { path = \"../kit\" }",
    );
    qrate(
        path,
        "kit",
        "pub use std::gate::x;\npub unitary fn flip(q: Q<Bit>) -> Q<Bit> { x(q) }",
        "",
    );
    fs::create_dir(path.join("app/src/kit")).unwrap();
    fs::write(
        path.join("app/src/kit/lib.qli"),
        "pub unitary fn flip(q: Q<Bit>) -> Q<Bit> { q }",
    )
    .unwrap();
    fs::write(
        path.join("app/rules.json"),
        json!({
            "version":1, "settings":[
                {"kind":"group","id":"idiom","level":"forbid"},
                {"kind":"rule","id":"x_before_x_measurement","level":"warn"}
            ],
            "scopes":[{"module":"lib.qli","reason":"The outer forbid wins.",
                "settings":[{"kind":"rule","id":"unused_import","level":"deny"}]}]
        })
        .to_string(),
    )
    .unwrap();
    let output = review(path, &["--lint-config=rules.json"], 1);
    let findings = output["result"]["review"]["findings"].as_array().unwrap();
    let unused = findings
        .iter()
        .find(|f| f["rule"] == "unused_import")
        .unwrap();
    assert_eq!(unused["setting"]["source"], "global");
    assert_eq!(unused["setting"]["level"], "forbid");
    assert_eq!(unused["setting"]["group"], "idiom");
    assert!(
        !findings.iter().any(|f| f["rule"] == "absolute_paths"),
        "{output}"
    );
    let read = findings
        .iter()
        .find(|f| f["rule"] == "x_before_x_measurement")
        .unwrap();
    let sites = read["related"].as_array().unwrap();
    assert!(
        sites
            .iter()
            .any(|s| s["role"] == "reference" && s["name"] == "@kit::lib::x")
    );
    assert!(
        sites
            .iter()
            .any(|s| s["role"] == "reexport" && s["owner"] == "kit")
    );
    assert!(
        sites
            .iter()
            .any(|s| s["role"] == "declaration" && s["owner"] == "std")
    );
}

#[test]
fn explicit_triple_gate_allowances_and_the_written_prelude_export_survive_review() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let code = "use std::gate::x;\n\
        observe fn read(q: Q<Bit>) -> Bit { measure_z(h(std::prelude::x(q))) }\n\
        unitary fn first(q: Q<Bit>) -> Q<Bit> { h(x(h(q))) }\n\
        unitary fn second(q: Q<Bit>) -> Q<Bit> { x(t(x(q))) }\n\
        unitary fn third(q: Q<Bit>) -> Q<Bit> { t(x(t(q))) }";
    qrate(path, "app", code, "");
    let rules = [
        ("first", "hadamard_conjugation"),
        ("second", "x_conjugated_phase"),
        ("third", "phase_sandwich"),
    ];
    let mut settings = rules
        .iter()
        .map(|(_, rule)| json!({"kind":"rule","id":rule,"level":"deny"}))
        .collect::<Vec<_>>();
    for id in ["absolute_paths", "x_before_x_measurement"] {
        settings.push(json!({"kind":"rule","id":id,"level":"warn"}));
    }
    let scopes = rules.map(|(function, rule)| {
        json!({
            "module":"lib.qli","function":function,"reason":"Demonstrate the pattern.",
            "settings":[{"kind":"rule","id":rule,"level":"allow"}]
        })
    });
    fs::write(
        path.join("app/rules.json"),
        json!({"version":1,"settings":settings,"scopes":scopes}).to_string(),
    )
    .unwrap();
    let envelope = review(path, &["--lint-config=rules.json"], 0);
    let report = &envelope["result"]["review"];
    let findings = report["findings"].as_array().unwrap();
    for rule in ["absolute_paths", "x_before_x_measurement"] {
        let f = findings
            .iter()
            .find(|f| f["rule"] == rule)
            .unwrap_or_else(|| panic!("{report}"));
        let related = f["related"].as_array().unwrap();
        assert!(
            related
                .iter()
                .any(|s| s["role"] == "reference" && s["name"] == "std::prelude::x")
        );
        assert!(
            related
                .iter()
                .any(|s| s["role"] == "reexport" && s["module"] == "std::prelude")
        );
        assert!(
            related
                .iter()
                .any(|s| s["role"] == "declaration" && s["module"] == "std::gate")
        );
    }
    let suppressed = report["suppressed"].as_array().unwrap();
    assert_eq!(suppressed.len(), 3, "{report}");
    for (observation, (function, rule)) in suppressed.iter().zip(rules) {
        assert_eq!(observation["rule"], rule);
        assert_eq!(observation["setting"]["function"], function);
        assert_eq!(observation["setting"]["reason"], "Demonstrate the pattern.");
    }
}

#[test]
fn review_distinguishes_a_graph_failure_from_an_empty_graph_and_rejects_ambiguous_selections() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    qrate(path, "app", "", "");
    let envelope = review(path, &[], 0);
    assert_eq!(envelope["result"]["qleisli_check"]["reason"], "no_sources");
    assert_eq!(envelope["result"]["review"]["findings"], json!([]));
    for flag in [
        "--review",
        "--qlilint=another",
        "src",
        "--deny-unmatched-scopes",
    ] {
        assert_eq!(cli(path, &["--review", flag]).status.code(), Some(2));
    }
    fs::write(
        path.join("app/src/lib.qli"),
        "fn invalid(b: Bit) -> Bit { missing(b) }",
    )
    .unwrap();
    let rejected = review(path, &[], 1);
    assert_eq!(rejected["diagnostics"][0]["category"], "compiler");
    assert_eq!(
        rejected["result"]["qleisli_check"]["reason"],
        "compiler_error"
    );
    assert!(rejected["result"].get("review").is_none());
}

#[test]
fn root_only_checks_every_dependency_and_scopes_the_gate_and_baseline() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let body = "pub unitary fn id(q: Q<Bit>) -> Q<Bit> { h(h(q)) }";
    qrate(path, "kit", body, "");
    qrate(
        path,
        "app",
        "pub unitary fn f(q: Q<Bit>) -> Q<Bit> { @kit::lib::id(q) }",
        "[dependencies]\nkit={path='../kit'}",
    );
    policy(path, &["repeated_hadamard"]);
    let flags = ["--lint-config=rules.json", "--deny-warnings"];
    let all = review(path, &flags, 1);
    assert_eq!(all["result"]["review"]["findings"][0]["owner"], "kit");
    let scoped = review(path, &[flags[0], flags[1], "--root-only", "--preview"], 0);
    let detail = &scoped["result"]["review"];
    assert_eq!(detail["omitted_dependency_findings"], 1);
    assert_eq!(detail["findings"], json!([]));
    assert_eq!(detail["repair_plan"]["proposals"], json!([]));
    assert_eq!(scoped["result"]["qleisli_check"]["status"], "passed");
    fs::write(path.join("app/baseline.json"), scoped.to_string()).unwrap();
    let baseline = "--baseline=baseline.json";
    let same = review(path, &[flags[0], flags[1], "--root-only", baseline], 0);
    assert_eq!(same["result"]["review"]["comparison"]["status"], "compared");
    let other = review(path, &[flags[0], flags[1], baseline], 1);
    assert_eq!(
        other["result"]["review"]["comparison"]["status"],
        "incompatible_scope"
    );
    assert_eq!(cli(path, &["--root-only"]).status.code(), Some(2));
    assert_eq!(
        cli(path, &["--review", "--root-only", "--root-only"])
            .status
            .code(),
        Some(2)
    );
    fs::write(path.join("app/src/lib.qli"), body).unwrap();
    let root = review(path, &[flags[0], flags[1], "--root-only"], 1);
    assert_eq!(root["result"]["review"]["findings"][0]["owner"], "app");
    fs::write(
        path.join("kit/src/lib.qli"),
        "fn broken(b: Bit) -> Bit { absent }",
    )
    .unwrap();
    let broken = review(path, &["--root-only"], 1);
    assert!(broken["result"]["review"].is_null(), "{broken}");
}

#[test]
fn checked_review_excludes_external_operand_from_double_inverse() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let text = "pub unitary fn f(q:Q<Bit>)->Q<Bit>{adjoint(adjoint(t))(@kit::lib::id(q))}";
    qrate(path, "kit", "pub unitary fn id(q:Q<Bit>)->Q<Bit>{q}", "");
    qrate(path, "app", text, "[dependencies]\nkit={path='../kit'}");
    let report = review(path, &[], 0);
    let p = &report["diagnostics"][0]["primary"];
    assert_eq!(
        &text[p["start"].as_u64().unwrap() as usize..p["end"].as_u64().unwrap() as usize],
        "adjoint(adjoint(t))"
    );
}
