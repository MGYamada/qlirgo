#!/usr/bin/env python3
"""Execute the reviewed stdlib examples and replay the pinned docproof."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import selectors
import signal
import subprocess
import tempfile
import time

from qleisli_dependency import verify_lean_sources
from verify_release import QLEISLI_VERSION, expected_std, input_id, require, sha256, unique_object


ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "qrates/qlidoc/src/evidence"
ALIGNED_RELEASES = ("0.3.1", "0.3.2", "0.3.3", "0.3.4", "0.3.5", "0.3.6")
OUTPUT_LIMIT = 1 << 20
SOURCE_LIMIT = 1 << 20
MANIFEST = (b'schema-version = 2\n[qrate]\nname = "stdlib-example"\nversion = "0.1.0"\n'
            b'edition = "2026"\n[source]\nroot = "src"\n'
            b'[tests]\nroot = "tests"\n[docs]\nroot = "docs"\n')


def digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def run(argv, cwd, environment, timeout=60, allow_stderr=False):
    """Bound the process group, time, and combined output of each operation."""
    deadline = time.monotonic() + timeout
    with subprocess.Popen(argv, cwd=cwd, env=environment, start_new_session=True,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as child, selectors.DefaultSelector() as ready:
        stdout, stderr = bytearray(), bytearray()
        ready.register(child.stdout, selectors.EVENT_READ, stdout)
        ready.register(child.stderr, selectors.EVENT_READ, stderr)
        try:
            while ready.get_map():
                remaining = deadline - time.monotonic()
                require(remaining > 0, f"Timed out: {argv[0]}")
                for key, _ in ready.select(remaining):
                    chunk = os.read(key.fd, 16 << 10)
                    if chunk:
                        require(len(stdout) + len(stderr) + len(chunk) <= OUTPUT_LIMIT,
                                f"Output exceeds the limit: {argv[0]}")
                        key.data.extend(chunk)
                    else:
                        ready.unregister(key.fileobj)
            status = child.wait(timeout=max(0, deadline - time.monotonic()))
            require(status == 0 and (allow_stderr or not stderr),
                    f"{argv[0]} failed ({status}): {bytes(stderr or stdout)[-4000:]!r}")
        except BaseException:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            raise
        return bytes(stdout)


def object_json(data):
    obj = json.loads(data, object_pairs_hook=unique_object)
    require(type(obj) is dict, "Expected a JSON object")
    return obj


def envelope(data, tool, version, command):
    require(data.endswith(b"\n") and data.count(b"\n") == 1, "Expected one JSON result line")
    report = object_json(data)
    require(set(report) == {"format", "version", "command", "outcome", "diagnostics", "result"}
            and report["format"] == tool + ".result" and type(report["version"]) is int
            and report["version"] == version and report["command"] == command
            and report["outcome"] == "ok" and report["diagnostics"] == []
            and type(report["result"]) is dict, f"Unexpected {tool} {command} result")
    return report["result"]


def distribution(result, qleisli_version):
    if qleisli_version == "0.3.0":
        require(set(result) == {"distribution"}, "Expected the Qleisli 0.3.0 distribution schema")
    else:
        require(qleisli_version in ALIGNED_RELEASES
                and set(result) == {"coefficient_paradigm", "distribution"}
                and result["coefficient_paradigm"] == "R_infty",
                "Expected the Qleisli R_infty distribution schema for the selected release")
    require(type(result["distribution"]) is list, "Expected a list of outcomes")
    observed = {}
    width = None
    for row in result["distribution"]:
        require(type(row) is dict and set(row) == {"bits", "probability"}
                and type(row["bits"]) is list and 0 < len(row["bits"]) <= 32
                and all(type(bit) is bool for bit in row["bits"]), "Invalid outcome bits")
        if width is None:
            width = len(row["bits"])
        bits = "".join("1" if bit else "0" for bit in row["bits"])
        probability = row["probability"]
        require(len(bits) == width and bits not in observed
                and type(probability) in (int, float) and 0 < probability <= 1,
                "Invalid or repeated outcome probability")
        observed[bits] = probability
    return observed


def compare(expected, observed, tolerance):
    if expected["kind"] == "deterministic":
        require(observed == {expected["bits"]: 1}, "Deterministic output differs from the expected bit order")
        return
    require(expected["kind"] == "distribution", "Unknown execution expectation")
    probabilities = expected["probabilities"]
    require(0 < tolerance <= 1e-6 and observed.keys() == probabilities.keys()
            and abs(math.fsum(observed.values()) - 1) <= tolerance
            and abs(math.fsum(probabilities.values()) - 1) <= tolerance
            and all(0 < p <= 1 and abs(observed[bits] - p) <= tolerance
                    for bits, p in probabilities.items()),
            "Observed distribution differs from the expected support or probabilities")


def run_verified_example(args, root, environment):
    options = (root, "--qrate", "--format=json", f"--source-bytes={SOURCE_LIMIT}",
               f"--project-bytes={SOURCE_LIMIT}")
    checked = envelope(run([args.qleisli, "check", *options], root, environment),
                       "qleisli", 1, "check")
    native = checked["native_decisions"]
    require(checked["checker_paths"] == [str(args.checker)]
            and native["complete"] is True
            and type(native["requests_checked"]) is int and native["requests_checked"] > 0,
            "Qleisli did not check the example with the selected checker")
    return envelope(run([args.qleisli, "run", *options], root, environment),
                    "qleisli", 1, "run")


def observe(args, environment, std, tool, example, tolerance):
    source = example["source"].encode()
    require(0 < len(source) <= SOURCE_LIMIT, "Example exceeds its source budget")
    source_id = input_id("qleisli.source.v1", {"main.qli": source})
    with tempfile.TemporaryDirectory(prefix="qlidoc-stdlib-example-") as temporary:
        root = Path(temporary).resolve()
        manifest = root / "Qlirgo.toml"
        manifest.write_bytes(MANIFEST)
        for name in ("src", "tests", "docs"):
            (root / name).mkdir()
        file = root / "src/main.qli"
        file.write_bytes(source)
        check = envelope(run([args.qlirgo, "check", "--manifest-path=" + str(manifest),
                              "--format=json"], root, environment), "qlirgo", 2, "check")
        require(check["source_id"] == source_id and check["source_count"] == 1
                and check["qleisli_check"] == {"status": "passed", "reason": None}
                and check["tool"] == tool and check["effective_std"] == std
                and check["native_decisions"]["checker_paths"] == [str(args.checker)]
                and check["native_decisions"]["complete"] is True
                and type(check["native_decisions"]["requests_checked"]) is int
                and check["native_decisions"]["requests_checked"] > 0
                and check["source_configuration_id"] == input_id(
                    "qlirgo.source-configuration.v1", {"Qlirgo.toml": MANIFEST})
                and check["input_id"] == input_id(
                    "qlirgo.qrate.v1", {"Qlirgo.toml": MANIFEST, "src/main.qli": source}),
                "Ordinary check is not bound to the staged example and selected checker")
        result = run_verified_example(args, root, environment)
        observed = distribution(result, std["qleisli_version"])
        compare(example["expected"], observed, tolerance)
        require(file.read_bytes() == source and manifest.read_bytes() == MANIFEST,
                "Example changed during verification")
    return {"source_id": source_id, "manifest_sha256": sha256(MANIFEST),
            "check": "passed", "execution": "passed", "observed": observed}


def git(cwd, environment, *args):
    return run(["git", *args], cwd, environment, allow_stderr=True).decode().strip()


def audit_checkout(root, commit, environment, inputs, role):
    require(git(root, environment, "rev-parse", "HEAD") == commit
            and not git(root, environment, "status", "--porcelain", "--untracked-files=normal", "--", *inputs),
            f"Select the clean pinned Qleisli {role} checkout at {commit}")


def audit_proof_inputs(root, plan, environment):
    lean = root / "lean"
    proof = plan["proof"]
    audit_checkout(root, proof.get("qleisli_commit", plan["qleisli_commit"]),
                   environment, ("lean", "lean-kernel"), "proof")
    require((lean / "lean-toolchain").read_text().strip() == proof["lean_toolchain"],
            "Wrong pinned Lean toolchain")
    manifest = (lean / "lake-manifest.json").read_bytes()
    require(sha256(manifest) == proof["lake_manifest_sha256"], "Wrong Lake lockfile")
    packages = object_json(manifest)["packages"]
    require(any(package["type"] == "git" and package["name"] == "mathlib"
                and package["rev"] == proof["mathlib_revision"] for package in packages),
            "Wrong mathlib revision")
    for package in packages:
        if package["type"] != "git":
            require(package["dir"] == "../lean-kernel", "Unexpected local proof dependency")
            continue
        path = lean / ".lake/packages" / package["name"]
        require(path.is_dir() and git(path, environment, "rev-parse", "HEAD") == package["rev"]
                and not git(path, environment, "status", "--porcelain", "--untracked-files=normal"),
                f"Wrong or modified proof dependency: {package['name']}")
    return lean


def verify_proof(args, plan, environment):
    proof_source = args.proof_source or args.qleisli_source
    lean = audit_proof_inputs(proof_source, plan, environment)
    proof = plan["proof"]
    binaries = {name: args.lean_bin / name for name in ("lean", "lake", "leanchecker")}
    identities = {name: digest(path) for name, path in binaries.items()}
    version = run([binaries["lean"], "--version"], lean, environment).decode().strip()
    expected_version = proof["lean_toolchain"].rsplit(":v", 1)[1]
    require(f"version {expected_version}," in version and "commit " + proof["lean_commit"] in version,
            "Wrong Lean executable for the pinned proof project")
    lake = binaries["lake"]
    module = proof["module"]
    run([lake, "build", module], lean, environment, timeout=900, allow_stderr=True)
    olean = lean / ".lake/build/lib/lean" / (module.replace(".", "/") + ".olean")
    compiled_sha256 = digest(olean)
    run([lake, "env", binaries["leanchecker"], module], lean, environment, timeout=600)
    driver = EVIDENCE / "Docproof.lean"
    driver_sha256 = digest(driver)
    result = object_json(run([lake, "env", binaries["lean"], "-DwarningAsError=true", driver],
                             lean, environment))
    require(set(result) == {"theorem", "proposition", "parameters", "axioms"}
            and result["theorem"] == proof["theorem"] and result["proposition"].strip()
            and result["parameters"] and set(result["axioms"]) <= {
                "propext", "Classical.choice", "Quot.sound"},
            "Wrong theorem, missing premises, or unexpected axioms")
    audit_proof_inputs(proof_source, plan, environment)
    require(identities == {name: digest(path) for name, path in binaries.items()}
            and digest(olean) == compiled_sha256 and digest(driver) == driver_sha256,
            "Proof inputs changed during replay")
    if "qleisli_commit" in proof:
        result["qleisli_commit"] = proof["qleisli_commit"]
    return {**result, "axioms": sorted(result["axioms"]), "status": "verified",
            "replay": "module_with_pinned_imports",
            "lean_commit": proof["lean_commit"], "mathlib_revision": proof["mathlib_revision"],
            "lake_manifest_sha256": digest(lean / "lake-manifest.json"),
            "compiled_module_sha256": compiled_sha256, "lean_sha256": identities["lean"],
            "lake_sha256": identities["lake"],
            "leanchecker_sha256": identities["leanchecker"], "driver_sha256": driver_sha256}


def verify(args):
    plan_file = args.plan
    plan_bytes = plan_file.read_bytes()
    plan = object_json(plan_bytes)
    require(plan["version"] == 1 and plan["edition"] == "2026", "Unknown stdlib plan")
    environment = {"PATH": str(args.lean_bin) + ":/usr/bin:/bin",
                   "QLEISLI_KERNEL": str(args.checker), "LC_ALL": "C",
                   "TMPDIR": tempfile.gettempdir()}
    selected = {name: digest(getattr(args, name)) for name in ("qleisli", "checker", "qlirgo")}
    require(selected["qleisli"] == args.qleisli_sha256 and selected["checker"] == args.checker_sha256,
            "Selected Qleisli runner or native checker differs from the expected executable")
    if args.qleisli_version != "0.3.1" or args.qlirgo_sha256 is not None:
        require(selected["qlirgo"] == args.qlirgo_sha256,
                "Selected qlirgo differs from the expected executable")
    runtime_inputs = ("stdlib", "Cargo.toml", "src/frontend/source.rs")
    audit_checkout(args.qleisli_source, plan["qleisli_commit"], environment, runtime_inputs, "runtime")
    audit_proof_inputs(args.proof_source or args.qleisli_source, plan, environment)
    std, inputs = expected_std(args.qleisli_source, expected_product=args.qleisli_version)
    qleisli_version = std["qleisli_version"]
    verify_lean_sources(args.qleisli_source, qleisli_version)
    identity = envelope(run([args.qlirgo, "--version", "--format=json"],
                            ROOT, environment), "qlirgo", 2, "version")
    require(identity["name"] == "qlirgo" and identity["qleisli_version"] == qleisli_version
            and identity["version"] == qleisli_version
            and identity["executable_sha256"] == selected["qlirgo"],
            "Wrong qlirgo ordinary checker identity")
    examples = {id: observe(args, environment, std, identity, item, plan["probability_tolerance"])
                for id, item in sorted(plan["examples"].items())}
    proof = verify_proof(args, plan, environment)
    audit_checkout(args.qleisli_source, plan["qleisli_commit"], environment, runtime_inputs, "runtime")
    require(selected == {name: digest(getattr(args, name)) for name in selected}
            and plan_file.read_bytes() == plan_bytes
            and expected_std(args.qleisli_source, expected_product=qleisli_version)[1] == inputs,
            "Selected verification inputs changed")
    sources = {"std/" + label.removeprefix("stdlib/src/"): (args.qleisli_source / label).read_bytes()
               for label in inputs if label.startswith("stdlib/src/")}
    return {"format": "qlidoc.stdlib-evidence", "version": 1,
            "plan_sha256": sha256(plan_bytes), "qleisli_commit": plan["qleisli_commit"],
            "std_source_id": input_id("qleisli.source.v1", sources),
            "std_manifest_sha256": std["std"]["manifest_sha256"], "tools": selected,
            "examples": examples, "proof": proof}


def record_bytes(record):
    return (json.dumps(record, ensure_ascii=False, allow_nan=False, indent=2, sort_keys=True) + "\n").encode()


def stage_evidence(args):
    import stage_v032

    require(args.plan is None and args.proof_source is None and args.qleisli_version == "0.3.2",
            "Use the built-in 0.3.2 plan and the same Qleisli checkout for both replays")
    require(args.qlirgo_sha256 is not None, "Supply the reviewed qlirgo digest for 0.3.2")

    def replay(plan, expected_driver):
        require(digest(EVIDENCE / "Docproof.lean") == expected_driver,
                "The local proof driver differs from the staged candidate")
        selected = argparse.Namespace(**vars(args))
        selected.plan = plan
        record = verify(selected)
        require(record["qleisli_commit"] == record["proof"]["qleisli_commit"] == stage_v032.QLEISLI
                and record["proof"]["driver_sha256"] == expected_driver
                and record["plan_sha256"] == digest(plan),
                "Replay does not identify the staged candidate, plan and proof driver")
        return record_bytes(record)

    return stage_v032.stage(ROOT, args.stage_v032, replay=replay)


def stage_v036_evidence(args):
    import stage_v036

    source, upstream = args.stage_v036
    require(args.plan is None and args.proof_source is None and args.qleisli_version == stage_v036.VERSION,
            "Use the built-in plan with the same 0.3.6 source and proof checkout")
    require(args.qlirgo_sha256 is not None, "Supply the reviewed 0.3.6 bootstrap executable digest")

    def replay(path, expected_driver):
        require(digest(EVIDENCE / "Docproof.lean") == expected_driver, "Different proof driver")
        selected = argparse.Namespace(**vars(args))
        selected.plan = path
        result = verify(selected)
        require(result["tools"] == {key: getattr(args, key + "_sha256")
                                    for key in ("qlirgo", "checker", "qleisli")}
                and digest(EVIDENCE / "Docproof.lean") == expected_driver,
                "Replay differs from selected 0.3.6 tools or driver")
        return record_bytes(result)

    return stage_v036.stage(ROOT, source, upstream=upstream, replay=replay)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("qleisli-source", "qleisli", "checker", "qlirgo", "lean-bin"):
        parser.add_argument("--" + name, type=lambda path: Path(path).resolve(strict=True), required=True)
    parser.add_argument("--proof-source", type=lambda path: Path(path).resolve(strict=True),
                        help="Clean checkout of the proof commit pinned by the plan when it differs from --qleisli-source")
    parser.add_argument("--plan", type=lambda path: Path(path).resolve(strict=True),
                        help="Selected evidence plan for the exact candidate")
    parser.add_argument("--qleisli-version", choices=ALIGNED_RELEASES, default=QLEISLI_VERSION,
                        help="Expected aligned Qleisli and qlirgo release version")
    parser.add_argument("--qleisli-sha256", required=True)
    parser.add_argument("--checker-sha256", required=True)
    parser.add_argument("--qlirgo-sha256", help="Expected qlirgo digest, required from 0.3.2")
    destination = parser.add_mutually_exclusive_group(required=True)
    destination.add_argument("--output", type=Path)
    destination.add_argument("--check", type=Path)
    destination.add_argument("--stage-v032", metavar="QLIRGO_COMMIT",
                             help="Replay and print a local 0.3.2 child commit without updating refs")
    destination.add_argument("--stage-v036", nargs=2, metavar=("QLIRGO_COMMIT", "QLEISLI_COMMIT"),
                             help="Bind a fresh stdlib replay to an unpublished 0.3.6 source companion")
    args = parser.parse_args()
    try:
        if args.stage_v036 is not None:
            print(stage_v036_evidence(args))
            return
        if args.stage_v032 is not None:
            print(stage_evidence(args))
            return
        args.plan = args.plan or EVIDENCE / "stdlib-plan.json"
        data = record_bytes(verify(args))
        if args.check:
            require(args.check.read_bytes() == data, "Stored evidence differs from the replayed record")
        else:
            with args.output.open("xb") as output:
                output.write(data)
    except (KeyError, OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"{error}\n")
    print("Verified stdlib example outputs and replayed the pinned Lean theorem module.")


if __name__ == "__main__":
    main()
