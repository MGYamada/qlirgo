#!/usr/bin/env python3
"""Compare two explicitly prepared qlirgo bundles on the lint contract."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from verify_release import (PRODUCT_VERSION, QLEISLI_VERSION, TOOLS, input_id, native_environment,
                            require, sha256, unique_object)


BASELINE_VERSION = "0.2.0"
BASELINE_QLEISLI_VERSION = "0.3.0"
MANIFEST = b'''schema-version = 2
[qrate]
name = "lint-comparison"
version = "1.0.0"
edition = "2026"
[source]
root = "src"
[tests]
root = "tests"
[docs]
root = "docs"
'''
WARNING_SOURCE = b"use std::gate::z; use std::gate::x; pub unitary fn flip(q:Q<Bit>)->Q<Bit>{x(q)}\n"
CASES = (
    ("empty", None, False, 0, None),
    ("non_match", b"use std::gate::x; pub unitary fn flip(q:Q<Bit>)->Q<Bit>{x(q)}\n", False, 0, None),
    ("advisory", WARNING_SOURCE, False, 0, "unused_import"),
    ("denied_advisory", WARNING_SOURCE, True, 1, "unused_import"),
    ("syntax_rejection", b"not a module {{{\n", False, 1, "parse"),
    ("unknown_name", b"pub unitary fn invalid()->Q<Bit>{missing()}\n", False, 1, "unknown_name"),
)


def invoke(binary, args, directory, environment, expected_exit, *, save_to=None):
    process = subprocess.run([str(binary), *args, "--format=json"], cwd=directory, env=environment,
                             capture_output=True, timeout=60)
    require(process.returncode == expected_exit and not process.stderr,
            f"Unexpected exit or stderr from {binary} {args}: {process.stdout!r} {process.stderr!r}")
    require(process.stdout.endswith(b"\n") and process.stdout.count(b"\n") == 1,
            f"Expected one JSON envelope from {binary} {args}")
    report = json.loads(process.stdout, object_pairs_hook=unique_object)
    name = binary.name
    require(set(report) == {"format", "version", "command", "outcome", "diagnostics", "result"}
            and report["format"] == f"{name}.result" and type(report["version"]) is int
            and report["version"] == (2 if name == "qlirgo" else 1)
            and report["outcome"] == ("ok" if expected_exit == 0 else "error"),
            f"Malformed envelope from {binary} {args}")
    if save_to is not None:
        save_to.write_bytes(process.stdout)
    return report


def bundle_identities(directory, version, work, environment, *,
                      tools=TOOLS, qleisli_version=QLEISLI_VERSION):
    identities = {}
    for name in tools:
        binary = directory / name
        report = invoke(binary, ["--version"], work, environment, 0)
        identity = {"name": name, "version": version, "executable_sha256": sha256(binary.read_bytes()),
                    "qleisli_version": qleisli_version, "profile": "finite-v0"}
        expected_result = identity if name in ("qlirgo", "qlidoc") else {"tool": identity}
        require(report["command"] == "version" and report["diagnostics"] == []
                and report["result"] == expected_result, f"Mismatched bundle identity: {binary}")
        identities[name] = identity
    return identities


def observe(bundle, entry_point, linter, identities, root, environment, content, denied, exit_code, diagnostic_id):
    name = "qlirgo" if entry_point == "qlirgo" else linter
    args = ["lint", f"--{linter}={bundle / linter}"] if name == "qlirgo" else ["src"]
    if denied:
        args.append("--deny-warnings")
    report = invoke(bundle / name, args, root, environment, exit_code)
    diagnostics = report["diagnostics"]
    payload = report["result"]
    require(report["command"] == "lint" and isinstance(payload, dict), "Expected a bound lint result")
    require([item["id"] for item in diagnostics] == ([diagnostic_id] if diagnostic_id else []),
            f"Unexpected lint diagnostics: {diagnostics}")
    files = {"sample.qli": content} if content is not None else {}
    compiler_error = diagnostic_id in ("parse", "unknown_name")
    if compiler_error:
        expected_step = {"status": "failed", "reason": "compiler_error"}
    elif files:
        expected_step = {"status": "passed", "reason": None}
    else:
        expected_step = {"status": "not_run", "reason": "no_sources"}
    require(type(payload["source_count"]) is int and payload["source_count"] == len(files)
            and payload["source_id"] == input_id("qleisli.source.v1", files)
            and payload["qleisli_check"] == expected_step, "Unexpected source or checker binding")
    if diagnostics:
        expected_kind = ("compiler", "error") if compiler_error else ("lint", "warning")
        require((diagnostics[0]["category"], diagnostics[0]["severity"]) == expected_kind,
                "Unexpected diagnostic category or severity")
    require(payload["tool"] == identities[linter], f"Incorrect linter executable identity for {bundle}")
    payload["tool"] = "linter"
    if name == linter:
        report["format"] = "linter.result"
    if name == "qlirgo":
        expected_inputs = {"Qlirgo.toml": MANIFEST, **{f"src/{key}": value for key, value in files.items()}}
        require(payload["orchestrator"] == identities[name]
                and payload["input_id"] == input_id("qlirgo.qrate.v1", expected_inputs)
                and payload["source_configuration_id"] == input_id(
                    "qlirgo.source-configuration.v1", {"Qlirgo.toml": MANIFEST}),
                "Incorrect qrate input, configuration, or orchestrator binding")
        payload["orchestrator"] = name
    # Diagnostic prose is descriptive. Preserve spans, IDs, and suggestion presence.
    for item in diagnostics:
        item.pop("message")
        item["suggestion"] = item["suggestion"] is not None
    return {"exit": exit_code, "report": report}


def compare(baseline, candidate, baseline_version, baseline_kernel):
    kernel, environment = native_environment()
    require(baseline_kernel is not None or QLEISLI_VERSION == BASELINE_QLEISLI_VERSION,
            "Use --baseline-kernel for the historical bundle's Qleisli 0.3.0 checker")
    baseline_checker = baseline_kernel.resolve(strict=True) if baseline_kernel is not None else kernel
    baseline_environment = dict(environment, QLEISLI_KERNEL=str(baseline_checker))
    evidence = {"kernel_sha256": sha256(kernel.read_bytes()),
                "baseline_kernel_sha256": sha256(baseline_checker.read_bytes()), "observations": []}
    with tempfile.TemporaryDirectory(prefix="qlilint-comparison-") as directory:
        work = Path(directory).resolve()
        historical_tools = tuple("qlinties" if name == "qlilint" else name for name in TOOLS)
        evidence["baseline"] = bundle_identities(baseline, baseline_version, work, baseline_environment,
                                                tools=historical_tools, qleisli_version=BASELINE_QLEISLI_VERSION)
        evidence["candidate"] = bundle_identities(candidate, PRODUCT_VERSION, work, environment)
        sides = (("baseline", baseline, "qlinties", baseline_environment),
                 ("candidate", candidate, "qlilint", environment))
        for case, content, denied, exit_code, diagnostic_id in CASES:
            root = work / case
            for folder in ("src", "tests", "docs"):
                (root / folder).mkdir(parents=True)
            (root / "Qlirgo.toml").write_bytes(MANIFEST)
            if content is not None:
                (root / "src/sample.qli").write_bytes(content)
            for name in ("linter", "qlirgo"):
                matching = []
                for label, bundle, linter, side_environment in sides:
                    fixture_environment = side_environment if content is not None else dict(
                        side_environment, QLEISLI_KERNEL=str(work / "absent-kernel"))
                    matching.append(observe(bundle, name, linter, evidence[label], root, fixture_environment,
                                            content, denied, exit_code, diagnostic_id))
                require(matching[0] == matching[1], f"Lint regression for {case}/{name}: {matching!r}")
                evidence["observations"].append({"case": case, "entry_point": name, **matching[0]})
    return evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-bin-dir", type=Path, required=True)
    parser.add_argument("--baseline-version", choices=(BASELINE_VERSION, "0.2.1", "0.2.2", "0.3.0"),
                        default=BASELINE_VERSION)
    parser.add_argument("--baseline-kernel", type=Path)
    parser.add_argument("--candidate-bin-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    evidence = compare(args.baseline_bin_dir.resolve(strict=True),
                       args.candidate_bin_dir.resolve(strict=True), args.baseline_version, args.baseline_kernel)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(evidence, output, indent=2, sort_keys=True)
        output.write("\n")
    print(f"Matched {len(evidence['observations'])} lint observations against qlirgo {args.baseline_version}")


if __name__ == "__main__":
    main()
