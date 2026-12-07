#!/usr/bin/env python3
"""Host-only checks of explicit metadata association; no Cargo/native execution."""

import copy
import hashlib
import json
from pathlib import Path
import tarfile
import tempfile
import shutil
import tomllib
import unittest
from unittest.mock import patch

from qleisli_dependency import (complete_qleisli_vendor, dependency_root, main, package_files,
                                same_packaged_source, support_registry_receipt, verify_lean_sources)


class DependencyAssociationTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.manifest = self.root / "Cargo.toml"
        self.manifest.write_text('[package]\nname="qlirgo"\nversion="0.1.9"\n[dependencies]\nqleisli="=0.3.1"\n')
        self.source = self.root / "registry/qleisli-0.3.1"
        files = {"Cargo.toml": '[package]\nname="qleisli"\nversion="0.3.1"\n',
                 "lean-kernel/lean-toolchain": "leanprover/lean4:v4.35.0\n",
                 "lean-kernel/lakefile.toml": 'name="qleisli_kernel"\nversion="0.3.1"\n',
                 "lean-kernel/lake-manifest.json": '{"packages":[]}',
                 "stdlib/Qlirgo.toml": "not interpreted here", "src/frontend/source.rs": "source",
                 "lean-kernel/Main.lean": "source", "lean-kernel/Audit.lean": "source",
                 "scripts/package_lean_kernel.py": "not executed", "scripts/check_lean_kernel.py": "not executed",
                 "scripts/native_packet.py": "not executed", "tests/fixtures/verification_v022/finite/t.v2.qirf": "fixture",
                 "LICENSE": "license", "NOTICE": "notice"}
        for label, content in files.items():
            path = self.source / label
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        self.mathlib = {
            "name": "mathlib", "type": "git", "inherited": False, "inputRev": "v4.35.0",
            "rev": "56a005855ea17e0b0958f73ec801ae140b0a1679",
            "url": "https://github.com/leanprover-community/mathlib4",
        }
        for name in ("lean", "qptl"):
            workspace = self.source / name
            workspace.mkdir()
            (workspace / "lean-toolchain").write_text("leanprover/lean4:v4.35.0\n")
            (workspace / "lakefile.toml").write_text(
                '[[require]]\nname = "mathlib"\nscope = "leanprover-community"\nrev = "v4.35.0"\n')
            (workspace / "lake-manifest.json").write_text(json.dumps({"packages": [self.mathlib]}))
        self.metadata = {"version": 1, "packages": [
            {"id": "root", "name": "qlirgo", "manifest_path": str(self.manifest)},
            {"id": "dependency", "name": "qleisli", "version": "0.3.1",
             "source": "registry+https://github.com/rust-lang/crates.io-index", "manifest_path": str(self.source / "Cargo.toml")}],
            "resolve": {"root": "root", "nodes": [{"id": "root", "deps": [{"name": "qleisli", "pkg": "dependency"}]}]}}

    def test_explicit_root_and_direct_package_are_bound_without_a_resolver(self):
        self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)
        self.assertEqual(dependency_root(self.metadata, self.manifest, self.source), self.source)
        self.manifest.write_text(self.manifest.read_text().replace('qleisli="=0.3.1"', '[dependencies.qleisli]\nversion="=0.3.1"'))
        self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)

    def test_actual_qlirgo_root_workspace_declaration_is_bound(self):
        # Exercise the real source manifest shape, not a normalized package copy.
        source_manifest = Path(__file__).resolve().parent.parent / "Cargo.toml"
        manifest = tomllib.loads(source_manifest.read_text(encoding="utf-8"))
        self.assertEqual(manifest["dependencies"]["qleisli"], {"workspace": True})
        self.assertEqual(manifest["workspace"]["dependencies"]["qleisli"], "=0.3.1")
        self.manifest.write_bytes(source_manifest.read_bytes())
        self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)
        self.manifest.write_text('[dependencies]\nqleisli={workspace=true}\n'
                                 '[workspace.dependencies.qleisli]\nversion="=0.3.1"\n')
        self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)

    def test_workspace_inheritance_never_searches_ancestors_or_repairs_malformed_pins(self):
        invalid = [
            '[dependencies]\nqleisli={workspace=true}\n',
            '[dependencies]\nqleisli={workspace=false}\n[workspace.dependencies]\nqleisli="=0.3.1"\n',
            '[dependencies]\nqleisli={workspace=1}\n[workspace.dependencies]\nqleisli="=0.3.1"\n',
            '[dependencies]\nqleisli={workspace=true,version="=0.3.1"}\n[workspace.dependencies]\nqleisli="=0.3.1"\n',
            '[dependencies]\nqleisli={workspace=true,path="../other"}\n[workspace.dependencies]\nqleisli="=0.3.1"\n',
            '[dependencies]\nqleisli={workspace=true}\n[workspace.dependencies]\nqleisli={workspace=true}\n',
            '[dependencies]\nqleisli={workspace=true}\n[workspace.dependencies]\nqleisli="=0.2.1"\n',
            '[dependencies]\nqleisli={workspace=true}\n[workspace.dependencies]\nqleisli={version="=0.3.1",path="../other"}\n',
        ]
        # A valid enclosing workspace must not fill the explicitly missing same-manifest pin.
        enclosing = self.root / "enclosing"
        enclosing.mkdir()
        (enclosing / "Cargo.toml").write_text('[workspace.dependencies]\nqleisli="=0.3.1"\n')
        nested = enclosing / "nested"
        nested.mkdir()
        missing = nested / "Cargo.toml"
        missing.write_text(invalid[0])
        with self.assertRaisesRegex(RuntimeError, "exact intended"):
            dependency_root(self.metadata, missing)
        for declaration in invalid:
            with self.subTest(declaration=declaration):
                self.manifest.write_text(declaration)
                with self.assertRaises(RuntimeError):
                    dependency_root(self.metadata, self.manifest)

    def test_old_mixed_local_git_and_wrong_root_records_refuse(self):
        changes = []
        for field, value in [("version", "0.2.1"), ("source", None), ("source", "git+https://example.invalid/repo")]:
            value_metadata = copy.deepcopy(self.metadata)
            value_metadata["packages"][1][field] = value
            changes.append(value_metadata)
        value_metadata = copy.deepcopy(self.metadata)
        value_metadata["packages"].append(copy.deepcopy(value_metadata["packages"][1]))
        changes.append(value_metadata)
        value_metadata = copy.deepcopy(self.metadata)
        value_metadata["resolve"]["root"] = "other"
        changes.append(value_metadata)
        value_metadata = copy.deepcopy(self.metadata)
        value_metadata["resolve"]["nodes"][0]["deps"][0]["pkg"] = "other"
        changes.append(value_metadata)
        for changed in changes:
            with self.subTest(changed=changed), self.assertRaises(RuntimeError):
                dependency_root(changed, self.manifest)

    def test_no_local_dependency_declaration_or_missing_link_is_filled_in(self):
        self.manifest.write_text('[dependencies.qleisli]\nversion="=0.3.1"\npath="../other"\n')
        with self.assertRaisesRegex(RuntimeError, "Unsupported"):
            dependency_root(self.metadata, self.manifest)
        self.manifest.write_text('[dependencies]\nqleisli="=0.3.1"\n')
        changed = copy.deepcopy(self.metadata)
        changed["resolve"]["nodes"][0]["deps"] = []
        with self.assertRaisesRegex(RuntimeError, "Missing or duplicate"):
            dependency_root(changed, self.manifest)

    def test_same_version_other_actual_source_and_kernel_source_are_not_inferred(self):
        other = self.root / "other"
        other.mkdir()
        with self.assertRaisesRegex(RuntimeError, "native-provisioning"):
            dependency_root(self.metadata, self.manifest, other)
        path = self.source / "Cargo.toml"
        path.write_text(path.read_text().replace('name="qleisli"', 'name="different"'))
        with self.assertRaisesRegex(RuntimeError, "Actual dependency identity"):
            dependency_root(self.metadata, self.manifest)

    def test_missing_or_mathlib_dependent_native_sources_refuse(self):
        path = self.source / "scripts/package_lean_kernel.py"
        path.unlink()
        with self.assertRaisesRegex(RuntimeError, "lacks native"):
            dependency_root(self.metadata, self.manifest)
        path.write_text("not executed")
        path = self.source / "lean-kernel/lake-manifest.json"
        path.write_text('{"packages":[{"name":"Mathlib"}]}')
        with self.assertRaisesRegex(RuntimeError, "Mathlib-free"):
            dependency_root(self.metadata, self.manifest)
        path.write_text('{"packages":[]}')
        (self.source / "lean-kernel/lean-toolchain").write_text("leanprover/lean4:v4.29.0")
        with self.assertRaisesRegex(RuntimeError, "Mathlib-free"):
            dependency_root(self.metadata, self.manifest)

    def test_aligned_releases_require_fixed_lean_and_mathlib_in_both_proof_workspaces(self):
        lean = "leanprover/lean4:v4.35.0\n"
        native = self.source / "lean-kernel/lakefile.toml"
        native_config = native.read_text()
        qptl_toolchain = self.source / "qptl/lean-toolchain"
        lock = self.source / "lean/lake-manifest.json"
        for version in ("0.3.1", "0.3.2"):
            with self.subTest(version=version):
                native.write_text(native_config.replace("0.3.1", version))
                verify_lean_sources(self.source, version)
                qptl_toolchain.write_text("leanprover/lean4:v4.30.0\n")
                with self.assertRaisesRegex(RuntimeError, "qptl must pin"):
                    verify_lean_sources(self.source, version)
                qptl_toolchain.write_text(lean)
                lock.write_text(json.dumps({"packages": [{**self.mathlib, "rev": "a" * 40}]}))
                with self.assertRaisesRegex(RuntimeError, "lean must declare and lock Mathlib"):
                    verify_lean_sources(self.source, version)
                lock.write_text(json.dumps({"packages": [self.mathlib]}))

    def paired_source(self):
        reference = self.root / "explicit-registry-source"
        shutil.copytree(self.source, reference)
        other_manifest = self.root / "bundle/Cargo.toml"
        other_manifest.parent.mkdir()
        other_manifest.write_bytes(self.manifest.read_bytes())
        checksum = "a" * 64
        lock = ('version=4\n[[package]]\nname="qleisli"\nversion="0.3.1"\n'
                'source="registry+https://github.com/rust-lang/crates.io-index"\nchecksum="' + checksum + '"\n')
        (self.manifest.parent / "Cargo.lock").write_text(lock)
        (other_manifest.parent / "Cargo.lock").write_text(lock)
        self.checksums = {label: row["sha256"] for label, row in package_files(self.source).items()}
        (self.source / ".cargo-checksum.json").write_text(json.dumps({"package": checksum, "files": self.checksums}))
        return reference, other_manifest

    def test_complete_vendor_includes_omitted_git_metadata_before_snapshot(self):
        reference, other_manifest = self.paired_source()
        index = self.source / ".cargo-checksum.json"
        record = json.loads(index.read_bytes())
        record["$comment"] = "Cargo informational metadata"
        index.write_text(json.dumps(record))
        (reference / ".github/workflows").mkdir(parents=True)
        (reference / ".github/workflows/ci.yml").write_text("name: build")
        (reference / ".cargo_vcs_info.json").write_text('{"git": {}}')
        (reference / "Cargo.toml.orig").write_bytes(self.manifest.read_bytes())
        (reference / ".gitattributes").write_bytes(b"*.qli text\n")
        (reference / "stdlib/.gitignore").write_bytes(b"target/\n")
        complete_qleisli_vendor(self.source, reference, self.manifest)
        self.assertEqual(same_packaged_source(self.source, reference, self.manifest, other_manifest), self.source)
        (reference / "missing.lean").write_text("unlisted source")
        with self.assertRaisesRegex(RuntimeError, "unexpected registry file"):
            complete_qleisli_vendor(self.source, reference, self.manifest)

    def test_complete_vendor_and_registry_payloads_bind_bytes_modes_and_both_locks(self):
        reference, other_manifest = self.paired_source()
        (reference / ".cargo-ok").write_text('{"v":1}')
        self.assertEqual(same_packaged_source(self.source, reference, self.manifest, other_manifest), self.source)
        path = reference / "LICENSE"
        path.write_text("changed")
        with self.assertRaisesRegex(RuntimeError, "bytes/modes differ"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)
        path.write_bytes((self.source / "LICENSE").read_bytes())
        path.chmod(path.stat().st_mode | 0o111)
        with self.assertRaisesRegex(RuntimeError, "bytes/modes differ"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)

    def test_extra_missing_symlink_or_forged_vendor_payload_does_not_get_identity_credit(self):
        reference, other_manifest = self.paired_source()
        extra = self.source / "extra.lean"
        extra.write_text("extra")
        with self.assertRaisesRegex(RuntimeError, "all actual package"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)
        extra.unlink()
        license_bytes = (self.source / "LICENSE").read_bytes()
        (self.source / "LICENSE").unlink()
        with self.assertRaisesRegex(RuntimeError, "all actual package"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)
        (self.source / "LICENSE").symlink_to(reference / "LICENSE")
        with self.assertRaisesRegex(RuntimeError, "links/special"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)
        (self.source / "LICENSE").unlink()
        (self.source / "LICENSE").write_bytes(license_bytes)
        index = self.source / ".cargo-checksum.json"
        value = json.loads(index.read_bytes())
        value["files"]["LICENSE"] = "0" * 64
        index.write_text(json.dumps(value))
        with self.assertRaisesRegex(RuntimeError, "all actual package"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)

    def test_same_version_different_locked_archive_or_local_graph_refuses(self):
        reference, other_manifest = self.paired_source()
        lock = other_manifest.parent / "Cargo.lock"
        original = lock.read_text()
        lock.write_text(original.replace("a" * 64, "b" * 64))
        with self.assertRaisesRegex(RuntimeError, "checksums differ"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)
        lock.write_text(original.replace('source="registry+https://github.com/rust-lang/crates.io-index"\n', ""))
        with self.assertRaisesRegex(RuntimeError, "exact registry"):
            same_packaged_source(self.source, reference, self.manifest, other_manifest)

    def test_data_cli_requires_the_explicit_comparison_pair_and_forwards_it(self):
        reference, other_manifest = self.paired_source()
        path = self.root / "metadata.json"
        path.write_text(json.dumps(self.metadata))
        base = ["qleisli_dependency.py", "--metadata=" + str(path), "--manifest-path=" + str(self.manifest)]
        with patch("sys.argv", [*base, "--same-package-source-root=" + str(reference)]), \
             self.assertRaisesRegex(RuntimeError, "both explicit"):
            main()
        with patch("sys.argv", [*base, "--same-package-source-root=" + str(reference),
                                "--same-package-manifest-path=" + str(other_manifest)]), \
             patch("builtins.print") as printed:
            main()
            printed.assert_called_once_with(self.source)

    def test_data_cli_uses_only_the_supplied_metadata_and_manifest(self):
        path = self.root / "metadata.json"
        path.write_text(json.dumps(self.metadata))
        with patch("sys.argv", ["qleisli_dependency.py", "--metadata=" + str(path),
                                "--manifest-path=" + str(self.manifest), "--require-source-root=" + str(self.source)]), \
             patch("builtins.print") as printed:
            main()
            printed.assert_called_once_with(self.source)


class SupportRegistryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name).resolve()
        self.manifest = root / "Cargo.toml"
        self.manifest.write_text('[package]\nname="qlirgo"\nversion="0.3.2"\n[dependencies]\n'
                                 'qleisli={package="qleisli-tooling",version="=0.3.2"}\n')
        self.manifest.with_name("Cargo.toml.orig").write_bytes(self.manifest.read_bytes())
        self.lock = self.manifest.with_name("Cargo.lock")
        self.home = root / "cargo-home"
        self.source = self.home / "registry/src/index.crates.io-fixture/qleisli-tooling-0.3.2"
        self.source.mkdir(parents=True)
        (self.source / "Cargo.toml").write_text('[package]\nname="qleisli-tooling"\nversion="0.3.2"\n')
        (self.source / "NOTICE").write_text("Synthetic support archive")
        self.archive = self.home / "registry/cache/index.crates.io-fixture/qleisli-tooling-0.3.2.crate"
        self.archive.parent.mkdir(parents=True)
        with tarfile.open(self.archive, "w:gz") as archive:
            archive.add(self.source, arcname=self.source.name)
        self.checksum = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        registry = "registry+https://github.com/rust-lang/crates.io-index"
        self.lock.write_text('version=4\n[[package]]\nname="qleisli-tooling"\nversion="0.3.2"\n'
                             f'source="{registry}"\nchecksum="{self.checksum}"\n')
        self.metadata = {
            "version": 1,
            "packages": [
                {"id": "qlirgo", "name": "qlirgo", "version": "0.3.2", "manifest_path": str(self.manifest)},
                {"id": "support", "name": "qleisli-tooling", "version": "0.3.2", "source": registry,
                 "manifest_path": str(self.source / "Cargo.toml"),
                 "targets": [{"name": "qleisli_tooling", "kind": ["lib"]}]},
            ],
            "resolve": {"root": "qlirgo", "nodes": [{"id": "qlirgo", "deps": [{"name": "qleisli", "pkg": "support"}]}]},
        }

    def receipt(self):
        return support_registry_receipt(self.metadata, self.manifest, self.home, self.checksum)

    def test_support_registry_binds_the_alias_lock_archive_and_extracted_bytes(self):
        result = self.receipt()
        self.assertEqual(result["archive_sha256"], self.checksum)
        self.assertEqual(result["files"], package_files(self.source))
        (self.source / "NOTICE").write_text("Same path, different content")
        with self.assertRaisesRegex(RuntimeError, "Resolved support source differs"):
            self.receipt()

    def test_support_registry_cli_reports_the_qualified_dependency_inputs(self):
        metadata = self.manifest.with_name("metadata.json")
        metadata.write_text(json.dumps(self.metadata))
        args = ["qleisli_dependency.py", "--metadata", str(metadata), "--manifest-path", str(self.manifest),
                "--cargo-home", str(self.home), "--support-sha256", self.checksum]
        with patch("sys.argv", args), patch("builtins.print") as printed:
            main()
        self.assertEqual(json.loads(printed.call_args.args[0]), self.receipt())

    def test_support_registry_rejects_an_unapproved_cache_checksum(self):
        self.archive.write_bytes(b"unrelated cached archive")
        with self.assertRaisesRegex(RuntimeError, "Cached support crate checksum differs"):
            self.receipt()
        self.lock.write_text(self.lock.read_text().replace(self.checksum, "f" * 64))
        with self.assertRaisesRegex(RuntimeError, "Support lock checksum differs"):
            self.receipt()

    def test_support_registry_refuses_overrides_and_mixed_dependencies(self):
        original = self.manifest.read_text()
        self.manifest.write_text(original + '\n[patch.crates-io]\nqleisli-tooling={path="../source"}\n')
        with self.assertRaisesRegex(RuntimeError, "forbids Cargo overrides"):
            self.receipt()
        self.manifest.write_text(original)
        self.metadata["packages"].append({**self.metadata["packages"][1], "id": "old", "name": "qleisli"})
        with self.assertRaisesRegex(RuntimeError, "Mixed or unbound"):
            self.receipt()
        self.metadata["packages"].pop()
        (self.home / "config.toml").write_text("[source.crates-io]\nreplace-with='vendor'\n")
        with self.assertRaisesRegex(RuntimeError, "clean Cargo home"):
            self.receipt()


if __name__ == "__main__":
    unittest.main()
