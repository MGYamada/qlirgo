"""Check the release pins and extraction boundaries without any network access."""

import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import prepare


class ReleaseCheckerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.output = self.root / "result"
        self.host = ("Linux", "x86_64")
        self.target = prepare.HOSTS[self.host][0]
        self.asset = self.root / f"qleisli-0.3.3-{self.target}.tar.gz"

    def fixture(self, members=1, link=False):
        with tarfile.open(self.asset, "w:gz") as archive:
            for _ in range(members):
                entry = tarfile.TarInfo(f"qleisli-0.3.3-{self.target}/bin/qleisli-kernel")
                if link:
                    entry.type = tarfile.SYMTYPE
                    entry.linkname = "other"
                else:
                    entry.size = 4
                archive.addfile(entry, io.BytesIO(b"test"))
        return hashlib.sha256(self.asset.read_bytes()).hexdigest(), hashlib.sha256(b"test").hexdigest()

    def stage(self, outer, inner):
        with patch.dict(prepare.HOSTS, {self.host: (self.target, outer, inner)}):
            prepare.prepare(self.output, self.host, self.root)

    def test_checked_executable_and_manifest(self):
        outer, inner = self.fixture()
        self.stage(outer, inner)
        self.assertEqual((self.output / "bin/qleisli-kernel").read_bytes(), b"test")
        receipt = json.loads((self.output / "manifest.json").read_bytes())
        self.assertEqual((receipt["asset_sha256"], receipt["kernel_sha256"]), (outer, inner))

    def test_wrong_archive_stops_before_unpacking(self):
        _, inner = self.fixture()
        with patch.object(prepare, "extract") as extract, self.assertRaises(ValueError):
            self.stage("0" * 64, inner)
        extract.assert_not_called()

    def test_wrong_checker_cannot_be_selected(self):
        outer, _ = self.fixture()
        with self.assertRaises(ValueError):
            self.stage(outer, "0" * 64)
        self.assertFalse((self.output / "bin").exists())

    def test_duplicate_checker_rejected(self):
        with self.assertRaises(ValueError):
            self.stage(*self.fixture(members=2))

    def test_checker_link_rejected(self):
        with self.assertRaises(ValueError):
            self.stage(*self.fixture(link=True))
