"""Exercise the real qlirgo and offline reviewer with synthetic release records.

The three passes reuse the same development host. They cannot qualify a release.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def identity(path):
    data = path.read_bytes()
    return {"sha256": digest(data), "bytes": len(data)}


def record(path, value):
    data = json.dumps(value, sort_keys=True).encode() + b"\n"
    path.write_bytes(data)
    return digest(data)


def require(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def now():
    return int(time.time())


def exercise(root, binaries, target, route, registry_bin):
    receiver = binaries / "examples/review_pair_trial"
    image = binaries / "qlirgo"
    state = root / "records"
    state.mkdir(mode=0o700)
    env = {"HOME": str(root), "TMPDIR": str(root), "PATH": str(root)}

    def invoke(*args, exit_code=0, override=None):
        output = subprocess.run(
            [image, *args, "--format=json"], env={**env, **(override or {})},
            cwd=root, capture_output=True, timeout=120,
        )
        require(output.returncode == exit_code, (args, output.stdout[-800:], output.stderr[-400:]))
        envelope = json.loads(output.stdout)
        require(envelope["version"] == 2 and envelope["command"] == args[0], envelope)
        if exit_code:
            require(envelope["result"] is None, envelope)
            diagnostic = envelope["diagnostics"][0]
            require(diagnostic["id"] == "pair_qualification", diagnostic)
            return diagnostic["message"]
        return envelope["result"]

    # Keep the real checker in its package layout when one is supplied.
    if "QLIRGO_QUALIFICATION_TEST_PAIRED_PREFIX" in os.environ:
        upstream = Path(os.environ["QLIRGO_QUALIFICATION_TEST_PAIRED_PREFIX"]).resolve(strict=True)
    else:
        upstream = root / "upstream"
        (upstream / "bin").mkdir(parents=True)
        shutil.copy(os.environ["QLEISLI_KERNEL"], upstream / "bin/qleisli-kernel")
        (upstream / "bin/qleisli").write_bytes(b"inventory fixture")
        (upstream / "bin/qleisli").chmod(0o755)
    kernel = upstream / "bin/qleisli-kernel"
    invoke("new", "first")
    manifest = root / "first/Qlirgo.toml"
    baseline = invoke("check", "--manifest-path", manifest, override={"QLEISLI_KERNEL": str(kernel)})
    tool = baseline["tool"]
    version = tool["version"]
    lifetime = 86_400 if version == "0.3.6" else 3_600
    std = baseline["effective_std"]["std"]["content_id"]
    tools = {name: identity(binaries / name) for name in ("qlirgo", "qlifmt", "qlilint", "qlidoc")}
    tools.update(kernel=identity(kernel), qleisli=identity(upstream / "bin/qleisli"))
    require(tools["qlirgo"]["sha256"] == tool["executable_sha256"], "unexpected running image")
    assets = {}
    for field, name in (
        ("upstream_asset", "upstream.archive"),
        ("companion_asset", "companion.archive"),
        ("support_crate", "support.crate"),
    ):
        (state / name).write_bytes(name.encode())
        assets[field] = identity(state / name)
    compatibility = {
        "format": "qlirgo.pair-compatibility", "schema": 1, "profile": tool["profile"],
        "qlirgo_version": version, "qleisli_version": tool["qleisli_version"],
        "edition": "2026", "qrate_schema": 2, "std_content_id": std,
        "support_crate_sha256": assets["support_crate"]["sha256"],
        "native": {"request": "QLR1", "response": "qleisli.native-result 4"},
        "rinfty": {"format": "rinfty-sparse-v1", "read": ["word_u64", "wide_gmp"],
                   "write": "wide_gmp", "max_wire_bytes": 262144, "max_terms": 4096,
                   "max_exponent": 1_000_000},
    }
    if version in ("0.3.3", "0.3.4", "0.3.5", "0.3.6"):
        compatibility.update(schema=2, runtime={
            "finite_matrix": {"format": "qleisli.finite-matrix", "domain": "rinfty-dyadic",
                              "read": [2], "write": 2, "max_dimension": 256},
            "gmp": "static", "tooling_requires_gmp": False,
        })
        for name in ("libgmp.10.dylib", "libgmp.so.10"):
            path = upstream / "lib" / name
            if path.is_file():
                assets["upstream_gmp"] = {"name": name, "identity": identity(path)}
                compatibility["runtime"]["gmp"] = "bundled"
    declaration = record(state / "compatibility.json", compatibility)
    lineage = {}
    prior = None
    for stage in ("candidate", "public", "pair"):
        if stage == "pair" and route == "candidate":
            break
        if stage == "pair":
            if route == "prebuilt":
                paired = root / "lib/qlirgo/paired/bin"
                paired.mkdir(parents=True)
                for name in ("qlirgo", "qlifmt", "qlilint", "qlidoc"):
                    shutil.copy(binaries / name, paired / name)
            else:
                paired = registry_bin
            image = paired / "qlirgo"
            for name in ("qlirgo", "qlifmt", "qlilint", "qlidoc"):
                tools[name] = identity(paired / name)
            invoke("doctor", exit_code=1)
            invoke("check", "--manifest-path", manifest, exit_code=1)
        platform = {
            "route": route if stage == "pair" else "candidate",
            "target": target.replace("-linux-musl", "-linux-gnu"), "companion_target": target,
        }
        scope = {
            "stage": stage, "max_offline_seconds": lifetime,
            "trust_root_id": digest(b"test root"), "time_source_id": digest(b"test clock"),
            "upstream_build_id": digest(b"upstream"), "companion_build_id": digest(b"companion"),
        }
        if prior is not None:
            scope["previous_replay_id"] = digest(prior)
            (state / "previous-replay.json").write_bytes(prior)
        issued_at = now()
        window = {"issued_at": issued_at, "expires_at": issued_at + lifetime}
        snapshot = {
            **assets, **platform, **window, **lineage,
            "schema": 2, "os_abi": "test", "product_version": version, "profile": tool["profile"],
            "std_content_id": std, "qrate_schema": 2, "edition": "2026", "executables": tools,
            "test_scope": scope, "compatibility_id": declaration,
        }
        revocations = {**platform, **window, "schema": 1, "revoked": [digest(b"other")]}
        common = {
            **platform, "schema": 1, "product_version": version, "stage": stage, "os_abi": "test",
            "max_offline_seconds": lifetime, "snapshot_sha256": record(state / "snapshot.json", snapshot),
            "revocations_sha256": record(state / "revocations.json", revocations),
        }

        def review(**request):
            pin = record(state / "review.json", {**common, "review": request})
            return subprocess.check_output([receiver, state, pin], cwd=root, env=env, timeout=30)

        def collect(kind, **extra):
            observation = {"acquired_at": now(), "environment_id": digest(f"{stage}-{kind}".encode())}
            control = {
                **common, **observation, "clock": "system_utc", "upstream_prefix": str(upstream),
                "companion_bin": str(image.parent), "manifest": str(manifest),
                "pass": {"kind": kind, **extra},
            }
            path = state / "trial.json"
            command = ("qualification-trial", state)
            if stage == "candidate" and kind == "online":
                pin = record(path, control)
                require("trial control" in invoke(*command, digest(b"wrong"), exit_code=1), "pin")
                # A valid pin cannot relax the closed schema or ordinary checker binding.
                for changed in (
                    {"schema": 2}, {"product_version": "0.0.0"}, {"manifest": "Qlirgo.toml"},
                    {"verification_time": now()}, {"pass": {"kind": kind, "issued_sha256": pin}},
                    {"companion_bin": str(root)}, {"acquired_at": now() + 600},
                    {"route": "crates_io"}, {"snapshot_sha256": digest(b"other")},
                ):
                    invoke(*command, record(path, {**control, **changed}), exit_code=1)
                pin = record(path, control)
                invoke(*command, pin, override={"QLEISLI_KERNEL": str(kernel)}, exit_code=1)
                (state / "support.crate").write_bytes(b"altered.crate")
                invoke(*command, pin, exit_code=1)
                (state / "support.crate").write_bytes(b"support.crate")
            pin = record(path, control)
            result = invoke(*command, pin)
            require(result["trial_only"] is True and result["release_authority"] is False, result)
            require(result["control_sha256"] == pin, "different control")
            for field in ("doctor", "check", "receipt"):
                data = result[field].encode()
                (state / f"{kind.replace('_', '-')}-{field}.json").write_bytes(data)
                if field != "receipt":
                    require(json.loads(data)["qualification"]["native_requests"] > 0, field)
            receipt = result["receipt"].encode()
            require(result["receipt_sha256"] == digest(receipt), "receipt encoding")
            return {**observation, "verified_at": json.loads(receipt)["verified_at"],
                    "receipt_sha256": digest(receipt)}

        online = collect("online")
        offline = collect("fresh_offline")
        issued = review(kind="draft", online=online, fresh_offline=offline, issued_at=now())
        (state / "issued.json").write_bytes(issued)
        # Simulate a separate issuer solely within this synthetic fixture.
        issue_pin = digest(issued)
        replay = collect("replay", issued_sha256=issue_pin)
        prior = review(kind="replay", replay=replay, issued_sha256=issue_pin)
        require(prior == (state / "replay-receipt.json").read_bytes(), "different replay bytes")
        if stage == "pair":
            # Even a complete trial must leave the installation unprovisioned.
            invoke("doctor", exit_code=1)
            invoke("check", "--manifest-path", manifest, exit_code=1)
            leaf = "prebuilt" if route == "prebuilt" else "crates-io"
            require(not (paired.parent / "share/qlirgo" / leaf).exists(), "provisioned")
        lineage[stage + "_id"] = issue_pin
        print(version, target, stage, platform["route"], "three passes reviewed, synthetic only",
              tools["qlirgo"]["sha256"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", required=True, type=Path)
    parser.add_argument("--target", required=True)
    parser.add_argument("--route", required=True, choices=("candidate", "prebuilt", "crates_io"))
    parser.add_argument("--registry-bin", type=Path)
    args = parser.parse_args()
    if (args.route == "crates_io") != (args.registry_bin is not None):
        parser.error("only the crates_io trial needs --registry-bin")
    registry = args.registry_bin.resolve(strict=True) if args.registry_bin else None
    with tempfile.TemporaryDirectory(dir=Path.home()) as temporary:
        exercise(Path(temporary).resolve(), args.bin_dir.resolve(strict=True), args.target, args.route, registry)
