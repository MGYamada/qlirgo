#!/usr/bin/env python3
"""Create a reproducible, unreferenced 0.3.5 source companion from reviewed main."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

VERSION = "0.3.5"
LOCKS = {
    ".": "fda119644583941a0db8ff7faa7d9c0425e7c362faf988eb323b5095cb280d8c",
    "rust/qlilint": "15771fb030fca675e54b34be268797c415fcf05c7ec9e6650939b2cd5ca6d7ed",
    "rust/qlifmt": "d4059dfaf98cf0f43e3796ee586e2b0e5691e27aac9ef1e70ad60abdd855d624",
    "rust/qlidoc": "9f7ce62116e3630bfcaacd58d884d21b6ca4df17c1c9b924e9f7d0a2167be128",
}
# sha256(git ls-tree -r SOURCE -- INPUTS), including paths, modes and object IDs.
CONTROL_TREE = "e99c8b02e34bead2f95d1623b2e1948cad2635ba4cefb2527d04863195abddda"
# The registry pair keeps its own records. Only the temporary index receives
# the plan and observed record from the reviewed 0.3.5 replay.
DOCS = "qrates/qlidoc/src/evidence"
REPLAY = {f"{DOCS}/{name}": f"scripts/v035/{name}" for name in ("stdlib-plan.json", "stdlib-record.json")}
EVIDENCE_INPUTS = (*REPLAY, *REPLAY.values(), f"{DOCS}/Docproof.lean")
EVIDENCE_TREE = "2f3afba95b0b238ea15629fd37ec2c6a71961c7be1c1d779da4b0afb10f7ce2f"
INPUTS = (
    *(str(Path(root) / name) for root in LOCKS for name in ("Cargo.toml", "Cargo.lock")),
    *(f"qrates/{tool}/{name}.toml" for tool in ("qlilint", "qlifmt", "qlidoc")
      for name in ("Qlirgo", "Qargo")),
    "tool-support/mod.rs", "AGENTS.md", "CLAUDE.md",
    "src/qlirgo/qualification/compatibility.rs", "src/qlirgo/qualification/tests.rs",
    "examples/review_pair_trial/tests.rs", "examples/provision_verified_pair.rs",
    "install.sh", "scripts/test_install.py", "scripts/rehearse_qualification_trial.py",
)


def require(ok, why):
    if not ok:
        raise ValueError(why)


def check_hex(value, length=40):
    require(re.fullmatch(f"[0-9a-f]{{{length}}}", value), f"Expected {length} lowercase hex digits")
    return value


def companion(commit):
    return {"version": VERSION, "commit": check_hex(commit), "linter": "qlilint", "locks": LOCKS}


def check_peer(config, commit):
    require(type(config.get("format")) is int and config["format"] == 1
            and config.get("support-pair", {}).get(VERSION) == companion(commit),
            "The Qleisli companion selection must match this source commit and all four original locks")


def transition(path, original):
    if path.endswith("Cargo.lock"):
        root = str(Path(path).parent)
        name = "qlirgo" if root == "." else Path(root).name + "-engine"
        old = ('name = "qleisli-tooling"\nversion = "0.3.4"\n'
               'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
               'checksum = "2e342f95d23092d91a99e0df5c6c091d0f1d55e41413d12f57134fabccbf6337"')
        new = original.replace(old, 'name = "qleisli-tooling"\nversion = "0.3.5"')
        new = new.replace(f'name = "{name}"\nversion = "0.3.4"', f'name = "{name}"\nversion = "0.3.5"')
        require(sha256(new.encode()).hexdigest() == LOCKS[root], "Unexpected lock transition in " + path)
        return new
    if path.endswith("Cargo.toml"):
        new = original.replace("0.3.4", VERSION).replace('publish = ["crates-io"]', 'publish = false')
        manifest = tomllib.loads(new)
        owner = manifest["workspace"] if path == "Cargo.toml" else manifest
        require(manifest["package"]["publish"] is False
                and manifest["package"]["version"] == VERSION
                and owner["dependencies"]["qleisli"] == {"package": "qleisli-tooling", "version": "=" + VERSION},
                "Expected an unpublished, exactly paired manifest in " + path)
        return new
    if path in ("src/qlirgo/qualification/compatibility.rs", "src/qlirgo/qualification/tests.rs",
                "examples/review_pair_trial/tests.rs", "scripts/rehearse_qualification_trial.py"):
        # Keep the old profiles alongside the explicitly reviewed candidate.
        return (original.replace('json!("0.3.5")', 'json!("0.3.6")')
                .replace('"0.3.3" | "0.3.4"', '"0.3.3" | "0.3.4" | "0.3.5"')
                .replace('"0.3.3", "0.3.4"', '"0.3.3", "0.3.4", "0.3.5"'))
    if path == "install.sh":
        return original.replace("0.3.3|0.3.4)", "0.3.3|0.3.4|0.3.5)")
    if path == "scripts/test_install.py":
        return (original.replace('CANDIDATE_VERSION = "0.3.4"', 'PREVIOUS = "0.3.4"\nCANDIDATE_VERSION = "0.3.5"')
                .replace("MATRIX_VERSION, CANDIDATE_VERSION)", "MATRIX_VERSION, PREVIOUS, CANDIDATE_VERSION)")
                .replace("(CANDIDATE_VERSION, MATRIX_VERSION)", "(PREVIOUS, MATRIX_VERSION), (CANDIDATE_VERSION, PREVIOUS)")
                .replace('"0.3.4-beta", "0.3.5"', '"0.3.4-beta", "0.3.5-beta", "0.3.6"'))
    return original.replace("0.3.4", VERSION)


def stage(root, source):
    check_hex(source)
    with tempfile.TemporaryDirectory(prefix="qlirgo-035-") as tmp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))

        def raw(*args, data=None):
            return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=root, env=env, input=data)

        def git(*args, data=None):
            return raw(*args, data=data).decode().strip()

        require(git("rev-parse", "--verify", f"{source}^{{commit}}") == source, "Expected a commit directly")
        listing = raw("ls-tree", "-r", source, "--", *INPUTS)
        require(sha256(listing).hexdigest() == CONTROL_TREE, "Re-review the changed 0.3.4 source inputs")
        evidence = raw("ls-tree", "-r", source, "--", *EVIDENCE_INPUTS)
        require(sha256(evidence).hexdigest() == EVIDENCE_TREE, "Re-review the qlidoc replay inputs")
        git("read-tree", source)
        for entry in listing.decode().splitlines():
            metadata, path = entry.split("\t")
            mode, kind, oid = metadata.split()
            require(mode in ("100644", "100755") and kind == "blob", "Expected a regular source file")
            original = raw("cat-file", "blob", oid).decode()
            updated = transition(path, original)
            blob = git("hash-object", "-w", "--stdin", data=updated.encode())
            git("update-index", "--cacheinfo", mode, blob, path)
        for path, replay in REPLAY.items():
            blob = git("rev-parse", f"{source}:{replay}")
            git("update-index", "--cacheinfo", "100644", blob, path)
        tree = git("write-tree")
        changed = set(git("diff", "--no-renames", "--name-only", source, tree).splitlines())
        require(changed == set(INPUTS) | set(REPLAY), "Unexpected candidate change inventory")
        stamp = git("show", "-s", "--format=%ct", source) + " +0000"
        for role in ("AUTHOR", "COMMITTER"):
            env.update({f"GIT_{role}_NAME": "qlirgo source rehearsal",
                        f"GIT_{role}_EMAIL": "rehearsal@example.invalid", f"GIT_{role}_DATE": stamp})
        return git("-c", "i18n.commitEncoding=UTF-8", "commit-tree", "--no-gpg-sign", tree, "-p", source,
                   "-m", "Rehearse qlirgo 0.3.5 against unpublished qleisli-tooling")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", help="Full commit ID of the reviewed qlirgo main")
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--verify", help="Require exactly this generated commit")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    if args.verify is not None:
        check_hex(args.verify)
    staged = stage(args.root, args.source)
    require(args.verify is None or staged == args.verify, "Source companion does not match the reviewed transition")
    if args.json:
        print(json.dumps(companion(staged), indent=2))
    else:
        print(staged)


if __name__ == "__main__":
    main()
