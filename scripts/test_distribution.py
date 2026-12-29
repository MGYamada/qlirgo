#!/usr/bin/env python3
"""Distribution integrity checks using generated executable headers and temporary files."""

import hashlib
import io
from pathlib import Path
import struct
import tarfile
import tempfile
import unittest
from unittest.mock import call, patch

from distribution import (TARGETS, archive_files, binary_platform, build, bundle_name,
                          collect, main, verify_archive, verify_published_assets)
from release_version import RegistryVersions, is_prerelease
from verify_release import DEFAULT_VERSIONS, PRODUCT_VERSION, TOOLS


def executable(target, *, interpreter=False, dynamic=False, dependency=None, dependency_command=0xC, minimum=11):
    if target.endswith("linux-musl"):
        content = bytearray(256)
        content[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<H", content, 18, 62 if target.startswith("x86_64") else 183)
        struct.pack_into("<Q", content, 32, 64)
        struct.pack_into("<HH", content, 54, 56, 1 if interpreter or dynamic else 0)
        if interpreter or dynamic:
            struct.pack_into("<I", content, 64, 3 if interpreter else 2)
        if dynamic:
            struct.pack_into("<Q", content, 72, 128)
            struct.pack_into("<Q", content, 96, 32)
            struct.pack_into("<q", content, 128, 1)
        return bytes(content)
    commands = struct.pack("<6I", 0x32, 24, 1, minimum << 16, 14 << 16, 0)
    if dependency:
        name = dependency.encode() + b"\0"
        size = (24 + len(name) + 7) // 8 * 8
        commands += struct.pack("<6I", dependency_command, size, 24, 0, 0, 0) + name.ljust(size - 24, b"\0")
    content = bytearray(32)
    struct.pack_into("<I", content, 0, 0xFEEDFACF)
    struct.pack_into("<I", content, 4, 0x01000007 if target.startswith("x86_64") else 0x0100000C)
    struct.pack_into("<II", content, 16, 2 if dependency else 1, len(commands))
    return bytes(content + commands).ljust(64, b"\0")


class DistributionTests(unittest.TestCase):
    def setUp(self):
        printer = patch("builtins.print")
        printer.start()
        self.addCleanup(printer.stop)
        self.temporary = tempfile.TemporaryDirectory(prefix="qlirgo-distribution-test-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.source = self.root / "source"
        self.source.mkdir()
        self.qleisli_source = self.root / "explicit-intended-qleisli"
        for name in ("LICENSE", "NOTICE", "install.sh"):
            (self.source / name).write_text(name + "\n")

    def bundle(self, target, directory=None):
        binaries = self.root / (target + "-bin")
        binaries.mkdir(exist_ok=True)
        for tool in TOOLS:
            (binaries / tool).write_bytes(executable(target))
        directory = directory or self.root / target
        with patch("distribution.verify") as verifier:
            build(self.source, binaries, target, directory, self.qleisli_source)
            verifier.assert_called_once_with(self.source, binaries, self.qleisli_source)
        return directory / (bundle_name(target) + ".tar.gz")

    def test_lazy_and_upward_macos_dependencies_follow_the_system_path_policy(self):
        for target in TARGETS[1:]:
            for kind in (0x20, 0x80000023):
                with self.subTest(target=target, kind=kind):
                    binary_platform(executable(target, dependency="/usr/lib/libSystem.B.dylib",
                                               dependency_command=kind), target)
                    with self.assertRaisesRegex(RuntimeError, "Non-system"):
                        binary_platform(executable(target, dependency="/opt/custom/libExample.dylib",
                                                   dependency_command=kind), target)

    def test_missing_explicit_dependency_source_refuses_before_archive_or_runtime(self):
        with patch("distribution.verify") as verifier, patch("distribution.archive_files") as archive:
            with self.assertRaisesRegex(RuntimeError, "explicit --qleisli-source-root"):
                build(self.source, self.root / "bins", TARGETS[0], self.root / "output")
            with self.assertRaisesRegex(RuntimeError, "explicit --qleisli-source-root"):
                verify_archive(self.source, self.root / "archive", TARGETS[0])
            verifier.assert_not_called()
            archive.assert_not_called()
        self.assertFalse((self.root / "output").exists())

    def test_build_and_verify_cli_forward_explicit_source_without_changing_collection(self):
        for command in ("build", "verify"):
            args = ["distribution.py", command, "--source-root=" + str(self.source),
                    "--target=" + TARGETS[0], "--qleisli-source-root=" + str(self.qleisli_source)]
            if command == "build":
                args += ["--bin-dir=" + str(self.root / "bins"), "--output-dir=" + str(self.root / "output")]
                with patch("sys.argv", args), patch("distribution.build") as operation:
                    main()
                    operation.assert_called_once_with(self.source.resolve(), (self.root / "bins").resolve(),
                                                      TARGETS[0], self.root / "output", self.qleisli_source.resolve())
            else:
                args += ["--archive=" + str(self.root / "archive")]
                with patch("sys.argv", args), patch("distribution.verify_archive") as operation:
                    main()
                    operation.assert_called_once_with(self.source.resolve(), self.root / "archive",
                                                      TARGETS[0], self.qleisli_source.resolve(), DEFAULT_VERSIONS)

    def test_published_archive_and_fixture_follow_the_requested_product_and_support(self):
        from unittest.mock import MagicMock
        versions = RegistryVersions("0.3.3", "0.3.2")
        inputs = self.root / "later"
        inputs.mkdir()
        for target in TARGETS:
            original = self.bundle(target)
            name = bundle_name(target, versions.qlirgo)
            with tarfile.open(original) as old, tarfile.open(inputs / (name + ".tar.gz"), "w:gz") as new:
                for item in old:
                    data = old.extractfile(item)
                    item.name = name + "/" + item.name.split("/", 1)[1]
                    new.addfile(item, data)
        args = ["--source-root", str(self.source), "--qlirgo-version", versions.qlirgo,
                "--support-version", versions.support]
        output = self.root / "collected"
        with patch("sys.argv", ["distribution.py", "collect", *args, "--artifact-dir", str(inputs),
                                "--output-dir", str(output)]):
            main()
        target = TARGETS[0]
        name = bundle_name(target, versions.qlirgo)
        path = output / (name + ".tar.gz")
        self.assertTrue(path.is_file())
        with self.assertRaisesRegex(RuntimeError, "unexpected archive path"):
            archive_files(self.source, path, target, "0.3.2")
        fixture = MagicMock()
        fixture.__enter__.return_value = fixture
        fixture.environment = {}
        fixture.prefix = self.root / "installed"
        link = fixture.prefix / "lib/qlirgo/current"
        link.parent.mkdir(parents=True)
        link.symlink_to("releases/" + name)
        fixture.marker = self.root / "never-started"
        fixture.run.return_value.returncode = 0
        command = ["distribution.py", "verify", *args, "--target", target, "--archive", str(path),
                   "--qleisli-source-root", str(self.qleisli_source)]
        with patch("sys.argv", command), patch("distribution.verify") as check, \
                patch("test_install.InstallerFixture", return_value=fixture) as installer:
            main()
        installer.assert_called_once_with(source_root=self.source.resolve())
        self.assertEqual([c.args[3] for c in check.call_args_list], [versions, versions])
        fixture.add_archive.assert_called_once_with(versions.qlirgo, target, path)
        self.assertEqual(fixture.environment["QLIRGO_TEST_LATEST_TAG"], "v0.3.3")
        self.assertEqual(fixture.run.call_args_list, [call("--version", "0.3.3"), call()])

    def test_archive_and_installed_runtime_checks_keep_the_same_explicit_source(self):
        # Transport mock only: no installer, native process or beta readiness.
        from unittest.mock import MagicMock
        archive = self.bundle(TARGETS[0])
        fixture = MagicMock()
        fixture.__enter__.return_value = fixture
        fixture.prefix = self.root / "fake-installed"
        link = fixture.prefix / "lib/qlirgo/current"
        link.parent.mkdir(parents=True)
        link.symlink_to("releases/" + bundle_name(TARGETS[0]))
        fixture.marker = self.root / "never-started"
        fixture.run.return_value.returncode = 0
        fixture.run.return_value.stderr = ""
        with patch("distribution.verify") as verifier, patch("test_install.InstallerFixture", return_value=fixture):
            verify_archive(self.source, archive, TARGETS[0], self.qleisli_source)
            pinned = call("--version", PRODUCT_VERSION)
            self.assertEqual(fixture.run.call_args_list, [pinned, pinned if is_prerelease(PRODUCT_VERSION) else call()])
            self.assertEqual(verifier.call_count, 2)
            for invocation in verifier.call_args_list:
                self.assertEqual(invocation.args[0], self.source)
                self.assertEqual(invocation.args[2], self.qleisli_source)
            self.assertEqual(verifier.call_args_list[1].args[1], fixture.prefix / "bin")

    def test_all_target_headers_and_cpu_rejection(self):
        for target in TARGETS:
            binary_platform(executable(target), target)
            wrong = target.replace("aarch64", "x86_64") if target.startswith("aarch64") else target.replace("x86_64", "aarch64")
            with self.assertRaises(RuntimeError):
                binary_platform(executable(target), wrong)
        for invalid in (b"", b"MZ" + bytes(80)):
            with self.assertRaises(RuntimeError):
                binary_platform(invalid, TARGETS[0])

    def test_linux_requires_no_interpreter_or_dynamic_libraries(self):
        for target in (target for target in TARGETS if target.endswith("linux-musl")):
            for option in ("interpreter", "dynamic"):
                with self.assertRaises(RuntimeError):
                    binary_platform(executable(target, **{option: True}), target)

    def test_macos_requires_11_and_only_system_libraries(self):
        for target in (target for target in TARGETS if target.endswith("apple-darwin")):
            binary_platform(executable(target, dependency="/usr/lib/libSystem.B.dylib"), target)
            for dependency in ("@rpath/development.dylib", "/opt/homebrew/lib/unavailable.dylib"):
                with self.assertRaises(RuntimeError):
                    binary_platform(executable(target, dependency=dependency), target)
            with self.assertRaises(RuntimeError):
                binary_platform(executable(target, minimum=14), target)

    def test_archive_is_reproducible_and_refuses_replacement(self):
        first = self.bundle(TARGETS[0], self.root / "first")
        second = self.bundle(TARGETS[0], self.root / "second")
        self.assertEqual(first.read_bytes(), second.read_bytes())
        files = archive_files(self.source, first, TARGETS[0])
        self.assertEqual(set(files), {"LICENSE", "NOTICE", *["bin/" + tool for tool in TOOLS]})
        with self.assertRaises(FileExistsError):
            self.bundle(TARGETS[0], self.root / "first")

    def test_published_archive_uses_selected_tag_documents(self):
        archive = self.bundle(TARGETS[0])
        tagged = {name: (self.source / name).read_bytes() for name in ("LICENSE", "NOTICE")}
        for name in tagged:
            (self.source / name).write_bytes(b"later controller")
            with self.assertRaisesRegex(RuntimeError, "Incorrect " + name):
                archive_files(self.source, archive, TARGETS[0], documents={**tagged, name: b"different"})
        files = archive_files(self.source, archive, TARGETS[0], documents=tagged)
        self.assertEqual({name: files[name] for name in tagged}, tagged)

    def test_archive_rejects_duplicate_path_symlink_permissions_and_wrong_license(self):
        original = self.bundle(TARGETS[0])
        with tarfile.open(original) as archive:
            original_entries = [(entry, archive.extractfile(entry).read()) for entry in archive]
        for mutation in ("duplicate", "symlink", "permissions", "license", "path", "missing"):
            path = self.root / (mutation + ".tar.gz")
            with tarfile.open(path, "w:gz", format=tarfile.USTAR_FORMAT) as archive:
                for index, (entry, content) in enumerate(original_entries):
                    entry = tarfile.TarInfo.frombuf(entry.tobuf(), "utf-8", "strict")
                    if index == 0:
                        if mutation == "symlink":
                            entry.type, entry.linkname, entry.size = tarfile.SYMTYPE, "/tmp/outside", 0
                        elif mutation == "permissions":
                            entry.mode = 0o777
                        elif mutation == "license":
                            content = b"wrong license"
                            entry.size = len(content)
                        elif mutation == "path":
                            entry.name = "../escape"
                        elif mutation == "missing":
                            continue
                    archive.addfile(entry, io.BytesIO(content))
                    if index == 0 and mutation == "duplicate":
                        archive.addfile(entry, io.BytesIO(content))
            with self.assertRaises(RuntimeError, msg=mutation):
                archive_files(self.source, path, TARGETS[0])

    def test_collect_requires_complete_unique_targets_and_hashes_installer(self):
        inputs = self.root / "inputs"
        for target in TARGETS:
            self.bundle(target, inputs / target)
        output = self.root / "output"
        collect(self.source, inputs, output)
        expected = {bundle_name(target) + ".tar.gz" for target in TARGETS} | {"install.sh", "SHA256SUMS"}
        self.assertEqual({path.name for path in output.iterdir()}, expected)
        sums = (output / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(len(sums), len(TARGETS) + 1)
        for line in sums:
            digest, name = line.split("  ")
            self.assertEqual(digest, hashlib.sha256((output / name).read_bytes()).hexdigest())
        duplicate = inputs / "duplicate"
        duplicate.mkdir()
        source = inputs / TARGETS[0] / (bundle_name(TARGETS[0]) + ".tar.gz")
        (duplicate / source.name).write_bytes(source.read_bytes())
        with self.assertRaises(RuntimeError):
            collect(self.source, inputs, self.root / "invalid")
        (duplicate / source.name).unlink()
        source.unlink()
        with self.assertRaises(RuntimeError):
            collect(self.source, inputs, self.root / "incomplete")

    def published(self):
        inputs = self.root / "inputs"
        for target in TARGETS:
            self.bundle(target, inputs / target)
        published = self.root / "published"
        collect(self.source, inputs, published)
        return published

    def test_published_inventory_accepts_exact_release(self):
        published = self.published()
        verify_published_assets(published)
        # All existing archive, platform, installer and checksum checks still apply.
        collected = self.root / "collected"
        collect(self.source, published, collected)
        self.assertEqual((published / "SHA256SUMS").read_bytes(),
                         (collected / "SHA256SUMS").read_bytes())

    def test_published_inventory_rejects_extra_asset_before_collection(self):
        published = self.published()
        (published / "unexpected-extra.tar.gz").write_bytes(b"unexpected")
        with self.assertRaisesRegex(RuntimeError, "unexpected-extra"):
            verify_published_assets(published)

    def test_published_inventory_rejects_every_missing_asset(self):
        published = self.published()
        for asset in published.iterdir():
            with self.subTest(asset=asset.name):
                content = asset.read_bytes()
                asset.unlink()
                with self.assertRaisesRegex(RuntimeError, "missing:"):
                    verify_published_assets(published)
                asset.write_bytes(content)

    def test_published_inventory_rejects_nested_duplicates(self):
        published = self.published()
        nested = published / "duplicate"
        nested.mkdir()
        name = bundle_name(TARGETS[0]) + ".tar.gz"
        (nested / name).write_bytes((published / name).read_bytes())
        with self.assertRaisesRegex(RuntimeError, "unexpected: duplicate"):
            verify_published_assets(published)

    def test_published_inventory_rejects_links_and_directories(self):
        published = self.published()
        asset = published / "install.sh"
        asset.unlink()
        asset.symlink_to(self.source / "install.sh")
        with self.assertRaisesRegex(RuntimeError, "regular files"):
            verify_published_assets(published)
        asset.unlink()
        asset.mkdir()
        with self.assertRaisesRegex(RuntimeError, "regular files"):
            verify_published_assets(published)

    def test_published_inventory_uses_the_requested_tag_version(self):
        published = self.published()
        previous = PRODUCT_VERSION
        for version in ("0.1.5", "0.1.5-alpha", "0.1.5-beta", "0.1.5-beta.1"):
            for target in TARGETS:
                (published / (bundle_name(target, previous) + ".tar.gz")).rename(
                    published / (bundle_name(target, version) + ".tar.gz"))
            verify_published_assets(published, version)
            with self.assertRaises(RuntimeError):
                verify_published_assets(published)
            previous = version
        for invalid in ("v0.1.5", "../0.1.5", "0.01.5", "0.1.5\n",
                        "0.1.5-beta.0", "0.1.5-beta.01", "0.1.5-beta.1/escape"):
            with self.subTest(version=invalid), self.assertRaisesRegex(RuntimeError, "canonical"):
                verify_published_assets(published, invalid)


if __name__ == "__main__":
    unittest.main()
