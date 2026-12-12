"""Exercise the transition with disposable Git objects and an unrelated dirty index."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import stage_v032 as transition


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
