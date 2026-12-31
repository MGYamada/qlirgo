#!/usr/bin/env python3
"""Build an unpublished 0.3.6 companion in a private index. Never move a ref."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

from stage_v035 import check_hex, require

VERSION = "0.3.6"
LOCKS = {
    ".": "b388defb9abc62280b8eb17327338cd26dcb117376a4de5a23929edf9f56fb8c",
    "rust/qlilint": "483ee073e37f35f0a257273c25718cb4a89691d8402d5cc71b8a9dac139fffc5",
    "rust/qlifmt": "e1f5e05b9623cf43d08814377b1ccfd68b8d6c1da2908f34d96a77f13878af76",
    "rust/qlidoc": "a8b689c11689d53c8e11ee90afb60831b857adbb3752a2cb9ad6210c56d9aa55"
}
INPUTS = (
    *(str(Path(root) / name) for root in LOCKS for name in ("Cargo.toml", "Cargo.lock")),
    *(f"qrates/{tool}/{name}.toml" for tool in ("qlilint", "qlifmt", "qlidoc")
      for name in ("Qlirgo", "Qargo")),
    "tool-support/mod.rs", "AGENTS.md", "CLAUDE.md", "install.sh", "scripts/test_install.py",
)
DOCS = "qrates/qlidoc/src/evidence"
PLAN, RECORD, DRIVER = (f"{DOCS}/{f}" for f in ("stdlib-plan.json", "stdlib-record.json", "Docproof.lean"))
GUARDS = (PLAN, RECORD, DRIVER, "examples/provision_verified_pair.rs", "examples/review_pair_trial/tests.rs",
          "src/qlirgo/qualification/compatibility.rs", "src/qlirgo/qualification/tests.rs")
# SHA-256 of git ls-tree -r with paths, modes and object identities, before staging.
CONTROL_TREE = "61436e385bf118b33d4c7fc3a7560eadb5504e42cf1296561ba890dc56860e1d"
PREVIOUS = "4312c24f295ab824b2bade6ecd78b0407a4e13ac"


def once(text, before, after):
    require(text.count(before) == 1, "Unexpected or ambiguous input: " + before.splitlines()[0])
    return text.replace(before, after)


def transition(path, text):
    require(path in INPUTS, "Unreviewed staging path")
    if path.endswith("Cargo.lock"):
        root = str(Path(path).parent)
        package = "qlirgo" if root == "." else Path(root).name + "-engine"
        old = ('name = "qleisli-tooling"\nversion = "0.3.5"\n'
               'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
               'checksum = "b96021617b157feff84ad1f17b3cd935b0d69916fb13b36a1e2a528d91ffa82e"')
        text = once(text, old, 'name = "qleisli-tooling"\nversion = "0.3.6"')
        prefix = f'name = "{package}"\nversion = '
        text = once(text, prefix + '"0.3.5"', prefix + '"0.3.6"')
        require(sha256(text.encode()).hexdigest() == LOCKS[root], "Different lock in " + root)
        return text
    if path.endswith("Cargo.toml"):
        text = once(text, 'version = "0.3.5"', 'version = "0.3.6"')
        text = once(text, 'version = "=0.3.5"', 'version = "=0.3.6"')
        if path == "Cargo.toml":
            text = once(text, 'publish = ["crates-io"]', 'publish = false')
            text = once(text, "https://docs.rs/qlirgo/0.3.5", "https://docs.rs/qlirgo/0.3.6")
        manifest = tomllib.loads(text)
        owner = manifest["workspace"] if path == "Cargo.toml" else manifest
        require(manifest["package"]["publish"] is False and manifest["package"]["version"] == VERSION
                and owner["dependencies"]["qleisli"] == {"package": "qleisli-tooling", "version": "=0.3.6"},
                "Expected an unpublished matched package in " + path)
        return text
    if path == "install.sh":
        return once(text, "0.3.4|0.3.5)", "0.3.4|0.3.5|0.3.6)")
    if path == "scripts/test_install.py":
        text = once(text, 'CANDIDATE_VERSION = "0.3.5"', 'LAST = "0.3.5"\nCANDIDATE_VERSION = "0.3.6"')
        text = once(text, "PREVIOUS, CANDIDATE_VERSION)", "PREVIOUS, LAST, CANDIDATE_VERSION)")
        text = once(text, "(CANDIDATE_VERSION, PREVIOUS)", "(LAST, PREVIOUS), (CANDIDATE_VERSION, LAST)")
        return once(text, '"0.3.5-beta", "0.3.6"', '"0.3.5-beta", "0.3.6-beta", "0.3.7"')
    return once(text, "0.3.5", VERSION)


def companion(commit):
    return dict(version=VERSION, commit=check_hex(commit), linter="qlilint", locks=dict(LOCKS))


def check_replay(plan, record, upstream, driver):
    expected = json.loads(plan)
    result = json.loads(record)
    proof = result["proof"]
    require(expected["qleisli_commit"] == expected["proof"]["qleisli_commit"] == upstream
            and result["format"] == "qlidoc.stdlib-evidence" and result["version"] == 1
            and result["plan_sha256"] == "sha256:" + sha256(plan).hexdigest()
            and result["qleisli_commit"] == proof["qleisli_commit"] == upstream
            and proof["driver_sha256"] == driver and proof["theorem"] == expected["proof"]["theorem"]
            and proof["status"] == "verified", "Different replay selection")
    require(result["examples"].keys() == expected["examples"].keys()
            and all(row["check"] == row["execution"] == "passed" for row in result["examples"].values()),
            "Missing or failed stdlib example")
    require(set(result["tools"]) == {"qleisli", "checker", "qlirgo"}, "Missing replay tool")
    for value in result["tools"].values():
        require(value.startswith("sha256:"), "Expected a SHA-256 tool identity")
        check_hex(value[7:], 64)


def stage(root, source, *, upstream=None, replay=None):
    check_hex(source)
    require((upstream is None) == (replay is None), "Supply both the upstream revision and replay")
    if upstream is not None:
        require(check_hex(upstream) != PREVIOUS, "The reviewed release cannot serve as the next candidate")

    with tempfile.TemporaryDirectory(prefix="qlirgo-pair-036-") as tmp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))

        def raw(*args, data=None):
            return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=root, env=env, input=data)

        def git(*args, data=None):
            return raw(*args, data=data).decode().strip()

        def put(name, data, mode="100644"):
            blob = git("hash-object", "-w", "--stdin", data=data)
            git("update-index", "--cacheinfo", mode, blob, name)

        def child(parent, paths, message):
            tree = git("write-tree")
            changed = git("diff", "--no-renames", "--name-only", parent, tree).splitlines()
            require(set(changed) == set(paths), "Unexpected source transition")
            return git("-c", "i18n.commitEncoding=UTF-8", "commit-tree", "--no-gpg-sign",
                       tree, "-p", parent, "-m", message)

        require(git("cat-file", "-t", source) == "commit", "Expected a direct commit identity")
        listing = raw("ls-tree", "-r", source, "--", *INPUTS, *GUARDS)
        require(sha256(listing).hexdigest() == CONTROL_TREE, "Review changed version or evidence inputs")
        stamp = git("show", "-s", "--format=%ct", source) + " +0000"
        for role in ("AUTHOR", "COMMITTER"):
            env.update({f"GIT_{role}_NAME": "qlirgo source rehearsal",
                        f"GIT_{role}_EMAIL": "rehearsal@example.invalid", f"GIT_{role}_DATE": stamp})
        git("read-tree", source)
        for entry in listing.decode().splitlines():
            metadata, path = entry.split("\t")
            mode, kind, oid = metadata.split()
            require(mode in ("100644", "100755") and kind == "blob", "Expected a source file")
            if path in INPUTS:
                put(path, transition(path, raw("cat-file", "blob", oid).decode()).encode(), mode)
        bootstrap = child(source, INPUTS, "Link the unpublished 0.3.6 source pair for local testing")
        if replay is None:
            return bootstrap

        original = raw("show", source + ":" + PLAN)
        require(original.count(PREVIOUS.encode()) == 2, "Different example and proof input pins")
        plan = original.replace(PREVIOUS.encode(), upstream.encode())
        path = Path(tmp) / "stdlib-plan.json"
        path.write_bytes(plan)
        driver = "sha256:" + sha256(raw("show", source + ":" + DRIVER)).hexdigest()
        record = replay(path, driver)
        require(path.read_bytes() == plan, "Replay changed the selected plan")
        check_replay(plan, record, upstream, driver)
        put(PLAN, plan)
        put(RECORD, record)
        return child(bootstrap, (PLAN, RECORD), "Record local standard library replay for " + upstream)


def verify_companion(root, source, candidate, product):
    """Reconstruct the two exact commits, without treating the stored replay as a new test."""
    for oid in (source, candidate, product):
        check_hex(oid)
    raw = subprocess.check_output(
        ["git", "--no-replace-objects", "show", candidate + ":" + RECORD], cwd=root)
    # Reject duplicate keys and different encodings of the replay output.
    canonical = (json.dumps(json.loads(raw), sort_keys=True, ensure_ascii=False,
                            allow_nan=False, indent=2) + "\n").encode()
    require(raw == canonical, "Expected the canonical replay record")
    expected = stage(root, source, upstream=product, replay=lambda path, driver: raw)
    require(candidate == expected, "Different source companion or replay parent")
    return companion(candidate)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source", help="Exact qlirgo commit")
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--verify")
    parser.add_argument("--product", help="Verify the evidence child against the exact Qleisli replay commit")
    args = parser.parse_args()
    if args.product is not None:
        if args.verify is None:
            parser.error("--product requires --verify")
        pin = verify_companion(args.root, args.source, args.verify, args.product)
    else:
        commit = stage(args.root, args.source)
        require(args.verify is None or args.verify == commit, "Different candidate commit")
        pin = companion(commit)
    print(json.dumps(pin, indent=2) if args.json else pin["commit"])


if __name__ == "__main__":
    main()
