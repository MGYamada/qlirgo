#!/usr/bin/env python3
"""Observe four review tasks using the fixed Clippy and an installed qlirgo."""

import argparse
import json
from pathlib import Path
import shlex
import subprocess
import tempfile
import tomllib

from compare_qlilint import MANIFEST, bundle_identities, invoke
from qlilint_clippy_baseline import RUST_COMMIT, RUST_RELEASE, verified_tools
from verify_release import PRODUCT_VERSION, native_environment, require, sha256

ROOT = Path(__file__).resolve().parents[1]
EXPECTED = ROOT / "docs/qlilint-review-workflows.json"
RULE = "let_and_return"
REASON = "Keep this teaching example."
RUST = "pub fn old(b: bool) -> bool { let value = !b; value }\n"
QLI = "fn old(b: Bit) -> Bit { let value = not b; value }\n"
ATTRIBUTE = f'#[allow(clippy::{RULE}, reason="{REASON}")]\n'


def policy(level="warn", allow=False):
    config = {"version": 1, "settings": [{"kind": "rule", "id": RULE, "level": level}]}
    if allow:
        config["scopes"] = [{
            "module": "lib.qli", "function": "old", "reason": REASON,
            "settings": [{"kind": "rule", "id": RULE, "level": "allow"}],
        }]
    return json.dumps(config, sort_keys=True) + "\n"


def trial(clippy, binaries, work):
    kernel, env = native_environment()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["dependencies"]["qleisli"]
    require(version["package"] == "qleisli-tooling" and version["version"] == "=" + PRODUCT_VERSION,
            "Expected matching literal product and tooling versions")
    identities = bundle_identities(binaries, PRODUCT_VERSION, work, env,
                                   tools=("qlirgo", "qlilint"), qleisli_version=PRODUCT_VERSION)
    digest = sha256(kernel.read_bytes())
    binaries_sha256, _, driver_version = verified_tools(clippy)
    (work / "Qlirgo.toml").write_bytes(MANIFEST)
    for folder in ("src", "docs", "tests"):
        (work / folder).mkdir()
    rust = work / "lib.rs"
    source = work / "src/lib.qli"
    config = work / "policy.json"
    steps, captures = [], []

    def observe(tool, arguments, status=0, *, save_to=None):
        if tool in identities:
            obj = invoke(binaries / tool, arguments, work, env, status, save_to=save_to)
            arguments = [*arguments, "--format=json"]
            result = obj["result"]
            if result is not None:
                require(result["tool"] == identities[tool], "Wrong tool identity")
            if tool == "qlirgo" and result is not None:
                require(obj["command"] == "lint-review"
                        and result["qleisli_check"] == {"status": "passed", "reason": None}
                        and result["graph"]["checker_sha256"] == digest,
                        "Expected a checked review from the selected native checker")
            evidence = obj
        else:
            result = subprocess.run([clippy / tool, *arguments], cwd=work, env=env,
                                    capture_output=True, text=True, timeout=60)
            require(result.returncode == status, f"Unexpected {tool} exit: {result.stderr}")
            evidence = {"stdout": result.stdout, "stderr": result.stderr}
            obj = result.stdout if tool == "cargo-clippy" else [
                json.loads(line) for line in result.stderr.splitlines()
            ]
        command = shlex.join([tool, *arguments])
        if save_to is not None:
            command += " > " + save_to.name
        steps.append({"command": command, "exit": status})
        captures.append(evidence)
        return obj

    def driver(level="-W", status=0):
        diagnostics = observe("clippy-driver", ["--edition=2024", "--crate-type=lib", "--emit=metadata",
                                                "--error-format=json", level, "clippy::" + RULE, "lib.rs"], status)
        return [item for item in diagnostics if item.get("code")]

    def lines(diagnostics):
        require(all(item["code"]["code"] == "clippy::" + RULE and item["level"] == "warning"
                    for item in diagnostics), "Unexpected Clippy diagnostic")
        return [span["line_start"] for item in diagnostics for span in item["spans"] if span["is_primary"]]

    def review(*flags, status=0, save_to=None):
        return observe("qlirgo", ["lint", "--review", "--lint-config=policy.json", *flags], status,
                       save_to=save_to)

    tasks = []

    def record(task, tool, outcome, *lookups):
        tasks.append({"task": task, "tool": tool, "steps": steps.copy(),
                      "manual_lookups": list(lookups), "outcome": outcome})
        steps.clear()

    explanation = observe("cargo-clippy", ["clippy", "--explain", "clippy::" + RULE])
    require(all(text in explanation for text in ("### What it does", "### Why is this bad?",
            "### Example", "instead, use", "String::new()")), "Missing Clippy explanation")
    record("explanation", "Clippy", "Offline rationale, example and correction.")
    explanation = observe("qlilint", ["--explain", RULE])["result"]["explanation"]
    require(explanation["id"] == RULE and explanation["rationale"]
            and "let value" in explanation["example"] and "not b" in explanation["corrected_example"],
            "Missing qlilint explanation")
    record("explanation", "qlilint", "Offline rationale, example and correction.")

    rust.write_text(ATTRIBUTE + RUST)
    source.write_text(QLI)
    config.write_text(policy(allow=True))
    require(not driver() and lines(driver("--force-warn")) == [2]
            and REASON in rust.read_text().splitlines()[0], "Failed to trace a Clippy allowance")
    record("suppression", "Clippy", REASON, "Read lib.rs line 1 above the forced warning for the attribute reason.")
    saved = review()
    suppressed, = saved["result"]["review"]["suppressed"]
    setting = suppressed["setting"]
    require(not saved["diagnostics"] and suppressed["rule"] == RULE and setting["source"] == "function"
            and setting["level"] == "allow" and setting["function"] == "old" and setting["reason"] == REASON,
            "Missing scoped allowance and reason")
    record("suppression", "qlirgo", setting["reason"])

    error, = driver("-F", status=1)
    require(error["level"] == "error" and error["code"]["code"] == "E0453",
            "Expected an incompatible allowance")
    record("forbidden allowance", "Clippy", "E0453")
    config.write_text(policy("forbid", allow=True))
    invalid = review(status=1)
    error, = invalid["diagnostics"]
    require(error["id"] == "invalid_lint_config" and "cannot weaken forbidden lint" in error["message"]
            and invalid["result"] is None, "Expected an invalid policy")
    record("forbidden allowance", "qlirgo", error["id"])

    rust.write_text(RUST)
    source.write_text(QLI)
    config.write_text(policy())
    old = lines(driver())
    rust.write_text(RUST + RUST.replace("old(", "added("))
    current = lines(driver())
    require(old == [1] and current == [1, 2], "Unexpected Rust occurrence positions")
    record("review", "Clippy", "The first warning remains. The second is new.",
           "Compare the two primary line lists [1] and [1, 2] for this append-only change.")
    review(save_to=work / "before.json")
    source.write_text(QLI + QLI.replace("old(", "added("))
    current = review("--baseline=before.json", "--deny-new-warnings", status=1)["result"]["review"]
    locations = [(f["rule"], f["primary"]["line"], f["comparison"]["status"]) for f in current["findings"]]
    require(locations == [(RULE, 1, "existing"), (RULE, 2, "new")]
            and current["comparison"]["status"] == "compared", "Incorrect new-warning decision")
    record("review", "qlirgo", "The first warning remains. The second is new and fails the gate.")

    for name, expected in binaries_sha256.items():
        require(sha256((clippy / name).read_bytes()) == expected, "Clippy executable changed")
    for name, identity in identities.items():
        require(sha256((binaries / name).read_bytes()) == identity["executable_sha256"],
                f"{name} executable changed")
    require(sha256(kernel.read_bytes()) == digest, "Checker changed")
    observation = {"rust": RUST_RELEASE, "commit": RUST_COMMIT, "clippy": driver_version,
                   "rule": RULE, "tasks": tasks}
    return {"observation": observation, "binaries": identities, "checker_sha256": digest,
            "clippy_sha256": binaries_sha256, "captures": captures}


def save_evidence(output, result):
    require(result["observation"] == json.loads(EXPECTED.read_text(encoding="utf-8")),
            "Review task observations changed")
    with output.open("x", encoding="utf-8") as destination:
        json.dump(result, destination, sort_keys=True, indent=2)
        destination.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clippy-bin-dir", type=Path, required=True)
    parser.add_argument("--candidate-bin-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        result = trial(args.clippy_bin_dir.resolve(strict=True), args.candidate_bin_dir.resolve(strict=True),
                       Path(directory))
    save_evidence(args.output, result)


if __name__ == "__main__":
    main()
