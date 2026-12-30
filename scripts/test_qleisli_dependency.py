#!/usr/bin/env python3
"""Host-only checks of explicit metadata association; no Cargo/native execution."""

import copy
import hashlib
import json
import os
from pathlib import Path
import tarfile
import tempfile
import shutil
import tomllib
import unittest
from unittest.mock import patch

from qleisli_dependency import (check_product_pin, complete_qleisli_vendor, dependency_root, main, package_files,
                                same_packaged_source, support_registry_receipt, verify_lean_sources)
from registry_handoff import RECEIPT, check_handoff, check_tracking, main as handoff_main, retain_handoff
from release_version import RegistryVersions
from verify_published_registry import REGISTRY, TARGETS, TOOLS, installed_tools, main as registry_main, sha256, verify

QLIRGO_CRATE = "qlirgo-0.3.5.crate"
SUPPORT_CRATE = "qleisli-tooling-0.3.5.crate"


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
        check_product_pin(manifest)
        self.manifest.write_bytes(source_manifest.read_bytes())
        if manifest["package"]["version"] == "0.3.1":
            self.assertEqual(manifest["workspace"]["dependencies"]["qleisli"], "=0.3.1")
            self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)
        else:
            self.assertEqual(manifest["workspace"]["dependencies"]["qleisli"],
                             {"package": "qleisli-tooling", "version": "=0.3.5"})
            with self.assertRaisesRegex(RuntimeError, "Expected the matching normalized qlirgo release root"):
                dependency_root(self.metadata, self.manifest)
        self.manifest.write_text('[dependencies]\nqleisli={workspace=true}\n'
                                 '[workspace.dependencies.qleisli]\nversion="=0.3.1"\n')
        self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)

    def test_source_pair_rejects_compiler_substitution_and_overrides(self):
        support = {"package": "qleisli-tooling", "version": "=0.3.2"}
        candidate = dict(support, version="=0.3.3")
        previous = dict(support, version="=0.3.4")
        for version, expected, wrong in (("0.3.1", "=0.3.1", support), ("0.3.2", support, "=0.3.1"),
                                         ("0.3.3", candidate, support),
                                         ("0.3.4", previous, candidate),
                                         ("0.3.5", dict(support, version="=0.3.5"), previous)):
            for name in ("qlirgo", "qlilint-engine"):
                deps = {"qleisli": expected}
                data = {"package": {"name": name, "version": version}, "dependencies": deps}
                if name == "qlirgo":
                    data.update(dependencies={"qleisli": {"workspace": True}}, workspace={"dependencies": deps})
                check_product_pin(data)
                with self.assertRaises(RuntimeError):
                    check_product_pin(dict(data, patch={}))
                exact = expected if isinstance(expected, dict) else support
                for pin in (wrong, exact["version"], dict(exact, path="../local"),
                            dict(exact, version=exact["version"].removeprefix("="))):
                    deps["qleisli"] = pin
                    with self.subTest(name=name, version=version, pin=pin), self.assertRaises(RuntimeError):
                        check_product_pin(data)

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
        for version in ("0.3.1", "0.3.2", "0.3.3", "0.3.4", "0.3.5", "0.3.6"):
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
        self.prepare_registry("0.3.5", "0.3.5")

    def prepare_registry(self, product, support):
        self.versions = RegistryVersions(product, support)
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name).resolve()
        self.manifest = root / "Cargo.toml"
        self.manifest.write_text(f'[package]\nname="qlirgo"\nversion="{product}"\n[dependencies]\n'
                                 f'qleisli={{package="qleisli-tooling",version="={support}"}}\n')
        self.manifest.with_name("Cargo.toml.orig").write_bytes(self.manifest.read_bytes())
        self.lock = self.manifest.with_name("Cargo.lock")
        self.home = root / "cargo-home"
        self.source = self.home / f"registry/src/index.crates.io-fixture/qleisli-tooling-{support}"
        self.source.mkdir(parents=True)
        (self.source / "Cargo.toml").write_text(f'[package]\nname="qleisli-tooling"\nversion="{support}"\n')
        (self.source / "NOTICE").write_text("Synthetic support archive")
        self.archive = self.home / f"registry/cache/index.crates.io-fixture/qleisli-tooling-{support}.crate"
        self.archive.parent.mkdir(parents=True)
        with tarfile.open(self.archive, "w:gz") as archive:
            archive.add(self.source, arcname=self.source.name)
        self.checksum = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        registry = "registry+https://github.com/rust-lang/crates.io-index"
        self.lock.write_text(f'version=4\n[[package]]\nname="qlirgo"\nversion="{product}"\n'
                             f'[[package]]\nname="qleisli-tooling"\nversion="{support}"\n'
                             f'source="{registry}"\nchecksum="{self.checksum}"\n')
        self.metadata = {
            "version": 1,
            "packages": [
                {"id": "qlirgo", "name": "qlirgo", "version": product, "manifest_path": str(self.manifest)},
                {"id": "support", "name": "qleisli-tooling", "version": support, "source": registry,
                 "manifest_path": str(self.source / "Cargo.toml"),
                 "targets": [{"name": "qleisli_tooling", "kind": ["lib"]}]},
            ],
            "resolve": {"root": "qlirgo", "nodes": [{"id": "qlirgo", "deps": [{"name": "qleisli", "pkg": "support"}]}]},
        }

    def receipt(self):
        return support_registry_receipt(self.metadata, self.manifest, self.home, self.checksum)

    def test_developer_support_checks_the_published_archive_for_every_caller(self):
        with self.assertRaisesRegex(RuntimeError, "Unapproved support archive"):
            dependency_root(self.metadata, self.manifest)
        with patch("qleisli_dependency.SUPPORT_SHA256", self.checksum):
            for name in ("qlirgo", "qlidoc-engine", "qlifmt-engine", "qlilint-engine"):
                for path in (self.manifest, self.lock):
                    path.write_text(path.read_text().replace('name="qlirgo"', f'name="{name}"'))
                self.metadata["packages"][0]["name"] = name
                self.assertEqual(dependency_root(self.metadata, self.manifest), self.source)
                for path in (self.manifest, self.lock):
                    path.write_text(path.read_text().replace(f'name="{name}"', 'name="qlirgo"'))
            self.metadata["packages"][0]["name"] = "qlirgo"
            with self.assertRaisesRegex(RuntimeError, "Dependency source differs"):
                dependency_root(self.metadata, self.manifest, self.home)
            (self.source / "NOTICE").write_text("changed")
            with self.assertRaisesRegex(RuntimeError, "Resolved support source differs"):
                dependency_root(self.metadata, self.manifest)

    def test_native_release_pins_the_tagged_product_and_support_independently(self):
        for product, support in (("0.3.3", "0.3.2"), ("0.3.4-beta.2", "0.3.3")):
            self.prepare_registry(product, support)
            self.manifest.write_text(f'[package]\nname="qlirgo"\nversion="{product}"\n'
                                     '[dependencies]\nqleisli={workspace=true}\n[workspace.dependencies]\n'
                                     f'qleisli={{package="qleisli-tooling",version="={support}"}}\n')
            metadata = self.manifest.with_name("metadata.json")
            metadata.write_text(json.dumps(self.metadata))
            args = ["qleisli_dependency.py", "--metadata", str(metadata), "--manifest-path", str(self.manifest),
                    "--qlirgo-version", product, "--support-version", support, "--support-sha256", self.checksum]
            with self.subTest(product=product, support=support), patch("sys.argv", args), patch("builtins.print") as out:
                main()
                out.assert_called_once_with(self.source)
            for option, wrong in (("--qlirgo-version", "0.9.9"), ("--support-version", "0.9.9"),
                                  ("--support-sha256", "f" * 64)):
                changed = args.copy()
                changed[changed.index(option) + 1] = wrong
                with self.subTest(option=option), patch("sys.argv", changed), self.assertRaises(RuntimeError):
                    main()
            with self.assertRaisesRegex(RuntimeError, "approved support archive checksum"):
                dependency_root(self.metadata, self.manifest, versions=self.versions)
            with self.assertRaisesRegex(RuntimeError, "requires both reviewed versions"):
                dependency_root(self.metadata, self.manifest, support_sha256=self.checksum)

    def test_support_registry_binds_the_alias_lock_archive_and_extracted_bytes(self):
        result = self.receipt()
        self.assertEqual(result["archive_sha256"], self.checksum)
        self.assertEqual(result["archive_size"], self.archive.stat().st_size)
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

    def test_registry_receipt_checks_the_entire_lock_including_other_platforms(self):
        original = self.lock.read_text()
        for name, source, error in [
            ("local", None, "from crates.io"),
            ("other", "git+https://example.invalid/other", "from crates.io"),
            ("other", "registry+https://example.invalid/index", "from crates.io"),
            ("gmp-mpfr-sys", REGISTRY, "GMP-free"),
            ("mpfr_sys", REGISTRY, "GMP-free"),
        ]:
            with self.subTest(name=name, source=source):
                dependency = f'[[package]]\nname="{name}"\nversion="1.0.0"\n'
                if source is not None:
                    dependency += f'source="{source}"\n'
                self.lock.write_text(original + dependency)
                with self.assertRaisesRegex(RuntimeError, error):
                    self.receipt()
        self.lock.write_text(original.replace('name="qlirgo"', 'name="wrong-root"'))
        with self.assertRaisesRegex(RuntimeError, "from crates.io"):
            self.receipt()

    def test_registry_receipt_checks_resolved_sources_and_permits_target_filtering(self):
        dependency = {"id": "other", "name": "other", "version": "1.0.0", "source": REGISTRY,
                      "manifest_path": str(self.source.parent / "other-1.0.0/Cargo.toml")}
        self.lock.write_text(self.lock.read_text() + '[[package]]\nname="other"\nversion="1.0.0"\n'
                             f'source="{REGISTRY}"\n')
        self.receipt()
        self.metadata["packages"].append(dependency)
        self.receipt()
        for change, error in [
            ({"source": None}, "from crates.io"),
            ({"source": "git+https://example.invalid/other"}, "from crates.io"),
            ({"name": "gmp-mpfr-sys"}, "GMP-free"),
            ({"version": "1.0.1"}, "differ from the normalized qlirgo lock"),
        ]:
            with self.subTest(change=change):
                self.metadata["packages"][-1] = {**dependency, **change}
                with self.assertRaisesRegex(RuntimeError, error):
                    self.receipt()

    def public_fixture(self, work):
        product = self.versions.qlirgo
        source = self.source.with_name(f"qlirgo-{product}")
        source.mkdir()
        for path in (self.manifest, self.manifest.with_name("Cargo.toml.orig"), self.lock):
            shutil.copyfile(path, source / path.name)
        commit = "a" * 40
        (source / ".cargo_vcs_info.json").write_text(json.dumps({"git": {"sha1": commit}, "path_in_vcs": ""}))
        crate = self.archive.with_name(f"qlirgo-{product}.crate")
        with tarfile.open(crate, "w:gz") as archive:
            archive.add(source, arcname=source.name)
        digest = hashlib.sha256(crate.read_bytes()).hexdigest()
        target = TARGETS[0]
        trace = []
        compiler = f"rustc 1.85.0\nrelease: 1.85.0\nhost: {target}\n"

        def command(args, *, env, cwd, text=False):
            self.assertEqual(cwd, work)
            self.assertEqual(Path(env["CARGO_HOME"]), work / "cargo")
            self.assertEqual(Path(env["HOME"]), work / "home")
            if args[0] == Path("/reviewed/rustc"):
                self.assertEqual(args[1:], ["-vV"])
                return compiler
            self.assertEqual(args[0], Path("/reviewed/cargo"))
            trace.append(args[1:])
            if args[1] == "info":
                self.assertEqual(args[2:], ["--registry", "crates-io", f"qlirgo@{product}"])
                shutil.copytree(self.home / "registry", work / "cargo/registry")
            if args[1] == "metadata":
                metadata = copy.deepcopy(self.metadata)
                for row in metadata["packages"]:
                    folder = source if row["name"] == "qlirgo" else self.source
                    row["manifest_path"] = str(work / "cargo" / folder.relative_to(self.home) / "Cargo.toml")
                return json.dumps(metadata).encode()
            if args[1] == "install":
                self.assertEqual(args[2:11], ["qlirgo", "--registry", "crates-io", "--version", f"={product}",
                                             "--locked", "--bins", "--target", target])
                self.assertEqual(args[11:], ["--root", work / "installed"])
                prefix = work / "installed"
                (prefix / "bin").mkdir(parents=True)
                (prefix / ".crates.toml").write_text(
                    f'[v1]\n"qlirgo {product} ({REGISTRY})" = {json.dumps(list(TOOLS))}\n')
                (prefix / ".crates2.json").write_text(json.dumps({
                    "installs": {f"qlirgo {product} ({REGISTRY})": {
                        "target": target, "bins": list(TOOLS), "rustc": compiler,
                        "profile": "release", "version_req": f"={product}",
                        "features": [], "all_features": False, "no_default_features": False,
                    }}
                }))
                for name in TOOLS:
                    (prefix / "bin" / name).write_bytes(name.encode())
            return b""

        return command, commit, digest, target, trace

    def verified_build(self):
        work = self.manifest.parent / "public-test"
        work.mkdir()
        command, commit, digest, target, trace = self.public_fixture(work)

        def version(path, args, environment, tool):
            self.assertEqual(args, ["--version"])
            self.assertEqual(path.parent, work / "installed/bin")
            return dict(command="version", result=dict(tool=dict(name=tool, version=self.versions.qlirgo,
                qleisli_version=self.versions.support, executable_sha256=sha256(path.read_bytes()))))

        with patch("verify_published_registry.cargo_toolchain",
                   return_value=(Path("/reviewed/cargo"), Path("/reviewed/rustc"))), \
                patch("verify_published_registry.subprocess.check_output", side_effect=command), \
                patch("verify_published_registry.platform.platform", return_value="test native host"), \
                patch("verify_published_registry.invoke", side_effect=version):
            receipt = verify(work, target, commit, digest, self.checksum, self.versions)
        self.assertEqual([call[0] for call in trace], ["info", "fetch", "metadata", "install"])
        self.assertEqual(receipt["qlirgo_version"], self.versions.qlirgo)
        self.assertEqual(receipt["support"]["package_version"], self.versions.support)
        self.assertEqual(receipt["registry"], REGISTRY)
        self.assertEqual(receipt["qlirgo_archive"]["sha256"], digest)
        self.assertEqual(receipt["support"]["archive_sha256"], self.checksum)
        self.assertEqual(receipt["installed"]["qlirgo"]["sha256"], sha256(b"qlirgo"))
        return work, receipt

    def test_public_registry_build_binds_both_approved_archives_before_installing(self):
        self.verified_build()

    def test_public_registry_handoff_survives_the_clean_installation_and_keeps_native_modes(self):
        self.check_registry_cli()

    def test_later_registry_releases_keep_the_product_and_support_versions_distinct(self):
        for product, support in (("0.3.2", "0.3.2"), ("0.3.3", "0.3.2"), ("0.3.4-beta.2", "0.3.3")):
            with self.subTest(product=product, support=support):
                self.prepare_registry(product, support)
                self.check_registry_cli()

    def test_registry_install_rejects_either_wrong_executable_version(self):
        self.prepare_registry("0.3.3", "0.3.2")
        work, receipt = self.verified_build()
        prefix = work / "installed"
        for field, wrong in (("version", "0.3.2"), ("qleisli_version", "0.3.3")):
            def wrong_identity(binary, args, environment, name):
                tool = dict(name=name, version="0.3.3", qleisli_version="0.3.2",
                            executable_sha256=sha256(binary.read_bytes()))
                tool[field] = wrong
                return dict(command="version", result=dict(tool=tool))

            with self.subTest(field=field), patch("verify_published_registry.invoke", side_effect=wrong_identity), \
                    self.assertRaisesRegex(RuntimeError, "linked Qleisli version"):
                installed_tools(prefix, receipt["target"], receipt["rustc"], {}, self.versions)

    def test_registry_pair_requires_canonical_versions_before_selecting_archives(self):
        for invalid in ("0.3", "0.3.*", "0.3.3/old", "0.3.3\n", "=0.3.3"):
            for product, support in ((invalid, "0.3.2"), ("0.3.3", invalid)):
                with self.subTest(product=product, support=support), self.assertRaises(ValueError):
                    RegistryVersions(product, support)

    def check_registry_cli(self):
        work, receipt = self.verified_build()
        output = work.parent / "registry.tar"
        versions = ["--qlirgo-version", self.versions.qlirgo, "--support-version", self.versions.support]
        args = ["verify_published_registry.py", "--target", receipt["target"],
                "--qlirgo-commit", receipt["qlirgo_commit"], "--qlirgo-sha256", receipt["qlirgo_archive"]["sha256"],
                "--support-sha256", self.checksum, "--retain-archive", str(output), *versions]

        def verified_install(directory, *inputs):
            self.assertEqual(inputs[-1], self.versions)
            shutil.copytree(work, directory, dirs_exist_ok=True)
            return receipt.copy()

        producer = {"GITHUB_ACTIONS": "true", "GITHUB_WORKFLOW_REF": "workflow@ref",
                    "GITHUB_WORKFLOW_SHA": "b" * 40, "GITHUB_RUN_ID": "7", "GITHUB_RUN_ATTEMPT": "2"}
        with patch.dict(os.environ, producer), patch("sys.argv", args), \
                patch("verify_published_registry.verify", side_effect=verified_install), patch("builtins.print") as emit:
            registry_main()
        record = json.loads(emit.call_args.args[0])
        identity = record.pop("handoff")
        self.assertEqual(identity["size"], output.stat().st_size)
        self.assertEqual(identity["sha256"], hashlib.sha256(output.read_bytes()).hexdigest())
        self.assertEqual(record["producer"]["attempt"], 2)
        check = ["registry_handoff.py", "--archive", str(output), "--sha256", identity["sha256"],
                 "--target", receipt["target"], *versions]
        with patch("sys.argv", check), patch("builtins.print") as emit, \
                patch("subprocess.Popen", side_effect=AssertionError("Offline validation started a process")):
            handoff_main()
        self.assertEqual(json.loads(emit.call_args.args[0]), record)
        with tarfile.open(output) as archive:
            crates = [f"qlirgo-{self.versions.qlirgo}.crate", f"qleisli-tooling-{self.versions.support}.crate"]
            expected = [RECEIPT, *crates] + ["bin/" + name for name in TOOLS]
            self.assertEqual(archive.getnames(), expected)
            for name in TOOLS:
                entry = archive.getmember("bin/" + name)
                self.assertEqual(entry.mode, 0o755)
                self.assertEqual(archive.extractfile(entry).read(), name.encode())
            for name in crates:
                self.assertEqual(archive.extractfile(name).read(), (self.archive.parent / name).read_bytes())
        for wrong in (RegistryVersions("0.9.9", self.versions.support), RegistryVersions(self.versions.qlirgo, "0.9.9")):
            with self.assertRaisesRegex(RuntimeError, "wrong build"):
                check_handoff(output, identity["sha256"], receipt["target"], wrong)
        with self.assertRaisesRegex(RuntimeError, "wrong build"):
            check_handoff(output, identity["sha256"], TARGETS[1])
        with self.assertRaisesRegex(RuntimeError, "SHA-256 differs"):
            check_handoff(output, "a" * 64, receipt["target"])

    def test_handoff_comparison_keeps_package_build_and_installation_distinct(self):
        work, receipt = self.verified_build()
        cache = (work / "cargo" / "registry" / "cache")
        cache, = cache.iterdir()
        binaries = work / "installed/bin"
        archives = [work.parent / (name + ".tar") for name in ("first", "second")]
        first = retain_handoff(archives[0], receipt, cache, binaries)
        tool = binaries / "qlirgo"
        changed = tool.read_bytes() + b"other build directory"
        tool.write_bytes(changed)
        receipt["installed"]["qlirgo"] = dict(sha256=sha256(changed), size=len(changed))
        second = retain_handoff(archives[1], receipt, cache, binaries)
        args = ["registry_handoff.py", "--target", receipt["target"], "--archive", str(archives[0]),
                "--sha256", first["sha256"], "--compare-with", str(archives[1]), "--compare-sha256", second["sha256"]]
        with patch("sys.argv", args), patch("builtins.print") as emit:
            handoff_main()
        result = json.loads(emit.call_args.args[0])
        self.assertTrue(all(result["packages"].values()))
        self.assertTrue(result["executables"]["qlidoc"]["identical"])
        self.assertFalse(result["executables"]["qlirgo"]["identical"])
        self.assertFalse(result["receipt_transfer"])
        self.assertEqual(result["installed_qualification"], "not_assessed")
        for bad in (args[:-2], args[:-1] + [first["sha256"]]):
            with patch("sys.argv", bad), patch("sys.stderr"), self.assertRaises(SystemExit):
                handoff_main()

    def test_actual_tracking_bytes_are_checked_before_and_after_transfer(self):
        work, receipt = self.verified_build()
        target, rustc = receipt["target"], receipt["rustc"]
        tracking = receipt["cargo_tracking"]
        prefix = work / "installed"
        self.assertEqual(set(tracking), {".crates.toml", ".crates2.json"})
        for name, text in tracking.items():
            self.assertEqual(text.encode(), (prefix / name).read_bytes())
            for changed in (text.replace(REGISTRY, "path+file:///untrusted"),
                            text.replace("qlifmt", "other"), " " * 65537):
                with self.subTest(file=name), self.assertRaises(RuntimeError):
                    check_tracking({**tracking, name: changed}, self.versions, target, rustc)
        for selected, compiler in ((TARGETS[1], rustc), (target, "other")):
            with self.assertRaises(RuntimeError):
                check_tracking(tracking, self.versions, selected, compiler)
        cache = work / "cargo" / self.archive.parent.relative_to(self.home)
        path = prefix / ".crates.toml"
        path.write_text(tracking[path.name] + "\n")
        output = work.parent / "registry.tar"
        with self.assertRaisesRegex(RuntimeError, "tracking changed"):
            retain_handoff(output, receipt, cache, prefix / "bin")
        path.unlink()
        path.symlink_to(prefix / ".crates2.json")
        with self.assertRaisesRegex(RuntimeError, "tracking file"):
            retain_handoff(output, receipt, cache, prefix / "bin")
        self.assertFalse(output.exists())

    def test_public_registry_handoff_refuses_substitution_and_existing_destinations(self):
        work, receipt = self.verified_build()
        cache = work / "cargo" / self.archive.parent.relative_to(self.home)
        binaries = work / "installed/bin"
        output = work.parent / "registry.tar"
        for source in (cache / QLIRGO_CRATE, cache / SUPPORT_CRATE, binaries / "qlidoc"):
            with self.subTest(source=source):
                original = source.read_bytes()
                source.write_bytes(bytes([original[0] ^ 1]) + original[1:])
                with self.assertRaisesRegex(RuntimeError, "bytes differ"):
                    retain_handoff(output, receipt, cache, binaries)
                self.assertFalse(output.exists())
                source.write_bytes(original)
        output.write_bytes(b"previous result")
        with self.assertRaises(FileExistsError):
            retain_handoff(output, receipt, cache, binaries)
        self.assertEqual(output.read_bytes(), b"previous result")

    def test_registry_handoff_checks_the_inventory_modes_and_links_even_with_a_new_digest(self):
        work, receipt = self.verified_build()
        cache = work / "cargo" / self.archive.parent.relative_to(self.home)
        original = work.parent / "original.tar"
        retain_handoff(original, receipt, cache, work / "installed/bin")
        for mutation in ("linked", "mode", "missing", "duplicate"):
            changed = work.parent / (mutation + ".tar")
            with self.subTest(mutation=mutation):
                with tarfile.open(original) as source, tarfile.open(changed, "w") as destination:
                    for entry in source:
                        data = source.extractfile(entry)
                        if entry.name == "bin/qlirgo":
                            if mutation == "missing":
                                continue
                            if mutation == "linked":
                                entry.type, entry.linkname, entry.size = tarfile.SYMTYPE, "other", 0
                            if mutation == "mode":
                                entry.mode = 0o644
                            if mutation == "duplicate":
                                destination.addfile(entry, source.extractfile(entry))
                        destination.addfile(entry, data)
                digest = hashlib.sha256(changed.read_bytes()).hexdigest()
                with self.assertRaisesRegex(RuntimeError, "inventory|type or mode"):
                    check_handoff(changed, digest, receipt["target"])

    def test_public_registry_refuses_unapproved_support_before_fetch_and_install(self):
        work = self.manifest.parent / "public-test"
        work.mkdir()
        command, commit, digest, target, trace = self.public_fixture(work)
        with patch("verify_published_registry.cargo_toolchain",
                   return_value=(Path("/reviewed/cargo"), Path("/reviewed/rustc"))), \
                patch("verify_published_registry.subprocess.check_output", side_effect=command), \
                patch("verify_published_registry.invoke") as launch:
            with self.assertRaisesRegex(RuntimeError, "Support lock checksum differs"):
                verify(work, target, commit, digest, "f" * 64)
        self.assertEqual([call[0] for call in trace], ["info"])
        launch.assert_not_called()

    def test_public_registry_rejects_transitive_gmp_before_fetch(self):
        self.lock.write_text(self.lock.read_text() + '[[package]]\nname="gmp-mpfr-sys"\nversion="1.0.0"\n'
                             f'source="{REGISTRY}"\n')
        work = self.manifest.parent / "public-test"
        work.mkdir()
        command, commit, digest, target, trace = self.public_fixture(work)
        with patch("verify_published_registry.cargo_toolchain",
                   return_value=(Path("/reviewed/cargo"), Path("/reviewed/rustc"))), \
                patch("verify_published_registry.subprocess.check_output", side_effect=command):
            with self.assertRaisesRegex(RuntimeError, "GMP-free"):
                verify(work, target, commit, digest, self.checksum)
        self.assertEqual([call[0] for call in trace], ["info"])

    def test_public_registry_refuses_an_unapproved_qlirgo_archive_before_using_its_manifest(self):
        work = self.manifest.parent / "public-test"
        work.mkdir()
        command, commit, _, target, trace = self.public_fixture(work)
        with patch("verify_published_registry.cargo_toolchain",
                   return_value=(Path("/reviewed/cargo"), Path("/reviewed/rustc"))), \
                patch("verify_published_registry.subprocess.check_output", side_effect=command):
            with self.assertRaisesRegex(RuntimeError, "Cached qlirgo crate checksum differs"):
                verify(work, target, commit, "f" * 64, self.checksum)
        self.assertEqual([call[0] for call in trace], ["info"])

    def test_public_registry_refuses_the_wrong_installed_registry_source(self):
        prefix = self.manifest.parent / "installed"
        prefix.mkdir()
        (prefix / ".crates2.json").write_text(json.dumps({
            "installs": {"qlirgo 0.3.5 (path+file:///fixture)": {"target": TARGETS[0], "bins": list(TOOLS)}}
        }))
        with self.assertRaisesRegex(RuntimeError, "exact crates.io qlirgo installation"):
            installed_tools(prefix, TARGETS[0], "fixture compiler", {})


if __name__ == "__main__":
    unittest.main()
