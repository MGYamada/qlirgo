"""Keep the release checkout intact while testing a disposable source link."""

from argparse import Namespace
from contextlib import redirect_stderr, redirect_stdout
from hashlib import sha256
from io import StringIO
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import stage_v036 as candidate
import rehearse_v036 as exercise
import verify_stdlib_evidence as evidence


ROOT = Path(__file__).resolve().parents[1]
PIN = "a" * 40
# Rebuild the original local link from the last 0.3.5 registry tree.
REHEARSAL_PARENT = "72b65c89a7c2a6498e3ec15e3b2e3f53db0a403b"
PRODUCT = "7b8cbc37c04b86e091ea411fb245b13b49c8184e"


class RehearsalOutput(unittest.TestCase):
    def test_report_is_one_json_document_even_when_checks_print_progress(self):
        def check(args):
            print("source comparison")
            print("installation checks")
            return {"target": args.target, "publication": False}

        out, err = StringIO(), StringIO()
        target = "aarch64-apple-darwin"
        argv = ["rehearse_v036.py", "--target", target, "--companion", PIN, "--upstream", PIN,
                "--archive-sha256", "b" * 64]
        for option in ("source-root", "qleisli-root", "receipt", "crate", "bin-dir", "archive"):
            argv.extend(["--" + option, str(ROOT)])
        with patch("sys.argv", argv), patch.object(exercise, "exercise", check):
            with redirect_stdout(out), redirect_stderr(err):
                exercise.main()
        self.assertEqual(json.loads(out.getvalue()), {"target": target, "publication": False})
        self.assertEqual(err.getvalue().splitlines(), ["source comparison", "installation checks"])


class RegistryReplay(unittest.TestCase):
    def test_signed_product_replays_the_selected_examples_and_proof_with_new_tools(self):
        # Preserve the evidence from the separate source branch even in a main-only checkout.
        source = ROOT / "docs/v036"
        old_plan = (source / "stdlib-plan.json").read_bytes()
        old_record = (source / "stdlib-record.json").read_bytes()
        self.assertEqual(sha256(old_plan).hexdigest(),
                         "ad64cde607302af6f2523f6594914b57f4a16b7f9999b33fae65e475291c201b")
        self.assertEqual(sha256(old_record).hexdigest(),
                         "0d2a62ee2055295d86cea571c366fe899e420340a94d889d4d6fc9ad5dff1bd8")
        expected = json.loads(old_plan)
        expected["qleisli_commit"] = expected["proof"]["qleisli_commit"] = PRODUCT
        plan = (ROOT / candidate.PLAN).read_bytes()
        self.assertEqual(json.loads(plan), expected)

        trial = json.loads(old_record)
        trial["qleisli_commit"] = trial["proof"]["qleisli_commit"] = PRODUCT
        trial["plan_sha256"] = "sha256:" + sha256(plan).hexdigest()
        record = json.loads((ROOT / candidate.RECORD).read_bytes())
        tools = record.pop("tools")
        previous = trial.pop("tools")
        self.assertEqual(set(tools), {"checker", "qleisli", "qlirgo"})
        for name, digest in tools.items():
            self.assertRegex(digest, r"^sha256:[0-9a-f]{64}$")
            self.assertNotEqual(digest, previous[name])
        self.assertEqual(record, trial)


class SourcePair(unittest.TestCase):
    def git(self, *command):
        return subprocess.check_output(["git", "--no-replace-objects", *command], cwd=self.root)

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q", "--object-format=sha1")
        for name in candidate.INPUTS + candidate.GUARDS:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(subprocess.check_output(
                ["git", "--no-replace-objects", "show", f"{REHEARSAL_PARENT}:{name}"], cwd=ROOT,
            ))
            path.chmod(0o644)
        self.git("add", ".")
        self.source = self.commit()
        self.git("update-ref", "HEAD", self.source)

    def commit(self):
        tree = self.git("write-tree").decode().strip()
        return self.git("-c", "user.name=Source rehearsal", "-c", "user.email=test@example.invalid",
                        "commit-tree", "--no-gpg-sign", tree, "-m", "Fixture").decode().strip()

    def changes(self, first, last):
        return set(self.git("diff", "--name-only", first, last).decode().splitlines())

    def test_exact_unpublished_transition_preserves_index_files_and_refs(self):
        self.assertEqual(len(candidate.INPUTS), 19)
        (self.root / "unrelated").write_text("local change")
        self.git("add", "unrelated")
        (self.root / "Cargo.toml").write_bytes(b"unstaged\n")
        before = (self.git("show-ref"), self.git("write-tree"))
        result = candidate.stage(self.root, self.source)
        self.assertEqual(candidate.stage(self.root, self.source), result)
        self.assertEqual(before, (self.git("show-ref"), self.git("write-tree")))
        self.assertEqual((self.root / "Cargo.toml").read_bytes(), b"unstaged\n")
        self.assertEqual(self.changes(self.source, result), set(candidate.INPUTS))
        for directory, digest in candidate.companion(result)["locks"].items():
            prefix = result + ":" + (directory + "/" if directory != "." else "")
            manifest = tomllib.loads(self.git("show", prefix + "Cargo.toml").decode())
            self.assertIs(manifest["package"]["publish"], False)
            self.assertEqual(manifest["package"]["version"], "0.3.6")
            lock = self.git("show", prefix + "Cargo.lock")
            self.assertEqual(sha256(lock).hexdigest(), digest)
            packages = tomllib.loads(lock.decode())["package"]
            [tooling] = [p for p in packages if p["name"] == "qleisli-tooling"]
            self.assertEqual(tooling, dict(name="qleisli-tooling", version="0.3.6",
                                           dependencies=["rustix", "toml", "toml_edit"]))

    def test_changed_input_or_helper_refuses_before_replay(self):
        for name in ("Cargo.lock", candidate.DRIVER, "examples/provision_verified_pair.rs"):
            with self.subTest(name=name):
                self.git("read-tree", self.source)
                (self.root / name).write_bytes(b"changed")
                self.git("add", name)
                with self.assertRaisesRegex(ValueError, "Review changed"):
                    candidate.stage(self.root, self.commit(), upstream=PIN, replay=self.fail)

    def test_only_exact_paired_revisions(self):
        for source, upstream, replay in (("HEAD", PIN, self.fail), (self.source, PIN, None),
                                         (self.source, None, self.fail), (self.source, "main", self.fail),
                                         (self.source, candidate.PREVIOUS, self.fail)):
            with self.assertRaises(ValueError):
                candidate.stage(self.root, source, upstream=upstream, replay=replay)

    def replay(self, path, driver):
        # Fixture only. Real replay executes both examples and the proof module.
        record = json.loads((self.root / candidate.RECORD).read_bytes())
        self.assertEqual(record["proof"]["driver_sha256"], driver)
        record["plan_sha256"] = evidence.digest(path)
        record["qleisli_commit"] = record["proof"]["qleisli_commit"] = PIN
        return evidence.record_bytes(record)

    def test_child_changes_only_evidence_and_keeps_the_same_driver(self):
        bootstrap = candidate.stage(self.root, self.source)
        result = candidate.stage(self.root, self.source, upstream=PIN, replay=self.replay)
        self.assertEqual(self.git("rev-parse", result + "^").decode().strip(), bootstrap)
        self.assertEqual(self.changes(bootstrap, result), {candidate.PLAN, candidate.RECORD})
        plan = self.git("show", result + ":" + candidate.PLAN)
        self.assertEqual(plan.count(PIN.encode()), 2)
        self.assertNotIn(candidate.PREVIOUS.encode(), plan)
        record = json.loads(self.git("show", result + ":" + candidate.RECORD))
        self.assertEqual(record["plan_sha256"], "sha256:" + sha256(plan).hexdigest())
        self.assertEqual(self.git("status", "--porcelain"), b"")

    def test_frozen_selection_checks_the_entire_commit_and_both_parents(self):
        selected = candidate.stage(self.root, self.source, upstream=PIN, replay=self.replay)
        before = (self.git("show-ref"), self.git("write-tree"))
        self.assertEqual(candidate.verify_companion(self.root, self.source, selected, PIN),
                         candidate.companion(selected))
        self.assertEqual((self.git("show-ref"), self.git("write-tree")), before)
        tree = self.git("rev-parse", selected + "^{tree}").decode().strip()
        changed_parent = self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                                  "commit-tree", "--no-gpg-sign", tree, "-p", self.source,
                                  "-m", "Same tree, missing bootstrap").decode().strip()
        with self.assertRaisesRegex(ValueError, "Different source companion"):
            candidate.verify_companion(self.root, self.source, changed_parent, PIN)
        with self.assertRaisesRegex(ValueError, "Different replay"):
            candidate.verify_companion(self.root, self.source, selected, "b" * 40)
        with self.assertRaises(ValueError):
            candidate.verify_companion(self.root, self.source, "HEAD", PIN)
        self.git("read-tree", selected)
        data = self.git("show", selected + ":" + candidate.RECORD)
        (self.root / candidate.RECORD).write_bytes(data.replace(b"{", b'{"version": 1,', 1))
        self.git("add", candidate.RECORD)
        with self.assertRaisesRegex(ValueError, "canonical replay"):
            candidate.verify_companion(self.root, self.source, self.commit(), PIN)

    def test_modified_replay_never_yields_a_companion(self):
        def change_plan(path, driver):
            data = self.replay(path, driver)
            path.write_bytes(b"changed")
            return data

        with self.assertRaisesRegex(ValueError, "changed the selected plan"):
            candidate.stage(self.root, self.source, upstream=PIN, replay=change_plan)
        plan = (self.root / candidate.PLAN).read_bytes().replace(candidate.PREVIOUS.encode(), PIN.encode())
        selected = self.root / "temporary-plan.json"
        selected.write_bytes(plan)
        driver = evidence.digest(self.root / candidate.DRIVER)
        for field in ("plan_sha256", "qleisli_commit", "proof.qleisli_commit", "proof.theorem",
                      "proof.status", "proof.driver_sha256", "examples.bell-pair.execution",
                      "examples.identity-measurement.check", "tools.checker"):
            with self.subTest(field=field):
                record = json.loads(self.replay(selected, driver))
                dest = record
                *keys, last = field.split(".")
                for key in keys:
                    dest = dest[key]
                dest[last] = "changed"
                with self.assertRaises(ValueError):
                    candidate.check_replay(plan, evidence.record_bytes(record), PIN, driver)

    def test_rehearsal_rejects_wrong_peer_or_replay_source_before_runtime(self):
        args = Namespace(source_root=self.root, companion=self.source, upstream=PIN, qleisli_root=self.root)
        with patch.object(exercise, "git", return_value="format=1"), patch.object(exercise, "verify_source_pair") as run:
            with self.assertRaises((KeyError, ValueError)):
                exercise.selection(args, self.root / "nonexistent")
            run.assert_not_called()
        pin = "format=1\n" + ('[support-pair."0.3.6"]\nversion="0.3.6"\nlinter="qlilint"\n'
                             f'commit="{self.source}"\n[support-pair."0.3.6".locks]\n')
        pin += "".join(f'"{path}"="{checksum}"\n' for path, checksum in candidate.LOCKS.items())
        with patch.object(exercise, "git", side_effect=[pin, "lean/changed.lean"]):
            with self.assertRaisesRegex(ValueError, "inputs changed"):
                exercise.selection(args, self.root / "nonexistent")

    def test_cli_requires_the_matched_plan_checkout_and_digests(self):
        tools = json.loads((self.root / candidate.RECORD).read_bytes())["tools"]
        options = dict(stage_v036=(self.source, PIN), qleisli_version="0.3.6", plan=None,
                       proof_source=None, **{name + "_sha256": value for name, value in tools.items()})
        with patch.object(evidence, "ROOT", self.root), patch.object(evidence, "verify") as verify:
            for key, bad in (("qleisli_version", "0.3.5"), ("plan", self.root),
                             ("proof_source", self.root), ("qlirgo_sha256", None)):
                with self.assertRaises(RuntimeError):
                    evidence.stage_v036_evidence(Namespace(**{**options, key: bad}))
            verify.assert_not_called()
            verify.side_effect = lambda args: json.loads(self.replay(args.plan, evidence.digest(
                self.root / candidate.DRIVER)))
            with self.assertRaisesRegex(RuntimeError, "tools or driver"):
                evidence.stage_v036_evidence(Namespace(**{**options, "checker_sha256": "changed"}))
            self.assertEqual(evidence.stage_v036_evidence(Namespace(**options)),
                             candidate.stage(self.root, self.source, upstream=PIN, replay=self.replay))


if __name__ == "__main__":
    unittest.main()
