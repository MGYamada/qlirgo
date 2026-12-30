use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use qlirgo_tools::qlirgo;
use qlirgo_tools::report::Report;
use qlirgo_tools::snapshot::FrozenSources;
use serde_json::{Value, json};

const MANIFEST: &str = "schema-version = 2\n[qrate]\nname = \"example\"\nversion = \"0.1.0\"\nedition = \"2026\"\n[source]\nroot = \"src\"\n[tests]\nroot = \"tests\"\n[docs]\nroot = \"docs\"\n";

fn qrate() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for root in ["src", "tests", "docs"] {
        fs::create_dir(directory.path().join(root)).unwrap();
    }
    fs::write(directory.path().join("Qlirgo.toml"), MANIFEST).unwrap();
    directory
}

fn run(directory: &Path, command: &str, other: &[&str]) -> Report {
    let mut args = vec![
        OsString::from(command),
        OsString::from(format!(
            "--manifest-path={}",
            directory.join("Qlirgo.toml").display()
        )),
    ];
    args.extend(other.iter().map(OsString::from));
    qlirgo::run(&args)
}

fn result(report: &Report) -> &Value {
    report.envelope.result.as_ref().unwrap()
}

#[test]
fn expanded_lints_are_opt_in_and_policy_denial_survives_transport() {
    let qrate = qrate();
    let static_signature = "static fn dimension[const n: Nat]() -> Nat";
    for (rule, signature, expression) in [
        ("static_repeated_addend", static_signature, "n + n"),
        (
            "static_factor_common_nat",
            static_signature,
            "n * 2 + 3 * n",
        ),
        (
            "bit_conditional_select",
            "fn select(s: Bit, a: Bit, b: Bit) -> Bit",
            "(s and a) xor (not s and b)",
        ),
        (
            "repeated_standard_involution",
            "unitary fn identity(q: Q<Bit>) -> Q<Bit>",
            "x(std::gate::x(q))",
        ),
        (
            "inverse_standard_phases",
            "unitary fn phase_pair(q: Q<Bit>) -> Q<Bit>",
            "std::gate::tdg(t(q))",
        ),
        (
            "phase_before_z_measurement",
            "observe fn read(q: Q<Bit>) -> Bit",
            "measure_z(z(q))",
        ),
        (
            "bit_inequality_products",
            "fn compare(a: Bit, b: Bit) -> Bit",
            "(a and not b) xor (not a and b)",
        ),
        (
            "bit_conflicting_products",
            "fn masks(a: Bit, b: Bit, c: Bit) -> Bit",
            "(a and b) and (not a and c)",
        ),
        (
            "z_before_x_measurement",
            "observe fn read(q: Q<Bit>) -> Bit",
            "measure_z(h(z(q)))",
        ),
        (
            "bit_masked_parity",
            "fn masked(a: Bit, b: Bit) -> Bit",
            "(a and b) and (b xor a)",
        ),
        (
            "measure_after_reset",
            "observe fn read(q: Q<Bit>) -> Bit",
            "measure_z(std::state::reset(q))",
        ),
    ] {
        let source = format!("{signature} {{ {expression} }}");
        fs::write(qrate.path().join("src/example.qli"), &source).unwrap();
        let tool = concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint"));
        let default = run(qrate.path(), "lint", &[tool, "--deny-warnings"]);
        assert_eq!(default.exit_code, 0, "{:?}", default.envelope);
        assert!(default.envelope.diagnostics.is_empty());
        let path = qrate.path().join("lint.json");
        let config = format!("--lint-config={}", path.display());
        for (level, severity, reason) in [
            ("warn", "warning", "denied_warnings"),
            ("deny", "error", "denied_lints"),
        ] {
            fs::write(
                &path,
                json!({
                    "version": 1,
                    "settings": [{"kind": "rule", "id": rule, "level": level}]
                })
                .to_string(),
            )
            .unwrap();
            let report = run(qrate.path(), "lint", &[tool, &config, "--deny-warnings"]);
            assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
            assert_eq!(result(&report)["steps"][2]["reason"], reason);
            let [diagnostic] = report.envelope.diagnostics.as_slice() else {
                panic!("{:?}", report.envelope.diagnostics);
            };
            assert_eq!(diagnostic.id, rule);
            assert_eq!(diagnostic.severity, severity);
            let location = diagnostic.primary.as_ref().unwrap();
            assert_eq!(&source[location.start..location.end], expression);
        }
    }
}

#[test]
fn build_indexes_public_types_and_reexports() {
    let qrate = qrate();
    let root = qrate.path();
    fs::write(
        root.join("src/types.qli"),
        "pub enum Choice { First, Second }\npub struct Record { pub bit: Bit }\nenum Hidden { Value }\n",
    ).unwrap();
    fs::write(
        root.join("src/api.qli"),
        "pub use types::{Record, Choice};\npub unitary fn identity(q: Q<Bit>) -> Q<Bit> { q }\n",
    )
    .unwrap();
    let build = run(root, "build", &[]);
    assert_eq!(build.exit_code, 0, "{:?}", build.envelope);
    let artifact = root.join(result(&build)["artifact_path"].as_str().unwrap());
    let index: Value =
        serde_json::from_slice(&fs::read(artifact.join("module-index.json")).unwrap()).unwrap();
    assert_eq!(
        index,
        json!([
            {"name":"api","path":"api.qli","declarations":[
                {"name":"Choice","kind":"reexport"},
                {"name":"Record","kind":"reexport"},
                {"name":"identity","kind":"unitary"}
            ]},
            {"name":"types","path":"types.qli","declarations":[
                {"name":"Choice","kind":"enum"},
                {"name":"Record","kind":"struct"}
            ]}
        ])
    );
}

#[test]
fn lint_recovers_in_both_entry_points_with_an_explicit_native_checker() {
    let qrate = qrate();
    fs::write(
        qrate.path().join("src/lib.qli"),
        "fn keep(b: Bit) -> Bit { b }",
    )
    .unwrap();
    let kernel = std::env::var_os("QLEISLI_KERNEL").expect("tests select the matching checker");
    let explicit = concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint"));
    for (binary, args) in [
        (env!("CARGO_BIN_EXE_qlirgo"), vec!["lint", explicit]),
        (env!("CARGO_BIN_EXE_qlilint"), vec!["src"]),
    ] {
        let command = || {
            let mut command = Command::new(binary);
            command
                .current_dir(qrate.path())
                .args(&args)
                .arg("--format=json");
            command
        };
        let missing = command().env_remove("QLEISLI_KERNEL").output().unwrap();
        assert_eq!(missing.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&missing.stdout).unwrap();
        let message = report["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains("Set QLEISLI_KERNEL"), "{message}");
        assert!(!message.contains("--lean-kernel"), "{message}");
        let retry = command().env("QLEISLI_KERNEL", &kernel).output().unwrap();
        assert!(retry.status.success(), "{retry:?}");
        let report: Value = serde_json::from_slice(&retry.stdout).unwrap();
        assert_eq!(report["result"]["qleisli_check"]["status"], "passed");
    }
}

#[test]
fn bit_literal_overlap_uses_the_effective_levels_on_both_lint_entry_points() {
    let qrate = qrate();
    let source = "fn literal()->Bit{1 and 1}\nclassical fn literal_basis()->Bit{0 xor 0}\nfn names(b:Bit)->Bit{b xor b}\n";
    fs::write(qrate.path().join("src/control.qli"), source).unwrap();
    let policy = qrate.path().join("lint.json");
    let cases = [
        (
            "warn",
            "warn",
            false,
            0,
            vec![("literal_bit_expression", "warning")],
        ),
        (
            "warn",
            "warn",
            true,
            1,
            vec![("literal_bit_expression", "warning")],
        ),
        ("warn", "allow", false, 0, vec![("eq_op", "warning")]),
        (
            "deny",
            "deny",
            false,
            1,
            vec![("literal_bit_expression", "error")],
        ),
        (
            "forbid",
            "warn",
            false,
            1,
            vec![("eq_op", "error"), ("literal_bit_expression", "warning")],
        ),
        (
            "forbid",
            "deny",
            false,
            1,
            vec![("eq_op", "error"), ("literal_bit_expression", "error")],
        ),
        (
            "warn",
            "deny",
            false,
            1,
            vec![("eq_op", "warning"), ("literal_bit_expression", "error")],
        ),
    ];
    for (equal, literal, deny_warnings, exit, overlapping) in cases {
        fs::write(
            &policy,
            json!({"version": 1, "settings": [
                {"kind":"group", "id":"complexity", "level": equal},
                {"kind":"rule", "id":"literal_bit_expression", "level": literal},
            ]})
            .to_string(),
        )
        .unwrap();
        for (binary, args) in [
            (
                env!("CARGO_BIN_EXE_qlirgo"),
                vec!["lint", concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint"))],
            ),
            (env!("CARGO_BIN_EXE_qlilint"), vec!["src"]),
        ] {
            let mut command = Command::new(binary);
            command
                .current_dir(qrate.path())
                .args(args)
                .args(["--lint-config=lint.json", "--format=json"]);
            if deny_warnings {
                command.arg("--deny-warnings");
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(exit), "{output:?}");
            let report: qlirgo_tools::report::Envelope =
                serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report.result.unwrap()["qleisli_check"]["status"], "passed");
            let actual: Vec<_> = report
                .diagnostics
                .iter()
                .map(|diagnostic| {
                    let span = diagnostic.primary.as_ref().unwrap();
                    (
                        &source[span.start..span.end],
                        diagnostic.id.as_str(),
                        diagnostic.severity.as_str(),
                    )
                })
                .collect();
            let mut expected: Vec<_> = ["1 and 1", "0 xor 0"]
                .into_iter()
                .flat_map(|expression| {
                    overlapping
                        .iter()
                        .map(move |&(id, severity)| (expression, id, severity))
                })
                .collect();
            expected.push((
                "b xor b",
                "eq_op",
                if equal == "warn" { "warning" } else { "error" },
            ));
            assert_eq!(actual, expected, "{equal}/{literal}");
        }
    }
}

#[test]
fn unmatched_scope_reports_use_source_relative_paths_and_declarations() {
    let qrate = qrate();
    let source = qrate.path().join("library");
    fs::rename(qrate.path().join("src"), &source).unwrap();
    fs::write(
        qrate.path().join("Qlirgo.toml"),
        MANIFEST.replace("root = \"src\"", "root = \"library\""),
    )
    .unwrap();
    fs::write(source.join("lib.qli"), "fn quiet(b:Bit)->Bit{b}").unwrap();
    let policy = qrate.path().join("lint.json");
    let scope = |module: &str, function: &str| {
        json!({
            "module":module, "function":function, "reason":"Test scope matching.",
            "settings":[{"kind":"rule","id":"double_negation","level":"allow"}]
        })
    };
    let configured = |scopes| json!({"version":1, "scopes":scopes}).to_string();
    let write_policy = |scopes| fs::write(&policy, configured(scopes)).unwrap();
    let module = source.join("lib.qli");
    let options = [
        concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint")),
        "--lint-config=lint.json", // The subprocess runs from the qrate directory.
    ];
    let expected = json!([
        {"module":"lib.qli","function":"typo","reason":"missing_function"},
        {"module":"library/lib.qli","function":"quiet","reason":"missing_module"}
    ]);
    for (binary, args) in [
        (
            env!("CARGO_BIN_EXE_qlirgo"),
            vec!["lint", options[0], options[1]],
        ),
        (env!("CARGO_BIN_EXE_qlilint"), vec!["library", options[1]]),
    ] {
        let run = |extra: &[&str]| {
            Command::new(binary)
                .current_dir(qrate.path())
                .args(&args)
                .args(extra)
                .output()
                .unwrap()
        };
        fs::write(&module, "fn quiet(b:Bit)->Bit{b}").unwrap();
        write_policy(vec![
            scope("lib.qli", "quiet"),
            scope("lib.qli", "typo"),
            scope("library/lib.qli", "quiet"),
        ]);
        let ordinary = run(&["--format=json"]);
        assert!(ordinary.status.success(), "{ordinary:?}");
        let ordinary: Value = serde_json::from_slice(&ordinary.stdout).unwrap();
        assert!(ordinary["result"].get("unmatched_scopes").is_none());
        let reported = run(&["--report-unmatched-scopes", "--format=json"]);
        assert!(reported.status.success(), "{reported:?}");
        let reported: Value = serde_json::from_slice(&reported.stdout).unwrap();
        assert_eq!(reported["result"]["unmatched_scopes"], expected);
        assert_eq!(reported["diagnostics"], json!([]));

        let strict = run(&[
            "--deny-unmatched-scopes",
            "--deny-warnings",
            "--format=json",
        ]);
        assert_eq!(strict.status.code(), Some(1), "{strict:?}");
        let strict: Value = serde_json::from_slice(&strict.stdout).unwrap();
        assert_eq!(strict["result"]["unmatched_scopes"], expected);
        assert_eq!(strict["result"]["qleisli_check"]["status"], "passed");
        assert_eq!(strict["diagnostics"][0]["id"], "unmatched_lint_scopes");
        if args[0] == "lint" {
            assert_eq!(strict["result"]["steps"][2]["reason"], "unmatched_scopes");
        }

        write_policy(vec![scope("lib.qli", "quiet")]);
        let matched = run(&["--deny-unmatched-scopes", "--format=json"]);
        assert!(matched.status.success(), "{matched:?}");
        let matched: Value = serde_json::from_slice(&matched.stdout).unwrap();
        assert_eq!(matched["result"]["unmatched_scopes"], json!([]));
        assert_eq!(matched["diagnostics"], json!([]));

        fs::remove_file(&module).unwrap();
        let empty = run(&["--deny-unmatched-scopes", "--format=json"]);
        assert_eq!(empty.status.code(), Some(1), "{empty:?}");
        let empty: Value = serde_json::from_slice(&empty.stdout).unwrap();
        assert_eq!(
            empty["result"]["qleisli_check"],
            json!({"status":"not_run","reason":"no_sources"})
        );
        assert_eq!(
            empty["result"]["unmatched_scopes"][0]["reason"],
            "missing_module"
        );

        fs::write(&module, "fn incomplete(").unwrap();
        let rejected = run(&["--deny-unmatched-scopes", "--format=json"]);
        assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
        let rejected: Value = serde_json::from_slice(&rejected.stdout).unwrap();
        assert_eq!(rejected["diagnostics"][0]["category"], "compiler");
        assert_eq!(rejected["result"]["qleisli_check"]["status"], "failed");
        assert!(rejected["result"].get("unmatched_scopes").is_none());
        assert_eq!(
            run(&["--deny-unmatched-scopes", "--report-unmatched-scopes"])
                .status
                .code(),
            Some(2)
        );
    }
}

#[test]
fn parity_rules_bind_diagnostics_and_enforce_inherited_forbid() {
    let qrate = qrate();
    let source = qrate.path().join("src");
    let text = "fn reverse(b:Bit)->Bit{if not b {not b} else {b}}\n\
        fn positive(b:Bit)->Bit{if b {not b} else {b}}\n\
        fn direct(b:Bit)->Bit{let value=not b; value}\n\
        fn changed(b:Bit)->Bit{let value=not b; not value}";
    fs::write(source.join("examples.qli"), text).unwrap();
    let policy = qrate.path().join("policy.json");
    let mut settings = json!({
        "version": 1,
        "settings": [
            {"kind":"rule","id":"if_not_else","level":"warn"},
            {"kind":"group","id":"complexity","level":"forbid"}
        ],
        "scopes": [
            {"module":"examples.qli","reason":"Keep the outer prohibition.",
             "settings":[{"kind":"group","id":"complexity","level":"deny"}]},
            {"module":"examples.qli","function":"direct","reason":"Explicit local level.",
             "settings":[{"kind":"rule","id":"let_and_return","level":"deny"}]}
        ]
    });
    let argument = format!("--lint-config={}", policy.display());
    let standalone = || {
        let output = Command::new(env!("CARGO_BIN_EXE_qlilint"))
            .arg(&source)
            .args([argument.as_str(), "--format=json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        serde_json::from_slice::<qlirgo_tools::report::Envelope>(&output.stdout).unwrap()
    };
    let managed = || {
        run(
            qrate.path(),
            "lint",
            &[
                &argument,
                concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint")),
            ],
        )
    };

    fs::write(&policy, serde_json::to_vec(&settings).unwrap()).unwrap();
    let direct = standalone();
    let embedded = managed();
    assert_eq!(embedded.exit_code, 1, "{:?}", embedded.envelope);
    assert_eq!(result(&embedded)["steps"][2]["reason"], "denied_lints");
    assert_eq!(
        result(&embedded)["lint_config_id"],
        direct.result.as_ref().unwrap()["lint_config_id"]
    );
    let findings: Vec<_> = direct
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let location = diagnostic.primary.as_ref().unwrap();
            (
                diagnostic.id.as_str(),
                diagnostic.severity.as_str(),
                location.line,
                &text[location.start..location.end],
            )
        })
        .collect();
    assert_eq!(
        findings,
        [
            ("if_not_else", "warning", 1, "if not b {not b} else {b}"),
            ("if_fixed_bit_result", "error", 2, "if b {not b} else {b}"),
            ("if_known_bit_branch", "error", 2, "b"),
            ("let_and_return", "error", 3, "value"),
        ]
    );
    let mut direct_diagnostics = direct.diagnostics;
    for diagnostic in &mut direct_diagnostics {
        diagnostic.primary.as_mut().unwrap().path = "src/examples.qli".into();
    }
    assert_eq!(embedded.envelope.diagnostics, direct_diagnostics);

    for level in ["allow", "warn"] {
        settings["scopes"][1]["settings"][0]["level"] = json!(level);
        fs::write(&policy, serde_json::to_vec(&settings).unwrap()).unwrap();
        let direct = standalone();
        let embedded = managed();
        assert_eq!(embedded.exit_code, 1);
        assert_eq!(embedded.envelope.diagnostics, direct.diagnostics);
        assert_eq!(direct.diagnostics[0].id, "invalid_lint_config");
        assert!(direct.result.is_none() && embedded.envelope.result.is_none());
    }

    let default = run(
        qrate.path(),
        "lint",
        &[concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint"))],
    );
    assert_eq!(default.exit_code, 0);
    assert!(default.envelope.diagnostics.is_empty());
    assert!(result(&default).get("lint_config_id").is_none());
}

#[test]
fn empty_standalone_lint_ignores_the_staging_ancestors() {
    let source = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let run = || {
        let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .arg("lint")
            .arg(source.path())
            .arg("--format=json")
            .env("TMPDIR", staging.path())
            .env("QLEISLI_KERNEL", staging.path().join("absent-kernel"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(output.stderr.is_empty());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let baseline = run();
    fs::write(
        staging.path().join("Qlirgo.toml"),
        "schema-version = 2\n[qrate]\nedition = \"2027\"\n",
    )
    .unwrap();
    assert_eq!(run(), baseline);
    assert_eq!(
        baseline["result"]["qleisli_check"],
        json!({
            "status": "not_run", "reason": "no_sources",
        })
    );
}

#[cfg(unix)]
#[test]
fn reusing_a_wide_build_keeps_open_descriptors_bounded() {
    let qrate = qrate();
    for number in 0..280 {
        let directory = qrate.path().join(format!("docs/entry-{number}"));
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("notes.md"), "documentation\n").unwrap();
    }
    let build = || {
        let output = Command::new("/bin/sh")
            .current_dir(qrate.path())
            .arg("-c")
            .arg("ulimit -n 256 && exec \"$@\"")
            .args([
                "qlirgo-fd-test",
                env!("CARGO_BIN_EXE_qlirgo"),
                "build",
                "--format=json",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let first = build();
    let second = build();
    assert!(first["result"]["artifact_path"].is_string());
    assert_eq!(
        first["result"]["artifact_path"],
        second["result"]["artifact_path"]
    );
}

#[test]
fn configured_lint_agrees_with_standalone_on_scope_levels_and_exits() {
    let qrate = qrate();
    let source = qrate.path().join("src");
    fs::write(
        source.join("gates.qli"),
        "pub unitary fn flip(q:Q<Bit>)->Q<Bit>{h(q)}",
    )
    .unwrap();
    let main = "use gates::flip;\n\
        unitary fn a(q:Q<Bit>)->Q<Bit>{gates::flip(q)}\n\
        unitary fn direct(q:Q<Bit>)->Q<Bit>{flip(q)}\n\
        fn choose(bit:Bit)->Bit{if bit {1} else {0}}\n\
        fn exempt(bit:Bit)->Bit{not not bit}\n\
        fn simple(bit:Bit)->Bit{not bit}\n\
        fn same(bit:Bit)->Bit{if bit {0} else {0}}\n\
        fn literal_if(bit:Bit)->Bit{if 1 {bit} else {not bit}}\n\
        fn identity_bit(bit:Bit)->Bit{bit and 1}\n\
        static fn identity_nat[const n:Nat]()->Nat{n + 0}\n\
        fn constant_bit()->Bit{not 1}\n\
        fn ann_bit(bit:Bit)->Bit{bit and 0}\n\
        classical fn toggle_bit(bit:Bit)->Bit{bit xor 1}\n\
        fn static_branch(bit:Bit)->Bit{if static 1 < 2 {bit} else {not bit}}\n\
        enum Choice{First,Second}\n\
        fn fixed_arm()->Bit{match Choice::First {Choice::First=>1, Choice::Second=>0}}\n\
        classical fn same_arms(c:Choice)->Bit{match c {Choice::First=>1, Choice::Second=>1}}\n\
        fn self_compare[const n:Nat](bit:Bit)->Bit{if static n < n {bit} else {not bit}}\n\
        static fn constant_size()->Nat{7 * 6}\n\
        enum Only{Item}\n\
        fn single(selector:Only)->Bit{match selector{Only::Item=>1}}\n\
        fn repeated(flag:Bit,b:Bit)->Bit{if flag{if flag{b}else{1}}else{0}}\n\
        fn spare(extra:Bit)->Bit{1}\n\
        fn complement(bit:Bit)->Bit{bit and not bit}\n\
        fn empty_fold(bit:Bit)->Bit{for static k in 0..0 carry value=bit {yield not value;}}\n\
        unitary fn zero_power(q:Q<Bit>)->Q<Bit>{power(flip, 0)(q)}\n\
        fn known_branch(bit:Bit, fallback:Bit)->Bit{if bit {bit} else {fallback}}\n\
        static fn zero_size[const n:Nat]()->Nat{0 * n}\n\
        static fn difference[const n:Nat]()->Nat{n - n}\n\
        unitary fn same_operations(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qif(s,q){0=>flip,1=>flip}}\n\
        fn repeated_operand(a:Bit,b:Bit)->Bit{a xor (b xor a)}\n\
        fn nonnegative[const n:Nat](b:Bit)->Bit{if static n >= 0 {b}else{not b}}\n\
        unitary fn unchanged_carry(q:Q<Bit>)->Q<Bit>{qfor static k in 0..1 carry r=flip(q) {yield r;}}";
    fs::write(source.join("main.qli"), main).unwrap();
    let other = "pub use gates::flip;\n\
        unitary fn namesake(flip:Q<Bit>)->Q<Bit>{gates::flip(flip)}\n\
        classical fn negate(bit:Bit)->Bit{not not bit}\n\
        classical fn complement(bit:Bit)->Bit{not bit xor bit}";
    fs::write(source.join("other.qli"), other).unwrap();
    let policy = qrate.path().join("lint policy.json");
    let settings = json!({
        "version": 1,
        "settings": [
            {"kind":"group", "id":"complexity", "level":"deny"},
            {"kind":"rule", "id":"absolute_paths", "level":"warn"},
            {"kind":"rule", "id":"unused_classical_parameter", "level":"warn"}
        ],
        "scopes": [
            {"module":"main.qli", "reason":"Examples are advisory.",
             "settings":[{"kind":"group", "id":"complexity", "level":"warn"}]},
            {"module":"main.qli", "function":"exempt", "reason":"Demonstrate the nested form.",
             "settings":[{"kind":"rule", "id":"double_negation", "level":"allow"}]}
        ]
    });
    fs::write(&policy, serde_json::to_vec(&settings).unwrap()).unwrap();
    let direct = Command::new(env!("CARGO_BIN_EXE_qlilint"))
        .arg(&source)
        .arg("--lint-config")
        .arg(&policy)
        .arg("--format=json")
        .output()
        .unwrap();
    let embedded = run(
        qrate.path(),
        "lint",
        &[
            concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint")),
            &format!("--lint-config={}", policy.display()),
        ],
    );
    assert_eq!(
        direct.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&direct.stdout)
    );
    assert!(direct.stderr.is_empty());
    let direct: qlirgo_tools::report::Envelope = serde_json::from_slice(&direct.stdout).unwrap();
    assert_eq!(embedded.exit_code, 1, "{:?}", embedded.envelope);
    let mut managed_diagnostics = direct.diagnostics.clone();
    for diagnostic in &mut managed_diagnostics {
        let primary = diagnostic.primary.as_mut().unwrap();
        primary.path = format!("src/{}", primary.path);
    }
    assert_eq!(managed_diagnostics, embedded.envelope.diagnostics);
    let diagnostics = direct
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.id.as_str(), diagnostic.severity.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        diagnostics,
        [
            ("absolute_paths", "warning"),
            ("needless_bool", "warning"),
            ("if_same_then_else", "warning"),
            ("literal_if_condition", "warning"),
            ("bit_identity", "warning"),
            ("redundant_static_arithmetic", "warning"),
            ("literal_bit_expression", "warning"),
            ("bit_annihilator", "warning"),
            ("bit_xor_one", "warning"),
            ("literal_static_if_condition", "warning"),
            ("literal_match_scrutinee", "warning"),
            ("match_same_arms", "warning"),
            ("redundant_static_comparison", "warning"),
            ("literal_static_arithmetic", "warning"),
            ("single_arm_match", "warning"),
            ("if_bit_or", "warning"),
            ("if_repeated_condition", "warning"),
            ("unused_classical_parameter", "warning"),
            ("bit_complement", "warning"),
            ("empty_static_fold", "warning"),
            ("redundant_repeat_zero", "warning"),
            ("if_known_bit_branch", "warning"),
            ("static_multiply_zero", "warning"),
            ("static_self_subtraction", "warning"),
            ("coherent_same_arms", "warning"),
            ("nested_bit_repetition", "warning"),
            ("static_nat_zero_comparison", "warning"),
            ("unchanged_static_fold_carry", "warning"),
            ("double_negation", "error"),
            ("bit_complement", "error"),
        ]
    );
    let absolute = direct.diagnostics[0].primary.as_ref().unwrap();
    assert_eq!(&main[absolute.start..absolute.end], "gates::flip");
    let branches = direct.diagnostics[2].primary.as_ref().unwrap();
    assert_eq!(&main[branches.start..branches.end], "if bit {0} else {0}");
    let direct_result = direct.result.unwrap();
    for field in [
        "qleisli_check",
        "source_id",
        "source_count",
        "tool",
        "lint_config_id",
    ] {
        assert_eq!(direct_result[field], result(&embedded)[field]);
    }
    assert_eq!(result(&embedded)["steps"][2]["reason"], "denied_lints");

    let default = run(
        qrate.path(),
        "lint",
        &[concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint"))],
    );
    assert_eq!(default.exit_code, 0, "{:?}", default.envelope);
    assert!(default.envelope.diagnostics.is_empty());
    assert!(result(&default).get("lint_config_id").is_none());

    let mut warnings_policy = settings;
    warnings_policy["settings"][0]["level"] = json!("warn");
    fs::write(&policy, serde_json::to_vec(&warnings_policy).unwrap()).unwrap();
    let warning_denial = run(
        qrate.path(),
        "lint",
        &[
            concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint")),
            &format!("--lint-config={}", policy.display()),
            "--deny-warnings",
        ],
    );
    assert_eq!(warning_denial.exit_code, 1, "{:?}", warning_denial.envelope);
    assert_eq!(warning_denial.envelope.diagnostics.len(), diagnostics.len());
    assert!(
        warning_denial
            .envelope
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity == "warning")
    );
    assert_eq!(
        result(&warning_denial)["steps"][2]["reason"],
        "denied_warnings"
    );
    assert_ne!(
        result(&warning_denial)["lint_config_id"],
        direct_result["lint_config_id"]
    );

    fs::write(source.join("main.qli"), "not a module {{{").unwrap();
    let rejected = run(
        qrate.path(),
        "lint",
        &[
            concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint")),
            &format!("--lint-config={}", policy.display()),
        ],
    );
    assert_eq!(rejected.exit_code, 1, "{:?}", rejected.envelope);
    assert_eq!(rejected.envelope.diagnostics.len(), 1);
    assert_eq!(rejected.envelope.diagnostics[0].id, "parse");
    assert_eq!(result(&rejected)["steps"][2]["reason"], "compiler_error");
    assert_eq!(
        result(&rejected)["lint_config_id"],
        result(&warning_denial)["lint_config_id"]
    );
}

#[test]
fn empty_qrate_check_and_build_report_no_compiler_result() {
    let qrate = qrate();
    let check = run(qrate.path(), "check", &[]);
    assert_eq!(check.exit_code, 0, "{:?}", check.envelope);
    assert_eq!(result(&check)["source_count"], 0);
    assert_eq!(
        result(&check)["qleisli_check"],
        json!({"status":"not_run","reason":"no_sources"})
    );
    let build = run(qrate.path(), "build", &[]);
    assert_eq!(build.exit_code, 0, "{:?}", build.envelope);
    let path = qrate
        .path()
        .join(result(&build)["artifact_path"].as_str().unwrap());
    for root in ["src", "tests", "docs"] {
        assert!(path.join("snapshot").join(root).is_dir());
    }
    assert_eq!(
        fs::read(path.join("snapshot/Qlirgo.toml")).unwrap(),
        MANIFEST.as_bytes()
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(path.join("module-index.json")).unwrap())
            .unwrap(),
        json!([])
    );
    let record: Value =
        serde_json::from_slice(&fs::read(path.join("build-record.json")).unwrap()).unwrap();
    assert_eq!(record["qleisli_check"]["status"], "not_run");
    assert_eq!(record["tool"]["name"], "qlirgo");
    for backend in ["QLT", "qlidoc"] {
        let step = record["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["name"] == backend)
            .unwrap();
        assert_eq!(step["status"], "not_run");
        assert_eq!(
            step["reason"],
            if backend == "QLT" {
                "backend_unavailable"
            } else {
                "not_requested"
            }
        );
    }
    assert_eq!(run(qrate.path(), "build", &[]).exit_code, 0);
}

#[test]
fn input_identity_survives_relocation_and_tracks_every_declared_input() {
    let first = qrate();
    let second = qrate();
    fs::write(first.path().join("docs/guide.md"), "one").unwrap();
    fs::write(second.path().join("docs/guide.md"), "one").unwrap();
    let before = run(first.path(), "check", &[]);
    let moved = run(second.path(), "check", &[]);
    assert_eq!(result(&before)["input_id"], result(&moved)["input_id"]);
    fs::write(first.path().join("docs/guide.md"), "two").unwrap();
    let changed = run(first.path(), "check", &[]);
    assert_ne!(result(&before)["input_id"], result(&changed)["input_id"]);
    assert_eq!(result(&before)["source_id"], result(&changed)["source_id"]);
}

#[test]
fn empty_qrates_keep_qlt_unavailable_and_generate_documentation() {
    let qrate = qrate();
    let report = run(qrate.path(), "test", &[]);
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.envelope.diagnostics[0].id, "backend_unavailable");
    assert!(
        report.envelope.diagnostics[0]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("qlirgo doc --test")
    );
    assert_eq!(result(&report)["backend"]["status"], "unavailable");
    let tool = format!("--qlidoc={}", env!("CARGO_BIN_EXE_qlidoc"));
    let report = run(qrate.path(), "doc", &[&tool]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        result(&report)["qleisli_check"],
        json!({"status":"not_run","reason":"no_sources"})
    );
    let path = qrate
        .path()
        .join(result(&report)["artifact_path"].as_str().unwrap());
    assert!(path.join("index.md").is_file());
}

#[test]
fn manifest_roots_require_strings_even_when_date_named_directories_exist() {
    for literal in [
        "2026-09-30",
        "2026-09-30T12:34:56",
        "2026-09-30T12:34:56Z",
        "12:34:56",
    ] {
        for root in ["src", "tests", "docs"] {
            let qrate = qrate();
            fs::create_dir(qrate.path().join(literal)).unwrap();
            let field = format!("root = \"{root}\"");
            let quoted = MANIFEST.replace(&field, &format!("root = \"{literal}\""));
            fs::write(qrate.path().join("Qlirgo.toml"), quoted).unwrap();
            let accepted = run(qrate.path(), "check", &[]);
            assert_eq!(
                accepted.exit_code, 0,
                "{root}: {literal}: {:?}",
                accepted.envelope
            );
            assert_eq!(result(&accepted)["qleisli_check"]["reason"], "no_sources");

            let unquoted = MANIFEST.replace(&field, &format!("root = {literal}"));
            fs::write(qrate.path().join("Qlirgo.toml"), unquoted).unwrap();
            for command in ["check", "build"] {
                let rejected = run(qrate.path(), command, &[]);
                assert_eq!(
                    rejected.exit_code, 1,
                    "{command}: {root}: {literal}: {:?}",
                    rejected.envelope
                );
                assert_eq!(rejected.envelope.diagnostics[0].id, "invalid_manifest");
                assert_eq!(rejected.envelope.diagnostics[0].category, "qlirgo");
                assert!(rejected.envelope.result.is_none());
            }
            assert!(!qrate.path().join("target").exists());
        }
    }
}

#[test]
fn manifest_validation_is_closed_and_rejects_bad_roots_names_versions() {
    for manifest in [
        MANIFEST.replace("schema-version = 2", "schema-version = 3"),
        format!("unexpected = true\n{MANIFEST}"),
        MANIFEST.replace("name = \"example\"", "name = \"9example\""),
        MANIFEST.replace("version = \"0.1.0\"", "version = \"00.1.0\""),
        MANIFEST.replace("root = \"src\"", "root = \"../src\""),
        MANIFEST.replace("root = \"src\"", "root = \"./src\""),
        MANIFEST.replace("root = \"src\"", "root = \"target\""),
        MANIFEST.replace("root = \"tests\"", "root = \"src\""),
        MANIFEST.replace("root = \"tests\"", "root = \"missing\""),
    ] {
        let qrate = qrate();
        fs::write(qrate.path().join("Qlirgo.toml"), manifest).unwrap();
        assert_eq!(run(qrate.path(), "check", &[]).exit_code, 1);
    }
}

#[test]
fn manifest_edition_is_required_and_validated_before_every_qrate_operation() {
    let field = "edition = \"2026\"\n";
    let missing = MANIFEST.replace(field, "");
    let mut invalid = vec![(missing.clone(), "invalid_manifest")];
    for literal in ["2026", "2026.0", "true", "2026-09-30", "[\"2026\"]"] {
        invalid.push((
            MANIFEST.replace(field, &format!("edition = {literal}\n")),
            "invalid_manifest",
        ));
    }
    for edition in ["", "2024", "2025", "2027", "02026", "2026 "] {
        invalid.push((
            MANIFEST.replace(field, &format!("edition = \"{edition}\"\n")),
            "unsupported_edition",
        ));
    }
    invalid.push((
        MANIFEST.replace(field, "edition = \"2026\"\nedition = \"2026\"\n"),
        "invalid_manifest",
    ));
    invalid.push((
        MANIFEST
            .replace(field, "")
            .replace("[source]", "[source]\nedition = \"2026\""),
        "invalid_manifest",
    ));
    for (manifest, expected_id) in invalid {
        let qrate = qrate();
        fs::write(qrate.path().join("Qlirgo.toml"), &manifest).unwrap();
        for command in ["check", "build", "lint", "fmt", "doc", "test"] {
            let rejected = run(qrate.path(), command, &[]);
            assert_eq!(rejected.exit_code, 1, "{command}: {manifest}");
            assert_eq!(rejected.envelope.version, 2);
            assert_eq!(rejected.envelope.diagnostics[0].id, expected_id);
            assert_eq!(rejected.envelope.diagnostics[0].category, "qlirgo");
            if manifest == missing || expected_id == "unsupported_edition" {
                assert!(rejected.envelope.diagnostics[0].message.contains(
                    "constitutional regime independently of the compiler release and source grammar"
                ));
            }
            assert!(rejected.envelope.result.is_none());
        }
        assert!(!qrate.path().join("target").exists());
    }
}

#[test]
fn legacy_manifest_schema_is_rejected_with_an_explicit_edition_migration() {
    let qrate = qrate();
    let legacy = MANIFEST
        .replace("schema-version = 2", "schema-version = 1")
        .replace("edition = \"2026\"\n", "");
    fs::write(qrate.path().join("Qlirgo.toml"), legacy).unwrap();
    for command in ["check", "build", "lint", "fmt", "doc", "test"] {
        let report = run(qrate.path(), command, &[]);
        assert_eq!(report.exit_code, 1);
        let diagnostic = &report.envelope.diagnostics[0];
        assert_eq!(diagnostic.id, "unsupported_manifest_version");
        let suggestion = diagnostic.suggestion.as_ref().unwrap();
        assert!(suggestion.contains("schema-version = 2"));
        assert!(suggestion.contains("edition = \"2026\""));
        assert!(report.envelope.result.is_none());
    }
}

#[test]
fn artifacts_are_never_silently_overwritten() {
    let qrate = qrate();
    let first = run(qrate.path(), "build", &[]);
    let path = qrate
        .path()
        .join(result(&first)["artifact_path"].as_str().unwrap());
    fs::write(path.join("module-index.json"), "user content").unwrap();
    let next = run(qrate.path(), "build", &[]);
    assert_eq!(next.exit_code, 1);
    assert_eq!(next.envelope.diagnostics[0].id, "artifact_mismatch");
    assert_eq!(result(&next)["input_id"], result(&first)["input_id"]);
    assert_eq!(result(&next)["qleisli_check"]["status"], "not_run");
    assert_eq!(result(&next)["build"]["status"], "failed");
    assert_eq!(
        fs::read_to_string(path.join("module-index.json")).unwrap(),
        "user content"
    );
}

#[test]
fn upward_discovery_stops_at_a_malformed_manifest() {
    let qrate = qrate();
    let nested = qrate.path().join("nested/deep");
    fs::create_dir_all(&nested).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(&nested)
        .args(["check", "--format=json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    fs::write(qrate.path().join("nested/Qlirgo.toml"), "invalid").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(&nested)
        .args(["check", "--format=json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["diagnostics"][0]["id"], "invalid_manifest");
}

#[test]
fn compiler_errors_remain_compiler_errors_with_qrate_relative_locations() {
    let qrate = qrate();
    fs::write(
        qrate.path().join("src/module.qli"),
        "unitary fn broken(q:Q<Bit>)->Q<Bit>{missing}",
    )
    .unwrap();
    let report = run(qrate.path(), "check", &[]);
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.envelope.diagnostics[0].category, "compiler");
    let location = report.envelope.diagnostics[0].primary.as_ref().unwrap();
    assert_eq!(location.path, "src/module.qli");
    assert_eq!(result(&report)["qleisli_check"]["status"], "failed");
}

#[test]
fn lint_preserves_normal_compiler_failures_and_remaps_default_qrate_locations() {
    let qrate = qrate();
    let tool = format!("--qlilint={}", env!("CARGO_BIN_EXE_qlilint"));
    for source in [
        "unitary fn broken(q:Q<Bit>)->Q<Bit>{missing}",
        "invalid syntax!",
    ] {
        fs::write(qrate.path().join("src/module.qli"), source).unwrap();
        let report = run(qrate.path(), "lint", &[&tool]);
        assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
        assert_eq!(report.envelope.diagnostics[0].category, "compiler");
        if let Some(location) = &report.envelope.diagnostics[0].primary {
            assert_eq!(location.path, "src/module.qli");
        }
        assert_eq!(result(&report)["qleisli_check"]["status"], "failed");
        assert_eq!(
            result(&report)["input_id"],
            result(&run(qrate.path(), "check", &[]))["input_id"]
        );
    }
}

#[test]
fn full_input_budget_builds_are_reusable_and_aggregate_overflow_is_rejected() {
    let qrate = qrate();
    let full = vec![b'x'; 1024 * 1024];
    for index in 0..15 {
        fs::write(qrate.path().join(format!("docs/{index}.txt")), &full).unwrap();
    }
    fs::write(
        qrate.path().join("tests/last.txt"),
        &full[..full.len() - MANIFEST.len()],
    )
    .unwrap();
    let first = run(qrate.path(), "build", &[]);
    assert_eq!(first.exit_code, 0, "{:?}", first.envelope);
    assert_eq!(run(qrate.path(), "build", &[]).exit_code, 0);
    fs::write(
        qrate.path().join("tests/last.txt"),
        &full[..full.len() - MANIFEST.len() + 1],
    )
    .unwrap();
    let overflow = run(qrate.path(), "check", &[]);
    assert_eq!(overflow.exit_code, 1);
    assert_eq!(overflow.envelope.diagnostics[0].id, "input_budget");
}

#[test]
fn standalone_lint_needs_no_qrate_and_preserves_warnings() {
    let source = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("Qlirgo.toml"),
        "schema-version=2\n[qrate]\nname=\"standalone\"\nversion=\"7.4.0\"\nedition=\"2026\"\n",
    )
    .unwrap();
    fs::write(
        source.path().join("module.qli"),
        "// 雪\r\nuse std::gate::x;\r\nunitary fn identity(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    let tool = format!("--qlilint={}", env!("CARGO_BIN_EXE_qlilint"));
    let args = [
        OsString::from("lint"),
        source.path().as_os_str().to_os_string(),
        OsString::from(&tool),
    ];
    let report = qlirgo::run(&args);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(report.envelope.diagnostics[0].id, "unused_import");
    assert_eq!(
        report.envelope.diagnostics[0]
            .primary
            .as_ref()
            .unwrap()
            .path,
        "module.qli"
    );
    let mut args = args.to_vec();
    args.push(OsString::from("--deny-warnings"));
    let denied = qlirgo::run(&args);
    assert_eq!(denied.exit_code, 1);
    assert_eq!(denied.envelope.diagnostics[0].severity, "warning");
    assert!(denied.envelope.result.is_some());
}

#[test]
fn cli_misuse_is_exit_two_and_json_is_one_object() {
    for args in [
        vec!["check", "--qlilint=somewhere"],
        vec!["check", "--deny-warnings"],
        vec!["lint", "--qlilint="],
        vec!["--version", "check"],
        vec!["check", "--format=json", "--format=json"],
        vec!["build", "unexpected"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
            .args(args)
            .arg("--format=json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stderr.is_empty());
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(response["format"], "qlirgo.result");
        assert_eq!(response["version"], 2);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .args(["--help", "--format=json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        response["result"]["help"]
            .as_str()
            .unwrap()
            .contains("qlirgo lint")
    );
}

#[cfg(unix)]
fn script(directory: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = directory.join("fake-qlilint");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"))
}

#[cfg(unix)]
#[test]
fn no_qlirgo_command_invokes_cargo() {
    let qrate = qrate();
    let trap = tempfile::tempdir().unwrap();
    let marker = trap.path().join("cargo-started");
    let fake = script(
        trap.path(),
        &format!("printf called > {}\nexit 98", quoted(&marker)),
    );
    fs::rename(fake, trap.path().join("cargo")).unwrap();
    for command in ["check", "build", "test", "doc", "lint"] {
        let mut process = Command::new(env!("CARGO_BIN_EXE_qlirgo"));
        process
            .current_dir(qrate.path())
            .env("PATH", trap.path())
            .args([command, "--format=json"]);
        if command == "lint" {
            process.arg(format!("--qlilint={}", env!("CARGO_BIN_EXE_qlilint")));
        }
        let output = process.output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(if command == "test" { 1 } else { 0 }),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn symlink_inputs_and_outputs_are_rejected() {
    use std::os::unix::fs::symlink;
    let qrate = qrate();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("file"), "outside").unwrap();
    symlink(outside.path().join("file"), qrate.path().join("src/link")).unwrap();
    assert_eq!(run(qrate.path(), "check", &[]).exit_code, 1);
    fs::remove_file(qrate.path().join("src/link")).unwrap();
    symlink(outside.path(), qrate.path().join("target")).unwrap();
    let build = run(qrate.path(), "build", &[]);
    assert_eq!(build.exit_code, 1);
    assert_eq!(build.envelope.diagnostics[0].id, "unsafe_output");
    assert_eq!(
        fs::read_to_string(outside.path().join("file")).unwrap(),
        "outside"
    );
}

#[cfg(unix)]
#[test]
fn selected_tools_do_not_fall_back_and_bad_transport_is_rejected() {
    let source = tempfile::tempdir().unwrap();
    let tool = tempfile::tempdir().unwrap();
    for body in ["printf invalid", "printf error >&2\nexit 1", "exit 7"] {
        let path = script(tool.path(), body);
        let report = qlirgo::run(&[
            OsString::from("lint"),
            source.path().as_os_str().to_os_string(),
            OsString::from(format!("--qlilint={}", path.display())),
        ]);
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.envelope.diagnostics[0].category, "tool");
    }
    let report = qlirgo::run(&[
        OsString::from("lint"),
        source.path().as_os_str().to_os_string(),
        OsString::from("--qlilint=/this/path/does/not/exist"),
    ]);
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.envelope.diagnostics[0].id, "tool_missing");
}

#[cfg(unix)]
#[test]
fn closed_child_schema_identity_and_coordinates_are_checked() {
    let source = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("Qlirgo.toml"),
        "schema-version=2\n[qrate]\nname=\"standalone\"\nversion=\"7.4.0\"\nedition=\"2026\"\n",
    )
    .unwrap();
    let tool = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("module.qli"),
        "unitary fn identity(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    let frozen = FrozenSources::capture(source.path()).unwrap();
    let response_path = tool.path().join("response.json");
    let tool_path = script(tool.path(), &format!("/bin/cat {}", quoted(&response_path)));
    let digest = qlirgo_tools::snapshot::digest_path(&tool_path).unwrap();
    let valid = json!({
        "format":"qlilint.result","version":1,"command":"lint","outcome":"ok","diagnostics":[],
        "result":{"source_count":1,"source_id":frozen.source_id(),"qleisli_check":{"status":"passed","reason":null},
          "tool":{"name":"qlilint","version":qlirgo_tools::VERSION,"executable_sha256":digest,"qleisli_version":qlirgo_tools::QLEISLI_VERSION,"profile":"finite-v0"}}
    });
    let args = [
        OsString::from("lint"),
        source.path().as_os_str().to_os_string(),
        OsString::from(format!("--qlilint={}", tool_path.display())),
    ];
    fs::write(&response_path, serde_json::to_vec(&valid).unwrap()).unwrap();
    assert_eq!(qlirgo::run(&args).exit_code, 0);
    let mut variants = Vec::new();
    let mut bad = valid.clone();
    bad["extra"] = json!(true);
    variants.push(bad);
    let mut bad = valid.clone();
    bad["version"] = json!(2);
    variants.push(bad);
    let mut bad = valid.clone();
    bad["result"]["source_id"] = json!("sha256:wrong");
    variants.push(bad);
    let mut bad = valid.clone();
    bad["result"]["tool"]["profile"] = json!("unknown");
    variants.push(bad);
    let mut bad = valid.clone();
    bad["result"]["tool"]["executable_sha256"] = json!("sha256:wrong");
    variants.push(bad);
    for location in [
        json!({"path":"../module.qli","start":0,"end":1,"line":1,"column":1}),
        json!({"path":"module.qli","start":0,"end":999,"line":1,"column":1}),
        json!({"path":"module.qli","start":0,"end":1,"line":2,"column":1}),
    ] {
        let mut bad = valid.clone();
        bad["diagnostics"] = json!([{"id":"unused_import","category":"lint","severity":"warning","primary":location,"message":"advice","suggestion":null}]);
        variants.push(bad);
    }
    for response in variants {
        fs::write(&response_path, serde_json::to_vec(&response).unwrap()).unwrap();
        let report = qlirgo::run(&args);
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.envelope.diagnostics[0].id, "invalid_tool_response");
    }
}

#[cfg(unix)]
#[test]
fn filesystem_aliases_cannot_overlap_declared_roots() {
    let qrate = qrate();
    if !qrate.path().join("SRC").exists() {
        eprintln!("Case-insensitive directory aliases are unavailable on this filesystem.");
        return;
    }
    fs::create_dir(qrate.path().join("src/nested")).unwrap();
    for alias in ["SRC", "SRC/nested"] {
        let manifest = MANIFEST.replace("root = \"tests\"", &format!("root = \"{alias}\""));
        fs::write(qrate.path().join("Qlirgo.toml"), manifest).unwrap();
        for command in ["check", "build", "lint", "fmt", "doc", "test"] {
            let report = run(qrate.path(), command, &[]);
            assert_eq!(
                report.exit_code, 1,
                "{command}: {alias}: {:?}",
                report.envelope
            );
            assert_eq!(report.envelope.diagnostics[0].id, "invalid_manifest");
            assert!(report.envelope.result.is_none());
        }
        assert!(!qrate.path().join("target").exists());
    }
}

#[cfg(unix)]
#[test]
fn filesystem_aliases_cannot_capture_reserved_output_directories() {
    let qrate = qrate();
    fs::create_dir_all(qrate.path().join("TARGET/input")).unwrap();
    if !qrate.path().join("target").exists() {
        eprintln!("Case-insensitive directory aliases are unavailable on this filesystem.");
        return;
    }
    fs::write(
        qrate.path().join("TARGET/input/generated.rs"),
        "generated output",
    )
    .unwrap();
    for alias in ["TARGET", "TARGET/input"] {
        let manifest = MANIFEST.replace("root = \"docs\"", &format!("root = \"{alias}\""));
        fs::write(qrate.path().join("Qlirgo.toml"), manifest).unwrap();
        for command in ["check", "build", "lint", "fmt", "doc", "test"] {
            let report = run(qrate.path(), command, &[]);
            assert_eq!(
                report.exit_code, 1,
                "{command}: {alias}: {:?}",
                report.envelope
            );
            assert_eq!(report.envelope.diagnostics[0].id, "invalid_manifest");
            assert!(report.envelope.result.is_none());
        }
        assert!(!qrate.path().join("TARGET/qlirgo").exists());
        assert!(!qrate.path().join("TARGET/qlidoc").exists());
        assert_eq!(
            fs::read_to_string(qrate.path().join("TARGET/input/generated.rs")).unwrap(),
            "generated output"
        );
    }
}

#[cfg(unix)]
#[test]
fn distinct_case_sensitive_directories_are_not_rejected_by_spelling() {
    let qrate = qrate();
    fs::create_dir(qrate.path().join("TARGET")).unwrap();
    if qrate.path().join("target").exists() {
        eprintln!("Distinct case-sensitive directory names are unavailable on this filesystem.");
        return;
    }
    fs::write(
        qrate.path().join("Qlirgo.toml"),
        MANIFEST.replace("root = \"docs\"", "root = \"TARGET\""),
    )
    .unwrap();
    assert_eq!(run(qrate.path(), "check", &[]).exit_code, 0);
    assert_eq!(run(qrate.path(), "build", &[]).exit_code, 0);
}

#[cfg(unix)]
#[test]
fn build_metadata_keeps_the_project_captured_before_native_checking() {
    let qrate = qrate();
    fs::write(
        qrate.path().join("src/main.qli"),
        "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}",
    )
    .unwrap();
    let stages = tempfile::tempdir().unwrap();
    let tool = tempfile::tempdir().unwrap();
    let mutation = tool.path().join("changed-manifests");
    let kernel = fs::canonicalize(
        std::env::var_os("QLEISLI_KERNEL").expect("runtime tests require an actual native checker"),
    )
    .unwrap();
    // Change only the child's private materialization before delegating every
    // request to the real checker. Captured user inputs remain untouched.
    let wrapper = script(
        tool.path(),
        &format!(
            r#"set -eu
if [ ! -e {mutation} ]; then
    /usr/bin/find {stages} -type f -name Qlirgo.toml -exec /bin/sh -c '
        log=$1
        shift
        for path do
            printf "%s\n" "schema-version=2" "[qrate]" "edition=\"2027\"" > "$path"
            printf "%s\n" "$path" >> "$log"
        done
    ' sh {mutation} {{}} +
fi
exec {kernel} "$@""#,
            mutation = quoted(&mutation),
            stages = quoted(stages.path()),
            kernel = quoted(&kernel),
        ),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_qlirgo"))
        .current_dir(qrate.path())
        .env("TMPDIR", stages.path())
        .env("QLEISLI_KERNEL", &wrapper)
        .args(["build", "--format=json"])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let changed = fs::read_to_string(mutation).unwrap();
    assert!(
        !changed.is_empty(),
        "the hostile checker must change a staged manifest"
    );
    for path in changed.lines() {
        assert!(Path::new(path).starts_with(stages.path()));
    }
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["outcome"], "ok");
    let result = &response["result"];
    assert_eq!(result["qleisli_check"]["status"], "passed");
    assert!(result["native_decisions"]["count"].as_u64().unwrap() > 0);
    assert_eq!(result["native_decisions"]["complete"], true);
    assert_eq!(
        result["native_decisions"]["entry_request_checked"],
        Value::Null
    );
    assert_eq!(result["effective_std"]["std"]["edition"], "2026");
    let artifact = qrate.path().join(result["artifact_path"].as_str().unwrap());
    assert_eq!(
        fs::read_to_string(qrate.path().join("Qlirgo.toml")).unwrap(),
        MANIFEST
    );
    assert_eq!(
        fs::read_to_string(artifact.join("snapshot/Qlirgo.toml")).unwrap(),
        MANIFEST
    );
    let index: Value =
        serde_json::from_slice(&fs::read(artifact.join("module-index.json")).unwrap()).unwrap();
    assert_eq!(
        index,
        json!([{"name":"main","path":"main.qli","declarations":[{"name":"identity","kind":"unitary"}]}])
    );
}

#[test]
fn lint_manifest_locations_are_checked_and_restored_for_both_selections() {
    let project = qrate();
    let src = project.path().join("src");
    fs::create_dir(src.join("sub")).unwrap();
    fs::write(
        src.join("sub/Qargo.toml"),
        "schema-version=2\n[qrate\nedition=\"2026\"\n",
    )
    .unwrap();
    fs::write(src.join("sub/f.qli"), "fn f(b: Bit) -> Bit { b }").unwrap();
    let tool = concat!("--qlilint=", env!("CARGO_BIN_EXE_qlilint"));
    for (report, label) in [
        (run(project.path(), "lint", &[tool]), "src/sub/Qargo.toml"),
        (
            qlirgo::run(&["lint".into(), src.into_os_string(), tool.into()]),
            "sub/Qargo.toml",
        ),
    ] {
        let diagnostic = &report.envelope.diagnostics[0];
        assert_eq!(diagnostic.id, "project", "{diagnostic:?}");
        assert_eq!(diagnostic.primary.as_ref().unwrap().path, label);
        assert!(
            diagnostic
                .message
                .starts_with(&format!("{label}: invalid Qargo.toml"))
        );
    }
}

#[cfg(unix)]
#[test]
fn lint_config_accepts_a_parent_alias_but_rejects_a_leaf_symlink() {
    use std::os::unix::fs::symlink;
    let project = qrate();
    let root = project.path();
    fs::create_dir(root.join("real")).unwrap();
    fs::write(root.join("real/lint.json"), r#"{"version":1}"#).unwrap();
    symlink("real", root.join("alias")).unwrap();
    symlink("lint.json", root.join("real/link.json")).unwrap();
    for (binary, input) in [
        (env!("CARGO_BIN_EXE_qlirgo"), "lint"),
        (env!("CARGO_BIN_EXE_qlilint"), "src"),
    ] {
        let invoke = |path: &str, code| {
            let output = Command::new(binary)
                .current_dir(root)
                .arg(input)
                .arg("--format=json")
                .arg(format!("--lint-config={path}"))
                .output()
                .unwrap();
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(output.status.code(), Some(code), "{report}");
            report
        };
        let direct = invoke("real/lint.json", 0);
        let alias = invoke("alias/lint.json", 0);
        assert!(alias["result"]["lint_config_id"].is_string());
        assert_eq!(
            alias["result"]["lint_config_id"],
            direct["result"]["lint_config_id"]
        );
        let bad = invoke("alias/link.json", 1);
        assert_eq!(bad["diagnostics"][0]["id"], "invalid_lint_config");
        assert!(
            bad["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains("link.json")
        );
    }
}
