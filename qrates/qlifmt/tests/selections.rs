use super::*;
use serde_json::Value;

fn result(output: Output, code: i32) -> Value {
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(code), "{value}");
    value
}

fn replay(input: &str, report: &Value) -> String {
    let mut bytes = input.as_bytes().to_vec();
    let mut limit = bytes.len();
    for edit in report["edits"].as_array().unwrap().iter().rev() {
        let a = edit["start"].as_u64().unwrap() as usize;
        let b = edit["end"].as_u64().unwrap() as usize;
        assert!(a <= b && b <= limit);
        for pos in [a, b] {
            assert!(input.is_char_boundary(pos));
            assert!(!(input[..pos].ends_with('\r') && input[pos..].starts_with('\n')));
        }
        bytes.splice(a..b, edit["replacement"].as_str().unwrap().bytes());
        limit = a;
    }
    String::from_utf8(bytes).unwrap()
}

#[test]
fn disjoint_quantum_ranges_replay_once_with_crlf_and_external_references() {
    let dir = root(&[]);
    let input=r#"/// 論理 λ
pub unitary fn apply_pair[const U:Op<Bit,Phase>,const V:Op<Bit>](q:Q<Bit>)->Q<Bit> requires Applicable(U),Adjointable(U),Controllable(V){
let q=apply[conjugate_op(tensor_op(checked_op(provider,Phase),controlled(V)),then_op(power(U,2),adjoint(V)))](q);
q}
// preserve π
fn outside(b:Bit)->Bit{b}
/// Coherent branches
unitary fn choose(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{
qmatch(s,q){1=>then_op(power(x,2),adjoint(z)),/* ζ */0=>{qif(s,q){0=>z,1=>x}}}}
use partner::gates::provider;
"#.replace('\n',"\r\n");
    let args = [
        "--line-range=9:9",
        "--line-range=2:2",
        "--format=json",
        "--edits",
        "--emit=diff",
    ];
    let editable = result(buffer(dir.path(), input.as_bytes(), &args), 0);
    let r = &editable["result"];
    let candidate = replay(&input, r);
    assert_eq!(candidate, r["formatted"]);
    assert_eq!(
        r["selection_summary"],
        serde_json::json!({
        "requests":2,"regions":2,"requested_lines":2,"extra_lines":5,"edits":2})
    );
    assert_eq!(
        r["selection"]["requests"][0]["reason"],
        "attached_documentation"
    );
    assert!(candidate.contains("// preserve π\r\nfn outside(b:Bit)->Bit{b}\r\n"));
    assert!(candidate.ends_with("use partner::gates::provider;\r\n"));
    assert!(candidate.contains("controlled(V)") && candidate.contains("adjoint(V)"));
    assert!(candidate.contains("/* ζ */") && candidate.contains("qmatch (s, q)"));
    assert!(!candidate.replace("\r\n", "").contains('\n'));
    let mut check = args.to_vec();
    check.push("--check");
    let ci = result(buffer(dir.path(), input.as_bytes(), &check), 1);
    for key in [
        "edits",
        "diff",
        "selection",
        "preview_id",
        "formatted_source_id",
        "format_config",
    ] {
        assert_eq!(ci["result"][key], r[key], "{key}");
    }
    let mut mapped = Vec::new();
    for region in r["selection"]["regions"].as_array().unwrap() {
        let start = region["formatted"]["start"].as_u64().unwrap() as usize;
        let line = 1 + candidate[..start].bytes().filter(|&b| b == b'\n').count();
        mapped.push(format!("--line-range={line}:{line}"));
    }
    let repeat = result(
        buffer(
            dir.path(),
            candidate.as_bytes(),
            &[
                &mapped[0],
                &mapped[1],
                "--format=json",
                "--check",
                "--edits",
            ],
        ),
        0,
    );
    assert_eq!(repeat["result"]["edits"], serde_json::json!([]));
    assert_eq!(repeat["result"]["formatted"], candidate);
}

#[test]
fn overlapping_expansions_and_width_sensitive_comments_stay_stable() {
    let dir = root(&[]);
    let text = format!(
        "fn a(b: Bit) -> Bit {{\nlet x = /* {} */ b;\nx\n}}\n",
        "λ".repeat(85)
    );
    let both = [
        "--line-range=2:2",
        "--line-range=4:4",
        "--edits",
        "--format=json",
    ];
    let r = result(buffer(dir.path(), text.as_bytes(), &both), 0);
    let formatted = replay(&text, &r["result"]);
    assert_eq!(r["result"]["selection_summary"]["regions"], 1);
    assert_eq!(
        r["result"]["selection"]["requests"][0]["reason"],
        "complete_statement"
    );
    assert_eq!(
        replay(
            &formatted,
            &result(buffer(dir.path(), formatted.as_bytes(), &both), 0)["result"]
        ),
        formatted
    );
    for op in ["<", ">"] {
        let body = format!("{{ if static n {op} m {{ b }} else {{ b }} }}");
        let input = format!(
            "fn v[const n: Nat, const m: Nat](b: Bit) -> Bit {body}\n\nfn g(b:Bit)->Bit{{b}}\n"
        );
        for width in [body.len() - 1, body.len()] {
            let config = format!("--config-option=single_line_fn_max_width={width}");
            let first = result(
                buffer(
                    dir.path(),
                    input.as_bytes(),
                    &[
                        "--line-range=1:1",
                        "--line-range=3:3",
                        &config,
                        "--format=json",
                        "--edits",
                    ],
                ),
                0,
            );
            assert_eq!(
                replay(&input, &first["result"]).contains(&body),
                width == body.len()
            );
        }
    }
}

#[test]
fn apply_rechecks_the_whole_source_config_options_and_requested_ranges() {
    let text = "fn a(b:Bit)->Bit{b}\n// unselected\nfn c(b:Bit)->Bit{b}\n";
    let dir = root(&[
        ("main.qli", text),
        ("qlifmt.toml", "max_width = 90\n"),
        ("other.qli", text),
    ]);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_qlifmt"))
            .current_dir(dir.path())
            .args(["main.qli", "--format=json", "--line-range=1:1"])
            .args(args)
            .output()
            .unwrap()
    };
    let r = result(run(&["--line-range=3:3", "--edits"]), 0);
    let expected = replay(text, &r["result"]);
    let id = format!(
        "--apply-preview={}",
        r["result"]["preview_id"].as_str().unwrap()
    );
    let args = ["--line-range=3:3", &id];
    let elsewhere = root(&[("main.qli", text), ("qlifmt.toml", "max_width = 90\n")]);
    let attempted = Command::new(env!("CARGO_BIN_EXE_qlifmt"))
        .current_dir(elsewhere.path())
        .args(["main.qli", "--format=json", "--line-range=1:1"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result(attempted, 1)["diagnostics"][0]["id"],
        "stale_preview"
    );
    assert_eq!(
        fs::read_to_string(elsewhere.path().join("main.qli")).unwrap(),
        text
    );
    let file = dir.path().join("main.qli");
    let cfg = dir.path().join("qlifmt.toml");
    let stale = |args: &[&str]| {
        let before = fs::read(&file).unwrap();
        let failure = result(run(args), 1);
        let msg = &failure["diagnostics"][0];
        assert_eq!(msg["id"], "stale_preview");
        assert!(msg["message"].as_str().unwrap().contains("main.qli"));
        assert!(msg["message"].as_str().unwrap().contains("--edits"));
        assert_eq!(fs::read(&file).unwrap(), before);
    };
    stale(&["--line-range=2:3", &id]);
    stale(&[args[0], args[1], "--style=legacy"]);
    fs::write(&cfg, "max_width = 90\n# same value\n").unwrap();
    stale(&args);
    fs::write(&cfg, "max_width = 90\n").unwrap();
    fs::write(&file, text.replace("unselected", "changed")).unwrap();
    stale(&args);
    fs::write(&file, text).unwrap();
    for invalid in [
        &["--line-range=1:3", "--edits"][..],
        &["--line-range=3:3"],
        &["--line-range=3:3", "--edits", &id],
    ] {
        result(run(invalid), 2);
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    result(run(&args), 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);
    assert_eq!(
        fs::read_to_string(dir.path().join("other.qli")).unwrap(),
        text
    );
    stale(&args);
}

#[test]
fn reject_unbounded_requests_and_partial_syntax_before_issuing_a_plan() {
    let dir = root(&[]);
    let args: Vec<_> = (1..=65).map(|i| format!("--line-range={i}:{i}")).collect();
    let mut all: Vec<_> = args.iter().map(String::as_str).collect();
    all.extend(["--edits", "--format=json"]);
    result(buffer(dir.path(), b"", &all), 2);
    let bad = b"fn a(b:Bit)->Bit{b}\nfn b(q:Bit)->Bit{q}\nfn c(\n";
    let failed = result(
        buffer(
            dir.path(),
            bad,
            &[
                "--line-range=1:1",
                "--line-range=2:2",
                "--edits",
                "--format=json",
            ],
        ),
        1,
    );
    assert!(failed["result"]["edits"].is_null());
    assert!(failed["result"]["preview_id"].is_null());
}
