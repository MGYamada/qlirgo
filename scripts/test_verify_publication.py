"""Regression checks for the read-only published release workflow."""

import contextlib
import hashlib
import io
from pathlib import Path
import tempfile
import unittest

from distribution import TARGETS, bundle_name
from verify_publication import REVIEWED_032, bind_tag, verify_downloads


class PublicationTests(unittest.TestCase):
    def test_release_and_upgrade_share_the_reviewed_tag(self):
        commit = REVIEWED_032["qlirgo_commit"]
        outputs = bind_tag("0.3.2", "", commit, {})
        self.assertEqual(outputs["registry"], "true")
        self.assertEqual(outputs["previous"], "0.3.1")
        self.assertEqual(outputs["commit"], commit)
        self.assertEqual(outputs, bind_tag("0.3.2", "0.3.1", commit, REVIEWED_032))
        with self.assertRaisesRegex(ValueError, "release tag"):
            bind_tag("0.3.2", "", "0" * 40, {})
        for key, value in REVIEWED_032.items():
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                bind_tag("0.3.2", "", commit, {key: "0" * len(value)})
        for previous in ("0.3.2", "0.3.3", "0.3.1\nregistry=false"):
            with self.subTest(previous=previous), self.assertRaises(ValueError):
                bind_tag("0.3.2", previous, commit, {})

    def test_later_versions_require_their_own_complete_record(self):
        supplied = {key: "a" * len(value) for key, value in REVIEWED_032.items()}
        commit = supplied["qlirgo_commit"]
        for version in ("0.3.3-beta", "0.3.10"):
            outputs = bind_tag(version, "0.3.2", commit, supplied)
            self.assertEqual(outputs["registry"], "true")
            self.assertEqual(outputs["checksums_sha256"], "a" * 64)
            for key in supplied:
                with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                    bind_tag(version, "", commit, {**supplied, key: ""})
            with self.assertRaisesRegex(ValueError, "release tag"):
                bind_tag(version, "", "b" * 40, supplied)
        self.assertEqual(bind_tag("0.3.1", "0.3.0", commit, {})["registry"], "false")

    def test_all_five_downloads_match_metadata_and_reviewed_inventory(self):
        version = "0.3.2"
        names = [bundle_name(target, version) + ".tar.gz" for target in TARGETS]
        with tempfile.TemporaryDirectory() as work, contextlib.redirect_stdout(io.StringIO()):
            directory = Path(work)
            assets = []
            for name in [*names, "install.sh", "SHA256SUMS"]:
                content = name.encode()
                (directory / name).write_bytes(content)
                digest = hashlib.sha256(content).hexdigest()
                assets.append(dict(name=name, size=len(content), state="uploaded", digest="sha256:" + digest))
            release = dict(tag_name="v0.3.2", draft=False, prerelease=False, assets=assets)
            checksums = hashlib.sha256(b"SHA256SUMS").hexdigest()
            verify_downloads(version, release, directory, checksums)
            for change in (dict(tag_name="v0.3.1"), dict(draft=True), dict(prerelease=True),
                           dict(assets=assets[:-1]), dict(assets=assets + assets[:1])):
                with self.subTest(change=change), self.assertRaises(ValueError):
                    verify_downloads(version, {**release, **change}, directory, checksums)
            with self.assertRaisesRegex(ValueError, "reviewed candidate"):
                verify_downloads(version, release, directory, "0" * 64)
            for asset in assets:
                for key, value in (("size", 0), ("digest", "sha256:" + "0" * 64), ("state", "new")):
                    original, asset[key] = asset[key], value
                    with self.subTest(name=asset["name"], key=key), self.assertRaisesRegex(ValueError, "metadata"):
                        verify_downloads(version, release, directory, checksums)
                    asset[key] = original
            (directory / "install.sh").write_bytes(b"unexpected")
            with self.assertRaisesRegex(ValueError, "install.sh"):
                verify_downloads(version, release, directory, checksums)


if __name__ == "__main__":
    unittest.main()
