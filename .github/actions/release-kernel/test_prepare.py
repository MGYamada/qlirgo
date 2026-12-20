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
        self.version = "0.3.4"
        self.target = prepare.TARGETS[self.host]
        self.asset = self.root / f"qleisli-{self.version}-{self.target}.tar.gz"

    def fixture(self, members=1, link=False):
        with tarfile.open(self.asset, "w:gz") as archive:
            for _ in range(members):
                entry = tarfile.TarInfo(f"qleisli-{self.version}-{self.target}/bin/qleisli-kernel")
                if link:
                    entry.type = tarfile.SYMTYPE
                    entry.linkname = "other"
                else:
                    entry.size = 4
                archive.addfile(entry, io.BytesIO(b"test"))
        return hashlib.sha256(self.asset.read_bytes()).hexdigest(), hashlib.sha256(b"test").hexdigest()

    def stage(self, outer, inner):
        with patch.dict(prepare.RELEASES[self.version], {self.target: (outer, inner)}):
            prepare.prepare(self.output, self.host, self.version, self.root)

    def test_explicit_version_selects_its_own_archive_and_member(self):
        for version in ("0.3.2", "0.3.3", "0.3.4"):
            with self.subTest(version=version):
                self.version = version
                self.output = self.root / ("output-" + version)
                self.asset = self.root / f"qleisli-{version}-{self.target}.tar.gz"
                self.stage(*self.fixture())
                record = json.loads((self.output / "manifest.json").read_bytes())
                self.assertEqual(record["asset"], self.asset.name)

    def test_rejects_unreviewed_versions_before_download(self):
        with patch.object(prepare.subprocess, "run") as download:
            for version in ("", "0.3.1", "0.3.4-beta", "0.3.5", "v0.3.4", "../0.3.3"):
                with self.subTest(version=version), self.assertRaises(ValueError):
                    prepare.prepare(self.output, self.host, version)
            download.assert_not_called()
            self.assertFalse(self.output.exists())

    def test_wrong_version_member_rejected_even_with_matching_archive_hash(self):
        self.version = "0.3.3"
        outer, inner = self.fixture()
        self.version = "0.3.4"
        with self.assertRaises(ValueError):
            self.stage(outer, inner)
        self.assertFalse((self.output / "bin").exists())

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
