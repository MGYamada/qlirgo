#!/usr/bin/env python3
"""Compose a source-only qlirgo 0.3.2 candidate without changing the checkout."""

import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile

# The companion input reviewed for Qleisli's maintained-support audit.
PIN = "f3e0b330b2eb6de3eed1b1d3687b4c751283b7bd"
QLEISLI = "c194dfdaf36dbdab44288ec7dcc4bb57a3679150"
PREVIOUS = "e36e64bee474b5bef58b7bb258778b3c89c5a2c9"
EVIDENCE = "qrates/qlidoc/src/evidence"
PLAN = f"{EVIDENCE}/stdlib-plan.json"
RECORD = f"{EVIDENCE}/stdlib-record.json"
DRIVER = f"{EVIDENCE}/Docproof.lean"
TOOLS = ("qlilint", "qlifmt", "qlidoc")
INPUTS = (
    "Cargo.toml", "Cargo.lock", "tool-support/mod.rs",
    *(f"rust/{tool}/Cargo.{ext}" for tool in TOOLS for ext in ("toml", "lock")),
    *(f"qrates/{tool}/{name}.toml" for tool in TOOLS for name in ("Qlirgo", "Qargo")),
)


def stage(root, source, *, replay=None):
    if not re.fullmatch("[0-9a-f]{40}", source):
        raise ValueError("Supply the full reviewed qlirgo commit")

    def raw(*args, data=None):
        return subprocess.check_output(
            ["git", "--no-replace-objects", *args], cwd=root, env=env, input=data,
        )

    def git(*args, data=None):
        return raw(*args, data=data).decode().strip()

    with tempfile.TemporaryDirectory(prefix="qlirgo-stage-") as tmp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))
        if git("rev-parse", "--verify", f"{source}^{{commit}}") != source:
            raise ValueError("The source must identify a commit directly")
        # Never overwrite an intervening manifest, lock, or shared-code edit.
        before = git("ls-tree", "-r", PIN + "^", "--", *INPUTS)
        if git("ls-tree", "-r", source, "--", *INPUTS) != before:
            raise ValueError("The reviewed 0.3.1 inputs changed. Review the transition again.")
        if set(git("diff", "--no-renames", "--name-only", PIN + "^", PIN).splitlines()) != set(INPUTS):
            raise ValueError("Unexpected transition inventory")
        git("read-tree", source)
        git("restore", "--staged", "--source=" + PIN, "--", *INPUTS)
        tree = git("write-tree")
        if set(git("diff", "--no-renames", "--name-only", source, tree).splitlines()) != set(INPUTS):
            raise ValueError("Staged changes differ from the reviewed inventory")
        if git("ls-tree", "-r", tree, "--", *INPUTS) != git("ls-tree", "-r", PIN, "--", *INPUTS):
            raise ValueError("Staged inputs differ from the reviewed 0.3.2 pin")
        # Give the upstream checker a reproducible commit, without updating any ref.
        stamp = git("show", "-s", "--format=%ct", source) + " +0000"
        for role in ("AUTHOR", "COMMITTER"):
            env.update({f"GIT_{role}_NAME": "qlirgo source rehearsal",
                        f"GIT_{role}_EMAIL": "rehearsal@example.invalid", f"GIT_{role}_DATE": stamp})
        staged = git("commit-tree", tree, "-p", source, "-m", "Rehearse qlirgo 0.3.2 with " + PIN)
        if replay is None:
            return staged

        # Only the reviewed plan may be retargeted. Keep the 15-file source
        # transition independently inspectable, even when replay fails.
        if git("ls-tree", "-r", staged, "--", EVIDENCE) != git("ls-tree", "-r", PIN, "--", EVIDENCE):
            raise ValueError("The reviewed qlidoc evidence inputs changed")
        previous = raw("show", f"{staged}:{PLAN}")
        if previous.count(PREVIOUS.encode()) != 2:
            raise ValueError("Expected both reviewed Qleisli source pins")
        plan = previous.replace(PREVIOUS.encode(), QLEISLI.encode())
        plan_path = Path(tmp) / "stdlib-plan.json"
        plan_path.write_bytes(plan)
        driver = raw("show", f"{staged}:{DRIVER}")
        record = replay(plan_path, "sha256:" + hashlib.sha256(driver).hexdigest())
        if plan_path.read_bytes() != plan:
            raise ValueError("The staged plan changed during replay")
        for path, payload in ((PLAN, plan), (RECORD, record)):
            blob = git("hash-object", "-w", "--stdin", data=payload)
            git("update-index", "--add", "--cacheinfo", "100644", blob, path)
        updated = git("write-tree")
        if set(git("diff", "--no-renames", "--name-only", staged, updated).splitlines()) != {PLAN, RECORD}:
            raise ValueError("Expected exactly the plan and replayed record")
        return git("commit-tree", updated, "-p", staged, "-m", "Rehearse qlidoc evidence for " + QLEISLI)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", help="Full qlirgo source commit in this checkout")
    args = parser.parse_args()
    try:
        print(stage(Path(__file__).resolve().parents[1], args.source))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Cannot stage the 0.3.2 candidate: {error}\n")
