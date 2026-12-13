"""Exercise the transition with disposable Git objects and an unrelated dirty index."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import stage_v032 as transition
import verify_stdlib_evidence as evidence


class SourceTransitionTests(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(["git", "-c", "user.name=Fixture", "-c",
                                        "user.email=fixture@example.invalid", *args],
                                       cwd=self.root, text=True).strip()

    def commit(self, name):
        self.git("add", ".")
        self.git("commit", "--quiet", "--no-gpg-sign", "-m", name)
        return self.git("rev-parse", "HEAD")

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        clean = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        environment = patch.dict(os.environ, clean, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        self.git("init", "-q", "--object-format=sha1")
        for label in transition.INPUTS:
            path = self.root / label
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("before")
        self.evidence = self.root / transition.EVIDENCE
        self.evidence.mkdir(parents=True)
        plan = {"qleisli_commit": transition.PREVIOUS, "proof": {"qleisli_commit": transition.PREVIOUS}}
        (self.root / transition.PLAN).write_text(json.dumps(plan) + "\n")
        (self.root / transition.RECORD).write_text("previous\n")
        (self.root / transition.DRIVER).write_text("driver\n")
        self.source = self.commit("base")
        for label in transition.INPUTS:
            (self.root / label).write_text("after")
        self.pin = self.commit("transition")
        self.git("checkout", "-q", "--detach", self.source)

    def test_deterministic_child_preserves_source_index_and_worktree(self):
        extra = self.root / "extra"
        extra.write_text("reviewed")
        source = self.commit("unrelated change")
        extra.write_text("staged")
        self.git("add", "extra")
        extra.write_text("unsaved")
        with patch.object(transition, "PIN", self.pin):
            staged = transition.stage(self.root, source)
            self.assertEqual(transition.stage(self.root, source), staged)
        self.assertEqual(self.git("rev-parse", staged + "^"), source)
        self.assertEqual(self.git("show", staged + ":extra"), "reviewed")
        self.assertEqual(self.git("show", staged + ":Cargo.lock"), "after")
        self.assertEqual(self.git("rev-parse", "HEAD"), source)
        self.assertEqual(self.git("show", ":extra"), "staged")
        self.assertEqual(extra.read_text(), "unsaved")
        self.assertEqual((self.root / "Cargo.lock").read_text(), "before")

    def stage_replay(self, replay, **options):
        args = dict(plan=None, proof_source=None, qleisli_version="0.3.2",
                    qlirgo_sha256="sha256:" + "1" * 64, stage_v032=self.source)
        with patch.object(transition, "PIN", self.pin), \
                patch.multiple(evidence, ROOT=self.root, EVIDENCE=self.evidence), \
                patch.object(evidence, "verify", side_effect=replay):
            return evidence.stage_evidence(SimpleNamespace(**{**args, **options}))

    def record(self, args):
        return {**json.loads(args.plan.read_bytes()), "plan_sha256": evidence.digest(args.plan),
                "proof": {"qleisli_commit": transition.QLEISLI,
                          "driver_sha256": evidence.digest(self.root / transition.DRIVER)}}

    def test_replay_is_a_separate_deterministic_two_file_change(self):
        with patch.object(transition, "PIN", self.pin):
            parent = transition.stage(self.root, self.source)
        plan = (self.root / transition.PLAN).read_text()
        self.assertEqual(self.git("show", parent + ":" + transition.PLAN), plan.strip())
        record = self.root / transition.RECORD
        record.write_text("staged")
        self.git("add", transition.RECORD)
        record.write_text("working")
        child = self.stage_replay(self.record)
        self.assertEqual(self.stage_replay(self.record), child)
        self.assertEqual(self.git("rev-parse", child + "^"), parent)
        self.assertEqual(set(self.git("diff", "--name-only", parent, child).splitlines()),
                         {transition.PLAN, transition.RECORD})
        updated = plan.replace(transition.PREVIOUS, transition.QLEISLI)
        self.assertEqual(self.git("show", child + ":" + transition.PLAN), updated.strip())
        data = subprocess.check_output(["git", "show", child + ":" + transition.RECORD], cwd=self.root)
        self.assertEqual(json.loads(data)["plan_sha256"], evidence.sha256(updated.encode()))
        self.assertEqual(data, evidence.record_bytes(json.loads(data)))
        self.assertEqual(self.git("rev-parse", "HEAD"), self.source)
        self.assertEqual(self.git("show", ":" + transition.RECORD), "staged")
        self.assertEqual(record.read_text(), "working")

    def test_replay_refuses_overrides_and_driver_drift_before_execution(self):
        for options in (dict(plan="other"), dict(proof_source="other"),
                        dict(qleisli_version="0.3.1"), dict(qlirgo_sha256=None)):
            with self.subTest(options=options), self.assertRaises(RuntimeError):
                self.stage_replay(self.fail, **options)
        (self.root / transition.DRIVER).write_text("modified")
        with self.assertRaisesRegex(RuntimeError, "local proof driver"):
            self.stage_replay(self.fail)
        with self.assertRaisesRegex(ValueError, "evidence inputs changed"):
            self.stage_replay(self.fail, stage_v032=self.commit("different driver"))

    def test_replay_refuses_unrelated_or_mutated_results_and_keeps_refs(self):
        def wrong_proof(args):
            record = self.record(args)
            record["proof"]["qleisli_commit"] = transition.PREVIOUS
            return record

        def changed_plan(args):
            args.plan.write_bytes(args.plan.read_bytes() + b" ")
            return self.record(args)

        refs = self.git("show-ref")
        with self.assertRaisesRegex(RuntimeError, "Replay does not identify"):
            self.stage_replay(wrong_proof)
        with self.assertRaisesRegex(ValueError, "plan changed"):
            self.stage_replay(changed_plan)
        with self.assertRaisesRegex(RuntimeError, "example failed"):
            self.stage_replay(RuntimeError("example failed"))
        self.assertEqual(self.git("show-ref"), refs)
        self.assertEqual(self.git("status", "--porcelain"), "")

    def test_unreviewed_changes_on_either_side_fail_closed(self):
        with patch.object(transition, "PIN", self.pin):
            (self.root / "Cargo.lock").write_text("intervening update")
            with self.assertRaisesRegex(ValueError, "inputs changed"):
                transition.stage(self.root, self.commit("new lock"))
            with self.assertRaisesRegex(ValueError, "full reviewed"):
                transition.stage(self.root, "HEAD")
        self.git("checkout", "-q", "--detach", self.pin)
        (self.root / "other").write_text("unexpected")
        with patch.object(transition, "PIN", self.commit("unreviewed file")):
            with self.assertRaisesRegex(ValueError, "inventory"):
                transition.stage(self.root, self.pin)


if __name__ == "__main__":
    unittest.main()
