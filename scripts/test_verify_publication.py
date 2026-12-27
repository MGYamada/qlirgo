"""Regression checks for the read-only published release workflow."""

import contextlib
import hashlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from distribution import TARGETS, bundle_name
from verify_publication import (
    HISTORICAL_COMMITS, REVIEWED_032, bind_tag, linked_support_version, tagged_release, verify_downloads,
    verify_latest, verify_signature,
)


class PublicationTests(unittest.TestCase):
    def test_signer_inventory_matches_the_reviewed_fingerprint(self):
        from verify_publication import RELEASE_SIGNERS, SIGNER_INVENTORY
        import base64
        data = RELEASE_SIGNERS.read_bytes()
        self.assertEqual(hashlib.sha256(data).hexdigest(), SIGNER_INVENTORY)
        fields = data.split()
        key = base64.b64decode(fields[fields.index(b"ssh-ed25519") + 1], validate=True)
        fingerprint = base64.b64encode(hashlib.sha256(key).digest()).decode().rstrip("=")
        self.assertEqual(fingerprint, "TV6bemSJekDGwb/TZfM4uh7ZKWwoqh9x6Pxz+rJAwj0")

    def test_only_a_matching_tag_in_verifier_history_is_accepted(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)

            def git(*args):
                return subprocess.check_output([
                    "git", "-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid",
                    "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", *args,
                ], cwd=root, text=True).strip()

            git("init", "-q", "-b", "reviewed")
            manifest = root / "Cargo.toml"
            manifest.write_text('[package]\nname = "qlirgo"\nversion = "0.3.3"\n'
                                '[dependencies]\nqleisli={workspace=true}\n'
                                '[workspace.dependencies]\nqleisli={package="qleisli-tooling",version="=0.3.2"}\n')
            git("add", "Cargo.toml")
            git("commit", "-qm", "released")
            first = git("rev-parse", "HEAD")
            git("tag", "-a", "v0.3.3", "-m", "release")
            git("tag", "v0.3.5")
            git("tag", "v0.3.1")
            git("checkout", "-qb", "other")
            manifest.write_text('[package]\nname = "qlirgo"\nversion = "0.3.4"\n')
            git("commit", "-qam", "other")
            git("tag", "v0.3.4")
            git("checkout", "-q", "reviewed")
            manifest.write_text('[package]\nname = "qlirgo"\nversion = "0.3.6"\n')
            git("commit", "-qam", "verifier")
            head = git("rev-parse", "HEAD")
            with self.assertRaisesRegex(ValueError, "single SSH signature"):
                tagged_release(root, "0.3.3")
            git("tag", "-d", "v0.3.3")
            git("tag", "v0.3.3", first)
            with self.assertRaisesRegex(ValueError, "annotated"):
                tagged_release(root, "0.3.3")
            git("tag", "-d", "v0.3.3")
            with tempfile.TemporaryDirectory() as keys:
                key = Path(keys) / "fixture"
                subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(key)], check=True)
                git("-c", "gpg.format=ssh", "-c", f"user.signingkey={key}", "tag", "-s",
                    "v0.3.3", first, "-m", "release")
                with self.assertRaisesRegex(ValueError, "pinned signers"):
                    tagged_release(root, "0.3.3")
                signers = Path(keys) / "allowed"
                signers.write_text("fixture " + key.with_suffix(".pub").read_text())
                with patch("verify_publication.RELEASE_SIGNERS", signers):
                    git("replace", first, head)
                    try:
                        commit, tagged = tagged_release(root, "0.3.3")
                    finally:
                        git("replace", "-d", first)
                    git("update-ref", "refs/tags/v0.3.6", "refs/tags/v0.3.3")
                    with self.assertRaisesRegex(ValueError, "tag name"):
                        verify_signature(root, "0.3.6", first)
            self.assertEqual(commit, first)
            self.assertEqual(linked_support_version(tagged), "0.3.2")
            pin = tagged["workspace"]["dependencies"]["qleisli"]
            pin["version"] = "=0.3.3"
            self.assertEqual(linked_support_version(tagged), "0.3.3")
            pin["version"] = "0.3.3"
            with self.assertRaisesRegex(RuntimeError, "exact registry support"):
                linked_support_version(tagged)
            for version, reason in (("0.3.1", "recorded publication"), ("0.3.4", "history"),
                                    ("0.3.5", "Tagged Cargo.toml"), ("0.3.3^", "canonical")):
                with self.subTest(version=version), self.assertRaisesRegex(ValueError, reason):
                    tagged_release(root, version)
            self.assertEqual(git("rev-parse", "HEAD"), head)
            self.assertEqual(git("status", "--porcelain"), "")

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
        for version, recorded in HISTORICAL_COMMITS.items():
            self.assertEqual(bind_tag(version, "", recorded, {})["registry"], "false")
            with self.assertRaisesRegex(ValueError, "recorded release commit"):
                bind_tag(version, "", commit, {})

    def test_historical_pin_with_a_newer_default(self):
        verify_latest("0.3.2", "0.3.1", "v0.3.3", pinned_only=True)
        verify_latest("0.3.2", "0.3.1", None, pinned_only=True)
        with self.assertRaisesRegex(ValueError, "mutually exclusive"):
            verify_latest("0.3.2", "0.3.1", "v0.3.3", True, pinned_only=True)
        for latest in ("v0.3.3", None):
            with self.assertRaises(ValueError):
                verify_latest("0.3.2", "0.3.1", latest)

    def test_before_promotion_requires_the_retained_default(self):
        verify_latest("0.3.3", "0.3.2", "v0.3.2", True)
        verify_latest("0.3.4", "0.3.3", "v0.3.3", True)
        verify_latest("0.3.5", "0.3.4", "v0.3.4", True)
        for fields in (("0.3.3", "0.3.2", "v0.3.3"), ("0.3.3", "0.3.2", "v0.3.1"),
                       ("0.3.3", "", "v0.3.2"), ("0.3.3-beta", "0.3.2", "v0.3.2"),
                       ("0.3.4", "0.3.3", "v0.3.4"), ("0.3.4", "0.3.2", "v0.3.2"),
                       ("0.3.4", "0.3.3", "v0.3.2"), ("0.3.4-beta", "0.3.3", "v0.3.3"),
                       ("0.3.5", "0.3.4", "v0.3.5"), ("0.3.5", "0.3.3", "v0.3.3"),
                       ("0.3.5", "0.3.4", "v0.3.3"), ("0.3.5-beta", "0.3.4", "v0.3.4"),
                       ("0.3.6", "0.3.5", "v0.3.5")):
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                verify_latest(*fields, before_promotion=True)
        verify_latest("0.3.3", "0.3.2", "v0.3.3")
        verify_latest("0.3.3-beta", "", "v0.3.2")
        for version, latest in (("0.3.3", "v0.3.2"), ("0.3.3-beta", "v0.3.3-beta")):
            with self.assertRaises(ValueError):
                verify_latest(version, "", latest)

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
