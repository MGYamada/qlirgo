"""Regression checks for the independent installer. No package is executed."""
import io
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import zipfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[1] / "scripts")]
import paired_archives as checked


class PairedArtifacts(unittest.TestCase):
    def inputs(self):
        target = checked.TARGETS[0]
        actor = dict(id=26708589)
        repository = dict(id=1395987276)
        run = dict(id=11, run_attempt=1, head_sha="a" * 40, head_branch="main",
                   path=checked.WORKFLOW, event="workflow_dispatch", actor=actor, triggering_actor=actor,
                   repository=repository, head_repository=repository, status="completed", conclusion="success")
        members = {checked.REPORT: b'{"test":true}', checked.TAR: b"dummy"}
        payload = self.archive(members)
        selected = dict(run=11, head=run["head_sha"], attempt=1, id=13, zip=checked.identity(payload),
                        report=checked.identity(members[checked.REPORT]), handoff=checked.identity(members[checked.TAR]))
        artifact = dict(id=13, name="qlirgo-published-registry-" + target, expired=False,
                        digest=selected["zip"]["sha256"], size_in_bytes=len(payload),
                        workflow_run=dict(id=run["id"], head_sha=run["head_sha"]))
        return run, artifact, selected, target, payload

    @staticmethod
    def archive(members):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as archive:
            for name, data in members.items():
                archive.writestr(name, data)
        return buf.getvalue()

    def test_require_successful_reviewed_producer(self):
        run, artifact, selected, target, _ = self.inputs()
        checked.producer(run, artifact, selected, target)
        for key, bad in (("head_sha", "b" * 40), ("head_branch", "other"), ("id", 10), ("run_attempt", 2),
                         ("path", "different.yml"), ("event", "push"), ("actor", dict(id=1)),
                         ("triggering_actor", dict(id=2)), ("repository", dict(id=3)), ("head_repository", dict(id=4)),
                         ("status", "in_progress"), ("conclusion", "failure")):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                checked.producer(dict(run, **{key: bad}), artifact, selected, target)
        for key, bad in (("expired", True), ("id", 22), ("name", "other"), ("digest", "sha256:" + "a" * 64),
                         ("size_in_bytes", 120), ("workflow_run", dict(id=30))):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                checked.producer(run, dict(artifact, **{key: bad}), selected, target)

    def test_pair_archive_identity_and_members(self):
        _, _, selection, _, raw = self.inputs()
        self.assertEqual(checked.retained(raw, selection), (b"dummy", {"test": True}))
        for key in ("handoff", "report", "zip"):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                checked.retained(raw, dict(selection, **{key: checked.identity(b"wrong")}))
        body = self.archive({checked.REPORT: b"{}", checked.TAR: b"dummy", "../name": b"bogus"})
        with self.assertRaises(RuntimeError):
            checked.retained(body, dict(selection, zip=checked.identity(body)))
        with self.assertRaises((RuntimeError, ValueError)):
            checked.decode(b'{"route":1,"route":2}')

    def test_exact_files_in_fresh_directories(self):
        base = {"bin/" + name: name.encode() for name in checked.TOOLS}
        for route, extras in (("prebuilt", ("LICENSE", "NOTICE")), ("crates_io", (".crates.toml", ".crates2.json"))):
            with TemporaryDirectory() as d:
                root = Path(d)
                files = dict(base, **{name: name.encode() for name in extras})
                with self.assertRaises(RuntimeError):
                    checked.materialize(root, dict(files, extra=b"unselected"), b"bundle", b"support", route)
                with self.assertRaises(RuntimeError):
                    checked.materialize(root, base, b"bundle", b"support", route)
                evidence = checked.materialize(root, files, b"bundle", b"support", route)
                self.assertEqual(set(evidence["executables"]), set(checked.TOOLS))
                for name, raw in files.items():
                    file = root / "pair-source" / name
                    self.assertEqual(file.read_bytes(), raw)
                    self.assertEqual(file.stat().st_mode & 0o777, 0o700 if name in base else 0o600)
                with self.assertRaises(FileExistsError):
                    checked.materialize(root, files, b"bundle", b"support", route)

    def test_published_tags_select_their_own_installer_and_legal_files(self):
        peer = HERE.parents[1]
        records = []
        for versions in (checked.VERSIONS, checked.V035, checked.V036):
            oid = checked.SIGNED_RELEASES[versions.qlirgo]
            commit = subprocess.check_output(["git", "--no-replace-objects", "rev-parse",
                                              oid + "^{commit}"], cwd=peer, text=True).strip()
            approval = dict(tag_object=oid, commit=commit)
            documents = checked.tag(peer, approval)
            records.append(documents)
            for name in ("LICENSE", "NOTICE", "install.sh"):
                self.assertEqual(documents[name], subprocess.check_output(
                    ["git", "--no-replace-objects", "show", commit + ":" + name], cwd=peer))
            for other in (checked.VERSIONS, checked.V035, checked.V036):
                if other != versions:
                    with self.assertRaisesRegex(RuntimeError, "companion version"):
                        checked.tag(peer, approval, versions=other)
            with self.assertRaisesRegex(RuntimeError, "companion tag"):
                checked.tag(peer, dict(approval, commit="a" * 40), versions=versions)
        for name in ("NOTICE", "install.sh"):
            self.assertNotEqual(records[0][name], records[1][name])

    def test_one_retry_only_for_an_interrupted_public_read(self):
        cmd = ["/usr/bin/curl", "--disable", "--no-netrc", "--silent", "--fail", checked.API]
        interrupted = subprocess.CalledProcessError(56, cmd)
        with patch("time.sleep"), patch("subprocess.check_output", side_effect=[interrupted, b"{}"]) as fetch:
            self.assertEqual(checked.anonymous(checked.API, 64), b"{}")
            self.assertEqual(fetch.call_count, 2)
            self.assertEqual(*fetch.call_args_list)
        for error, count in ((interrupted, 2), (subprocess.CalledProcessError(22, cmd), 1),
                             (subprocess.CalledProcessError(56, ["git", "verify-tag"]), 1),
                             (ValueError("identity mismatch"), 1)):
            with patch("time.sleep"), patch("subprocess.check_output", side_effect=error) as fetch:
                with self.assertRaises(type(error)):
                    checked.anonymous(checked.API, 64)
                self.assertEqual(fetch.call_count, count)

    def test_unsupported_downloads_stop_before_network(self):
        with patch.object(checked.subprocess, "check_output") as run:
            for url in (checked.DOWNLOAD + "../README", checked.DOWNLOAD + "unexpected", "file:///tmp/a"):
                with self.assertRaises(RuntimeError):
                    checked.anonymous(url, 64)
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
