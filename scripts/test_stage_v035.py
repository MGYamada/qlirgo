"""Test the reviewed transition without staging or committing in the user's checkout."""

from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import patch

from rehearse_v035 import check_replay_inputs
from stage_v035 import DOCS, EVIDENCE_INPUTS, INPUTS, LOCKS, REPLAY, VERSION, check_hex, check_peer, companion, stage


ROOT = Path(__file__).resolve().parents[1]
# Test the frozen transition against its actual inputs, including the old registry
# locks and the original qlidoc evidence. Read the 0.3.5 record at its own commit.
REHEARSAL_PARENT = "e89eb6fc0b338d586ff7ebff3f9855c522438a4b"
REGISTRY_COMMIT = "76fd038fb35f9ee33919ce30c7fcc9c132c65ac4"


def published_record(name):
    return subprocess.check_output(
        ["git", "--no-replace-objects", "show", f"{REGISTRY_COMMIT}:{DOCS}/{name}"], cwd=ROOT,
    )


class DocumentationReplay(unittest.TestCase):
    def test_record_binds_the_reviewed_plan_driver_and_examples(self):
        plan_bytes = (ROOT / REPLAY[f"{DOCS}/stdlib-plan.json"]).read_bytes()
        plan = json.loads(plan_bytes)
        commit = plan["qleisli_commit"]
        record = json.loads((ROOT / REPLAY[f"{DOCS}/stdlib-record.json"]).read_bytes())
        self.assertEqual(record["plan_sha256"], "sha256:" + sha256(plan_bytes).hexdigest())
        self.assertEqual(record["qleisli_commit"], commit)
        self.assertEqual(record["proof"]["qleisli_commit"], commit)
        self.assertEqual(record["proof"]["driver_sha256"],
                         "sha256:" + sha256((ROOT / DOCS / "Docproof.lean").read_bytes()).hexdigest())
        self.assertEqual(record["proof"]["theorem"], plan["proof"]["theorem"])
        self.assertEqual(record["proof"]["status"], "verified")
        self.assertEqual(record["examples"].keys(), plan["examples"].keys())
        for item in record["examples"].values():
            self.assertEqual((item["check"], item["execution"]), ("passed", "passed"))

    def test_registry_replay_keeps_the_examples_and_theorem_with_its_own_tools(self):
        # Runtime and proof must follow the signed product, not the source rehearsal.
        plan_bytes = published_record("stdlib-plan.json")
        plan = json.loads(plan_bytes)
        record = json.loads(published_record("stdlib-record.json"))
        original = json.loads((ROOT / REPLAY[f"{DOCS}/stdlib-plan.json"]).read_bytes())
        trial = json.loads((ROOT / REPLAY[f"{DOCS}/stdlib-record.json"]).read_bytes())
        product = "4312c24f295ab824b2bade6ecd78b0407a4e13ac"
        self.assertNotEqual(original["qleisli_commit"], product)
        original["qleisli_commit"] = original["proof"]["qleisli_commit"] = product
        self.assertEqual(plan, original)
        self.assertEqual(record["plan_sha256"], "sha256:" + sha256(plan_bytes).hexdigest())
        self.assertEqual(record["qleisli_commit"], product)
        self.assertEqual(record["proof"]["qleisli_commit"], product)
        trial["proof"]["qleisli_commit"] = product
        for key in ("examples", "proof", "std_source_id", "std_manifest_sha256"):
            self.assertEqual(record[key], trial[key], key)
        self.assertEqual(set(record["tools"]), {"checker", "qleisli", "qlirgo"})
        for name, digest in record["tools"].items():
            self.assertRegex(digest, r"^sha256:[0-9a-f]{64}$")
            self.assertNotEqual(digest, trial["tools"][name], name)

    def test_refuse_changed_upstream_replay_inputs(self):
        with patch("rehearse_v035.run", return_value=b"changed tree\n"):
            with self.assertRaisesRegex(ValueError, "changed since the qlidoc replay"):
                check_replay_inputs(ROOT, "a" * 40)


class SourcePair(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(
            ["git", "--no-replace-objects", *args], cwd=self.root,
            env=self.environment,
        ).decode().strip()

    def commit(self, name):
        tree = self.git("write-tree")
        return self.git("commit-tree", "--no-gpg-sign", tree, "-m", name)

    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.root = Path(home.name)
        self.environment = dict(os.environ)
        for role in ("AUTHOR", "COMMITTER"):
            self.environment[f"GIT_{role}_NAME"] = "Source rehearsal"
            self.environment[f"GIT_{role}_EMAIL"] = "rehearsal@example.invalid"
        self.git("init", "--quiet", "--object-format=sha1")
        for path in (*INPUTS, *EVIDENCE_INPUTS):
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            original = subprocess.check_output(
                ["git", "--no-replace-objects", "show", f"{REHEARSAL_PARENT}:{path}"], cwd=ROOT,
            )
            (self.root / path).write_bytes(original)
            (self.root / path).chmod(0o644)
        (self.root / "other").write_bytes(b"unchanged\n")
        self.git("add", "--", *INPUTS, *EVIDENCE_INPUTS, "other")
        self.source = self.commit("original")

    def test_exact_transition_and_immutable_checkout(self):
        (self.root / "Cargo.lock").write_bytes(b"local work")
        for replay in REPLAY.values():
            (self.root / replay).write_bytes(b"uncommitted replay")
        self.git("add", "Cargo.lock")
        index = self.git("write-tree")
        staged = stage(self.root, self.source)
        self.assertEqual(staged, stage(self.root, self.source))
        self.assertEqual(index, self.git("write-tree"))
        self.assertEqual(self.git("for-each-ref"), "")
        self.assertEqual((self.root / "Cargo.lock").read_bytes(), b"local work")
        self.assertEqual(self.git("rev-parse", staged + "^"), self.source)
        self.assertEqual(self.git("show", staged + ":other"), "unchanged")
        self.assertEqual(set(self.git("diff", "--name-only", self.source, staged).splitlines()),
                         set(INPUTS) | set(REPLAY))
        for path, replay in REPLAY.items():
            self.assertEqual(self.git("rev-parse", f"{staged}:{path}"), self.git("rev-parse", f"{self.source}:{replay}"))
            self.assertEqual((self.root / replay).read_bytes(), b"uncommitted replay")
        self.assertEqual(self.git("show", staged + ":AGENTS.md"), self.git("show", staged + ":CLAUDE.md"))
        for root, expected in LOCKS.items():
            with self.subTest(root=root):
                def read(name, commit=staged):
                    path = str(Path(root) / name)
                    return subprocess.check_output(["git", "show", f"{commit}:{path}"], cwd=self.root)

                manifest = tomllib.loads(read("Cargo.toml").decode())
                self.assertIs(manifest["package"]["publish"], False)
                self.assertEqual(manifest["package"]["version"], VERSION)
                deps = manifest["workspace"] if root == "." else manifest
                self.assertEqual(deps["dependencies"]["qleisli"], {"package": "qleisli-tooling", "version": "=0.3.5"})
                lock = read("Cargo.lock")
                self.assertEqual(sha256(lock).hexdigest(), expected)
                before = tomllib.loads(read("Cargo.lock", self.source).decode())
                after = tomllib.loads(lock.decode())
                support, = (p for p in after["package"] if p["name"] == "qleisli-tooling")
                self.assertEqual(support["version"], VERSION)
                self.assertNotIn("source", support)
                self.assertNotIn("checksum", support)
                for package in before["package"]:
                    if package["name"] in ("qleisli-tooling", manifest["package"]["name"]):
                        package["version"] = VERSION
                        package.pop("source", None)
                        package.pop("checksum", None)
                self.assertEqual(before, after)

    def test_refuse_changed_controls_and_nonliteral_inputs(self):
        for value in ("main", "0" * 39, "a" * 40 + "^", "A" * 40, "--help"):
            with self.assertRaises(ValueError):
                stage(self.root, value)
        with self.assertRaises(ValueError):
            check_hex("0" * 40, 64)
        for path in ("Cargo.lock", "rust/qlifmt/Cargo.toml", "tool-support/mod.rs", "install.sh", *EVIDENCE_INPUTS):
            self.git("read-tree", self.source)
            with (self.root / path).open("ab") as output:
                output.write(b"\n")
            self.git("add", path)
            with self.assertRaisesRegex(ValueError, "Re-review"):
                stage(self.root, self.commit("changed"))

    def test_require_the_exact_upstream_companion_entry(self):
        def check(entry):
            check_peer({"format": 1, "support-pair": {VERSION: entry}}, self.source)

        good = companion(self.source)
        check(good)
        for change in ({"version": "0.3.4"}, {"commit": "e" * 40}, {"linter": "qlinties"},
                       {"locks": {}}, {"unexpected": True}):
            with self.assertRaises(ValueError):
                check(good | change)
        for workspace in LOCKS:
            with self.assertRaises(ValueError):
                check(good | {"locks": LOCKS | {workspace: "a" * 64}})


if __name__ == "__main__":
    unittest.main()
