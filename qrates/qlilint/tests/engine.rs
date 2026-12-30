use std::ffi::OsString;
use std::fs;
use std::process::Command;

use qlilint_engine::qlilint;
use qlilint_engine::report::{Diagnostic, Envelope, Report};
use tempfile::TempDir;

const APPLY: &str =
    "unitary fn apply[const U:Op<Bit>](q:Q<Bit>)->Q<Bit> requires Applicable(U){U(q)}";

fn root(files: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("Qlirgo.toml"),
        "schema-version=2\n[qrate]\nname=\"standalone\"\nversion=\"7.4.0\"\nedition=\"2026\"\n",
    )
    .unwrap();
    for (path, source) in files {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    root
}

fn lint(files: &[(&str, &str)], deny: bool) -> Report {
    let root = root(files);
    let mut args = vec![root.path().as_os_str().to_owned()];
    if deny {
        args.push(OsString::from("--deny-warnings"));
    }
    qlilint::run(&args)
}

fn lint_with_policy(files: &[(&str, &str)], policy: &str) -> Report {
    let root = root(files);
    let config = root.path().join("lint.json");
    fs::write(&config, policy).unwrap();
    qlilint::run(&[
        root.path().as_os_str().to_owned(),
        OsString::from("--lint-config"),
        config.into_os_string(),
    ])
}

fn assert_denied_qualified_calls(files: &[(&str, &str)], expected: &[(usize, &str)]) {
    let report = lint_with_policy(
        files,
        r#"{"version":1,"settings":[{"kind":"rule","id":"absolute_paths","level":"deny"}]}"#,
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let calls = report
        .envelope
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.id == "absolute_paths")
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "error");
            let location = diagnostic.primary.as_ref().unwrap();
            let (file, source) = files[0];
            assert_eq!(location.path, file);
            (location.line, &source[location.start..location.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(calls, expected);
}

fn warnings(report: &Report) -> &[Diagnostic] {
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(report.envelope.outcome, "ok");
    for diagnostic in &report.envelope.diagnostics {
        assert_eq!(diagnostic.category, "lint");
        assert_eq!(diagnostic.severity, "warning");
        assert!(diagnostic.suggestion.is_some());
        let policy = qlilint_engine::rules::find(&diagnostic.id).expect("catalogued lint rule");
        assert_eq!(diagnostic.severity, policy.default_severity);
        assert_eq!(policy.promotion, qlilint_engine::rules::Promotion::Advisory);
    }
    &report.envelope.diagnostics
}

#[test]
fn expanded_catalog_lints_bind_exact_spans_and_ignore_nearby_controls() {
    let bits = r#"
struct Pair { first: Bit, second: Bit }
fn factor(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) xor (c and a) }
classical fn basis_factor(a: Bit, b: Bit, c: Bit) -> Bit { (b and a) xor (a and c) }
fn disjoint(a: Bit, b: Bit, c: Bit, d: Bit) -> Bit { (a and b) xor (c and d) }
fn identical(a: Bit, b: Bit) -> Bit { (a and b) xor (b and a) }
fn absorb_and(a: Bit, b: Bit) -> Bit { a and (b xor a) }
classical fn absorb_xor(a: Bit, b: Bit) -> Bit { (b and a) xor a }
fn contradiction(a: Bit, b: Bit) -> Bit { a and (b and not a) }
classical fn basis_contradiction(a: Bit, b: Bit) -> Bit { (not a and b) and a }
fn distinct_operand(a: Bit, b: Bit, c: Bit) -> Bit { a and (not c and b) }
classical fn flip(b: Bit) -> Bit { not b }
fn computed(a: Bit, b: Bit) -> Bit { flip(a) and (a xor b) }
classical fn both_negated(a: Bit, b: Bit) -> Bit { (not a) xor (not b) }
fn both_calls_negated(a: Bit, b: Bit) -> Bit { (not flip(a)) xor (not flip(b)) }
fn just_one_negated(a: Bit, b: Bit) -> Bit { a xor not b }
fn toggle(a: Bit, b: Bit) -> Bit { if a { not b } else { b } }
fn inverse_toggle(a: Bit, b: Bit) -> Bit { if a { b } else { not b } }
fn fixed_one(a: Bit) -> Bit { if a { a } else { not a } }
fn fixed_zero(a: Bit) -> Bit { if a { not a } else { a } }
fn block_result(a: Bit, b: Bit) -> Bit { if a { let answer=not b; answer } else { b } }
fn field(a: Bit, b: Bit) -> Bit { Pair { first: a, second: b }.first }
classical fn basis_field(a: Bit, b: Bit) -> Bit { Pair { first: a, second: b }.second }
fn record_with_call(a: Bit, b: Bit) -> Bit { Pair { first: a, second: flip(b) }.first }
fn stored_record(r: Pair) -> Bit { r.first }
"#;
    let statics = r#"
static fn nested() -> Nat { (2 + 3) * 4 }
static fn simple_literal() -> Nat { 2 + 3 }
static fn twice[const n: Nat]() -> Nat { n + n }
static fn different[const a: Nat, const b: Nat]() -> Nat { a + b }
static fn unused_argument[const input_size: Nat]() -> Nat { 2 }
static fn deliberate[const _size: Nat]() -> Nat { 2 }
unitary fn type_uses_parameter[const n: Nat](q: Q<Bits<n>>) -> Q<Bits<n>> { q }
unitary fn requirement_uses_parameter[const U: Op<Bit>](q: Q<Bit>) -> Q<Bit> requires Applicable(U) { q }
fn affine[const n: Nat](b: Bit) -> Bit { if static n + 1 < 2 + n { b } else { not b } }
fn incomparable[const n: Nat, const m: Nat](b: Bit) -> Bit { if static n + 1 < m + 2 { b } else { not b } }
fn bound[const n: Nat](b: Bit) -> Bit { if static n <= 4294967295 { b } else { not b } }
fn reverse_bound[const n: Nat](b: Bit) -> Bit { if static 4294967295 < n { b } else { not b } }
fn exact_bound[const n: Nat](b: Bit) -> Bit { if static n == 4294967295 { b } else { not b } }
fn static_same[const n: Nat](b: Bit) -> Bit { if static n == 0 { b } else { b } }
fn single_iteration(b: Bit) -> Bit { for static _i in 2..3 carry next = b {yield not next;} }
unitary fn single_quantum(q: Q<Bit>) -> Q<Bit> { qfor static _i in 1..2 carry next = q {yield h(next);} }
fn unchanged(b: Bit) -> Bit { for static _j in 0..1 carry next = b {yield next;} }
fn symbolic[const n: Nat](b: Bit) -> Bit { for static _i in 0..n carry next = b {yield not next;} }
fn index_unused(b: Bit) -> Bit { for static iteration in 0..2 carry next = b {yield not next;} }
fn index_used(b: Bit) -> Bit { for static i in 0..2 carry next = b {yield if static i == 0 { not next } else { next };} }
fn local_used[const n: Nat](b: Bit) -> Bit { static let dimension = n; if static dimension == 0 { b } else { not b } }
fn local_unused[const n: Nat](b: Bit) -> Bit { static let dead_size = n; b }
fn local_deliberate(b: Bit) -> Bit { static let _size = 3; b }
"#;
    let expected = [
        ("bit_factor_common_operand", "(a and b) xor (c and a)"),
        ("bit_factor_common_operand", "(b and a) xor (a and c)"),
        ("bit_mixed_absorption", "a and (b xor a)"),
        ("bit_mixed_absorption", "(b and a) xor a"),
        ("bit_nested_complement", "a and (b and not a)"),
        ("bit_nested_complement", "(not a and b) and a"),
        ("bit_xor_negated_operands", "(not a) xor (not b)"),
        (
            "bit_xor_negated_operands",
            "(not flip(a)) xor (not flip(b))",
        ),
        ("if_bit_xor", "if a { not b } else { b }"),
        ("if_bit_xor", "if a { b } else { not b }"),
        ("if_fixed_bit_result", "if a { a } else { not a }"),
        ("if_fixed_bit_result", "if a { not a } else { a }"),
        (
            "immediate_record_projection",
            "Pair { first: a, second: b }.first",
        ),
        (
            "immediate_record_projection",
            "Pair { first: a, second: b }.second",
        ),
        ("nested_literal_static_arithmetic", "(2 + 3) * 4"),
        ("single_iteration_static_fold", "2..3"),
        ("single_iteration_static_fold", "1..2"),
        ("static_affine_comparison", "n + 1 < 2 + n"),
        ("static_if_same_result", "if static n == 0 { b } else { b }"),
        ("static_nat_upper_bound_comparison", "n <= 4294967295"),
        ("static_nat_upper_bound_comparison", "4294967295 < n"),
        ("static_repeated_addend", "n + n"),
        ("unused_static_fold_index", "iteration"),
        ("unused_static_local", "dead_size"),
        ("unused_static_parameter", "input_size"),
    ];
    let files = [("bits.qli", bits), ("statics.qli", statics)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let ids: std::collections::BTreeSet<_> = expected.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), 16);
    let settings = ids
        .iter()
        .map(|id| {
            serde_json::json!({
                "kind": "rule", "id": id, "level": "warn",
            })
        })
        .collect::<Vec<_>>();
    let config = serde_json::json!({"version": 1, "settings": settings});
    let report = lint_with_policy(&files, &config.to_string());
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let mut actual = report
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "warning");
            assert_eq!(diagnostic.category, "lint");
            assert!(diagnostic.suggestion.is_some());
            let location = diagnostic.primary.as_ref().unwrap();
            let (_, source) = files
                .iter()
                .find(|(path, _)| *path == location.path)
                .unwrap();
            (
                diagnostic.id.as_str(),
                &source[location.start..location.end],
            )
        })
        .collect::<Vec<_>>();
    let mut expected = expected;
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn opt_in_complexity_rules_cover_bit_complements_empty_folds_and_literal_zero_powers() {
    let source = r#"
unitary fn apply[const U:Op<Bit>](q:Q<Bit>)->Q<Bit> requires Applicable(U){U(q)}
fn fixed_and(b:Bit)->Bit{b and (not b)}
fn fixed_xor(b:Bit)->Bit{(not b) xor b}
classical fn basis_fixed(b:Bit)->Bit{b xor (not b)}
classical fn flip_bit(b:Bit)->Bit{not b}
classical fn calls(b:Bit)->Bit{flip_bit(b) xor not flip_bit(b)}
fn unrelated(a:Bit,b:Bit)->Bit{a and not b}
fn literal()->Bit{1 xor not 1}
fn ordinary_empty(b:Bit)->Bit{for static k in 3..3 carry v=b {yield not v;}}
unitary fn quantum_empty(q:Q<Bit>)->Q<Bit>{qfor static k in 0..0 carry r=x(q) {yield z(r);}}
fn one_iteration(b:Bit)->Bit{for static k in 0..1 carry v=b {yield not v;}}
fn symbolic[const n:Nat](b:Bit)->Bit{for static k in 0..n carry v=b {yield not v;}}
unitary fn direct_zero(q:Q<Bit>)->Q<Bit>{power(x, 0)(z(q))}
unitary fn static_zero(q:Q<Bit>)->Q<Bit>{apply[power(z, 0)](q)}
unitary fn exponent_zero(q:Q<Bit>)->Q<Bit>{power(x, 2^0)(q)}
unitary fn computed_zero(q:Q<Bit>)->Q<Bit>{power(x, 1 - 1)(q)}
"#;
    let files = [("main.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"bit_complement","level":"warn"},
        {"kind":"rule","id":"empty_static_fold","level":"warn"},
        {"kind":"rule","id":"redundant_repeat_zero","level":"warn"}
    ]}"#;
    let report = lint_with_policy(&files, policy);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let diagnostics = &report.envelope.diagnostics;
    let reported = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "warning");
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(span.path, "main.qli");
            (diagnostic.id.as_str(), &source[span.start..span.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(
        reported,
        [
            ("bit_complement", "b and (not b)"),
            ("bit_complement", "(not b) xor b"),
            ("bit_complement", "b xor (not b)"),
            ("empty_static_fold", "3..3"),
            ("empty_static_fold", "0..0"),
            ("redundant_repeat_zero", "power(x, 0)"),
            ("redundant_repeat_zero", "power(z, 0)"),
        ]
    );
    assert!(diagnostics[0].message.ends_with("literal 0."));
    assert!(diagnostics[1].message.ends_with("literal 1."));
    assert!(
        diagnostics[4]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("preserve evaluation of the initial carry")
    );
    assert!(
        diagnostics[5]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("Preserve evaluation of any applied input")
    );

    let invalid = "unitary fn bad(q:Q<Bit>)->Q<Bit>{power(missing, 0)(q)}";
    let rejected = lint_with_policy(&[("main.qli", invalid)], policy);
    assert_eq!(rejected.exit_code, 1, "{:?}", rejected.envelope);
    assert_eq!(
        rejected.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "failed"
    );
    assert!(!rejected.envelope.diagnostics.is_empty());
    assert!(
        rejected
            .envelope
            .diagnostics
            .iter()
            .all(|item| item.category == "compiler")
    );
}

#[test]
fn opt_in_rules_find_nested_bit_repetition_zero_bounds_and_unchanged_carries() {
    let source = r#"
fn repeated_and(a:Bit,b:Bit)->Bit{a and (b and a)}
fn repeated_xor(a:Bit,b:Bit)->Bit{(a xor b) xor a}
classical fn basis_xor(a:Bit,b:Bit)->Bit{b xor (b xor a)}
classical fn basis_and(a:Bit,b:Bit)->Bit{(a and b) and b}
fn mix(a:Bit,b:Bit)->Bit{a and (b xor a)}
fn already_equal(a:Bit,b:Bit)->Bit{b xor (a xor a)}
fn independent(a:Bit,b:Bit,c:Bit)->Bit{a and (b and c)}
observe fn measured(a:Bit,q:Q<Bit>)->Bit{a xor (measure_z(q) xor a)}
fn ge[const n:Nat](b:Bit)->Bit{if static n >= 0 {b}else{not b}}
fn lt[const n:Nat](b:Bit)->Bit{if static n < 0 {b}else{not b}}
fn le[const n:Nat](b:Bit)->Bit{if static 0 <= n {b}else{not b}}
fn gt[const n:Nat](b:Bit)->Bit{if static 0 > n {b}else{not b}}
fn equal[const n:Nat](b:Bit)->Bit{if static n == 0 {b}else{not b}}
fn positive[const n:Nat](b:Bit)->Bit{if static n > 0 {b}else{not b}}
fn local(b:Bit)->Bit{static let n=2;if static n >= 0 {b}else{not b}}
fn require_nonnegative[const n:Nat](b:Bit)->Bit requires n >= 0 {b}
fn computed[const n:Nat](b:Bit)->Bit{if static (n + 1) >= 0 {b}else{not b}}
fn ordinary(b:Bit)->Bit{for static k in 1..3 carry value=b {yield value;}}
unitary fn quantum(q:Q<Bit>)->Q<Bit>{qfor static k in 0..1 carry owner=x(q) {yield owner;}}
fn empty(b:Bit)->Bit{for static k in 0..0 carry value=b {yield value;}}
fn symbolic[const n:Nat](b:Bit)->Bit{for static k in 0..n carry value=b {yield value;}}
fn transformed(b:Bit)->Bit{for static k in 0..1 carry value=b {yield not value;}}
fn rebound(b:Bit)->Bit{for static k in 0..1 carry value=b {let value=not value;yield value;}}
"#;
    let files = [("main.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"nested_bit_repetition","level":"warn"},
            {"kind":"rule","id":"static_nat_zero_comparison","level":"warn"},
            {"kind":"rule","id":"unchanged_static_fold_carry","level":"warn"},
            {"kind":"rule","id":"empty_static_fold","level":"warn"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let diagnostics = &report.envelope.diagnostics;
    let actual = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.category, "lint");
            assert_eq!(diagnostic.severity, "warning");
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(span.path, "main.qli");
            (diagnostic.id.as_str(), &source[span.start..span.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            ("nested_bit_repetition", "a and (b and a)"),
            ("nested_bit_repetition", "(a xor b) xor a"),
            ("nested_bit_repetition", "b xor (b xor a)"),
            ("nested_bit_repetition", "(a and b) and b"),
            ("static_nat_zero_comparison", "n >= 0"),
            ("static_nat_zero_comparison", "n < 0"),
            ("static_nat_zero_comparison", "0 <= n"),
            ("static_nat_zero_comparison", "0 > n"),
            ("static_nat_zero_comparison", "n >= 0"),
            ("unchanged_static_fold_carry", "value"),
            ("unchanged_static_fold_carry", "owner"),
            ("empty_static_fold", "0..0"),
        ]
    );
    assert!(diagnostics[0].message.contains("`a` twice"));
    assert!(diagnostics[2].message.contains("`b` cancel"));
    for diagnostic in [&diagnostics[4], &diagnostics[6], &diagnostics[8]] {
        assert!(diagnostic.message.ends_with("first static branch."));
    }
    for diagnostic in [&diagnostics[5], &diagnostics[7]] {
        assert!(diagnostic.message.ends_with("second static branch."));
    }
    assert!(
        diagnostics[10]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("Preserve evaluation of the initial carry and any ownership transitions")
    );
}

#[test]
fn opt_in_rules_cover_fixed_branch_values_coherent_arms_and_static_arithmetic() {
    let source = r#"
fn known_true(flag:Bit,other:Bit)->Bit{if flag{flag}else{other}}
fn known_false(flag:Bit)->Bit{if flag{1}else{flag}}
fn same(flag:Bit)->Bit{if flag{flag}else{flag}}
fn shadowed(flag:Bit,other:Bit)->Bit{if flag{let flag=other;flag}else{0}}
fn different_bit(flag:Bit,other:Bit)->Bit{if flag{other}else{0}}
observe fn computed(q:Q<Bit>,flag:Bit)->Bit{if measure_z(q){flag}else{0}}
static fn size()->Nat{2}
static fn zero_right[const n:Nat]()->Nat{n * 0}
static fn zero_left()->Nat{0 * size()}
static fn literal()->Nat{3 * 0}
static fn identity[const n:Nat]()->Nat{n * 1}
static fn difference[const n:Nat]()->Nat{n - n}
static fn repeated_call()->Nat{size() - size()}
fn local(b:Bit)->Bit{static let n=2;if static (n - n) == 0 {b}else{not b}}
unitary fn same_if(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qif(s,q){0=>std::gate::x,1=>std::gate::x}}
unitary fn same_match(s:Q<Bits<2>>,q:Q<Bit>)->(Q<Bits<2>>,Q<Bit>){qmatch(s,q){3=>x,1=>x,0=>x,2=>x}}
unitary fn different_match(s:Q<Bits<2>>,q:Q<Bit>)->(Q<Bits<2>>,Q<Bit>){qmatch(s,q){0=>x,1=>x,2=>z,3=>x}}
unitary fn aliases(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qif(s,q){0=>x,1=>std::gate::x}}
unitary fn inline_block(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qmatch(s,q){0=>x,1=>{x(q)}}}
unitary fn composed(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qmatch(s,q){0=>then_op(x,z),1=>then_op(x,z)}}
"#;
    let files = [("main.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"coherent_same_arms","level":"warn"},
            {"kind":"rule","id":"if_known_bit_branch","level":"warn"},
            {"kind":"rule","id":"static_multiply_zero","level":"warn"},
            {"kind":"rule","id":"static_self_subtraction","level":"warn"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let diagnostics = report.envelope.diagnostics;
    let actual = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "warning");
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(span.path, "main.qli");
            (diagnostic.id.as_str(), &source[span.start..span.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            ("if_known_bit_branch", "flag"),
            ("if_known_bit_branch", "flag"),
            ("static_multiply_zero", "n * 0"),
            ("static_multiply_zero", "0 * size()"),
            ("static_self_subtraction", "n - n"),
            ("static_self_subtraction", "(n - n)"),
            (
                "coherent_same_arms",
                "qif(s,q){0=>std::gate::x,1=>std::gate::x}"
            ),
            ("coherent_same_arms", "qmatch(s,q){3=>x,1=>x,0=>x,2=>x}"),
        ]
    );
    assert!(diagnostics[0].message.ends_with("as 1."));
    assert!(diagnostics[1].message.ends_with("as 0."));
    assert!(
        diagnostics[3]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("checked evaluation")
    );
    assert!(
        diagnostics[6]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("Preserve coherent control")
    );
}

#[test]
fn targeted_advisories_use_checked_source_and_preserve_conservative_controls() {
    let source = r#"enum Only { Item }
enum Two { First, Second }
fn single(selector:Only,b:Bit)->Bit{match selector {Only::Item=>{let v=b;not v}}}
classical fn single_basis(selector:Only,b:Bit)->Bit{match selector {Only::Item=>b}}
observe fn select(q:Q<Bit>)->Only{let _=measure_z(q);Only::Item}
observe fn measured(q:Q<Bit>)->Bit{match select(q) {Only::Item=>1}}
fn literal()->Bit{match Only::Item {Only::Item=>1}}
fn two(selector:Two)->Bit{match selector {Two::First=>0,Two::Second=>1}}
fn repeated(flag:Bit,b:Bit)->Bit{if flag{if flag{b}else{1}}else{if flag{0}else{b}}}
fn changed(flag:Bit,b:Bit)->Bit{if flag{if b{b}else{1}}else{0}}
fn shadow(flag:Bit,b:Bit)->Bit{if flag{let flag=b;if flag{b}else{1}}else{0}}
static fn arithmetic()->Nat{(2 + 3) * (10 - 4)}
static fn multiply()->Nat{6 * 7}
static fn symbolic[const n:Nat]()->Nat{n + 1}
fn spare(bit:Bit,_kept:Bit,unused_bits:Bits<2>,unused_unit:Unit)->Bit{bit}
classical fn spare_basis(ignored:Bit)->Bit{1}
fn tuple((first,second):(Bit,Bit))->Bit{first}
fn shadowed(ambiguous:Bit,b:Bit)->Bit{let ambiguous=b;ambiguous}
fn nominal(e:Only)->Bit{1}
"#;
    assert!(warnings(&lint(&[("main.qli", source)], false)).is_empty());

    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"if_repeated_condition","level":"warn"},
        {"kind":"rule","id":"literal_static_arithmetic","level":"warn"},
        {"kind":"rule","id":"single_arm_match","level":"warn"},
        {"kind":"rule","id":"unused_classical_parameter","level":"warn"}
    ]}"#;
    let report = lint_with_policy(&[("main.qli", source)], policy);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed",
    );
    let diagnostics = &report.envelope.diagnostics;
    let reported: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "warning");
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(span.path, "main.qli");
            (diagnostic.id.as_str(), &source[span.start..span.end])
        })
        .collect();
    assert_eq!(
        reported,
        [
            (
                "single_arm_match",
                "match selector {Only::Item=>{let v=b;not v}}"
            ),
            ("single_arm_match", "match selector {Only::Item=>b}"),
            ("single_arm_match", "match select(q) {Only::Item=>1}"),
            ("if_repeated_condition", "flag"),
            ("if_repeated_condition", "flag"),
            ("literal_static_arithmetic", "(2 + 3)"),
            ("literal_static_arithmetic", "(10 - 4)"),
            ("literal_static_arithmetic", "6 * 7"),
            ("unused_classical_parameter", "unused_bits"),
            ("unused_classical_parameter", "unused_unit"),
            ("unused_classical_parameter", "ignored"),
        ],
    );
    let measured = &diagnostics[2];
    assert!(
        measured
            .suggestion
            .as_deref()
            .unwrap()
            .contains("preserve evaluation of the selector")
    );
    for (diagnostic, expected) in diagnostics[3..8]
        .iter()
        .zip(["as 1.", "as 0.", "to 5.", "to 6.", "to 42."])
    {
        assert!(diagnostic.message.ends_with(expected), "{diagnostic:?}");
    }

    let invalid =
        format!("{source}fn incomplete(selector:Two)->Bit{{match selector {{Two::First=>0}}}}",);
    let rejected = lint_with_policy(&[("main.qli", &invalid)], policy);
    assert_eq!(rejected.exit_code, 1, "{:?}", rejected.envelope);
    assert_eq!(
        rejected.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "failed",
    );
    assert!(!rejected.envelope.diagnostics.is_empty());
    assert!(
        rejected
            .envelope
            .diagnostics
            .iter()
            .all(|item| item.category == "compiler")
    );
}

#[test]
fn representative_clippy_rules_bind_supported_shapes_and_spans() {
    let source = r#"fn same(b:Bit,x:Bit)->Bit{if b {x} else {x}}
fn different(b:Bit,x:Bit)->Bit{if b {x} else {0}}
fn with_statements(b:Bit,x:Bit)->Bit{if b {let y=x;y} else {let y=x;y}}
fn same_literal(b:Bit)->Bit{if b {1} else {1}}
fn repeated_runtime(x:Bit)->Bit{x xor x}
classical fn repeated_basis(x:Bit)->Bit{x and x}
classical fn literal_bits()->Bit{1 xor 1}
classical fn distinct(x:Bit,y:Bit)->Bit{x and y}
fn rebind(x:Bit)->Bit{let x=x; not x}
fn changed(x:Bit)->Bit{let x=not x; not x}
"#;
    let files = [("controls.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
          {"kind":"rule","id":"eq_op","level":"deny"},
          {"kind":"rule","id":"if_same_then_else","level":"deny"},
          {"kind":"rule","id":"redundant_locals","level":"deny"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let findings: Vec<_> = report
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "error");
            let location = diagnostic.primary.as_ref().unwrap();
            assert_eq!(location.path, "controls.qli");
            (
                diagnostic.id.as_str(),
                location.line,
                &source[location.start..location.end],
            )
        })
        .collect();
    assert_eq!(
        findings,
        [
            ("if_same_then_else", 1, "if b {x} else {x}"),
            ("if_same_then_else", 4, "if b {1} else {1}"),
            ("eq_op", 5, "x xor x"),
            ("eq_op", 6, "x and x"),
            ("eq_op", 7, "1 xor 1"),
            ("redundant_locals", 9, "let x=x;"),
        ]
    );
}

#[test]
fn literal_rules_check_only_their_supported_shapes_and_preserve_evaluation_guidance() {
    let source = r#"fn runtime_and(b:Bit)->Bit{b and 1}
fn runtime_xor(b:Bit)->Bit{0 xor b}
classical fn basis_and(b:Bit)->Bit{1 and b}
classical fn basis_xor(b:Bit)->Bit{b xor 0}
observe fn measure(q:Q<Bit>)->Bit{measure_z(q) and 1}
fn annihilator(b:Bit)->Bit{b and 0}
classical fn toggle(b:Bit)->Bit{1 xor b}
classical fn both_literals()->Bit{1 and 0}
static fn add[const n:Nat]()->Nat{n + 0}
static fn subtract[const n:Nat]()->Nat{n - 0}
static fn multiply[const n:Nat]()->Nat{1 * n}
static fn increment[const n:Nat]()->Nat{n + 1}
static fn literal_nat()->Nat{0 + 1}
fn first(b:Bit)->Bit{if 1 {not b} else {b}}
fn second(b:Bit)->Bit{if 0 {not b} else {b}}
fn variable(b:Bit)->Bit{if b {not b} else {b}}
observe fn selected(q:Q<Bit>)->Bit{if 1 {let measured=measure_z(q); measured} else {discard(q); 0}}
static fn left_add[const n:Nat]()->Nat{0 + n}
static fn right_multiply[const n:Nat]()->Nat{n * 1}
"#;
    let files = [("literals.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"bit_identity","level":"warn"},
            {"kind":"rule","id":"literal_if_condition","level":"warn"},
            {"kind":"rule","id":"redundant_static_arithmetic","level":"warn"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let findings = report.envelope.diagnostics;
    let locations: Vec<_> = findings
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(diagnostic.severity, "warning");
            assert_eq!(span.path, "literals.qli");
            (
                diagnostic.id.as_str(),
                span.line,
                &source[span.start..span.end],
            )
        })
        .collect();
    assert_eq!(
        locations,
        [
            ("bit_identity", 1, "b and 1"),
            ("bit_identity", 2, "0 xor b"),
            ("bit_identity", 3, "1 and b"),
            ("bit_identity", 4, "b xor 0"),
            ("bit_identity", 5, "measure_z(q) and 1"),
            ("redundant_static_arithmetic", 9, "n + 0"),
            ("redundant_static_arithmetic", 10, "n - 0"),
            ("redundant_static_arithmetic", 11, "1 * n"),
            ("literal_if_condition", 14, "1"),
            ("literal_if_condition", 15, "0"),
            ("literal_if_condition", 17, "1"),
            ("redundant_static_arithmetic", 18, "0 + n"),
            ("redundant_static_arithmetic", 19, "n * 1"),
        ]
    );
    assert!(
        findings[4]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("evaluate it once")
    );
    assert!(findings[8].message.contains("first branch"));
    assert!(findings[9].message.contains("second branch"));
    assert!(
        findings[10]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("statements and bindings")
    );
}

#[test]
fn bit_simplifications_preserve_operand_evaluation() {
    let source = r#"fn literal_not()->Bit{not 0}
classical fn basis_not()->Bit{not 1}
fn literal_and()->Bit{1 and 0}
classical fn basis_xor()->Bit{0 xor 1}
fn reversed(b:Bit)->Bit{1 xor b}
classical fn basis_toggle(b:Bit)->Bit{b xor 1}
observe fn measured(q:Q<Bit>)->Bit{measure_z(q) xor 1}
observe fn first(q:Q<Bit>)->Bit{0 and measure_z(q)}
observe fn second(q:Q<Bit>)->Bit{measure_z(q) and 0}
classical fn basis_zero(b:Bit)->Bit{b and 0}
fn unchanged(b:Bit, c:Bit)->Bit{not b xor c}
fn identities(b:Bit)->Bit{0 xor (b and 1)}
"#;
    let files = [("bits.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"bit_annihilator","level":"warn"},
            {"kind":"rule","id":"bit_xor_one","level":"warn"},
            {"kind":"rule","id":"literal_bit_expression","level":"warn"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let findings = &report.envelope.diagnostics;
    let locations: Vec<_> = findings
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(diagnostic.severity, "warning");
            (diagnostic.id.as_str(), &source[span.start..span.end])
        })
        .collect();
    assert_eq!(
        locations,
        [
            ("literal_bit_expression", "not 0"),
            ("literal_bit_expression", "not 1"),
            ("literal_bit_expression", "1 and 0"),
            ("literal_bit_expression", "0 xor 1"),
            ("bit_xor_one", "1 xor b"),
            ("bit_xor_one", "b xor 1"),
            ("bit_xor_one", "measure_z(q) xor 1"),
            ("bit_annihilator", "0 and measure_z(q)"),
            ("bit_annihilator", "measure_z(q) and 0"),
            ("bit_annihilator", "b and 0"),
        ]
    );
    for (diagnostic, expected) in findings[..4].iter().zip(["1.", "0.", "0.", "1."]) {
        assert!(diagnostic.message.ends_with(expected), "{diagnostic:?}");
    }
    assert!(
        findings[6]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("evaluate it once")
    );
    for diagnostic in &findings[7..9] {
        assert!(
            diagnostic
                .suggestion
                .as_deref()
                .unwrap()
                .contains("preserve evaluation")
        );
    }
}

#[test]
fn enum_match_lints_cover_runtime_and_basis_without_hiding_selector_effects() {
    let source = r#"enum Choice{First,Second,Third}
fn known()->Bit{match Choice::Second { Choice::Third=>0, Choice::First=>0, Choice::Second=>{let v=1;v} }}
classical fn known_basis()->Bit{match Choice::Third { Choice::Second=>0, Choice::First=>0, Choice::Third=>1 }}
fn equal_names(c:Choice,b:Bit)->Bit{match c {Choice::First=>b, Choice::Second=>{b}, Choice::Third=>b}}
classical fn equal_units(c:Choice)->Unit{match c {Choice::First=>(), Choice::Second=>(), Choice::Third=>()}}
observe fn select(q:Q<Bit>)->Choice{if measure_z(q) {Choice::First}else{Choice::Second}}
observe fn measured(q:Q<Bit>)->Bit{match select(q) {Choice::First=>0, Choice::Second=>0, Choice::Third=>0}}
fn statements(c:Choice,b:Bit)->Bit{match c {Choice::First=>{let local=b;b}, Choice::Second=>b, Choice::Third=>b}}
fn unequal(c:Choice)->Bit{match c {Choice::First=>1, Choice::Second=>1, Choice::Third=>0}}
classical fn compound(c:Choice,b:Bit)->Bit{match c {Choice::First=>not b, Choice::Second=>not b, Choice::Third=>not b}}
unitary fn identity(q:Q<Bit>)->Q<Bit>{q}
unitary fn coherent(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qmatch(s,q){0=>identity,1=>identity}}
"#;
    let files = [("matches.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"literal_match_scrutinee","level":"warn"},
            {"kind":"rule","id":"match_same_arms","level":"warn"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let findings: Vec<_> = report
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(span.path, "matches.qli");
            assert_eq!(diagnostic.severity, "warning");
            (diagnostic.id.as_str(), &source[span.start..span.end])
        })
        .collect();
    assert_eq!(
        findings,
        [
            ("literal_match_scrutinee", "Choice::Second"),
            ("literal_match_scrutinee", "Choice::Third"),
            (
                "match_same_arms",
                "match c {Choice::First=>b, Choice::Second=>{b}, Choice::Third=>b}"
            ),
            (
                "match_same_arms",
                "match c {Choice::First=>(), Choice::Second=>(), Choice::Third=>()}"
            ),
            (
                "match_same_arms",
                "match select(q) {Choice::First=>0, Choice::Second=>0, Choice::Third=>0}"
            ),
        ]
    );
    let diagnostics = &report.envelope.diagnostics;
    assert!(
        diagnostics[0]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("statements and bindings")
    );
    assert!(
        diagnostics[4]
            .suggestion
            .as_deref()
            .unwrap()
            .contains("preserve evaluation of the selector")
    );
}

#[test]
fn static_self_comparison_reports_fixed_branches_but_leaves_other_predicates_alone() {
    let source = r#"fn lt[const n:Nat](b:Bit)->Bit{if static n < n {b}else{not b}}
fn gt[const n:Nat](b:Bit)->Bit{if static n > n {b}else{not b}}
fn le[const n:Nat](b:Bit)->Bit{if static n <= n {b}else{not b}}
fn ge[const n:Nat](b:Bit)->Bit{if static n >= n {b}else{not b}}
fn eq[const n:Nat](b:Bit)->Bit{if static n == n {b}else{not b}}
fn ne[const n:Nat](b:Bit)->Bit{if static n != n {b}else{not b}}
fn local(b:Bit)->Bit{static let w=2; if static w == w {b}else{not b}}
fn different[const n:Nat,const m:Nat](b:Bit)->Bit{if static n <= m {b}else{not b}}
fn literal(b:Bit)->Bit{if static 2 == 2 {b}else{not b}}
fn arithmetic[const n:Nat](b:Bit)->Bit{if static n + 0 == n + 0 {b}else{not b}}
fn requirement[const n:Nat](b:Bit)->Bit requires n <= n {b}
"#;
    let files = [("static_comparisons.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"redundant_static_comparison","level":"deny"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed",
        "{:?}",
        report.envelope
    );
    let findings: Vec<_> = report
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(span.path, "static_comparisons.qli");
            assert_eq!(diagnostic.id, "redundant_static_comparison");
            assert_eq!(diagnostic.severity, "error");
            (&source[span.start..span.end], diagnostic.message.as_str())
        })
        .collect();
    let first = "Comparing this static natural name with itself selects the first branch.";
    let second = "Comparing this static natural name with itself selects the second branch.";
    assert_eq!(
        findings,
        [
            ("n < n", second),
            ("n > n", second),
            ("n <= n", first),
            ("n >= n", first),
            ("n == n", first),
            ("n != n", second),
            ("w == w", first),
        ]
    );
}

#[test]
fn literal_static_if_reports_only_direct_comparisons_and_the_selected_branch() {
    let source = r#"fn lt(b:Bit)->Bit{if static 1 < 2 {b}else{not b}}
fn gt(b:Bit)->Bit{if static 1 > 2 {b}else{not b}}
fn le(b:Bit)->Bit{if static 2 <= 2 {b}else{not b}}
fn ge(b:Bit)->Bit{if static 1 >= 2 {b}else{not b}}
fn eq(b:Bit)->Bit{if static 2 == 2 {b}else{not b}}
fn ne(b:Bit)->Bit{if static 2 != 2 {b}else{not b}}
fn symbolic[const n:Nat](b:Bit)->Bit{if static n < 2 {b}else{not b}}
fn arithmetic(b:Bit)->Bit{if static 1 + 1 == 2 {b}else{not b}}
fn required[const n:Nat](b:Bit)->Bit requires 1 <= 2 {b}
"#;
    let files = [("comparisons.qli", source)];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"literal_static_if_condition","level":"deny"}
        ]}"#,
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed",
        "{:?}",
        report.envelope
    );
    let findings: Vec<_> = report
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary.as_ref().unwrap();
            assert_eq!(diagnostic.id, "literal_static_if_condition");
            assert_eq!(diagnostic.severity, "error");
            (&source[span.start..span.end], diagnostic.message.as_str())
        })
        .collect();
    let first = "The literal comparison selects the first static branch.";
    let second = "The literal comparison selects the second static branch.";
    assert_eq!(
        findings,
        [
            ("1 < 2", first),
            ("1 > 2", second),
            ("2 <= 2", first),
            ("1 >= 2", second),
            ("2 == 2", first),
            ("2 != 2", second),
        ]
    );
}

const OWNERSHIP_POLICY: &str = r#"{"version":1,"settings":[
    {"kind":"group","id":"resource","level":"warn"}
]}"#;

#[test]
fn ownership_lints_distinguish_classical_results_and_explicit_quantum_consumption() {
    let source = r#"fn ignored_literal()->Bit{let _=0;1}
classical fn classical_unit()->Unit{()}
fn named_unit()->Unit{let receipt=classical_unit();receipt}
observe fn ignored_measurement(q:Q<Bit>)->Bit{let _=measure_z(q);1}
observe fn named_discard(q:Q<Bit>)->Unit{let receipt=discard(q);receipt}
observe fn ignored_discard(q:Q<Bit>)->Bit{let _=discard(q);1}
unitary fn zero_width_owner(q:Q<Unit>)->Q<Unit>{let owner=q;owner}
observe fn keep_measurement(q:Q<Bit>)->Bit{let bit=measure_z(q);bit}
fn explicit_unit()->Unit{let marker=();marker}
"#;
    let files = [
        ("controls.qli", source),
        (
            "helpers.qli",
            "pub fn measure_z(b:Bit)->Bit{b} pub fn discard(b:Bit)->Bit{b}",
        ),
        (
            "imported.qli",
            "use helpers::{measure_z,discard}; fn shadowed()->Bit{let _=measure_z(0);let named=discard(0);named}",
        ),
        (
            "local.qli",
            "fn measure_z(b:Bit)->Bit{b} fn discard(b:Bit)->Bit{b} fn shadowed()->Bit{let _=measure_z(0);let named=discard(0);named}",
        ),
    ];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(&files, OWNERSHIP_POLICY);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let findings = &report.envelope.diagnostics;
    assert_eq!(findings.len(), 5, "{findings:?}");
    for (diagnostic, (id, text, message)) in findings.iter().zip([
        (
            "let_underscore_untyped",
            "let _=0;",
            "ignores a classical value",
        ),
        (
            "let_unit_value",
            "let receipt=classical_unit();",
            "classical Unit returned by a classical call",
        ),
        (
            "let_underscore_untyped",
            "let _=measure_z(q);",
            "classical Bit outcome",
        ),
        (
            "let_unit_value",
            "let receipt=discard(q);",
            "The discard call consumes the quantum owner",
        ),
        (
            "let_underscore_untyped",
            "let _=discard(q);",
            "The discard call consumes the quantum owner",
        ),
    ]) {
        assert_eq!(diagnostic.id, id);
        assert_eq!(diagnostic.severity, "warning");
        let location = diagnostic.primary.as_ref().unwrap();
        assert_eq!(location.path, "controls.qli");
        assert_eq!(&source[location.start..location.end], text);
        assert!(diagnostic.message.contains(message), "{diagnostic:?}");
    }
    assert!(
        findings[2]
            .message
            .contains("The measure_z call consumes the quantum owner")
    );
    for finding in &findings[2..] {
        assert!(
            finding
                .suggestion
                .as_ref()
                .unwrap()
                .contains("its evaluation order")
        );
    }
}

#[test]
fn ownership_lints_leave_wildcards_on_live_quantum_owners_to_the_checker() {
    for basis in ["Bit", "Unit"] {
        let source = format!("unitary fn bad(q:Q<{basis}>)->Unit{{let _=q;()}}");
        let report = lint_with_policy(&[("bad.qli", &source)], OWNERSHIP_POLICY);
        assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
        assert_eq!(
            report.envelope.result.as_ref().unwrap()["qleisli_check"]["reason"],
            "compiler_error"
        );
        assert_eq!(report.envelope.diagnostics.len(), 1);
        let diagnostic = &report.envelope.diagnostics[0];
        assert_eq!(diagnostic.category, "compiler");
        assert_eq!(diagnostic.id, "ownership");
    }
}

#[test]
fn unit_arg_preserves_the_ownership_boundary_and_argument_order() {
    let source = r#"classical fn receipt()->Unit{()}
fn sink(_:Unit)->Bit{1}
fn pair(_:Unit,_:Unit)->Bit{0}
fn from_classical()->Bit{sink(receipt())}
observe fn from_discard(q:Q<Bit>)->Bit{sink(discard(q))}
observe fn from_two(q:Q<Bit>,r:Q<Bit>)->Bit{pair(discard(q),discard(r))}
fn literal()->Bit{sink(())}
fn pass_owner(q:Q<Unit>)->Q<Unit>{q}
unitary fn zero_width(q:Q<Unit>)->Q<Unit>{pass_owner(q)}
fn bit_sink(bit:Bit)->Bit{bit}
observe fn from_bit(q:Q<Bit>)->Bit{bit_sink(measure_z(q))}
"#;
    let files = [
        ("controls.qli", source),
        ("helpers.qli", "pub fn discard(b:Bit)->Unit{()}"),
        (
            "imported.qli",
            "use helpers::discard; fn sink(_:Unit)->Bit{1} fn shadowed()->Bit{sink(discard(0))}",
        ),
        (
            "local.qli",
            "fn discard(b:Bit)->Unit{()} fn sink(_:Unit)->Bit{1} fn shadowed()->Bit{sink(discard(0))}",
        ),
    ];
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(
        &files,
        r#"{"version":1,"settings":[{"kind":"rule","id":"unit_arg","level":"deny"}]}"#,
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let diagnostics = &report.envelope.diagnostics;
    assert_eq!(diagnostics.len(), 4, "{diagnostics:?}");
    for (index, (diagnostic, (line, argument))) in diagnostics
        .iter()
        .zip([
            (4, "receipt()"),
            (5, "discard(q)"),
            (6, "discard(q)"),
            (6, "discard(r)"),
        ])
        .enumerate()
    {
        assert_eq!(diagnostic.id, "unit_arg");
        assert_eq!(diagnostic.severity, "error");
        let location = diagnostic.primary.as_ref().unwrap();
        assert_eq!(location.path, "controls.qli");
        assert_eq!(location.line, line);
        assert_eq!(&source[location.start..location.end], argument);
        assert!(diagnostic.message.contains("classical Unit"));
        assert_eq!(
            diagnostic.message.contains("consumes the quantum owner"),
            index != 0,
        );
        assert!(
            diagnostic
                .suggestion
                .as_ref()
                .unwrap()
                .contains("its evaluation order")
        );
    }
}

#[test]
fn public_reexports_are_not_suggested_for_unused_import_removal() {
    let source = "#![no_implicit_prelude]\npub use std::gate::{x,z};";
    let report = lint(&[("facade.qli", source)], false);
    assert!(warnings(&report).is_empty());
}

#[test]
fn qualified_calls_and_unused_imports_give_compatible_advice() {
    let client = "use gates::flip; unitary fn call(q:Q<Bit>)->Q<Bit>{gates::flip(q)}";
    let gates = "pub unitary fn flip(q:Q<Bit>)->Q<Bit>{h(q)}";
    let inputs = &[("client.qli", client), ("gates.qli", gates)];
    let default = lint(inputs, false);
    let [unused] = warnings(&default) else {
        panic!("Expected one unused import");
    };
    assert_eq!(
        unused.suggestion.as_deref(),
        Some("Remove the unused import.")
    );

    let report = lint_with_policy(
        inputs,
        r#"{"version":1,"settings":[
        {"kind":"rule","id":"absolute_paths","level":"warn"},
        {"kind":"rule","id":"unused_import","level":"deny"}
    ]}"#,
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    let [unused, qualified] = report.envelope.diagnostics.as_slice() else {
        panic!(
            "Expected both configured diagnostics: {:?}",
            report.envelope
        );
    };
    assert_eq!(
        (unused.id.as_str(), unused.severity.as_str()),
        ("unused_import", "error")
    );
    assert_eq!(
        (qualified.id.as_str(), qualified.severity.as_str()),
        ("absolute_paths", "warning")
    );
    assert_eq!(
        unused.suggestion.as_deref(),
        Some("Keep this import and use its short name in the reported qualified calls.")
    );
    assert_eq!(
        qualified.suggestion.as_deref(),
        Some("Consider using the imported name at this call.")
    );
}

#[test]
fn absolute_paths_recognizes_the_imported_reexport_path() {
    let client = "use facade::flip;\n\
        unitary fn same(q:Q<Bit>)->Q<Bit>{facade::flip(q)}\n\
        unitary fn different(q:Q<Bit>)->Q<Bit>{other::flip(q)}";
    assert_denied_qualified_calls(
        &[
            ("client.qli", client),
            ("gates.qli", "pub unitary fn flip(q:Q<Bit>)->Q<Bit>{h(q)}"),
            ("facade.qli", "pub use gates::flip;"),
            ("other.qli", "pub use gates::flip;"),
        ],
        &[(2, "facade::flip")],
    );
}

#[test]
fn absolute_paths_checks_static_natural_calls() {
    assert_denied_qualified_calls(
        &[
            (
                "client.qli",
                "use sizes::size;\nstatic fn get()->Nat{sizes::size()}",
            ),
            ("sizes.qli", "pub static fn size()->Nat{1}"),
        ],
        &[(2, "sizes::size")],
    );
}

#[test]
fn absolute_paths_checks_shadowing_at_each_call_site() {
    let client = "use gates::flip;\n\
        fn call(b:Bit)->Bit{gates::flip(b)}\n\
        fn shadow(flip:Bit)->Bit{gates::flip(flip)}\n\
        fn scoped(b:Bit)->Bit{\n\
            let result = if b {\n\
                let flip = gates::flip(b);\n\
                gates::flip(flip)\n\
            } else { gates::flip(b) };\n\
            gates::flip(result)\n\
        }";
    assert_denied_qualified_calls(
        &[
            ("client.qli", client),
            ("gates.qli", "pub classical fn flip(b:Bit)->Bit{not b}"),
        ],
        &[
            (2, "gates::flip"),
            (6, "gates::flip"),
            (8, "gates::flip"),
            (9, "gates::flip"),
        ],
    );
}

#[test]
fn a_partially_used_group_points_only_to_the_unused_member() {
    let source = "#![no_implicit_prelude]\nuse std::gate::{x,z};\npub unitary fn flip(q:Q<Bit>)->Q<Bit>{x(q)}";
    let report = lint(&[("gate.qli", source)], false);
    let [diagnostic] = warnings(&report) else {
        panic!("Expected one unused import");
    };
    assert_eq!(diagnostic.id, "unused_import");
    let span = diagnostic.primary.as_ref().unwrap();
    assert_eq!(&source[span.start..span.end], "z");
    assert!(
        diagnostic
            .suggestion
            .as_ref()
            .unwrap()
            .contains("only this member")
    );
}

#[test]
fn a_single_member_group_also_points_to_the_leaf() {
    let source = "use std::gate::{z}; unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    let report = lint(&[("gate.qli", source)], false);
    let [diagnostic] = warnings(&report) else {
        panic!("Expected one unused import");
    };
    let span = diagnostic.primary.as_ref().unwrap();
    assert_eq!(&source[span.start..span.end], "z");
    assert!(
        diagnostic
            .suggestion
            .as_deref()
            .unwrap()
            .contains("entire use statement")
    );
    let (_, repaired) = source.split_once("; ").unwrap();
    let repaired = lint(&[("gate.qli", repaired)], true);
    assert_eq!(repaired.exit_code, 0, "{:?}", repaired.envelope);
    assert_eq!(
        repaired.envelope.result.unwrap()["qleisli_check"]["status"],
        "passed"
    );
}
#[test]
fn nested_singleton_import_repair_preserves_other_members() {
    let source = "use std::gate::{{{z}},x}; unitary fn apply(q:Q<Bit>)->Q<Bit>{x(q)}";
    let report = lint(&[("gate.qli", source)], false);
    let [diagnostic] = warnings(&report) else {
        panic!("Expected one unused import");
    };
    let span = diagnostic.primary.as_ref().unwrap();
    assert_eq!(&source[span.start..span.end], "z");
    assert!(
        diagnostic
            .suggestion
            .as_deref()
            .unwrap()
            .contains("enclosing groups it leaves empty")
    );
    let repaired = source.replace("{{z}},", "");
    let repaired = lint(&[("gate.qli", &repaired)], true);
    assert_eq!(repaired.exit_code, 0, "{:?}", repaired.envelope);
    assert_eq!(
        repaired.envelope.result.unwrap()["qleisli_check"]["status"],
        "passed"
    );
}

#[test]
fn removing_reported_imports_keeps_groups_well_formed() {
    let identity = "pub unitary fn keep(q:Q<Bit>)->Q<Bit>{q}";
    for group in ["{cnot,swap}", "{{cnot,swap}}"] {
        let source = format!("use std::gate::{group}; {identity}");
        let report = lint(&[("gate.qli", &source)], false);
        let unused = warnings(&report);
        assert_eq!(unused.len(), 2, "{:?}", report.envelope);
        assert!(unused.iter().all(|item| {
            item.id == "unused_import"
                && item
                    .suggestion
                    .as_deref()
                    .unwrap()
                    .contains("entire use statement")
        }));
    }
    assert_eq!(lint(&[("gate.qli", identity)], true).exit_code, 0);
    let source = "use std::gate::{{cnot,swap},x}; pub unitary fn keep(q:Q<Bit>)->Q<Bit>{x(q)}";
    let report = lint(&[("gate.qli", source)], false);
    let unused = warnings(&report);
    assert_eq!(unused.len(), 2, "{:?}", report.envelope);
    assert!(unused.iter().all(|item| {
        item.id == "unused_import"
            && item
                .suggestion
                .as_deref()
                .unwrap()
                .contains("unused nested import group")
    }));
    let repaired = source.replace("{cnot,swap},", "");
    assert_eq!(lint(&[("gate.qli", &repaired)], true).exit_code, 0);
}

#[test]
fn qmatch_retains_imports_in_named_and_composed_arms() {
    let source = "#![no_implicit_prelude]
        use gates::{plain, first, second};
        unitary fn apply(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){
            qmatch(s,q){0=>plain,1=>then_op(first,second)}
        }";
    let gates = "#![no_implicit_prelude]
        pub unitary fn plain(q:Q<Bit>)->Q<Bit>{q}
        pub unitary fn first(q:Q<Bit>)->Q<Bit>{h(q)}
        pub unitary fn second(q:Q<Bit>)->Q<Bit>{h(q)}";
    let report = lint(&[("main.qli", source), ("gates.qli", gates)], false);
    assert!(warnings(&report).is_empty());
}

#[test]
fn qmatch_specialization_visits_ordered_arguments_and_preserves_warning_span() {
    let source = "#![no_implicit_prelude]
        use gates::{plain, first, second, sequence};
        unitary fn apply(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){
            qmatch(s,q){0=>plain,1=>sequence[first,power(second, 1)]}
        }";
    let gates = "#![no_implicit_prelude]
        pub unitary fn plain(q:Q<Bit>)->Q<Bit>{q}
        pub unitary fn first(q:Q<Bit>)->Q<Bit>{h(q)}
        pub unitary fn second(q:Q<Bit>)->Q<Bit>{h(q)}
        pub unitary fn sequence[const A:Op<Bit>,const B:Op<Bit>](q:Q<Bit>)->Q<Bit>
            requires Applicable(A), Applicable(B){B(A(q))}";
    let report = lint(&[("main.qli", source), ("gates.qli", gates)], false);
    let diagnostics = warnings(&report);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].id, "redundant_repeat_one");
    let primary = diagnostics[0].primary.as_ref().unwrap();
    assert_eq!(primary.path, "main.qli");
    assert_eq!(&source[primary.start..primary.end], "power(second, 1)");
}

#[test]
fn coherent_blocks_retain_imports_used_only_inside_an_arm() {
    let gates = "pub unitary fn flip(q:Q<Bit>)->Q<Bit>{h(q)}";
    for selection in ["qif", "qmatch"] {
        let source = format!(
            "#![no_implicit_prelude]
             use gates::flip;
             unitary fn select(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){{
                 {selection}(s,q){{0=>h,1=>{{ flip(q) }}}}
             }}"
        );
        let report = lint(&[("main.qli", &source), ("gates.qli", gates)], false);
        assert!(warnings(&report).is_empty(), "{selection}");
    }
}

#[test]
fn rule_catalog_is_machine_readable_and_independent_of_checking() {
    let root = root(&[("invalid.qli", "this is not Qleisli")]);
    let output = Command::new(env!("CARGO_BIN_EXE_qlilint"))
        .current_dir(root.path())
        .args(["--list-rules", "--format=json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout.iter().filter(|byte| **byte == b'\n').count(),
        1
    );
    let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope.format, "qlilint.result");
    assert_eq!(envelope.version, 1);
    assert_eq!(envelope.command, "list-rules");
    let result = envelope.result.unwrap();
    assert_eq!(result["catalog_version"], 14);
    assert_eq!(result["tool"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(result.get("qleisli_check").is_none());
    assert!(result.get("verified").is_none());
    let groups: Vec<_> = result["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["id"].as_str().unwrap())
        .collect();
    assert_eq!(groups, ["idiom", "complexity", "resource"]);
    let rules = result["rules"].as_array().unwrap();
    let fields = [
        "id",
        "group",
        "promotion",
        "default_severity",
        "requires_check",
        "description",
        "rationale",
    ];
    for rule in rules {
        let entry = rule.as_object().unwrap();
        assert_eq!(entry.len(), fields.len(), "{entry:?}");
        assert!(fields.iter().all(|field| entry.contains_key(*field)));
    }
    let ids: Vec<_> = rules
        .iter()
        .map(|rule| rule["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "absolute_paths",
            "adjoint_of_standard_involution",
            "adjoint_of_standard_phase",
            "bit_annihilator",
            "bit_complement",
            "bit_complemented_conjunctions",
            "bit_conditional_select",
            "bit_conflicting_products",
            "bit_duplicate_conjunction",
            "bit_equality_products",
            "bit_factor_common_operand",
            "bit_identity",
            "bit_inequality_products",
            "bit_masked_parity",
            "bit_mixed_absorption",
            "bit_nested_complement",
            "bit_opposite_parities",
            "bit_overlapping_products",
            "bit_product_xor_parity",
            "bit_repeated_pair",
            "bit_xor_negated_operands",
            "bit_xor_nested_complement",
            "bit_xor_one",
            "bit_xor_shared_operand",
            "coherent_same_arms",
            "discard_after_reset",
            "double_inverse",
            "double_negation",
            "empty_static_fold",
            "eq_op",
            "finish_unit_round_trip",
            "fresh_bit_immediately_consumed",
            "gate_before_discard",
            "gate_before_reset",
            "hadamard_between_paulis",
            "hadamard_conjugation",
            "if_bit_mask",
            "if_bit_or",
            "if_bit_xor",
            "if_complemented_condition",
            "if_fixed_bit_result",
            "if_known_bit_branch",
            "if_not_else",
            "if_repeated_condition",
            "if_same_then_else",
            "immediate_record_projection",
            "inverse_standard_phases",
            "let_and_return",
            "let_tuple_and_return",
            "let_underscore_untyped",
            "let_unit_value",
            "literal_bit_expression",
            "literal_if_condition",
            "literal_match_scrutinee",
            "literal_static_arithmetic",
            "literal_static_if_condition",
            "match_same_arms",
            "match_variant_identity",
            "measure_after_reset",
            "merge_adjacent_imports",
            "mixed_standard_phases",
            "needless_bool",
            "nested_bit_repetition",
            "nested_literal_static_arithmetic",
            "pauli_before_y_measurement",
            "phase_before_z_measurement",
            "phase_on_fresh_one",
            "phase_on_fresh_zero",
            "phase_sandwich",
            "power_of_standard_involution",
            "power_of_standard_phase",
            "redundant_locals",
            "redundant_repeat_one",
            "redundant_repeat_zero",
            "redundant_standard_identity",
            "redundant_static_arithmetic",
            "redundant_static_comparison",
            "redundant_unit_statement",
            "reflexive_static_requirement",
            "repeated_hadamard",
            "repeated_reset",
            "repeated_standard_involution",
            "repeated_standard_phase",
            "reset_on_fresh_zero",
            "scalar_before_observation",
            "scaled_static_comparison",
            "shadowed_by_literal_binding",
            "single_arm_match",
            "single_iteration_static_fold",
            "single_member_import_group",
            "split_join_round_trip",
            "static_affine_comparison",
            "static_factor_common_nat",
            "static_if_same_result",
            "static_multiply_zero",
            "static_nat_upper_bound_comparison",
            "static_nat_zero_comparison",
            "static_offset_cancellation",
            "static_repeated_addend",
            "static_self_subtraction",
            "static_shifted_comparison",
            "symbolic_empty_static_fold",
            "symbolic_single_iteration_static_fold",
            "trivial_static_requirement",
            "unchanged_static_fold_carry",
            "unchanged_static_tuple_carry",
            "unit_arg",
            "unused_classical_local",
            "unused_classical_parameter",
            "unused_import",
            "unused_static_fold_index",
            "unused_static_local",
            "unused_static_parameter",
            "x_before_x_measurement",
            "x_before_z_measurement",
            "x_conjugated_phase",
            "x_on_fresh_plus",
            "z_before_x_measurement",
        ]
    );
    for rule in rules {
        assert!(groups.contains(&rule["group"].as_str().unwrap()));
        assert_eq!(rule["promotion"], "advisory");
        let default = match rule["id"].as_str().unwrap() {
            "double_inverse" | "redundant_repeat_one" | "unused_import" => "warning",
            _ => "allow",
        };
        assert_eq!(rule["default_severity"], default);
        assert!(!rule["rationale"].as_str().unwrap().is_empty());
    }
    let human = Command::new(env!("CARGO_BIN_EXE_qlilint"))
        .arg("--list-rules")
        .output()
        .unwrap();
    assert!(human.status.success());
    let catalog = String::from_utf8(human.stdout).unwrap();
    for rule in rules {
        let prefix = format!(
            "{} [{}; {}; default: {}]",
            rule["id"].as_str().unwrap(),
            rule["group"].as_str().unwrap(),
            rule["promotion"].as_str().unwrap(),
            rule["default_severity"].as_str().unwrap(),
        );
        assert!(
            catalog.lines().any(|line| line.starts_with(&prefix)),
            "{prefix}"
        );
    }
    for args in [
        vec!["--list-rules", "--list-rules"],
        vec!["--list-rules", "--help"],
        vec!["--version", "--list-rules"],
        vec!["--list-rules", "source"],
        vec!["--list-rules", "--deny-warnings"],
        vec!["--list-rules", "--lint-config=unused.json"],
        vec!["--list-rules", "--format=json", "--format=json"],
    ] {
        let args: Vec<_> = args.into_iter().map(OsString::from).collect();
        assert_eq!(qlilint::run(&args).exit_code, 2);
    }
}

#[test]
fn explanations_use_the_rule_catalog_without_checking_sources() {
    let root = root(&[("invalid.qli", "this is not Qleisli")]);
    let binary = env!("CARGO_BIN_EXE_qlilint");
    let missing_kernel = root.path().join("missing-kernel");
    let command = || {
        let mut command = Command::new(binary);
        command
            .current_dir(root.path())
            .env("QLEISLI_KERNEL", &missing_kernel);
        command
    };
    for rule in qlilint_engine::rules::RULES {
        let json = command()
            .args(["--format=json", "--explain", rule.id])
            .output()
            .unwrap();
        assert!(json.status.success(), "{}: {json:?}", rule.id);
        assert!(json.stderr.is_empty());
        assert_eq!(json.stdout.iter().filter(|&&byte| byte == b'\n').count(), 1);
        let explanation: Envelope = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(explanation.version, 1);
        assert_eq!(explanation.command, "explain");
        assert!(explanation.diagnostics.is_empty());
        let result = explanation.result.unwrap();
        assert_eq!(result.as_object().unwrap().len(), 3);
        assert_eq!(result["catalog_version"], 14);
        assert_eq!(result["tool"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            result["explanation"],
            serde_json::json!({
                "id": rule.id,
                "description": rule.description,
                "rationale": rule.rationale,
                "correction": rule.suggestion,
                "example": rule.example,
                "corrected_example": rule.corrected_example,
            })
        );
    }
    let human = command().arg("--explain=unused_import").output().unwrap();
    assert!(human.status.success());
    assert!(human.stderr.is_empty());
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.starts_with("unused_import\n"));
    assert!(human.contains(qlilint_engine::rules::UNUSED_IMPORT.suggestion));

    for (args, expected) in [
        (vec!["--explain", "Unused_Import"], "unknown_rule"),
        (vec!["--explain"], "invalid_arguments"),
        (vec!["--explain="], "invalid_arguments"),
        (vec!["--explain", "--help"], "invalid_arguments"),
        (
            vec!["--explain", "unused_import", "src"],
            "invalid_arguments",
        ),
        (
            vec!["--explain=unused_import", "--list-rules"],
            "invalid_arguments",
        ),
        (
            vec!["--explain=unused_import", "--deny-warnings"],
            "invalid_arguments",
        ),
        (
            vec!["--explain=unused_import", "--explain=double_inverse"],
            "invalid_arguments",
        ),
    ] {
        let output = command().arg("--format=json").args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stderr.is_empty());
        let report: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert!(report.result.is_none());
        assert_eq!(report.diagnostics.len(), 1);
        assert_eq!(report.diagnostics[0].id, expected);
    }
}

#[test]
fn unused_imports_are_advisory_and_used_calls_are_retained() {
    let source = "use std::gate::z; use std::gate::x; unitary fn flip(q:Q<Bit>)->Q<Bit>{x(q)}";
    let report = lint(&[("library.qli", source)], false);
    let diagnostics = warnings(&report);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].id, "unused_import");
    let primary = diagnostics[0].primary.as_ref().unwrap();
    assert_eq!(primary.path, "library.qli");
    assert_eq!(&source[primary.start..primary.end], "use std::gate::z;");
    let result = report.envelope.result.as_ref().unwrap();
    assert_eq!(result["qleisli_check"]["status"], "passed");
    assert_eq!(result["source_count"], 1);
    assert_eq!(result["tool"]["qleisli_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(result["tool"]["profile"], "finite-v0");
}

#[test]
fn one_repetition_points_to_complete_runtime_and_static_constructors() {
    let source = format!(
        "use std::gate::x; {APPLY}
         unitary fn flip(q:Q<Bit>)->Q<Bit>{{x(q)}}
         unitary fn once(q:Q<Bit>)->Q<Bit>{{power(flip, 1)(q)}}
         unitary fn once_op(q:Q<Bit>)->Q<Bit>{{apply[power(flip, 1)](q)}}"
    );
    let report = lint(&[("library.qli", &source)], false);
    let diagnostics = warnings(&report);
    assert_eq!(diagnostics.len(), 2);
    let snippets: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.id, "redundant_repeat_one");
            let primary = diagnostic.primary.as_ref().unwrap();
            &source[primary.start..primary.end]
        })
        .collect();
    assert_eq!(snippets, ["power(flip, 1)", "power(flip, 1)"]);
}

#[test]
fn inverse_lint_covers_the_complete_outer_constructor() {
    let source = format!(
        "{APPLY} unitary fn identity(q:Q<Bit>)->Q<Bit>{{q}}
         unitary fn twice(q:Q<Bit>)->Q<Bit>{{apply[adjoint(adjoint(identity))](q)}}"
    );
    let report = lint(&[("library.qli", &source)], false);
    let diagnostics = warnings(&report);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].id, "double_inverse");
    let primary = diagnostics[0].primary.as_ref().unwrap();
    assert_eq!(
        &source[primary.start..primary.end],
        "adjoint(adjoint(identity))"
    );
}

#[test]
fn directly_applied_inverses_cover_each_adjacent_pair() {
    let source = r#"
        use std::gate::s;
        pub unitary fn tail(q: Q<Bit>) -> Q<Bit> { adjoint(adjoint(s))(q) }
        pub unitary fn bound(q: Q<Bit>) -> Q<Bit> {
            let q = adjoint(adjoint(s) /* ) */)(q);
            q
        }
        pub unitary fn argument(q: Q<Bit>) -> Q<Bit> { s(adjoint(adjoint(s))(q)) }
        pub unitary fn triple(q: Q<Bit>) -> Q<Bit> { adjoint(adjoint(adjoint(s)))(q) }
    "#;
    let report = lint(&[("library.qli", source)], false);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    let snippets: Vec<_> = warnings(&report)
        .iter()
        .filter(|d| d.id == "double_inverse")
        .map(|d| {
            let location = d.primary.as_ref().unwrap();
            &source[location.start..location.end]
        })
        .collect();
    assert_eq!(
        snippets,
        [
            "adjoint(adjoint(s))",
            "adjoint(adjoint(s) /* ) */)",
            "adjoint(adjoint(s))",
            "adjoint(adjoint(adjoint(s)))",
            "adjoint(adjoint(s))",
        ]
    );
}

#[test]
fn nested_static_combinators_are_traversed_for_all_rules() {
    let source = format!(
        "{APPLY} unitary fn identity(q:Q<Bit>)->Q<Bit>{{q}}
         unitary fn nested(q:Q<Bit>)->Q<Bit>{{
             apply[conjugate_op(identity,then_op(power(identity, 1),adjoint(adjoint(identity))))](q)
         }}"
    );
    let report = lint(&[("library.qli", &source)], false);
    let diagnostics = warnings(&report);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].id, "redundant_repeat_one");
    assert_eq!(diagnostics[1].id, "double_inverse");
}

#[test]
fn zero_many_and_single_inverse_are_not_redundant() {
    let source = format!(
        "{APPLY} unitary fn identity(q:Q<Bit>)->Q<Bit>{{q}}
         unitary fn zero(q:Q<Bit>)->Q<Bit>{{power(identity, 0)(q)}}
         unitary fn many(q:Q<Bit>)->Q<Bit>{{power(identity, 2)(q)}}
         unitary fn zero_op(q:Q<Bit>)->Q<Bit>{{apply[power(identity, 0)](q)}}
         unitary fn many_op(q:Q<Bit>)->Q<Bit>{{apply[power(identity, 2)](q)}}
         unitary fn inverse(q:Q<Bit>)->Q<Bit>{{apply[adjoint(identity)](q)}}"
    );
    assert!(warnings(&lint(&[("library.qli", &source)], false)).is_empty());
}

#[test]
fn meaning_static_arguments_and_annotations_keep_imports() {
    let client = "use provider::flip; use provider::Flip; use provider::implementation;
        meaning LocalFlip:Bit=permutation_by(flip);
        unitary fn apply[const U:Op<Bit,Flip>](q:Q<Bit>)->Q<Bit> requires Applicable(U){U(q)}
        unitary fn client(q:Q<Bit>)->Q<Bit>{apply[checked_op(implementation,Flip)](q)}";
    let provider = "use std::gate::x;
        pub classical fn flip(b:Bit)->Bit{not b}
        pub meaning Flip:Bit=permutation_by(flip);
        pub unitary fn implementation(q:Q<Bit>)->Q<Bit>{x(q)}";
    let report = lint(&[("client.qli", client), ("provider.qli", provider)], false);
    assert!(warnings(&report).is_empty());
    assert_eq!(report.envelope.result.as_ref().unwrap()["source_count"], 2);
}

#[test]
fn imported_meaning_used_only_in_a_static_annotation_is_retained() {
    let client = "use meanings::Flip;
        unitary fn apply[const U:Op<Bit,Flip>](q:Q<Bit>)->Q<Bit> requires Applicable(U){U(q)}";
    let meanings = "classical fn flip(b:Bit)->Bit{not b}
        pub meaning Flip:Bit=permutation_by(flip);";
    assert!(
        warnings(&lint(
            &[("client.qli", client), ("meanings.qli", meanings)],
            false
        ))
        .is_empty()
    );
}

#[test]
fn imported_operations_used_only_as_static_arguments_are_retained() {
    let client = format!(
        "use provider::identity; {APPLY}
         unitary fn client(q:Q<Bit>)->Q<Bit>{{apply[identity](q)}}"
    );
    let provider = "pub unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    assert!(
        warnings(&lint(
            &[("client.qli", &client), ("provider.qli", provider)],
            false
        ))
        .is_empty()
    );
}

#[test]
fn shadowed_import_names_are_conservatively_retained() {
    for source in [
        "use std::gate::x; unitary fn identity(x:Q<Bit>)->Q<Bit>{x}",
        "use std::gate::x; unitary fn identity(q:Q<Bit>)->Q<Bit>{let x=q;x}",
        "use std::gate::x; unitary fn identity[const x:Op<Bit>](q:Q<Bit>)->Q<Bit> requires Applicable(x){q}",
    ] {
        assert!(warnings(&lint(&[("library.qli", source)], false)).is_empty());
    }
}

#[test]
fn utf8_crlf_and_multiple_modules_keep_original_byte_spans() {
    let first = "// 雪\r\nuse std::gate::z;\r\nunitary fn identity(q:Q<Bit>)->Q<Bit>{q}\r\n";
    let second = "// λ\r\nunitary fn identity(q:Q<Bit>)->Q<Bit>{ power(identity, 1)(q) }";
    // The repeat function must be independent to avoid an ordinary recursive-call error.
    let second = second.replace("power(identity, 1)(q)", "power(provider, 1)(q)")
        + "\r\nunitary fn provider(q:Q<Bit>)->Q<Bit>{q}";
    let report = lint(&[("a.qli", first), ("nested/b.qli", &second)], false);
    let diagnostics = warnings(&report);
    assert_eq!(diagnostics.len(), 2);
    let unused = diagnostics[0].primary.as_ref().unwrap();
    assert_eq!((unused.line, unused.column), (2, 1));
    assert_eq!(unused.start, first.find("use").unwrap());
    let repeat = diagnostics[1].primary.as_ref().unwrap();
    assert_eq!(repeat.path, "nested/b.qli");
    assert_eq!(repeat.line, 2);
    let before = &second[second.find("unitary").unwrap()..repeat.start];
    assert_eq!(repeat.column, before.chars().count() + 1);
    assert_eq!(&second[repeat.start..repeat.end], "power(provider, 1)");
}

#[test]
fn compiler_failures_prevent_all_advisory_lints() {
    let cases = [
        ("type_mismatch", "unitary fn bad(q:Q<Bit>)->Bit{q}"),
        (
            "ownership",
            "unitary fn bad(q:Q<Bit>)->(Q<Bit>,Q<Bit>){(q,q)}",
        ),
        ("effect", "unitary fn bad(q:Q<Bit>)->Bit{measure_z(q)}"),
        (
            "contract",
            "classical fn flip(b:Bit)->Bit{not b} meaning Flip:Bit=permutation_by(flip);
             unitary fn wrong(q:Q<Bit>)->Q<Bit>{q}
             unitary fn apply[const U:Op<Bit,Flip>](q:Q<Bit>)->Q<Bit> requires Applicable(U){U(q)}
             unitary fn bad(q:Q<Bit>)->Q<Bit>{apply[checked_op(wrong,Flip)](q)}",
        ),
        (
            "capability",
            "unitary fn bad[const U:Op<Bit>](q:Q<Bit>)->Q<Bit>{U(q)}",
        ),
    ];
    for (id, source) in cases {
        let source = format!("use std::gate::z; {source}");
        let report = lint(&[("library.qli", &source)], false);
        assert_eq!(report.exit_code, 1, "{id}: {:?}", report.envelope);
        let result = report.envelope.result.as_ref().unwrap();
        assert_eq!(result["qleisli_check"]["status"], "failed");
        assert_eq!(result["source_count"], 1);
        assert!(result["source_id"].as_str().unwrap().starts_with("sha256:"));
        assert_eq!(result["tool"]["qleisli_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(report.envelope.diagnostics.len(), 1);
        let diagnostic = &report.envelope.diagnostics[0];
        assert_eq!(diagnostic.category, "compiler", "{id}: {diagnostic:?}");
        assert_eq!(diagnostic.id, id, "{diagnostic:?}");
        assert_eq!(diagnostic.severity, "error");
        assert_eq!(diagnostic.primary.as_ref().unwrap().path, "library.qli");
    }
}

#[test]
fn denied_warnings_retain_the_actual_analysis_result() {
    let source = "use std::gate::z; unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    let report = lint(&[("library.qli", source)], true);
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.envelope.outcome, "error");
    assert!(report.envelope.result.is_some());
    assert_eq!(report.envelope.diagnostics[0].severity, "warning");
    assert_eq!(report.envelope.diagnostics[0].id, "unused_import");
}

#[test]
fn invalid_cli_combinations_are_usage_failures() {
    for args in [
        vec![],
        vec!["--version", "--help"],
        vec!["--version", "--deny-warnings"],
        vec!["--version", "source"],
        vec!["--help", "source"],
        vec!["source", "other"],
        vec!["--format=json", "--format=json", "source"],
        vec!["source", "--deny-warnings", "--deny-warnings"],
        vec!["source", "--unknown"],
        vec!["source", "--format=xml"],
        vec![""],
    ] {
        let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
        let report = qlilint::run(&args);
        assert_eq!(report.exit_code, 2, "{args:?}: {:?}", report.envelope);
        assert_eq!(report.envelope.diagnostics[0].category, "usage");
        assert!(report.envelope.result.is_none());
    }
}

#[test]
fn binary_json_version_help_and_empty_roots_have_one_envelope() {
    let root = root(&[]);
    for args in [
        vec![OsString::from("--version")],
        vec![OsString::from("--help")],
        vec![root.path().as_os_str().to_owned()],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlilint"))
            .arg("--format=json")
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output);
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout.last(), Some(&b'\n'));
        assert_eq!(
            output.stdout.iter().filter(|byte| **byte == b'\n').count(),
            1
        );
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope.format, "qlilint.result");
        assert_eq!(envelope.version, 1);
        assert_eq!(envelope.outcome, "ok");
        if envelope.command == "lint" {
            let result = envelope.result.unwrap();
            assert_eq!(result["source_count"], 0);
            assert_eq!(result["qleisli_check"]["status"], "not_run");
            assert_eq!(result["qleisli_check"]["reason"], "no_sources");
        }
    }
}

#[test]
fn binary_json_failures_use_consistent_exit_codes_and_results() {
    let root = root(&[(
        "library.qli",
        "use std::gate::z; unitary fn identity(q:Q<Bit>)->Q<Bit>{q}",
    )]);
    for (options, expected_exit, result_present, severity) in [
        (vec!["--deny-warnings"], 1, true, "warning"),
        (vec!["--unknown"], 2, false, "error"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_qlilint"))
            .arg(root.path())
            .args(options)
            .arg("--format=json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected_exit));
        assert!(output.stderr.is_empty());
        assert_eq!(
            output.stdout.iter().filter(|byte| **byte == b'\n').count(),
            1
        );
        let envelope: Envelope = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope.outcome, "error");
        assert_eq!(envelope.result.is_some(), result_present);
        assert_eq!(envelope.diagnostics[0].severity, severity);
    }
}

#[test]
fn source_ids_are_portable_and_content_sensitive() {
    let source = "unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
    let first = lint(&[("library.qli", source)], false);
    let second = lint(&[("library.qli", source)], false);
    let changed = lint(&[("library.qli", &format!("{source}\n"))], false);
    assert_eq!(first.exit_code, 0);
    assert_eq!(second.exit_code, 0);
    assert_eq!(changed.exit_code, 0);
    let source_id = |report: &Report| report.envelope.result.as_ref().unwrap()["source_id"].clone();
    assert_eq!(source_id(&first), source_id(&second));
    assert_ne!(source_id(&first), source_id(&changed));
}

#[test]
fn catalog_twelve_checks_scope_effects_and_exact_source_ranges() {
    let bits = r#"
classical fn flip(b: Bit) -> Bit { not b }
classical fn shared(a: Bit, b: Bit, c: Bit) -> Bit { (a xor b) xor (c xor a) }
fn equal_pairs(a: Bit, b: Bit) -> Bit { (a xor b) xor (b xor a) }
fn two_and(a: Bit, b: Bit) -> Bit { (a and b) xor (b and a) }
fn shared_call(a: Bit, b: Bit, c: Bit) -> Bit { (a xor flip(b)) xor (c xor a) }
fn complementary(a: Bit, b: Bit) -> Bit { (not b and a) xor (b and a) }
fn different(a: Bit, b: Bit, c: Bit) -> Bit { (not b and c) xor (b and a) }
fn mask(a: Bit, b: Bit) -> Bit { if a { 0 } else { b } }
fn mask_call(a: Bit, b: Bit) -> Bit { if a { 0 } else { flip(b) } }
fn negated(a: Bit, b: Bit) -> Bit { if a { b } else { if not a { 1 } else { 0 } } }
fn rebound(a: Bit, b: Bit) -> Bit {
    if a { let a = b; if not a { 1 } else { 0 } } else { b }
}
enum Choice { Left, Right }
classical fn same_variant(choice: Choice) -> Choice {
    match choice { Choice::Left => Choice::Left, Choice::Right => Choice::Right }
}
fn swap_variant(choice: Choice) -> Choice {
    match choice { Choice::Left => Choice::Right, Choice::Right => Choice::Left }
}
fn repack(a: Bit, b: Bit, c: Bit) -> (Bit, (Bit, Bit)) {
    let (head, (left, right)) = (a, (b, c)); (head, (left, right))
}
fn permute(a: Bit, b: Bit) -> (Bit, Bit) {
    let (left, right) = (a, b); (right, left)
}
fn unit(b: Bit) -> Bit { (); b }
fn lexical(b: Bit) -> Bit {
    let result = not b;
    if b { let result = 0; result } else { b }
}
fn reads_prior(b: Bit) -> Bit { let result = not b; let result = not result; result }
fn intentional(b: Bit) -> Bit { let _unused = not b; b }
observe fn keep_measurement(q: Q<Bit>) -> Unit { let outcome = measure_z(q); () }
"#;
    let statics = r#"
static fn factor[const n: Nat]() -> Nat { 2 * n + n * 3 }
static fn different[const n: Nat, const m: Nat]() -> Nat { n * 2 + m * 3 }
static fn too_large[const n: Nat]() -> Nat { n * 4294967295 + 2 * n }
static fn underflow_check[const n: Nat]() -> Nat requires n >= 2 { 2 + (n - 2) }
static fn overflow_check[const n: Nat]() -> Nat { (n + 2) - 2 }
static fn unequal_offsets[const n: Nat]() -> Nat requires n + 2 >= 3 { (n + 2) - 3 }
fn fixed[const n: Nat](b: Bit) -> Bit requires n >= 2 { if static n - 2 >= n { b } else { not b } }
fn unequal_bases[const n: Nat, const m: Nat](b: Bit) -> Bit {
    if static n + 2 >= m { b } else { not b }
}
fn trivial[const n: Nat](b: Bit) -> Bit requires 2 != 3 { b }
fn necessary[const n: Nat](b: Bit) -> Bit requires n != 3 { b }
fn empty[const n: Nat](b: Bit) -> Bit { for static _i in n..n carry next = b { yield not next; } }
fn single[const n: Nat](b: Bit) -> Bit requires n >= 1 {
    for static _i in n - 1..n carry next = b { yield not next; }
}
fn many[const n: Nat](b: Bit) -> Bit {
    for static _i in n..n + 2 carry next = b { yield not next; }
}
unitary fn tuple_carry(a: Q<Bit>, b: Q<Bit>) -> (Q<Bit>, Q<Bit>) {
    qfor static _i in 0..1 carry (x, y) = (a, b) { yield (x, y); }
}
fn swapped_carry(a: Bit, b: Bit) -> (Bit, Bit) {
    for static _i in 0..2 carry (x, y) = (a, b) { yield (y, x); }
}
"#;
    let imports = r#"#![no_implicit_prelude]
use std::gate::x;
use std::gate::z;
use std::gate::t;
// This comment keeps the next import separate.
use std::gate::s;
use std::gate::{sdg};
unitary fn gates(q: Q<Bit>) -> Q<Bit> { sdg(s(t(z(x(q))))) }
"#;
    let resources = r#"
fn round_trip(a: Q<Bit>, b: Q<Bit>) -> (Q<Bit>, Q<Bit>) { split(join(a, b)) }
fn unit_round_trip() -> Unit { finish(unit(())) }
observe fn consume() -> Unit { discard(std::state::init0()) }
observe fn prepared() -> Bit { measure_z(h(init0())) }
"#;
    let shadowed_init = r#"
fn init0() -> Q<Bit> { h(std::state::init0()) }
observe fn observe_shadow() -> Bit { measure_z(init0()) }
"#;
    let shadowed_consumer = r#"
observe fn measure_z(q: Q<Bit>) -> Bit { discard(q); 0 }
observe fn call_shadow() -> Bit { measure_z(std::state::init0()) }
"#;
    let resolved = r#"#![no_implicit_prelude]
use std::state::init0;
observe fn fresh() -> Bit { measure_z(init0()) }
"#;
    let files = [
        ("bits.qli", bits),
        ("statics.qli", statics),
        ("imports.qli", imports),
        ("resources.qli", resources),
        ("shadowed_init.qli", shadowed_init),
        ("shadowed_consumer.qli", shadowed_consumer),
        ("resolved.qli", resolved),
    ];
    let mut expected = [
        (
            "bits.qli",
            "bit_xor_shared_operand",
            "(a xor b) xor (c xor a)",
        ),
        (
            "bits.qli",
            "bit_xor_shared_operand",
            "(a xor b) xor (b xor a)",
        ),
        (
            "bits.qli",
            "bit_duplicate_conjunction",
            "(a and b) xor (b and a)",
        ),
        (
            "bits.qli",
            "bit_complemented_conjunctions",
            "(not b and a) xor (b and a)",
        ),
        ("bits.qli", "if_bit_mask", "if a { 0 } else { b }"),
        ("bits.qli", "if_complemented_condition", "not a"),
        (
            "bits.qli",
            "match_variant_identity",
            "match choice { Choice::Left => Choice::Left, Choice::Right => Choice::Right }",
        ),
        ("bits.qli", "let_tuple_and_return", "(head, (left, right))"),
        ("bits.qli", "redundant_unit_statement", "();"),
        ("bits.qli", "unused_classical_local", "result"),
        ("bits.qli", "shadowed_by_literal_binding", "result"),
        ("bits.qli", "unused_classical_local", "outcome"),
        ("statics.qli", "static_factor_common_nat", "2 * n + n * 3"),
        ("statics.qli", "static_offset_cancellation", "2 + (n - 2)"),
        ("statics.qli", "static_offset_cancellation", "(n + 2) - 2"),
        ("statics.qli", "static_shifted_comparison", "n - 2 >= n"),
        ("statics.qli", "trivial_static_requirement", "2 != 3"),
        ("statics.qli", "symbolic_empty_static_fold", "n..n"),
        (
            "statics.qli",
            "symbolic_single_iteration_static_fold",
            "n - 1..n",
        ),
        ("statics.qli", "unchanged_static_tuple_carry", "(x, y)"),
        (
            "imports.qli",
            "merge_adjacent_imports",
            "use std::gate::x;\nuse std::gate::z;\nuse std::gate::t;",
        ),
        (
            "imports.qli",
            "single_member_import_group",
            "use std::gate::{sdg};",
        ),
        (
            "resources.qli",
            "split_join_round_trip",
            "split(join(a, b))",
        ),
        (
            "resources.qli",
            "finish_unit_round_trip",
            "finish(unit(()))",
        ),
        (
            "resources.qli",
            "fresh_bit_immediately_consumed",
            "discard(std::state::init0())",
        ),
        (
            "resolved.qli",
            "fresh_bit_immediately_consumed",
            "measure_z(init0())",
        ),
    ];
    let ids = expected
        .iter()
        .map(|(_, id, _)| *id)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), 22);
    let settings = ids
        .into_iter()
        .map(|id| {
            serde_json::json!({
                "kind": "rule", "id": id, "level": "warn",
            })
        })
        .collect::<Vec<_>>();
    let config = serde_json::json!({"version": 1, "settings": settings});
    assert!(warnings(&lint(&files, false)).is_empty());
    let report = lint_with_policy(&files, &config.to_string());
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let mut actual = report
        .envelope
        .diagnostics
        .iter()
        .map(|item| {
            assert_eq!(item.severity, "warning");
            assert_eq!(item.category, "lint");
            let location = item.primary.as_ref().unwrap();
            let (path, source) = files
                .iter()
                .find(|(path, _)| *path == location.path)
                .unwrap();
            (
                *path,
                item.id.as_str(),
                &source[location.start..location.end],
            )
        })
        .collect::<Vec<_>>();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn new_advisories_respect_checked_gate_identity_and_exact_source_patterns() {
    let gates = r#"
#![no_implicit_prelude]
use facade::z;
unitary fn run[const U: Op<Bit>](q: Q<Bit>) -> Q<Bit> requires Applicable(U) { U(q) }
unitary fn inverse(q: Q<Bit>) -> Q<Bit> { run[adjoint(z)](q) }
unitary fn even(q: Q<Bit>) -> Q<Bit> { run[power(std::gate::x, 2)](q) }
unitary fn identity_call(q: Q<Bit>) -> Q<Bit> { std::gate::id[type(Bit)](q) }
unitary fn quarter_turn(q: Q<Bit>) -> Q<Bit> { adjoint(std::gate::t)(q) }
"#;
    let local = r#"
unitary fn id(q: Q<Bit>) -> Q<Bit> { std::gate::x(q) }
unitary fn x(q: Q<Bit>) -> Q<Bit> { std::gate::t(q) }
unitary fn use_local(q: Q<Bit>) -> Q<Bit> { adjoint(x)(power(x, 2)(id(q))) }
"#;
    let arithmetic = r#"
fn disjunction(a: Bit, b: Bit) -> Bit { if a { b } else { 1 } }
fn existing_mask(a: Bit, b: Bit) -> Bit { if a { b } else { 0 } }
fn same_bit(a: Bit) -> Bit { if a { a } else { 1 } }
fn computed(a: Bit, b: Bit) -> Bit { if a { 1 } else { not b } }
fn bound[const n: Nat](b: Bit) -> Bit requires n >= n { b }
fn other_bound[const n: Nat, const m: Nat](b: Bit) -> Bit requires n <= m { b }
fn scaled[const n: Nat, const m: Nat](b: Bit) -> Bit {
    if static n * 3 != 3 * m { b } else { not b }
}
fn unscaled[const n: Nat, const m: Nat](b: Bit) -> Bit {
    if static n * 3 != 2 * m { b } else { not b }
}
"#;
    let files = [
        ("gates.qli", gates),
        ("facade.qli", "pub use std::gate::z;"),
        ("local.qli", local),
        ("arithmetic.qli", arithmetic),
    ];
    let expected = [
        ("adjoint_of_standard_involution", "gates.qli", "z"),
        (
            "power_of_standard_involution",
            "gates.qli",
            "power(std::gate::x, 2)",
        ),
        (
            "redundant_standard_identity",
            "gates.qli",
            "std::gate::id[type(Bit)](q)",
        ),
        ("if_bit_or", "arithmetic.qli", "if a { b } else { 1 }"),
        ("reflexive_static_requirement", "arithmetic.qli", "n >= n"),
        (
            "scaled_static_comparison",
            "arithmetic.qli",
            "n * 3 != 3 * m",
        ),
    ];
    let default = lint(&files, false);
    assert!(
        warnings(&default)
            .iter()
            .all(|finding| { !expected.iter().any(|(id, _, _)| finding.id == *id) })
    );
    let settings =
        expected.map(|(id, _, _)| serde_json::json!({"kind":"rule","id":id,"level":"deny"}));
    let report = lint_with_policy(
        &files,
        &serde_json::json!({
            "version": 1,
            "settings": settings,
        })
        .to_string(),
    );
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope.diagnostics);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed",
        "{:?}",
        report.envelope.diagnostics,
    );
    let diagnostics = &report.envelope.diagnostics;
    assert_eq!(diagnostics.len(), expected.len(), "{diagnostics:?}");
    for (id, path, highlighted) in expected {
        let diagnostic = diagnostics.iter().find(|item| item.id == id).unwrap();
        let location = diagnostic.primary.as_ref().unwrap();
        let source = files.iter().find(|(label, _)| *label == path).unwrap().1;
        assert_eq!(diagnostic.severity, "error");
        assert_eq!(location.path, path);
        assert_eq!(&source[location.start..location.end], highlighted);
    }
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.id == "power_of_standard_involution" && diagnostic.message.contains("even")
    }));
}

#[test]
fn conditional_select_and_repeated_involution_are_opt_in_and_respect_scope() {
    let bits = r#"
fn select(s: Bit, a: Bit, b: Bit) -> Bit { (a and s) xor (not s and b) }
classical fn reversed(s: Bit, a: Bit, b: Bit) -> Bit { (b and not s) xor (s and a) }
fn same_payload(s: Bit, a: Bit) -> Bit { (s and a) xor (not s and a) }
fn distinct_guards(s: Bit, t: Bit, a: Bit, b: Bit) -> Bit { (s and a) xor (not t and b) }
fn flip(a: Bit) -> Bit { not a }
fn call_in_payload(s: Bit, a: Bit, b: Bit) -> Bit { (s and flip(a)) xor (not s and b) }
"#;
    let gates = r#"
#![no_implicit_prelude]
use facade::z;
unitary fn same_x(q: Q<Bit>) -> Q<Bit> { std::gate::x(std::gate::x(q)) }
unitary fn same_z(q: Q<Bit>) -> Q<Bit> { z(std::gate::z(q)) }
unitary fn mixed(q: Q<Bit>) -> Q<Bit> { z(std::gate::x(q)) }
unitary fn phase(q: Q<Bit>) -> Q<Bit> { std::gate::t(std::gate::t(q)) }
unitary fn x(q: Q<Bit>) -> Q<Bit> { std::gate::z(q) }
unitary fn shadowed(q: Q<Bit>) -> Q<Bit> { x(std::gate::x(q)) }
"#;
    let files = [
        ("bits.qli", bits),
        ("facade.qli", "pub use std::gate::z;"),
        ("gates.qli", gates),
    ];
    let ids = ["bit_conditional_select", "repeated_standard_involution"];
    assert!(
        warnings(&lint(&files, false))
            .iter()
            .all(|item| !ids.contains(&item.id.as_str()))
    );
    let settings = ids.map(|id| serde_json::json!({"kind":"rule","id":id,"level":"deny"}));
    let policy = serde_json::json!({"version":1,"settings":settings});
    let report = lint_with_policy(&files, &policy.to_string());
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope.diagnostics);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let actual = report
        .envelope
        .diagnostics
        .iter()
        .map(|item| {
            assert_eq!(item.severity, "error");
            let location = item.primary.as_ref().unwrap();
            let (_, source) = files
                .iter()
                .find(|(path, _)| *path == location.path)
                .unwrap();
            (
                item.id.as_str(),
                location.path.as_str(),
                &source[location.start..location.end],
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            (ids[0], "bits.qli", "(a and s) xor (not s and b)"),
            (ids[0], "bits.qli", "(b and not s) xor (s and a)"),
            (ids[1], "gates.qli", "std::gate::x(std::gate::x(q))"),
            (ids[1], "gates.qli", "z(std::gate::z(q))"),
        ]
    );
}

#[test]
fn exact_gate_advisories_distinguish_controlled_phases_and_local_names() {
    let gates = r#"
#![no_implicit_prelude]
use facade::{s, sdg};
unitary fn run[const U: Op<Bit>](q: Q<Bit>) -> Q<Bit> requires Applicable(U) { U(q) }
unitary fn cancel(q: Q<Bit>) -> Q<Bit> { s(sdg(q)) }
unitary fn doubled(q: Q<Bit>) -> Q<Bit> { std::gate::tdg(std::gate::tdg(q)) }
unitary fn changed(q: Q<Bit>) -> Q<Bit> { h(std::gate::x(h(q))) }
unitary fn inverse(q: Q<Bit>) -> Q<Bit> { run[adjoint(sdg)](q) }
unitary fn period(q: Q<Bit>) -> Q<Bit> { run[power(std::gate::t, 8)](q) }
unitary fn negative(q: Q<Bit>) -> Q<Bit> { power(s, 3)(q) }
unitary fn unnamed(q: Q<Bit>) -> Q<Bit> { power(std::gate::t, 3)(q) }
unitary fn mixed(q: Q<Bit>) -> Q<Bit> { h(s(h(q))) }
unitary fn unrelated(q: Q<Bit>) -> Q<Bit> { s(std::gate::tdg(q)) }
unitary fn other(q: Q<Bit>) -> Q<Bit> { std::gate::z(std::gate::z(q)) }
"#;
    let local = r#"
unitary fn t(q: Q<Bit>) -> Q<Bit> { h(q) }
unitary fn s(q: Q<Bit>) -> Q<Bit> { h(q) }
unitary fn z(q: Q<Bit>) -> Q<Bit> { h(q) }
unitary fn shadow(q: Q<Bit>) -> Q<Bit> { adjoint(t)(power(s, 2)(t(t(q)))) }
unitary fn shadow_z(q: Q<Bit>) -> Q<Bit> { h(z(h(q))) }
observe fn shadow_read() -> Bit { measure_z(t(init0())) }
"#;
    let readout = r#"
unitary fn undo(q: Q<Bit>) -> Q<Bit> { h(h(q)) }
unitary fn pair(q: Q<Bit>) -> Q<Bit> { std::gate::tdg(t(q)) }
observe fn before() -> Bit { measure_z(z(h(init0()))) }
observe fn after() -> Bit { measure_z(h(std::gate::sdg(init0()))) }
observe fn interference(q: Q<Bit>) -> Bit { measure_z(h(t(q))) }
observe fn flip() -> Bit { measure_z(x(init0())) }
"#;
    let files = [
        ("facade.qli", "pub use std::gate::{s, sdg};"),
        ("gates.qli", gates),
        ("local.qli", local),
        ("readout.qli", readout),
    ];
    let ids = [
        "inverse_standard_phases",
        "repeated_standard_phase",
        "hadamard_conjugation",
        "adjoint_of_standard_phase",
        "power_of_standard_phase",
        "repeated_hadamard",
        "phase_before_z_measurement",
        "phase_on_fresh_zero",
    ];
    let default = lint(&files, true);
    assert_eq!(default.exit_code, 0, "{:?}", default.envelope.diagnostics);
    let settings = ids.map(|id| serde_json::json!({"kind":"rule","id":id,"level":"deny"}));
    let policy = serde_json::json!({"version":1,"settings":settings});
    let report = lint_with_policy(&files, &policy.to_string());
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope.diagnostics);
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let highlights = report
        .envelope
        .diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, "error");
            let loc = diagnostic.primary.as_ref().unwrap();
            let source = files.iter().find(|(path, _)| *path == loc.path).unwrap().1;
            (diagnostic.id.as_str(), &source[loc.start..loc.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(
        highlights,
        [
            (ids[0], "s(sdg(q))"),
            (ids[1], "std::gate::tdg(std::gate::tdg(q))"),
            (ids[2], "h(std::gate::x(h(q)))"),
            (ids[3], "sdg"),
            (ids[4], "power(std::gate::t, 8)"),
            (ids[4], "power(s, 3)"),
            (ids[5], "h(h(q))"),
            (ids[0], "std::gate::tdg(t(q))"),
            (ids[6], "measure_z(z(h(init0())))"),
            (ids[7], "std::gate::sdg(init0())"),
        ]
    );
    for (index, replacement) in [(1, "sdg"), (2, "z"), (3, "s"), (4, "id"), (5, "sdg")] {
        assert!(
            report.envelope.diagnostics[index]
                .message
                .contains(&format!("std::gate::{replacement}`"))
        );
    }
}

#[test]
fn maximal_involutions_report_outer_spans_and_keep_other_input_checks() {
    let source = r#"
unitary fn hhh(q: Q<Bit>) -> Q<Bit> { h(h(h(q))) }
unitary fn hhhh(q: Q<Bit>) -> Q<Bit> { h(h(h(h(q)))) }
unitary fn ttt(q: Q<Bit>) -> Q<Bit> { t(t(t(q))) }
unitary fn separate(q: Q<Bit>) -> Q<Bit> { h(h(t(h(h(q))))) }
unitary fn odd(q: Q<Bit>) -> Q<Bit> { x(std::gate::x(x(q))) }
unitary fn even(q: Q<Bit>) -> Q<Bit> { z(z(z(z(q)))) }
observe fn nested() -> Bit { measure_z(h(h(t(init0())))) }
"#;
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"repeated_hadamard","level":"deny"},
        {"kind":"rule","id":"repeated_standard_involution","level":"deny"},
        {"kind":"rule","id":"repeated_standard_phase","level":"deny"},
        {"kind":"rule","id":"phase_on_fresh_zero","level":"deny"}
    ]}"#;
    let report = lint_with_policy(&[("runs.qli", source)], policy);
    let items = &report.envelope.diagnostics;
    assert_eq!(report.exit_code, 1, "{items:?}");
    let expected = [
        ("repeated_hadamard", "h(h(h(q)))", "one Hadamard"),
        ("repeated_hadamard", "h(h(h(h(q))))", "identity"),
        ("repeated_standard_phase", "t(t(t(q)))", "std::gate::s"),
        ("repeated_hadamard", "h(h(t(h(h(q)))))", "identity"),
        ("repeated_hadamard", "h(h(q))", "identity"),
        (
            "repeated_standard_involution",
            "x(std::gate::x(x(q)))",
            "one standard X",
        ),
        ("repeated_standard_involution", "z(z(z(z(q))))", "identity"),
        ("repeated_hadamard", "h(h(t(init0())))", "identity"),
        ("phase_on_fresh_zero", "t(init0())", "fresh zero"),
    ];
    assert_eq!(items.len(), expected.len(), "{items:?}");
    for (item, (id, span, message)) in items.iter().zip(expected) {
        assert_eq!(item.id, id);
        assert_eq!(item.severity, "error");
        assert!(item.message.contains(message), "{item:?}");
        let loc = item.primary.as_ref().unwrap();
        assert_eq!(&source[loc.start..loc.end], span);
    }
}

#[test]
fn gate_context_respects_resolved_names_and_measurement_boundaries() {
    let checked = r#"
#![no_implicit_prelude]
use facade::{x, s, sdg, tdg};
unitary fn merged(q: Q<Bit>) -> Q<Bit> { s(tdg(q)) }
unitary fn sandwich(q: Q<Bit>) -> Q<Bit> { sdg(x(std::gate::sdg(q))) }
unitary fn conjugated(q: Q<Bit>) -> Q<Bit> { x(s(std::gate::x(q))) }
observe fn fixed() -> Bit { measure_z(h(x(h(std::state::init0())))) }
observe fn flip(q: Q<Bit>) -> Bit { measure_z(x(q)) }
observe fn dropped(q: Q<Bit>) -> Unit { discard(std::gate::z(q)) }
observe fn drop_h(q: Q<Bit>) -> Unit { discard(h(q)) }
unitary fn different(q: Q<Bit>) -> Q<Bit> { s(x(sdg(q))) }
unitary fn unnamed(q: Q<Bit>) -> Q<Bit> { s(std::gate::t(q)) }
unitary fn inverse(q: Q<Bit>) -> Q<Bit> { s(sdg(q)) }
unitary fn same(q: Q<Bit>) -> Q<Bit> { s(s(q)) }
observe fn arbitrary(q: Q<Bit>) -> Bit { measure_z(h(x(h(q)))) }
observe fn separate(q: Q<Bit>) -> Bit { let r = x(q); measure_z(r) }
observe fn indirect(q: Q<Bit>) -> Unit { discard(merged(q)) }
"#;
    let local = r#"
unitary fn x(q: Q<Bit>) -> Q<Bit> { q }
unitary fn s(q: Q<Bit>) -> Q<Bit> { q }
unitary fn local_pair(q: Q<Bit>) -> Q<Bit> { s(std::gate::tdg(q)) }
unitary fn local_gate(q: Q<Bit>) -> Q<Bit> { x(t(x(q))) }
observe fn read() -> Bit { measure_z(x(h(init0()))) }
observe fn drop_local(q: Q<Bit>) -> Unit { discard(s(q)) }
"#;
    let files = [
        ("facade.qli", "pub use std::gate::{x, s, sdg, tdg};"),
        ("gates.qli", checked),
        ("local.qli", local),
    ];
    let ids = [
        "mixed_standard_phases",
        "phase_sandwich",
        "x_conjugated_phase",
        "x_on_fresh_plus",
        "x_before_z_measurement",
        "gate_before_discard",
    ];
    let clean = lint(&files, true);
    assert_eq!(clean.exit_code, 0, "{:?}", clean.envelope.diagnostics);
    let settings = ids.map(|id| serde_json::json!({"kind":"rule","id":id,"level":"deny"}));
    let policy = serde_json::json!({"version":1,"settings":settings});
    let report = lint_with_policy(&files, &policy.to_string());
    let items = &report.envelope.diagnostics;
    assert_eq!(report.exit_code, 1, "{items:?}");
    assert_eq!(
        report.envelope.result.as_ref().unwrap()["qleisli_check"]["status"],
        "passed"
    );
    let found = items
        .iter()
        .map(|item| {
            assert_eq!(item.severity, "error");
            let loc = item.primary.as_ref().unwrap();
            assert_eq!(loc.path, "gates.qli");
            (item.id.as_str(), &checked[loc.start..loc.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            (ids[0], "s(tdg(q))"),
            (ids[1], "sdg(x(std::gate::sdg(q)))"),
            (ids[2], "x(s(std::gate::x(q)))"),
            (ids[3], "x(h(std::state::init0()))"),
            (ids[4], "measure_z(x(q))"),
            (ids[5], "discard(std::gate::z(q))"),
            (ids[5], "discard(h(q))"),
        ]
    );
    assert!(items[0].message.contains("std::gate::t"));
    assert!(items[1].message.contains("scalar -i."));
    assert!(items[2].message.contains("std::gate::sdg"));
    assert!(items[2].message.contains("scalar i."));
}

#[test]
fn readout_requires_checked_gates_and_preserves_the_scalar_on_one() {
    let source = r#"
use gates::{x, z};
observe fn unchanged(q: Q<Bit>) -> Bit { measure_z(h(x(q))) }
observe fn opposite(q: Q<Bit>) -> Bit { measure_z(h(std::gate::z(q))) }
observe fn diagonal(q: Q<Bit>) -> Bit { measure_z(h(t(q))) }
observe fn other_axis(q: Q<Bit>) -> Bit { measure_z(z(h(q))) }
observe fn indirect(q: Q<Bit>) -> Bit { let r = x(q); measure_z(h(r)) }
isometry fn phase_zero() -> Q<Bit> { z(init0()) }
isometry fn different() -> Q<Bit> { t(x(h(init0()))) }
isometry fn p1() -> Q<Bit> { t(x(init0())) }
isometry fn p2() -> Q<Bit> { std::gate::s(x(init0())) }
isometry fn p4() -> Q<Bit> { z(x(std::state::init0())) }
isometry fn p6() -> Q<Bit> { std::gate::sdg(x(init0())) }
isometry fn p7() -> Q<Bit> { std::gate::tdg(std::gate::x(init0())) }
"#;
    let local = r#"
unitary fn x(q: Q<Bit>) -> Q<Bit> { q }
unitary fn z(q: Q<Bit>) -> Q<Bit> { q }
observe fn read_x(q: Q<Bit>) -> Bit { measure_z(h(x(q))) }
observe fn read_z(q: Q<Bit>) -> Bit { measure_z(h(z(q))) }
isometry fn local_x() -> Q<Bit> { t(x(init0())) }
isometry fn local_z() -> Q<Bit> { z(std::gate::x(init0())) }
"#;
    let files = [
        ("gates.qli", "pub use std::gate::{x, z};"),
        ("readout.qli", source),
        ("local.qli", local),
    ];
    assert!(warnings(&lint(&files, true)).is_empty());
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"x_before_x_measurement","level":"deny"},
        {"kind":"rule","id":"z_before_x_measurement","level":"deny"},
        {"kind":"rule","id":"phase_on_fresh_one","level":"deny"}
    ]}"#;
    let report = lint_with_policy(&files, policy);
    let items = &report.envelope.diagnostics;
    assert_eq!(report.exit_code, 1, "{items:?}");
    assert_eq!(items.len(), 7, "{items:?}");
    let expected = [
        ("x_before_x_measurement", "measure_z(h(x(q)))", "unchanged."),
        (
            "z_before_x_measurement",
            "measure_z(h(std::gate::z(q)))",
            "complements",
        ),
        ("phase_on_fresh_one", "t(x(init0()))", "scalar exp(iπ/4)."),
        (
            "phase_on_fresh_one",
            "std::gate::s(x(init0()))",
            "scalar i.",
        ),
        (
            "phase_on_fresh_one",
            "z(x(std::state::init0()))",
            "scalar -1.",
        ),
        (
            "phase_on_fresh_one",
            "std::gate::sdg(x(init0()))",
            "scalar -i.",
        ),
        (
            "phase_on_fresh_one",
            "std::gate::tdg(std::gate::x(init0()))",
            "scalar exp(-iπ/4).",
        ),
    ];
    for (item, (id, snippet, message)) in items.iter().zip(expected) {
        let loc = item.primary.as_ref().unwrap();
        assert_eq!(loc.path, "readout.qli");
        assert_eq!(item.severity, "error");
        assert_eq!(item.id, id);
        assert_eq!(&source[loc.start..loc.end], snippet);
        assert!(item.message.contains(message), "{item:?}");
    }
}

#[test]
fn masks_and_parity_use_local_names_in_both_modes() {
    let source = r#"
fn impossible(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) and (c and not a) }
classical fn opposite(a: Bit, b: Bit) -> Bit { (not b and a) and (b and a) }
fn repeat(a: Bit, b: Bit) -> Bit { (a and b) and (b and a) }
classical fn parity(a: Bit, b: Bit) -> Bit { (a xor b) and (a xor b) }
fn cancel(a: Bit, b: Bit) -> Bit { a xor (not a xor b) }
classical fn reverse(a: Bit, b: Bit) -> Bit { (b xor a) xor not a }
fn different(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) and (c and b) }
fn mixed(a: Bit, b: Bit) -> Bit { (a xor b) and (b and a) }
fn different_bits(a: Bit, b: Bit, c: Bit) -> Bit { a xor (not b xor c) }
fn single(a: Bit) -> Bit { a xor (not a xor a) }
fn computed(a: Bit, b: Bit) -> Bit { (a and b) and (not a and parity(a, b)) }
fn computed_xor(a: Bit, b: Bit) -> Bit { a xor (not a xor parity(a, b)) }
observe fn read(q: Q<Bit>) -> Bit { measure_z(h(x(q))) }
"#;
    let files = [("masks.qli", source)];
    let ids = [
        "bit_conflicting_products",
        "bit_repeated_pair",
        "bit_xor_nested_complement",
    ];
    let mut settings = ids
        .map(|id| serde_json::json!({"kind":"rule","id":id,"level":"warn"}))
        .to_vec();
    let policy = serde_json::json!({"version":1,"settings":settings});
    let checked = lint_with_policy(&files, &policy.to_string());
    let dir = root(&files);
    let path = dir.path().join("lint.json");
    settings.push(serde_json::json!({"kind":"rule","id":"x_before_x_measurement","level":"deny"}));
    fs::write(
        &path,
        serde_json::json!({"version":1,"settings":settings}).to_string(),
    )
    .unwrap();
    let syntax = qlilint::run(&[
        dir.path().as_os_str().to_owned(),
        "--syntax-only".into(),
        "--lint-config".into(),
        path.into_os_string(),
    ]);
    for report in [checked, syntax] {
        assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
        let spans: Vec<_> = report
            .envelope
            .diagnostics
            .iter()
            .map(|item| {
                let loc = item.primary.as_ref().unwrap();
                (item.id.as_str(), &source[loc.start..loc.end])
            })
            .collect();
        assert_eq!(
            spans,
            [
                (ids[0], "(a and b) and (c and not a)"),
                (ids[0], "(not b and a) and (b and a)"),
                (ids[1], "(a and b) and (b and a)"),
                (ids[1], "(a xor b) and (a xor b)"),
                (ids[2], "a xor (not a xor b)"),
                (ids[2], "(b xor a) xor not a"),
            ]
        );
    }
}

#[test]
fn mixed_phase_pairs_require_a_single_named_result_in_either_order() {
    let gates = ["z", "s", "sdg", "t", "tdg"];
    let mut source = String::new();
    let mut expected = Vec::new();
    for a in gates {
        for b in gates {
            let calls = format!("std::gate::{a}(std::gate::{b}(q))");
            source.push_str(&format!(
                "unitary fn pair_{a}_{b}(q: Q<Bit>) -> Q<Bit> {{ {calls} }}\n"
            ));
            let result = match (a, b) {
                ("z", "s") | ("s", "z") => "sdg",
                ("z", "sdg") | ("sdg", "z") => "s",
                ("s", "tdg") | ("tdg", "s") => "t",
                ("sdg", "t") | ("t", "sdg") => "tdg",
                _ => continue,
            };
            expected.push((calls, result));
        }
    }
    let policy =
        r#"{"version":1,"settings":[{"kind":"rule","id":"mixed_standard_phases","level":"warn"}]}"#;
    let report = lint_with_policy(&[("pairs.qli", &source)], policy);
    let items = &report.envelope.diagnostics;
    assert_eq!(report.exit_code, 0, "{items:?}");
    assert_eq!(items.len(), expected.len());
    for (item, (calls, gate)) in items.iter().zip(expected) {
        assert_eq!(item.id, "mixed_standard_phases");
        assert_eq!(item.severity, "warning");
        let loc = item.primary.as_ref().unwrap();
        assert_eq!(&source[loc.start..loc.end], calls);
        assert!(item.message.ends_with(&format!("to `std::gate::{gate}`.")));
    }
}

#[test]
fn phase_runs_report_once_without_hiding_the_inner_input_or_crossing_other_gates() {
    let source = r#"
unitary fn scalar(q: Q<Bit>) -> Q<Bit> { t(t(t(std::gate::t(t(t(t(q))))))) }
unitary fn separated(q: Q<Bit>) -> Q<Bit> { t(t(t(h(t(t(q)))))) }
observe fn fresh() -> Bit { measure_z(h(t(t(init0())))) }
"#;
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"repeated_standard_phase","level":"warn"},
        {"kind":"rule","id":"phase_on_fresh_zero","level":"warn"}
    ]}"#;
    let report = lint_with_policy(&[("runs.qli", source)], policy);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    let actual = report
        .envelope
        .diagnostics
        .iter()
        .map(|item| {
            let loc = item.primary.as_ref().unwrap();
            (item.id.as_str(), &source[loc.start..loc.end])
        })
        .collect::<Vec<_>>();
    let repeated = "repeated_standard_phase";
    assert_eq!(
        actual,
        [
            (repeated, "t(t(t(std::gate::t(t(t(t(q)))))))"),
            (repeated, "t(t(t(h(t(t(q))))))"),
            (repeated, "t(t(q))"),
            (repeated, "t(t(init0()))"),
            ("phase_on_fresh_zero", "t(init0())"),
        ]
    );
    assert!(
        report.envelope.diagnostics[0]
            .message
            .contains("`std::gate::tdg`")
    );
    assert!(
        report.envelope.diagnostics[1]
            .message
            .contains("`std::gate::s` followed by `std::gate::t`")
    );
}

#[test]
fn phase_power_suggestions_cover_each_residue_and_skip_unnamed_turns() {
    let policy = r#"{"version":1,"settings":[{"kind":"rule","id":"power_of_standard_phase","level":"warn"}]}"#;
    // Rows give the exact named results for exponents 2 through 9.
    for (gate, names) in [
        ("s", ["z", "sdg", "id", "s", "z", "sdg", "id", "s"]),
        ("sdg", ["z", "s", "id", "sdg", "z", "s", "id", "sdg"]),
        ("t", ["s", "", "z", "", "sdg", "tdg", "id", "t"]),
        ("tdg", ["sdg", "", "z", "", "s", "t", "id", "tdg"]),
    ] {
        let mut source = String::new();
        let mut expected = Vec::new();
        for (count, name) in (2..=9).zip(names) {
            let power = format!("power(std::gate::{gate}, {count})");
            source.push_str(&format!(
                "unitary fn p{count}(q: Q<Bit>) -> Q<Bit> {{ {power}(q) }}\n"
            ));
            if !name.is_empty() {
                expected.push((power, name));
            }
        }
        let report = lint_with_policy(&[("powers.qli", &source)], policy);
        assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
        assert_eq!(report.envelope.diagnostics.len(), expected.len());
        for (item, (power, name)) in report.envelope.diagnostics.iter().zip(expected) {
            let span = item.primary.as_ref().unwrap();
            assert_eq!(item.id, "power_of_standard_phase");
            assert_eq!(&source[span.start..span.end], power);
            assert!(item.message.contains(&format!("`std::gate::{name}`")));
        }
    }
}

#[test]
fn paired_products_require_opposite_polarities_of_the_same_two_local_bits() {
    let source = r#"
fn same(a: Bit, b: Bit) -> Bit { (not b and not a) xor (a and b) }
classical fn unequal(a: Bit, b: Bit) -> Bit { (not b and a) xor (not a and b) }
fn third(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) xor (not a and not c) }
fn half(a: Bit, b: Bit) -> Bit { (a and b) xor (not a and b) }
fn repeated(a: Bit) -> Bit { (a and a) xor (not a and not a) }
fn flip(a: Bit) -> Bit { not a }
fn call(a: Bit, b: Bit) -> Bit { (a and flip(b)) xor (not a and b) }
fn ignored(a: Bit, b: Bit) -> Bit { (a and not b) xor (b and not a) }
"#;
    let files = [("bits.qli", source)];
    let ids = ["bit_equality_products", "bit_inequality_products"];
    assert_eq!(lint(&files, true).exit_code, 0);
    let policy = serde_json::json!({
        "version":1,
        "settings":ids.map(|id| serde_json::json!({"kind":"rule","id":id,"level":"warn"})),
        "scopes":[{"module":"bits.qli","function":"ignored","reason":"Explicit truth table.",
            "settings":[{"kind":"rule","id":ids[1],"level":"allow"}]}],
    });
    let report = lint_with_policy(&files, &policy.to_string());
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
    let actual = report
        .envelope
        .diagnostics
        .iter()
        .map(|item| {
            assert_eq!(item.severity, "warning");
            let loc = item.primary.as_ref().unwrap();
            (item.id.as_str(), &source[loc.start..loc.end])
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            (ids[0], "(not b and not a) xor (a and b)"),
            (ids[1], "(not b and a) xor (not a and b)"),
        ]
    );
}

#[test]
fn product_and_parity_rules_handle_both_syntax_trees_and_preserve_polarity() {
    let source = r#"
fn impossible(a: Bit, b: Bit) -> Bit { (a and b) and (b xor a) }
classical fn fixed(a: Bit, b: Bit) -> Bit { (b xor a) and (not b and a) }
fn either(a: Bit, b: Bit) -> Bit { (not b xor a) xor (a and not b) }
classical fn neither(a: Bit, b: Bit) -> Bit { (not a and b) xor (b xor a) }
classical fn opposite(a: Bit, b: Bit) -> Bit { (b xor a) and (not a xor b) }
fn complement(a: Bit, b: Bit) -> Bit { (not a xor not b) xor (a xor not b) }
fn shared(a: Bit, b: Bit, c: Bit) -> Bit { (a and not b) and (not b and c) }
fn same(a: Bit, b: Bit) -> Bit { (a xor b) xor (not b xor not a) }
fn different(a: Bit, b: Bit, c: Bit) -> Bit { (a xor b) xor (b and c) }
fn repeated(a: Bit, b: Bit) -> Bit { (a and b) and (b and a) }
fn conflict(a: Bit, b: Bit) -> Bit { (a and b) and (b and not a) }
fn duplicate(a: Bit) -> Bit { (a xor a) and (a and a) }
fn constant(a: Bit) -> Bit { (a xor 1) and (a and 1) }
fn computed(a: Bit, b: Bit) -> Bit { (fixed(a, b) and a) xor (a xor b) }
fn double(a: Bit, b: Bit) -> Bit { (not not a and b) and (a xor b) }
"#;
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"bit_masked_parity","level":"warn"},
        {"kind":"rule","id":"bit_product_xor_parity","level":"warn"},
        {"kind":"rule","id":"bit_opposite_parities","level":"warn"},
        {"kind":"rule","id":"bit_overlapping_products","level":"warn"}
    ]}"#;
    let report = lint_with_policy(&[("masks.qli", source)], policy);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let expected = [
        (
            "bit_masked_parity",
            "(a and b) and (b xor a)",
            "always zero",
        ),
        (
            "bit_masked_parity",
            "(b xor a) and (not b and a)",
            "product alone",
        ),
        (
            "bit_product_xor_parity",
            "(not b xor a) xor (a and not b)",
            "`not (not a and b)`",
        ),
        (
            "bit_product_xor_parity",
            "(not a and b) xor (b xor a)",
            "`a and not b`",
        ),
        (
            "bit_opposite_parities",
            "(b xor a) and (not a xor b)",
            "result is 0",
        ),
        (
            "bit_opposite_parities",
            "(not a xor not b) xor (a xor not b)",
            "result is 1",
        ),
        (
            "bit_overlapping_products",
            "(a and not b) and (not b and c)",
            "`b`",
        ),
    ];
    let diagnostics = report.envelope.diagnostics;
    assert_eq!(diagnostics.len(), expected.len(), "{diagnostics:?}");
    for (item, (id, snippet, message)) in diagnostics.iter().zip(expected) {
        assert_eq!(item.id, id);
        assert!(item.message.contains(message), "{item:?}");
        let span = item.primary.as_ref().unwrap();
        assert_eq!(&source[span.start..span.end], snippet);
    }
}

#[test]
fn observation_rules_respect_resolved_calls_and_stop_at_intervening_operations() {
    let source = r#"
use std::state::reset;
use std::gate::{s, sdg};
observe fn chain(q: Q<Bit>) -> Q<Bit> { reset(std::state::reset(reset(q))) }
observe fn fresh() -> Q<Bit> { reset(std::state::init0()) }
observe fn drop_gate(q: Q<Bit>) -> Q<Bit> { reset(std::gate::tdg(q)) }
observe fn read(q: Q<Bit>) -> Bit { measure_z(reset(q)) }
observe fn erase(q: Q<Bit>) -> Unit { discard(std::state::reset(q)) }
observe fn plus_y(q: Q<Bit>) -> Bit { measure_z(h(sdg(x(q)))) }
observe fn minus_y(q: Q<Bit>) -> Bit { measure_z(h(s(std::gate::z(q)))) }
observe fn scalar(q: Q<Bit>) -> Bit { measure_z(adjoint(global_phase_eighth)(q)) }
observe fn lost(q: Q<Bit>) -> Unit { discard(global_phase_eighth(q)) }
observe fn prepare(q: Q<Bit>) -> Q<Bit> { reset(adjoint(global_phase_eighth)(q)) }
unitary fn swap_x(q: Q<Bit>) -> Q<Bit> { x(h(std::gate::z(q))) }
unitary fn swap_z(q: Q<Bit>) -> Q<Bit> { z(h(std::gate::x(q))) }
unitary fn keep(q: Q<Bit>) -> Q<Bit> { global_phase_eighth(q) }
unitary fn equal(q: Q<Bit>) -> Q<Bit> { x(h(x(q))) }
observe fn spaced(q: Q<Bit>) -> Bit { measure_z(h(reset(q))) }
observe fn arbitrary(q: Q<Bit>) -> Q<Bit> { reset(keep(q)) }
observe fn oblique(q: Q<Bit>) -> Bit { measure_z(h(t(x(q)))) }
observe fn no_pauli(q: Q<Bit>) -> Bit { measure_z(h(sdg(q))) }
"#;
    let local = r#"
unitary fn reset(q: Q<Bit>) -> Q<Bit> { q }
unitary fn x(q: Q<Bit>) -> Q<Bit> { q }
unitary fn s(q: Q<Bit>) -> Q<Bit> { q }
unitary fn keep(q: Q<Bit>) -> Q<Bit> { x(h(z(q))) }
observe fn indirect(q: Q<Bit>) -> Bit { measure_z(reset(reset(q))) }
observe fn different(q: Q<Bit>) -> Bit { measure_z(h(s(z(q)))) }
observe fn gate(q: Q<Bit>) -> Q<Bit> { std::state::reset(x(q)) }
"#;
    let files = [("checked.qli", source), ("local.qli", local)];
    assert!(warnings(&lint(&files, true)).is_empty());
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"discard_after_reset","level":"deny"},
        {"kind":"rule","id":"gate_before_reset","level":"deny"},
        {"kind":"rule","id":"hadamard_between_paulis","level":"deny"},
        {"kind":"rule","id":"measure_after_reset","level":"deny"},
        {"kind":"rule","id":"pauli_before_y_measurement","level":"deny"},
        {"kind":"rule","id":"repeated_reset","level":"deny"},
        {"kind":"rule","id":"reset_on_fresh_zero","level":"deny"},
        {"kind":"rule","id":"scalar_before_observation","level":"deny"}
    ]}"#;
    let report = lint_with_policy(&files, policy);
    let items = report.envelope.diagnostics;
    assert_eq!(report.exit_code, 1, "{items:?}");
    let expected = [
        ("repeated_reset", "reset(std::state::reset(reset(q)))"),
        ("reset_on_fresh_zero", "reset(std::state::init0())"),
        ("gate_before_reset", "reset(std::gate::tdg(q))"),
        ("measure_after_reset", "measure_z(reset(q))"),
        ("discard_after_reset", "discard(std::state::reset(q))"),
        ("pauli_before_y_measurement", "measure_z(h(sdg(x(q))))"),
        (
            "pauli_before_y_measurement",
            "measure_z(h(s(std::gate::z(q))))",
        ),
        (
            "scalar_before_observation",
            "measure_z(adjoint(global_phase_eighth)(q))",
        ),
        (
            "scalar_before_observation",
            "discard(global_phase_eighth(q))",
        ),
        (
            "scalar_before_observation",
            "reset(adjoint(global_phase_eighth)(q))",
        ),
        ("hadamard_between_paulis", "x(h(std::gate::z(q)))"),
        ("hadamard_between_paulis", "z(h(std::gate::x(q)))"),
    ];
    assert_eq!(items.len(), expected.len(), "{items:?}");
    for (item, (id, snippet)) in items.iter().zip(expected) {
        assert_eq!(item.id, id);
        assert_eq!(item.severity, "error");
        let span = item.primary.as_ref().unwrap();
        assert_eq!(span.path, "checked.qli");
        assert_eq!(&source[span.start..span.end], snippet);
    }
}

#[test]
fn explanation_examples_exercise_every_catalogued_rule() {
    use qlilint_engine::rules::RULES;
    for rules in RULES.chunks(8) {
        let mut input = Vec::new();
        let mut scopes = Vec::new();
        for rule in rules {
            for (kind, source) in [
                ("example", Some(rule.example)),
                ("corrected", rule.corrected_example),
            ] {
                let Some(source) = source else { continue };
                let path = format!("{kind}_{}.qli", rule.id);
                scopes.push(serde_json::json!({
                    "module": path,
                    "reason": "Check the explanation example",
                    "settings": [{"kind": "rule", "id": rule.id, "level": "warn"}],
                }));
                input.push((path, source, rule.id, kind == "example"));
            }
        }
        let files = input
            .iter()
            .map(|(path, source, _, _)| (path.as_str(), *source))
            .collect::<Vec<_>>();
        let policy = serde_json::json!({
            "version": 1,
            "settings": (["complexity", "idiom", "resource"].map(|id| {
                serde_json::json!({"kind": "group", "id": id, "level": "allow"})
            })),
            "scopes": scopes,
        });
        let report = lint_with_policy(&files, &policy.to_string());
        assert_eq!(report.exit_code, 0, "{:?}", report.envelope.diagnostics);
        let syntax_root = root(&files);
        let config = syntax_root.path().join("lint.json");
        fs::write(&config, policy.to_string()).unwrap();
        let syntax = qlilint::run(&[
            syntax_root.path().into(),
            "--syntax-only".into(),
            "--lint-config".into(),
            config.into_os_string(),
        ]);
        assert_eq!(syntax.exit_code, 0, "{:?}", syntax.envelope);
        for (path, source, id, should_warn) in input {
            let checked_only = qlilint_engine::rules::find(id).unwrap().requires_check();
            assert_eq!(
                syntax
                    .envelope
                    .diagnostics
                    .iter()
                    .any(|d| { d.id == id && d.primary.as_ref().is_some_and(|p| p.path == path) }),
                should_warn && !checked_only,
                "syntax-only coverage for {path}"
            );
            assert_eq!(
                syntax.envelope.result.as_ref().unwrap()["skipped_rules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|skipped| skipped == id),
                checked_only,
                "{id}"
            );
            let findings: Vec<_> = report
                .envelope
                .diagnostics
                .iter()
                .filter_map(|item| {
                    let location = item.primary.as_ref()?;
                    (item.id == id && location.path == path).then_some(location)
                })
                .collect();
            assert_eq!(!findings.is_empty(), should_warn, "{path}: {source}");
            if id == "nested_literal_static_arithmetic" && should_warn {
                assert_eq!(findings.len(), 1);
                assert_eq!(
                    &source[findings[0].start..findings[0].end],
                    "((1 + 2) + 3) + 4"
                );
            }
        }
    }
}

#[test]
fn compiler_diagnostics_point_to_the_captured_manifest_spelling_and_span() {
    for name in ["Qargo.toml", "Qlirgo.toml"] {
        let label = format!("nested/{name}");
        let report = lint(
            &[
                ("a.qli", "fn f(b: Bit) -> Bit { b }"),
                ("nested/b.qli", "fn g(b: Bit) -> Bit { b }"),
                (&label, "schema-version=2\n[qrate\nedition=\"2026\"\n"),
            ],
            false,
        );
        assert_eq!(report.exit_code, 1);
        let error = &report.envelope.diagnostics[0];
        assert_eq!(error.id, "project");
        let location = error.primary.as_ref().unwrap();
        assert_eq!(location.path, label);
        assert_eq!((location.line, location.column), (2, 7));
        assert!(
            error
                .message
                .starts_with(&format!("{label}: invalid {name}")),
            "{error:?}"
        );
        assert!(!error.message.contains("qlirgo-snapshot-"));
    }
}

#[test]
fn judgment_calls_have_no_mechanical_correction_in_the_catalog() {
    for id in [
        "fresh_bit_immediately_consumed",
        "coherent_same_arms",
        "unit_arg",
        "static_affine_comparison",
        "static_offset_cancellation",
        "static_shifted_comparison",
        "symbolic_single_iteration_static_fold",
        "scaled_static_comparison",
    ] {
        let report = qlilint::run(&[OsString::from("--explain"), OsString::from(id)]);
        assert_eq!(report.exit_code, 0, "{id}");
        let result = report.envelope.result.unwrap();
        assert_eq!(
            result["explanation"].get("corrected_example"),
            Some(&serde_json::Value::Null),
            "{id}"
        );
    }
}

#[test]
fn struct_and_enum_names_are_not_function_selectors() {
    if std::env::var_os("QLEISLI_KERNEL").is_none_or(|path| path.is_empty()) {
        return;
    }
    let dir = root(&[(
        "m.qli",
        "struct Wide { field: Bits<1 + 1> }\nenum Choice { Off, On }\n",
    )]);
    let file = dir.path().join("lint.json");
    let scope = |name| {
        serde_json::json!({"module":"m.qli","function":name,"reason":"Coverage",
        "settings":[{"kind":"rule","id":"literal_static_arithmetic","level":"allow"}]})
    };
    fs::write(
        &file,
        serde_json::json!({"version":1,
        "settings":[{"kind":"rule","id":"literal_static_arithmetic","level":"deny"}],
        "scopes":[scope("Wide"),scope("Choice")]})
        .to_string(),
    )
    .unwrap();
    let report = qlilint::run(&[
        dir.path().as_os_str().to_owned(),
        "--lint-config".into(),
        file.into_os_string(),
        "--report-unmatched-scopes".into(),
    ]);
    assert_eq!(report.exit_code, 1, "{:?}", report.envelope);
    assert_eq!(
        report.envelope.diagnostics[0].id, "literal_static_arithmetic",
        "{:?}",
        report.envelope
    );
    assert_eq!(
        report.envelope.result.unwrap()["unmatched_scopes"],
        serde_json::json!([
            {"module":"m.qli","function":"Choice","reason":"missing_function"},
            {"module":"m.qli","function":"Wide","reason":"missing_function"}
        ])
    );
}

#[test]
fn regular_file_names_the_expected_source_root() {
    let dir = root(&[("input.qli", APPLY)]);
    let file = dir.path().join("input.qli");
    let report = qlilint::run(&[file.into_os_string()]);
    let text = &report.envelope.diagnostics[0].message;
    assert!(
        text.contains("source-root directory") && text.contains("input.qli"),
        "{text}"
    );
    assert!(!text.contains("symlink"));
}

#[test]
fn maximal_mixed_phase_and_overlapping_gate_windows() {
    let policy = r#"{"version":1,"settings":[
        {"kind":"rule","id":"mixed_standard_phases","level":"warn"},
        {"kind":"rule","id":"repeated_hadamard","level":"warn"},
        {"kind":"rule","id":"hadamard_conjugation","level":"warn"},
        {"kind":"rule","id":"x_conjugated_phase","level":"warn"},
        {"kind":"rule","id":"phase_sandwich","level":"warn"}
    ]}"#;
    for (expr, expected) in [
        ("t(sdg(t(sdg(q))))", vec!["mixed_standard_phases"]),
        (
            "h(h(x(h(h(q)))))",
            vec!["repeated_hadamard", "repeated_hadamard"],
        ),
        ("h(h(x(h(q))))", vec!["repeated_hadamard"]),
        ("x(t(x(t(q))))", vec!["x_conjugated_phase"]),
    ] {
        let imports = if expr.contains("sdg") {
            "use std::gate::{t, sdg};"
        } else if expr.contains("t(") {
            "use std::gate::t;"
        } else {
            ""
        };
        let source = format!("{imports}\npub unitary fn f(q: Q<Bit>) -> Q<Bit> {{ {expr} }}");
        let report = lint_with_policy(&[("api.qli", &source)], policy);
        let items = &report.envelope.diagnostics;
        assert_eq!(
            items.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
            expected,
            "{items:?}"
        );
        if expr.starts_with("t(") {
            assert!(items[0].message.contains("std::gate::sdg"));
        }
    }
}

#[test]
fn phase_totals_and_gate_precedence_are_symmetric() {
    let rules = [
        "mixed_standard_phases",
        "repeated_standard_phase",
        "inverse_standard_phases",
        "repeated_standard_involution",
        "repeated_hadamard",
        "hadamard_conjugation",
        "x_conjugated_phase",
        "phase_sandwich",
    ];
    let policy = serde_json::json!({"version":1,"settings":rules.map(|id| {
        serde_json::json!({"kind":"rule","id":id,"level":"deny"})
    })})
    .to_string();
    for (expr, id, text) in [
        (
            "z(sdg(t(q)))",
            "mixed_standard_phases",
            "`std::gate::s` followed by `std::gate::t`",
        ),
        (
            "t(sdg(z(s(q))))",
            "mixed_standard_phases",
            "`std::gate::sdg` followed by `std::gate::tdg`",
        ),
        ("s(tdg(tdg(q)))", "mixed_standard_phases", "std::gate::id"),
        (
            "t(tdg(t(tdg(q))))",
            "inverse_standard_phases",
            "std::gate::id",
        ),
        (
            "tdg(t(tdg(q)))",
            "inverse_standard_phases",
            "std::gate::tdg",
        ),
        ("h(x(h(h(q))))", "hadamard_conjugation", "std::gate::z"),
        ("x(x(t(x(q))))", "repeated_standard_involution", "identity"),
        ("t(t(x(t(q))))", "repeated_standard_phase", "std::gate::s"),
        ("x(t(x(x(q))))", "x_conjugated_phase", "std::gate::tdg"),
        ("t(x(t(t(q))))", "phase_sandwich", "std::gate::x"),
    ] {
        let source = format!(
            "use std::gate::{{s, sdg, tdg}};\npub unitary fn f(q: Q<Bit>) -> Q<Bit> {{ {expr} }}"
        );
        let result = lint_with_policy(&[("lib.qli", &source)], &policy);
        let errors: Vec<_> = result
            .envelope
            .diagnostics
            .iter()
            .filter(|d| d.severity == "error")
            .collect();
        assert_eq!(result.exit_code, 1, "{expr}");
        assert_eq!(errors.len(), 1, "{expr} {:?}", result.envelope.diagnostics);
        assert_eq!(errors[0].id, id, "{expr}");
        assert!(errors[0].message.contains(text), "{expr} {:?}", errors[0]);
    }
}

#[test]
fn external_input_is_outside_the_double_inverse_span() {
    let source =
        "unitary fn f(q: Q<Bit>) -> Q<Bit> { adjoint(adjoint(t))(@lib::lib::identity(q)) }";
    let root = root(&[("lib.qli", source)]);
    let report = qlilint::run(&[root.path().into(), "--syntax-only".into()]);
    let finding = report
        .envelope
        .diagnostics
        .iter()
        .find(|d| d.id == "double_inverse")
        .unwrap();
    let location = finding.primary.as_ref().unwrap();
    assert_eq!(&source[location.start..location.end], "adjoint(adjoint(t))");
}

#[test]
fn overlapping_gates_respect_the_effective_policy() {
    for (expr, outer, inner) in [
        (
            "x(h(z(h(q))))",
            "hadamard_between_paulis",
            "hadamard_conjugation",
        ),
        ("x(t(x(t(q))))", "x_conjugated_phase", "phase_sandwich"),
        ("h(h(x(h(q))))", "repeated_hadamard", "hadamard_conjugation"),
        ("h(x(h(h(q))))", "hadamard_conjugation", "repeated_hadamard"),
        (
            "x(x(t(x(q))))",
            "repeated_standard_involution",
            "x_conjugated_phase",
        ),
    ] {
        let source = format!("pub unitary fn f(q: Q<Bit>) -> Q<Bit> {{ {expr} }}");
        for (outer_level, inner_level) in [("allow", "warn"), ("allow", "deny"), ("warn", "forbid")]
        {
            let policy = serde_json::json!({"version":1, "settings":[
                {"kind":"rule", "id":outer, "level":outer_level},
                {"kind":"rule", "id":inner, "level":inner_level}
            ]});
            let report = lint_with_policy(&[("api.qli", &source)], &policy.to_string());
            let items = &report.envelope.diagnostics;
            let found = items
                .iter()
                .find(|d| d.id == inner)
                .unwrap_or_else(|| panic!("{expr} with {policy}: {items:?}"));
            assert_eq!(
                found.severity,
                if inner_level == "warn" {
                    "warning"
                } else {
                    "error"
                }
            );
            assert_eq!(items.len(), 1, "{expr} with {policy}: {items:?}");
        }
    }
}

#[test]
fn syntax_lint_distinguishes_external_and_local_names() {
    let source = r#"
unitary fn mixed(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qif(s,q){0=>@a::m::x,1=>a::m::x}}
unitary fn same(s:Q<Bit>,q:Q<Bit>)->(Q<Bit>,Q<Bit>){qif(s,q){0=>@a::m::x,1=>@/* λ */a::m::x}}
fn different()->Bit{match @a::m::E::V {a::m::E::V=>0}}
fn identical()->Bit{match @a::m::E::V {@a::m::E::V=>0}}
"#;
    let root = root(&[("main.qli", source)]);
    let config = root.path().join("lint.json");
    fs::write(
        &config,
        r#"{"version":1,"settings":[
            {"kind":"rule","id":"coherent_same_arms","level":"warn"},
            {"kind":"rule","id":"literal_match_scrutinee","level":"warn"}
        ]}"#,
    )
    .unwrap();
    let report = qlilint::run(&[
        root.path().as_os_str().to_owned(),
        "--syntax-only".into(),
        "--lint-config".into(),
        config.into_os_string(),
    ]);
    assert_eq!(report.exit_code, 0, "{:?}", report.envelope);
    let findings: Vec<_> = report
        .envelope
        .diagnostics
        .iter()
        .map(|item| (item.id.as_str(), item.primary.as_ref().unwrap().line))
        .collect();
    assert_eq!(
        findings,
        [("coherent_same_arms", 3), ("literal_match_scrutinee", 5)]
    );
    let location = report.envelope.diagnostics[1].primary.as_ref().unwrap();
    assert_eq!(&source[location.start..location.end], "@a::m::E::V");
}

#[test]
fn graph_root_lint_is_local_and_validates_the_captured_edition() {
    let source = "// λ @ignored\r\nuse @dep::m::{f, unused};\r\nfn pass(b:Bit)->Bit{f(b)}";
    let root = root(&[("src/lib.qli", source)]);
    fs::write(
        root.path().join("Qlirgo.toml"),
        "schema-version=2\n[qrate]\nedition='2026'\n[dependencies]\ndep={path='../missing'}\n",
    )
    .unwrap();
    let args = [
        root.path().join("src").into_os_string(),
        "--deny-warnings".into(),
    ];
    let report = qlilint::run(&args);
    assert_eq!(report.exit_code, 1);
    assert_eq!(
        report.envelope.result.unwrap()["qleisli_check"],
        serde_json::json!({"status":"not_run","reason":"syntax_only"})
    );
    assert_eq!(report.envelope.diagnostics.len(), 1);
    let diagnostic = &report.envelope.diagnostics[0];
    assert_eq!(diagnostic.id, "unused_import");
    let location = diagnostic.primary.as_ref().unwrap();
    assert_eq!(&source[location.start..location.end], "unused");

    fs::create_dir(root.path().join("src/sub")).unwrap();
    fs::write(
        root.path().join("src/sub/Qlirgo.toml"),
        "schema-version=2\n[qrate]\nedition='2027'\n",
    )
    .unwrap();
    let invalid = qlilint::run(&args);
    assert_eq!(invalid.exit_code, 1);
    assert_eq!(invalid.envelope.diagnostics[0].id, "project");
    assert!(invalid.envelope.diagnostics[0].message.contains("2027"));
}
