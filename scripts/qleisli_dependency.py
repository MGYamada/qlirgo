#!/usr/bin/env python3
"""Read explicit developer Cargo metadata; never resolve, build, or select runtime tools."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import stat
import tarfile
import tomllib

from release_version import RegistryVersions, add_version_arguments

EXPECTED = "0.3.1"
SUPPORT_NAME = "qleisli-tooling"
DEVELOPER_VERSIONS = RegistryVersions(qlirgo="0.3.6", support="0.3.6")
SUPPORT_VERSION = DEVELOPER_VERSIONS.support
SUPPORT_SHA256 = "fd9ae7e0d26793eab9610dc32aab076a0d1043ac08ac03879e547a5e408a0bf4"
ENGINE_NAMES = {"qlilint-engine", "qlifmt-engine", "qlidoc-engine"}
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
LEAN_031 = "leanprover/lean4:v4.35.0"
MATHLIB_031 = "56a005855ea17e0b0958f73ec801ae140b0a1679"
MATHLIB_URL = "https://github.com/leanprover-community/mathlib4"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def check_product_pin(manifest, versions=None):
    """Check the literal linked dependency in a bundle or standalone engine."""
    version = manifest["package"]["version"]
    if versions is None and version in ("0.3.2", "0.3.3", "0.3.4", "0.3.5"):
        versions = RegistryVersions(version, version)
    elif versions is None and version != EXPECTED:
        require(version == DEVELOPER_VERSIONS.qlirgo, "Unreviewed companion release")
        versions = DEVELOPER_VERSIONS
    if versions is not None:
        require(version == versions.qlirgo, "Unexpected companion release")
    declared = manifest["dependencies"]["qleisli"]
    inherited = isinstance(declared, dict) and "workspace" in declared
    require(inherited == (manifest["package"]["name"] == "qlirgo"), "Unexpected workspace inheritance")
    require("patch" not in manifest and "replace" not in manifest, "Unexpected Cargo override")
    if versions is not None:
        check_declaration(manifest, SUPPORT_NAME, versions.support)
    else:
        check_declaration(manifest, "qleisli", EXPECTED)


def verify_lean_sources(source, version):
    """Validate the native package and the proof workspace pins for the release pair."""
    lean = {"0.3.0": "leanprover/lean4:v4.30.0", "0.3.1": LEAN_031,
            "0.3.2": LEAN_031, "0.3.3": LEAN_031, "0.3.4": LEAN_031, "0.3.5": LEAN_031, "0.3.6": LEAN_031}[version]
    native = source / "lean-kernel"
    native_config = tomllib.loads((native / "lakefile.toml").read_text(encoding="utf-8"))
    native_lock = json.loads((native / "lake-manifest.json").read_bytes(), object_pairs_hook=unique_object)
    require((native / "lean-toolchain").read_text(encoding="utf-8").strip() == lean
            and native_config.get("version") == version and not native_config.get("require")
            and native_lock.get("packages") == [],
            f"Expected matching pinned Mathlib-free native sources for Qleisli {version} and {lean}")
    if version == "0.3.0":
        return

    for name in ("lean", "qptl"):
        workspace = source / name
        require((workspace / "lean-toolchain").read_text(encoding="utf-8").strip() == lean,
                f"{name} must pin {lean}")
        config = tomllib.loads((workspace / "lakefile.toml").read_text(encoding="utf-8"))
        lock = json.loads((workspace / "lake-manifest.json").read_bytes(), object_pairs_hook=unique_object)
        declared = [item for item in config.get("require", []) if item.get("name") == "mathlib"]
        locked = [item for item in lock["packages"] if item.get("name") == "mathlib"]
        require(len(declared) == len(locked) == 1
                and (set(declared[0]) == {"name", "scope", "rev"} and declared[0]["scope"] == "leanprover-community"
                     or set(declared[0]) == {"name", "git", "rev"} and declared[0]["git"] == MATHLIB_URL)
                and declared[0].get("rev") in ("v4.35.0", MATHLIB_031)
                and locked[0].get("inputRev") == declared[0]["rev"]
                and locked[0].get("type") == "git"
                and locked[0].get("url") == MATHLIB_URL
                and locked[0].get("subDir") is None and locked[0].get("inherited") is False
                and locked[0].get("rev") == MATHLIB_031,
                f"{name} must declare and lock Mathlib v4.35.0 at {MATHLIB_031}")


def declared_dependency(manifest):
    declared = manifest["dependencies"]["qleisli"]
    if isinstance(declared, dict) and "workspace" in declared:
        require(set(declared) == {"workspace"} and declared["workspace"] is True,
                "Unsupported Qleisli workspace inheritance")
        # Only this explicit manifest may supply the inherited pin; no ancestor lookup.
        declared = manifest.get("workspace", {}).get("dependencies", {}).get("qleisli")
    return declared


def check_declaration(manifest, name, version):
    declared = declared_dependency(manifest)
    if name == SUPPORT_NAME:
        require(declared == {"package": name, "version": "=" + version},
                "Caller must pin the exact registry support crate under the qleisli alias")
        require("patch" not in manifest and "replace" not in manifest, "Registry support forbids Cargo overrides")
    else:
        if isinstance(declared, dict):
            require(set(declared) == {"version"}, "Unsupported Qleisli dependency declaration")
            declared = declared["version"]
        require(declared == "=" + version, "Caller must pin the exact intended Qleisli")


def registry_package(metadata, manifest_path, name, version, *, caller="qlirgo", caller_version=None):
    manifest_path = manifest_path.resolve(strict=True)
    require(manifest_path.is_file() and not manifest_path.is_symlink(), "Invalid caller manifest")
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    check_declaration(manifest, name, version)
    require(type(metadata.get("version")) is int and metadata["version"] == 1, "Unsupported Cargo metadata")
    packages = metadata["packages"]
    roots = [package for package in packages if Path(package["manifest_path"]).resolve() == manifest_path]
    require(len(roots) == 1, "Metadata does not identify the explicit caller manifest")
    root = roots[0]
    if name == SUPPORT_NAME:
        if caller_version is None:
            caller_version = version
        require(root.get("source") is None and all(
            record.get("name") == caller and record.get("version") == caller_version
            for record in (root, manifest["package"])), "Expected the matching normalized qlirgo release root")
    require(metadata["resolve"]["root"] == root["id"], "Metadata selected a different root package")
    nodes = [node for node in metadata["resolve"]["nodes"] if node["id"] == root["id"]]
    require(len(nodes) == 1, "Missing or duplicate root dependency node")
    dependencies = [dependency for dependency in nodes[0]["deps"] if dependency["name"] == "qleisli"]
    require(len(dependencies) == 1, "Missing or duplicate direct Qleisli dependency")
    candidates = [package for package in packages if package["name"] in {"qleisli", SUPPORT_NAME}]
    require(len(candidates) == 1 and candidates[0]["id"] == dependencies[0]["pkg"]
            and candidates[0]["name"] == name, "Mixed or unbound Qleisli packages")
    package = candidates[0]
    require(package["version"] == version and package["source"] == REGISTRY,
            "Registry CI requires the exact registry Qleisli; no local/Git fallback")
    dependency_manifest = Path(package["manifest_path"])
    require(dependency_manifest.is_absolute() and dependency_manifest.is_file() and not dependency_manifest.is_symlink(),
            "Invalid actual Qleisli dependency manifest")
    source = dependency_manifest.resolve(strict=True).parent
    actual = tomllib.loads(dependency_manifest.read_text(encoding="utf-8"))["package"]
    require(actual["name"] == name and actual["version"] == version, "Actual dependency identity differs")
    return package, source


def dependency_root(metadata, manifest_path, required_source=None, *, vendor_reference=None,
                    versions=None, support_sha256=None):
    """Resolve the exact developer dependency, keeping the historical compiler path."""
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    if versions is not None:
        require(isinstance(support_sha256, str) and re.fullmatch("[0-9a-f]{64}", support_sha256),
                "Supply the approved support archive checksum for the release pair")
        require(manifest["package"]["name"] == "qlirgo", "Expected the tagged qlirgo release manifest")
        check_product_pin(manifest, versions)
    else:
        require(support_sha256 is None, "A release checksum requires both reviewed versions")
        declared = declared_dependency(manifest)
        if isinstance(declared, dict) and declared.get("package") == SUPPORT_NAME:
            versions = DEVELOPER_VERSIONS
            support_sha256 = SUPPORT_SHA256
        else:
            require(manifest.get("package", {}).get("version") != DEVELOPER_VERSIONS.qlirgo,
                    "The current developer release requires the registry support alias")
    if versions is not None:
        caller = manifest["package"]["name"]
        require(caller in ENGINE_NAMES | {"qlirgo"}, "Unexpected support package caller")
        package, source = registry_package(metadata, manifest_path, SUPPORT_NAME, versions.support,
                                           caller=caller, caller_version=versions.qlirgo)
        require([(t["name"], t["kind"]) for t in package["targets"]] == [("qleisli_tooling", ["lib"])],
                "Expected only the support library")
        require(locked_checksum(manifest_path, SUPPORT_NAME, versions.support, metadata=metadata, caller=caller,
                                caller_version=versions.qlirgo) == support_sha256,
                "Unapproved support archive in Cargo.lock")
        require(source.name == f"{SUPPORT_NAME}-{versions.support}", "Unexpected support source directory")
        reference = source if vendor_reference is None else vendor_reference.resolve(strict=True)
        require(reference.parent.parent.name == "src" and reference.name == source.name,
                "Expected the Cargo registry source")
        cache = reference.parents[2] / "cache" / reference.parent.name / (source.name + ".crate")
        verify_registry_archive(cache, reference, support_sha256)
        if vendor_reference is not None:
            require(package_files(source) == package_files(reference), "Vendored support differs from the archive")
    else:
        _, source = registry_package(metadata, manifest_path, "qleisli", EXPECTED)
    if required_source is not None:
        require(source == required_source.resolve(strict=True), "Dependency source differs from the native-provisioning source")
    text = str(source)
    text.encode("utf-8")
    require("\n" not in text and "\r" not in text, "Source directory cannot be exported as one CI environment value")
    if versions is not None:
        return source
    # Source availability only; the caller still builds/audits the official kernel.
    for label in ("stdlib/Qlirgo.toml", "src/frontend/source.rs", "lean-kernel/Main.lean", "lean-kernel/Audit.lean",
                  "scripts/package_lean_kernel.py", "scripts/check_lean_kernel.py", "scripts/native_packet.py",
                  "tests/fixtures/verification_v022/finite/t.v2.qirf", "LICENSE", "NOTICE"):
        path = source / label
        require(path.is_file() and not path.is_symlink(), "Dependency lacks native preparation source: " + label)
    verify_lean_sources(source, EXPECTED)
    return source



def support_registry_dependencies(packages, caller, caller_version):
    """Only the selected caller may be local, including on filtered targets."""
    roots = [package for package in packages if package.get("source") != REGISTRY]
    require(len(roots) == 1 and roots[0].get("source") is None
            and (roots[0]["name"], roots[0]["version"]) == (caller, caller_version),
            "The normalized qlirgo package must resolve all dependencies from crates.io")
    require(not any({"gmp", "mpfr"}.intersection(re.split(r"[-_]", package["name"].lower()))
                    for package in packages),
            "The qlirgo registry build must have a GMP-free dependency graph")
    return {(package["name"], package["version"]) for package in packages if package.get("source") == REGISTRY}


def locked_checksum(manifest_path, name="qleisli", version=EXPECTED, *, metadata=None, caller="qlirgo",
                    caller_version=None):
    lock = manifest_path.resolve(strict=True).parent / "Cargo.lock"
    require(lock.is_file() and not lock.is_symlink(), "Missing explicit registry lockfile")
    packages = tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
    selected = [package for package in packages if package["name"] in {"qleisli", SUPPORT_NAME}]
    require(len(selected) == 1 and selected[0].get("name") == name and selected[0].get("version") == version
            and selected[0].get("source") == REGISTRY, "Lockfile does not bind the exact registry Qleisli")
    checksum = selected[0].get("checksum")
    require(isinstance(checksum, str) and re.fullmatch("[0-9a-f]{64}", checksum),
            "Missing registry package checksum")
    if name == SUPPORT_NAME:
        if caller_version is None:
            caller_version = version
        locked = support_registry_dependencies(packages, caller, caller_version)
        if metadata is not None:
            # Cargo metadata may omit dependencies for other platforms.
            resolved = support_registry_dependencies(metadata["packages"], caller, caller_version)
            require(resolved <= locked, "Resolved registry dependencies differ from the normalized qlirgo lock")
    return checksum


def package_files(root):
    """Complete regular package payload, excluding only root Cargo management files."""
    result = {}
    def visit(path):
        before = path.lstat()
        label = path.relative_to(root).as_posix()
        label.encode("utf-8")
        if stat.S_ISDIR(before.st_mode):
            children = sorted(child.name for child in path.iterdir())
            for name in children:
                visit(path / name)
            require(children == sorted(child.name for child in path.iterdir()), "Package changed during comparison")
        else:
            require(stat.S_ISREG(before.st_mode), "Package links/special files are forbidden: " + label)
            if label not in (".cargo-ok", ".cargo-checksum.json"):
                result[label] = {"sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                                 "executable": bool(before.st_mode & 0o111)}
        after = path.lstat()
        require((before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns, before.st_ctime_ns) ==
                (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns, after.st_ctime_ns),
                "Package changed during comparison: " + label)
    require(root.is_dir() and not root.is_symlink(), "Invalid package source directory")
    visit(root)
    return result


def verify_registry_archive(archive, source, expected_checksum, *, package="support crate"):
    require(archive.is_file() and archive.resolve() == archive, "Missing or linked cached registry archive")
    raw = archive.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == expected_checksum, f"Cached {package} checksum differs")
    entries = {}
    prefix = source.name + "/"
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as package:
        for member in package:
            if member.isdir() and member.name == source.name:
                continue
            path = member.name.removeprefix(prefix)
            require(path != member.name and Path(path).as_posix() == path and not Path(path).is_absolute()
                    and ".." not in Path(path).parts and "\\" not in path,
                    "Unexpected registry archive path: " + member.name)
            if member.isdir():
                continue
            require(member.isfile() and path not in entries, "Unexpected registry archive entry: " + member.name)
            with package.extractfile(member) as content:
                entries[path] = {"sha256": hashlib.file_digest(content, "sha256").hexdigest(),
                                 "executable": bool(member.mode & 0o111)}
    require(entries == package_files(source), "Resolved support source differs from the cached registry archive")
    return entries


def support_registry_receipt(metadata, manifest_path, cargo_home, checksum, *,
                             qlirgo_version=DEVELOPER_VERSIONS.qlirgo, support_version=SUPPORT_VERSION):
    require(re.fullmatch(r"[0-9a-f]{64}", checksum), "Supply the approved registry archive checksum")
    manifest_path = manifest_path.resolve(strict=True)
    original = manifest_path.with_name("Cargo.toml.orig")
    require(original.is_file() and not original.is_symlink(), "Expected the extracted normalized qlirgo package")
    lock = manifest_path.with_name("Cargo.lock")
    manifest_bytes, lock_bytes = manifest_path.read_bytes(), lock.read_bytes()
    package, source = registry_package(metadata, manifest_path, SUPPORT_NAME, support_version,
                                       caller_version=qlirgo_version)
    require([(target["name"], target["kind"]) for target in package["targets"]] == [("qleisli_tooling", ["lib"])],
            "Expected the support crate to export only its library")
    require(locked_checksum(manifest_path, SUPPORT_NAME, support_version, metadata=metadata,
                            caller_version=qlirgo_version) == checksum,
            "Support lock checksum differs from the approved registry archive")

    cargo_home = cargo_home.resolve(strict=True)
    for config in (cargo_home / "config", cargo_home / "config.toml"):
        require(not config.exists() and not config.is_symlink(), "Use a clean Cargo home for registry qualification")
    registry = cargo_home / "registry"
    require(source.parent.parent == registry / "src" and source.name == f"{SUPPORT_NAME}-{support_version}",
            "Resolved support source is outside the selected Cargo registry cache")
    archive = registry / "cache" / source.parent.name / f"{source.name}.crate"
    files = verify_registry_archive(archive, source, checksum)
    require(manifest_path.read_bytes() == manifest_bytes and lock.read_bytes() == lock_bytes,
            "The normalized qlirgo Cargo inputs changed during verification")
    return dict(format="qlirgo.support-registry", version=1, package=SUPPORT_NAME, package_version=support_version,
                source=REGISTRY, archive_sha256=checksum, archive_size=archive.stat().st_size, files=files,
                qlirgo_manifest_sha256=hashlib.sha256(manifest_bytes).hexdigest(),
                qlirgo_lock_sha256=hashlib.sha256(lock_bytes).hexdigest())


def developer_checksum(manifest_path):
    product = tomllib.loads(manifest_path.read_text(encoding="utf-8")).get("package", {})
    if product.get("version") == DEVELOPER_VERSIONS.qlirgo:
        checksum = locked_checksum(manifest_path, SUPPORT_NAME, SUPPORT_VERSION, caller=product["name"],
                                   caller_version=DEVELOPER_VERSIONS.qlirgo)
        require(checksum == SUPPORT_SHA256, "Unapproved support archive in Cargo.lock")
        return checksum
    return locked_checksum(manifest_path)


def vendor_index(source, checksum):
    index = source / ".cargo-checksum.json"
    require(index.is_file() and not index.is_symlink(), "Missing complete vendored package inventory")
    raw = index.read_bytes()
    record = json.loads(raw, object_pairs_hook=unique_object)
    # Newer Cargo writes an informational $comment alongside the same two data fields.
    require(isinstance(record, dict) and set(record) - {"$comment"} == {"files", "package"}
            and isinstance(record.get("$comment", ""), str) and record["package"] == checksum
            and isinstance(record["files"], dict), "Vendored package identity differs from the explicit locks")
    return raw, record


def complete_qleisli_vendor(source, reference, manifest_path):
    """Restore Cargo's omitted package and Git metadata before sealing the fresh extraction."""
    checksum = developer_checksum(manifest_path)
    raw, record = vendor_index(source, checksum)
    actual = package_files(source)
    expected = package_files(reference)
    require(record["files"] == {k: v["sha256"] for k, v in actual.items()},
            "Vendored inventory does not match all actual package bytes")
    require(all(expected.get(k) == v for k, v in actual.items()),
            "Actual registry and vendored package bytes/modes differ")
    missing = sorted(expected.keys() - actual.keys())
    # Cargo 1.85 additionally filters the root .github tree and the package's
    # original Cargo manifest and VCS record. Every restored byte is compared.
    for label in missing:
        require(Path(label).name in {".gitignore", ".gitattributes"} or label.startswith(".github/")
                or label in {"Cargo.toml.orig", ".cargo_vcs_info.json"},
                "Cargo vendor omitted an unexpected registry file: " + label)
    if missing:
        for label in missing:
            target = source / label
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as output:
                output.write((reference / label).read_bytes())
            target.chmod(0o755 if expected[label]["executable"] else 0o644)
            record["files"][label] = expected[label]["sha256"]
        index = source / ".cargo-checksum.json"
        require(index.read_bytes() == raw and package_files(source) == expected,
                "Qleisli package changed while completing the vendored inventory")
        index.write_text(json.dumps(record, sort_keys=True) + "\n")


def same_packaged_source(source, reference, manifest_path, reference_manifest):
    """Bind a vendored copy to an explicit registry source and both actual locks.

    Cargo's lock/checksum provenance is a development-input association, not
    executable/source authentication, a native decision or registry availability.
    """
    reference = reference.resolve(strict=True)
    checksum = developer_checksum(manifest_path)
    require(checksum == developer_checksum(reference_manifest), "Registry package checksums differ")
    index = source / ".cargo-checksum.json"
    raw_index, record = vendor_index(source, checksum)
    actual = package_files(source)
    hashes = {label: row["sha256"] for label, row in actual.items()}
    require(record["files"] == hashes, "Vendored inventory does not match all actual package bytes")
    require(actual == package_files(reference), "Actual registry and vendored package bytes/modes differ")
    require(index.read_bytes() == raw_index and package_files(source) == actual,
            "Package association changed during comparison")
    return source


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "Repeated metadata field: " + key)
        result[key] = value
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_version_arguments(parser)
    parser.add_argument("--metadata", type=Path)
    parser.add_argument("--manifest-path", type=Path)
    parser.add_argument("--v031-lean-source", type=Path,
                        help="Validate the Lean and Mathlib pins of an explicit Qleisli 0.3.1 candidate source")
    parser.add_argument("--require-source-root", type=Path)
    parser.add_argument("--support-sha256", help="Approved crates.io archive checksum for qleisli-tooling")
    parser.add_argument("--cargo-home", type=Path, help="Clean Cargo home used for the support registry build")
    parser.add_argument("--same-package-source-root", type=Path,
                        help="Explicit registry source to compare with a complete vendored copy")
    parser.add_argument("--same-package-manifest-path", type=Path,
                        help="Explicit manifest/lock pair for the compared registry source")
    args = parser.parse_args()
    metadata_options = (args.metadata, args.manifest_path, args.require_source_root,
                        args.same_package_source_root, args.same_package_manifest_path,
                        args.support_sha256, args.cargo_home, args.qlirgo_version, args.support_version)
    if args.v031_lean_source is not None:
        if any(option is not None for option in metadata_options):
            parser.error("--v031-lean-source is a separate check from Cargo metadata validation")
        verify_lean_sources(args.v031_lean_source.resolve(strict=True), "0.3.1")
        print("Qleisli 0.3.1 Lean and Mathlib source pins match.")
        return
    if args.metadata is None or args.manifest_path is None:
        parser.error("Cargo metadata validation requires --metadata and --manifest-path")
    metadata = json.loads(args.metadata.read_bytes(), object_pairs_hook=unique_object)
    if args.qlirgo_version is not None or args.support_version is not None:
        if (not args.qlirgo_version or not args.support_version or not args.support_sha256
                or args.cargo_home is not None or args.same_package_source_root is not None
                or args.same_package_manifest_path is not None):
            parser.error("Native release verification requires both versions and the approved support checksum")
        versions = RegistryVersions(args.qlirgo_version, args.support_version)
        print(dependency_root(metadata, args.manifest_path, args.require_source_root, versions=versions,
                              support_sha256=args.support_sha256))
        return
    if args.support_sha256 is not None or args.cargo_home is not None:
        if (args.support_sha256 is None or args.cargo_home is None or args.require_source_root is not None
                or args.same_package_source_root is not None or args.same_package_manifest_path is not None):
            parser.error("Use both --support-sha256 and --cargo-home for the support registry check")
        result = support_registry_receipt(metadata, args.manifest_path, args.cargo_home, args.support_sha256)
        print(json.dumps(result, indent=2, sort_keys=True))
        return
    require((args.same_package_source_root is None) == (args.same_package_manifest_path is None),
            "Supply both explicit same-package inputs")
    source = dependency_root(metadata, args.manifest_path, args.require_source_root,
                             vendor_reference=args.same_package_source_root)
    if args.same_package_source_root is not None:
        same_packaged_source(source, args.same_package_source_root, args.manifest_path,
                             args.same_package_manifest_path)
    print(source)


if __name__ == "__main__":
    main()
