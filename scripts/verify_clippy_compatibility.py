#!/usr/bin/env python3
"""Verify paired lint behavior and report every ID in the fixed Clippy inventory."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import tempfile

from compare_qlinties import MANIFEST, bundle_identities, invoke
from qlinties_clippy_baseline import BASELINE, capture
from verify_release import PRODUCT_VERSION, native_environment, require, sha256


ASSESSMENTS = {
    "absolute_paths": ("partial", "absolute_paths",
                       "Checked, unshadowed calls with a matching import are covered. "
                       "Paths without an import, other reference positions, and path-length settings remain open.",
                       ["absolute_paths_recognizes_the_imported_reexport_path",
                        "absolute_paths_checks_static_natural_calls",
                        "absolute_paths_checks_shadowing_at_each_call_site"]),
    "needless_bool": ("partial", "needless_bool",
                     "Checked runtime conditionals with opposite literal branches are covered. "
                     "Other Rust branch shapes lack paired observations.",
                     ["configured_lint_agrees_with_standalone_on_scope_levels_and_exits"]),
    "if_not_else": ("implemented", "if_not_else",
                    "Paired controls cover positive and leading-negation conditions with explicit branches.",
                    ["runtime_controls", "parity_rules_bind_diagnostics_and_enforce_inherited_forbid"]),
    "let_and_return": ("implemented", "let_and_return",
                       "Paired controls cover final simple bindings and a transformed tail expression.",
                       ["runtime_controls", "parity_rules_bind_diagnostics_and_enforce_inherited_forbid"]),
    "eq_op": ("partial", "eq_op",
              "Same-name Bit operands have paired controls. Local tests cover literal Bits and basis operations. "
              "Compound operands remain open.",
              ["runtime_controls", "representative_clippy_rules_bind_supported_shapes_and_spans"]),
    "if_same_then_else": ("partial", "if_same_then_else",
                          "Statement-free branches with the same simple result are covered. "
                          "Statements and compound results remain open.",
                          ["runtime_controls", "representative_clippy_rules_bind_supported_shapes_and_spans"]),
    "redundant_locals": ("partial", "redundant_locals",
                         "Paired controls cover an immutable runtime local rebound to itself. "
                         "Tuple patterns and Rust-specific binding modes are outside the checked scope.",
                         ["runtime_controls", "representative_clippy_rules_bind_supported_shapes_and_spans"]),
    "let_underscore_untyped": ("partial", "let_underscore_untyped",
                               "A wildcard can ignore a classical result. A measured outcome is classical, "
                               "and the measurement separately consumes the quantum owner. Ordinary checking "
                               "rejects wildcards on quantum owners. Other initializers remain open.",
                               ["ownership_controls",
                                "ownership_lints_distinguish_classical_results_and_explicit_quantum_consumption",
                                "ownership_lints_leave_wildcards_on_live_quantum_owners_to_the_checker"]),
    "let_unit_value": ("partial", "let_unit_value",
                       "Named Unit results from a local classical call or the discard primitive are covered. "
                       "Discard preserves its explicit quantum effect when the classical result is unused. "
                       "General Unit-producing expressions remain open.",
                       ["ownership_controls",
                        "ownership_lints_distinguish_classical_results_and_explicit_quantum_consumption"]),
    "unit_arg": ("partial", "unit_arg",
                 "Paired controls cover a classical Unit call, a call consuming its input, and a Unit literal. "
                 "Qleisli preserves explicit quantum consumption during argument evaluation. "
                 "Other Unit-producing expressions remain open.",
                 ["ownership_controls", "unit_arg_preserves_the_ownership_boundary_and_argument_order"]),
    "self_assignment": ("nonapplicable", None,
                        "Ordinary Qleisli checking rejects place assignment in the fixed profile.",
                        ["unsupported_assignment"]),
    "multiple_crate_versions": ("nonapplicable", None,
                                "Qrates have no dependency resolver or parallel dependency versions.", []),
    "await_holding_lock": ("nonapplicable", None,
                           "Qleisli 0.3.0 has no async suspension or lock guards.", []),
    "await_holding_refcell_ref": ("nonapplicable", None,
                                  "Qleisli 0.3.0 has no async suspension or RefCell borrows.", []),
    "await_holding_invalid_type": ("nonapplicable", None,
                                   "Qleisli 0.3.0 has no async suspension or Rust type configuration.", []),
    "cargo_common_metadata": ("nonapplicable", None,
                              "The Cargo package metadata fields are outside the qrate manifest contract.", []),
    "negative_feature_names": ("nonapplicable", None,
                               "Qrate manifests have no Cargo feature namespace.", []),
    "redundant_feature_names": ("nonapplicable", None,
                                "Qrate manifests have no Cargo feature namespace.", []),
    "wildcard_dependencies": ("nonapplicable", None,
                              "Qrate manifests have no dependency version requirements.", []),
    "macro_metavars_in_unsafe": ("nonapplicable", None,
                                 "Qleisli 0.3.0 has no Rust macros or unsafe blocks.", []),
    "multiple_unsafe_ops_per_block": ("nonapplicable", None,
                                      "Qleisli 0.3.0 has no unsafe block syntax.", []),
    "not_unsafe_ptr_arg_deref": ("nonapplicable", None,
                                 "Qleisli 0.3.0 has no raw-pointer arguments or dereference operation.", []),
    "undocumented_unsafe_blocks": ("nonapplicable", None,
                                   "Qleisli 0.3.0 has no unsafe block syntax.", []),
    "unsafe_derive_deserialize": ("nonapplicable", None,
                                  "Qleisli 0.3.0 has no unsafe blocks or derive macros.", []),
    "unsafe_removed_from_name": ("nonapplicable", None,
                                 "Qleisli has no Rust unsafe functions or declaration renaming imports.", []),
}

RUST_CONTROLS = """pub fn reverse(b: bool) -> bool { if !b { !b } else { b } }
pub fn positive(b: bool) -> bool { if b { !b } else { b } }
pub fn direct(b: bool) -> bool { let value = !b; value }
pub fn changed(b: bool) -> bool { let value = !b; !value }
pub fn same(b: bool, value: bool) -> bool { if b { value } else { value } }
pub fn different(b: bool, value: bool) -> bool { if b { value } else { !value } }
pub fn same_and(value: bool) -> bool { value & value }
pub fn same_xor(value: bool) -> bool { value ^ value }
pub fn distinct_bits(left: bool, right: bool) -> bool { left ^ right }
pub fn rebind(value: bool) -> bool { let value = value; !value }
pub fn bind_changed(value: bool) -> bool { let value = !value; !value }
"""
QLEISLI_CONTROLS = """fn reverse(b: Bit) -> Bit { if not b { not b } else { b } }
fn positive(b: Bit) -> Bit { if b { not b } else { b } }
fn direct(b: Bit) -> Bit { let value = not b; value }
fn changed(b: Bit) -> Bit { let value = not b; not value }
fn same(b: Bit, value: Bit) -> Bit { if b { value } else { value } }
fn different(b: Bit, value: Bit) -> Bit { if b { value } else { not value } }
fn same_and(value: Bit) -> Bit { value and value }
fn same_xor(value: Bit) -> Bit { value xor value }
fn distinct_bits(left: Bit, right: Bit) -> Bit { left xor right }
fn rebind(value: Bit) -> Bit { let value = value; not value }
fn bind_changed(value: Bit) -> Bit { let value = not value; not value }
"""
EXPECTED = [
    ("if_not_else", "warning", 1),
    ("let_and_return", "warning", 3),
    ("if_same_then_else", "warning", 5),
    ("eq_op", "warning", 7),
    ("eq_op", "warning", 8),
    ("redundant_locals", "warning", 10),
]


RUST_OWNERSHIP_CONTROLS = """pub fn ignored_literal() -> bool { let _ = false; true }
fn classical_unit() {}
pub fn named_unit() { let result = classical_unit(); result }
pub fn named_drop(value: String) { let result = drop(value); result }
pub fn keep_bit(value: bool) -> bool { let result = value; result }
pub fn affine_wildcard(value: String) { let _ = value; drop(value); }
fn sink(_: ()) -> bool { true }
pub fn pass_drop(value: String) -> bool { sink(drop(value)) }
pub fn pass_classical() -> bool { sink(classical_unit()) }
pub fn pass_literal() -> bool { sink(()) }
"""
QLEISLI_OWNERSHIP_CONTROLS = """fn ignored_literal()->Bit { let _=0; 1 }
classical fn classical_unit()->Unit { () }
fn named_unit()->Unit { let result=classical_unit(); result }
observe fn named_discard(q:Q<Bit>)->Unit { let result=discard(q); result }
fn keep_bit(value:Bit)->Bit { let result=value; result }
observe fn ignore_measurement(q:Q<Bit>)->Bit { let _=measure_z(q); 1 }
observe fn ignore_discard(q:Q<Bit>)->Bit { let _=discard(q); 1 }
unitary fn zero_width(q:Q<Unit>)->Q<Unit> { let result=q; result }
fn sink(_:Unit)->Bit { 1 }
observe fn pass_discard(q:Q<Bit>)->Bit { sink(discard(q)) }
fn pass_classical()->Bit { sink(classical_unit()) }
fn pass_literal()->Bit { sink(()) }
"""


def run_clippy(driver, sysroot, path, environment, levels, expected_exit):
    args = [str(driver), str(path), "--crate-type=lib", "--edition=2024",
            "--emit=metadata", "--out-dir", str(path.parent), "--error-format=json",
            "-A", "clippy::all", *levels]
    if sysroot is not None:
        args.extend(("--sysroot", str(sysroot)))
    output = subprocess.run(args, cwd=path.parent, capture_output=True, timeout=60,
                            env=dict(environment, CLIPPY_CONF_DIR=str(path.parent)))
    require(output.returncode == expected_exit and not output.stdout,
            f"Unexpected Clippy exit: {output.returncode} {output.stderr!r}")
    diagnostics = [json.loads(line) for line in output.stderr.splitlines()]
    return [(item["code"]["code"].removeprefix("clippy::"), item["level"], primary["line_start"])
            for item in diagnostics if item.get("code")
            for primary in item["spans"] if primary["is_primary"]]


def findings(report, prefix):
    require(report["result"]["qleisli_check"] == {"status": "passed", "reason": None},
            "The lint controls must pass ordinary checking")
    entries = []
    for item in report["diagnostics"]:
        location = item["primary"]
        require(location["path"] == prefix + "controls.qli", "Lint was attributed to the wrong file")
        entries.append((item["id"], item["severity"], location["line"]))
    return entries


def compare_ownership(clippy, sysroot, bundle, work, environment):
    rules = ("let_underscore_untyped", "let_unit_value", "unit_arg")
    rust = work / "controls.rs"
    rust.write_text(RUST_OWNERSHIP_CONTROLS, encoding="utf-8")
    warnings = [option for rule in rules for option in ("-W", f"clippy::{rule}")]
    rust_findings = run_clippy(clippy, sysroot, rust, environment, warnings, 0)
    rust_findings.sort(key=lambda finding: finding[2])
    require(rust_findings == [
        ("let_underscore_untyped", "warning", 1),
        ("let_unit_value", "warning", 3),
        ("let_unit_value", "warning", 4),
        ("let_underscore_untyped", "warning", 6),
        ("unit_arg", "warning", 8),
        ("unit_arg", "warning", 9),
    ], f"Unexpected Rust ownership controls: {rust_findings!r}")

    source = work / "src/controls.qli"
    policy = work / "lint.json"
    policy.write_text(json.dumps({
        "version": 1, "settings": [{"kind": "rule", "id": rule, "level": "warn"} for rule in rules],
    }), encoding="utf-8")
    lint_args = [f"--lint-config={policy}"]
    observed = {"clippy": rust_findings}
    for name, args, prefix in (("qlinties", ["src"], ""), ("qlirgo", ["lint"], "src/")):
        source.write_text(QLEISLI_OWNERSHIP_CONTROLS, encoding="utf-8")
        report = invoke(bundle / name, args + lint_args, work, environment, 0)
        require(findings(report, prefix) == [
            *rust_findings[:3],
            ("let_underscore_untyped", "warning", 6),
            ("let_underscore_untyped", "warning", 7),
            ("unit_arg", "warning", 10),
            ("unit_arg", "warning", 11),
        ], f"Unexpected Qleisli ownership controls: {report['diagnostics']!r}")
        diagnostics = report["diagnostics"]
        for item, language in zip(diagnostics, (
            ("ignores a classical value", "cannot dispose of a quantum owner"),
            ("classical Unit", "No quantum owner crosses this call"),
            ("classical Unit", "discard call consumes the quantum owner"),
            ("classical Bit outcome", "measure_z call consumes the quantum owner"),
            ("classical Unit", "discard call consumes the quantum owner"),
            ("classical Unit result is passed to the callee", "discard call consumes the quantum owner"),
            ("classical Unit returned by a classical call",),
        ), strict=True):
            require(all(phrase in item["message"] for phrase in language),
                    f"{name} failed to distinguish the classical result from quantum ownership")
        require(all("its evaluation order" in item["suggestion"] for item in diagnostics[2:]),
                f"{name} failed to preserve evaluation of an explicit quantum transition")
        require(invoke(bundle / name, args, work, environment, 0)["diagnostics"] == [],
                f"{name} enabled a resource lint by default")
        refusals = {}
        for basis in ("Bit", "Unit"):
            source.write_text(f"unitary fn bad(q:Q<{basis}>)->Q<{basis}>{{let _=q;q}}\n", encoding="utf-8")
            failure = invoke(bundle / name, args + lint_args, work, environment, 1)
            codes = [(d["category"], d["id"]) for d in failure["diagnostics"]]
            require(failure["result"]["qleisli_check"] == {"status": "failed", "reason": "compiler_error"}
                    and codes == [("compiler", "ownership")],
                    f"{name} did not reject a wildcard on Q<{basis}> before linting")
            refusals[f"Q<{basis}>"] = codes
        observed[name] = {"diagnostics": diagnostics, "checker_refusals": refusals}
    return observed


def compare(clippy, sysroot, bundle, inventory, tool_evidence):
    unknown = ASSESSMENTS.keys() - inventory["lints"].keys()
    require(not unknown, f"Assessments name unknown pinned Clippy IDs: {sorted(unknown)!r}")
    require(inventory["renamed_lints"].get("double_neg") == "double_negations"
            and any(line.split()[:2] == ["double-negations", "warn"]
                    for line in tool_evidence["lint_help"].splitlines()),
            "The historical double_neg mapping must lead to the built-in lint")
    kernel, environment = native_environment()
    kernel_digest = sha256(kernel.read_bytes())
    with tempfile.TemporaryDirectory(prefix="qlinties-clippy-controls-") as directory:
        work = Path(directory).resolve()
        tools = bundle_identities(bundle, PRODUCT_VERSION, work, environment)
        (work / "Qlirgo.toml").write_bytes(MANIFEST)
        for label in ("src", "docs", "tests"):
            (work / label).mkdir()
        (work / "src/controls.qli").write_text(QLEISLI_CONTROLS, encoding="utf-8")
        rust = work / "controls.rs"
        rust.write_text(RUST_CONTROLS, encoding="utf-8")
        rule_ids = dict.fromkeys(rule for rule, _, _ in EXPECTED)
        warnings = [option for rule in rule_ids for option in ("-W", f"clippy::{rule}")]
        actual = run_clippy(clippy, sysroot, rust, environment, warnings, 0)
        actual.sort(key=lambda finding: finding[2])
        require(actual == EXPECTED, f"Unexpected Clippy controls: {actual!r}")
        policy = work / "lint.json"
        settings = [{"kind": "rule", "id": rule, "level": "warn"} for rule in rule_ids]
        policy.write_text(json.dumps({"version": 1, "settings": settings}), encoding="utf-8")
        lint_args = [f"--lint-config={policy}"]
        observed = {}
        for name, args, prefix in (("qlinties", ["src"], ""), ("qlirgo", ["lint"], "src/")):
            report = invoke(bundle / name, args + lint_args, work, environment, 0)
            observed[name] = findings(report, prefix)
            require(observed[name] == EXPECTED, f"Unexpected {name} controls: {observed[name]!r}")
            require(report["result"]["tool"] == tools["qlinties"], "Unexpected lint executable")
            require(invoke(bundle / name, args, work, environment, 0)["diagnostics"] == [],
                    "The new rules must be opt-in")
        rust.write_text("#![forbid(clippy::let_and_return)]\n#[allow(clippy::let_and_return)]\n"
                        "pub fn sample(b: bool) -> bool { b }\n", encoding="utf-8")
        forbidden = run_clippy(clippy, sysroot, rust, environment, [], 1)
        require(forbidden == [("E0453", "error", 2)], f"Unexpected Clippy forbid control: {forbidden!r}")
        prohibition = [{"kind": "rule", "id": "let_and_return", "level": "forbid"}]
        policy.write_text(json.dumps({"version": 1, "settings": prohibition, "scopes": [{
            "module": "controls.qli", "function": "positive", "reason": "Try weakening the prohibition.",
            "settings": [{"kind": "rule", "id": "let_and_return", "level": "allow"}],
        }]}), encoding="utf-8")
        for name, args in (("qlinties", ["src"]), ("qlirgo", ["lint"])):
            report = invoke(bundle / name, args + lint_args, work, environment, 1)
            require(report["result"] is None and [d["id"] for d in report["diagnostics"]] == ["invalid_lint_config"],
                    f"{name} allowed a forbidden override")
        (work / "src/controls.qli").write_text(
            "fn reassign(value: Bit) -> Bit { let x = value; x = x; x }\n", encoding="utf-8")
        unsupported = {}
        for name, args in (("qlinties", ["src"]), ("qlirgo", ["lint"])):
            report = invoke(bundle / name, args, work, environment, 1)
            unsupported[name] = [(d["category"], d["id"]) for d in report["diagnostics"]]
            require(report["result"]["qleisli_check"] == {"status": "failed", "reason": "compiler_error"}
                    and unsupported[name] == [("compiler", "unsupported")],
                    f"{name} did not reject ordinary Qleisli assignment")
        ownership = compare_ownership(clippy, sysroot, bundle, work, environment)
        catalog = invoke(bundle / "qlinties", ["--list-rules"], work, environment, 0)["result"]
    require(all(sha256((bundle / name).read_bytes()) == tool["executable_sha256"]
                for name, tool in tools.items()), "Candidate executables changed during comparison")
    require(sha256(kernel.read_bytes()) == kernel_digest, "Checker changed during comparison")
    require(sha256(clippy.read_bytes()) == tool_evidence["binary_sha256"]["clippy-driver"],
            "Clippy changed during comparison")
    require(catalog["tool"] == tools["qlinties"], "Unexpected catalog executable identity")
    catalog_ids = {rule["id"] for rule in catalog["rules"]}
    rows = {}
    for identifier, info in sorted(inventory["lints"].items()):
        status, rule, reason, tests = ASSESSMENTS.get(
            identifier, ("unassessed", None, "Qleisli applicability and paired cases need review.", []))
        require(rule is None or rule in catalog_ids, f"Unknown local rule {rule}")
        rows[identifier] = {**info, "status": status, "qlinties_rule": rule,
                            "reason": reason, "tests": tests}
    return {"format": "qlinties.clippy-compatibility", "version": 1, "qlirgo_version": PRODUCT_VERSION,
            "rust_commit": inventory["rust_commit"], "clippy": tool_evidence["binary_sha256"],
            "baseline_sha256": sha256(BASELINE.read_bytes()),
            "candidate": tools, "kernel_sha256": kernel_digest,
            "historical_analogues": {
                "double_neg": {"renamed_to": "double_negations", "namespace": "rustc",
                               "qlinties_rule": "double_negation",
                               "reason": "Qleisli has nested Bit negation and no signed numeric negation."},
            },
            "features": {
                "forbid": {"status": "partial", "tests": ["forbid_override"],
                           "remaining": "Rust attribute ordering and legacy lint group overrides."},
                "expectations": {"status": "unmet",
                                 "remaining": "Define fulfillment, scope matching, and the unmet diagnostic."},
                "rule_specific_configuration": {"status": "unmet",
                                                "remaining": "Specify and test the applicable fixed rule options."},
                "structured_repairs": {"status": "unmet",
                                       "remaining": "Requires a source-bound upstream protocol and an explicit CLI contract."},
            },
            "observations": {"runtime_controls": {"clippy": actual, **observed},
                             "forbid_override": {"clippy": forbidden, "qlinties": "invalid_lint_config",
                                                 "qlirgo": "invalid_lint_config"},
                             "unsupported_assignment": unsupported,
                             "ownership_controls": ownership},
            "counts": dict(Counter(row["status"] for row in rows.values())), "lints": rows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clippy-bin-dir", type=Path, required=True)
    parser.add_argument("--source-dir", type=Path, required=True)
    parser.add_argument("--rust-sysroot", type=Path)
    parser.add_argument("--candidate-bin-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    clippy = args.clippy_bin_dir.resolve(strict=True)
    inventory, evidence = capture(clippy, args.source_dir)
    require(inventory == json.loads(BASELINE.read_text(encoding="utf-8")), "Wrong pinned Clippy inventory")
    report = compare(clippy / "clippy-driver", args.rust_sysroot,
                     args.candidate_bin_dir.resolve(strict=True), inventory, evidence)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2, sort_keys=True)
        output.write("\n")
    print(f"Verified paired lint controls and accounted for {len(report['lints'])} IDs. {report['counts']}")


if __name__ == "__main__":
    main()
