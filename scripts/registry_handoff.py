#!/usr/bin/env python3
"""Check the exact registry installation retained for later pair qualification."""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import tomllib

from qleisli_dependency import REGISTRY, SUPPORT_NAME, require, unique_object
from release_version import RegistryVersions, add_version_arguments, release_order
from verify_release import DEFAULT_VERSIONS, TOOLS

TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin")
RECEIPT = "registry-build.json"


TRACKING = (".crates.toml", ".crates2.json")


def tracking_required(versions):
    return release_order(versions.qlirgo) >= release_order("0.3.3")


def check_tracking(files, versions, target, rustc):
    """Keep Cargo's original layout markers. They never supply paths or trust."""
    require(type(files) is dict and set(files) == set(TRACKING)
            and all(type(raw) is str and 0 < len(raw.encode()) <= 65536 for raw in files.values()),
            "Expected two bounded Cargo tracking files")
    key = f"qlirgo {versions.qlirgo} ({REGISTRY})"
    legacy = tomllib.loads(files[".crates.toml"])
    current = json.loads(files[".crates2.json"], object_pairs_hook=unique_object)
    require(set(legacy) == {"v1"} and set(legacy["v1"]) == {key}
            and set(current) == {"installs"} and set(current["installs"]) == {key},
            "Different Cargo tracking source or installation")
    record = current["installs"][key]
    require(type(record) is dict and sorted(legacy["v1"][key]) == sorted(TOOLS)
            and sorted(record["bins"]) == sorted(TOOLS) and record["all_features"] is False
            and record["no_default_features"] is False and record == dict(
                version_req="=" + versions.qlirgo, bins=record["bins"], features=[],
                all_features=False, no_default_features=False, target=target, rustc=rustc, profile="release"),
            "Different Cargo tracking binaries, compiler or install options")


def capture_tracking(prefix, versions, target, rustc):
    files = {}
    for name in TRACKING:
        path = prefix / name
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 65536,
                "Missing or invalid Cargo tracking file")
        files[name] = path.read_bytes().decode()
    check_tracking(files, versions, target, rustc)
    return files


def payload_identities(receipt, target, versions):
    support = receipt["support"]
    require(receipt["format"] == "qlirgo.published-registry-build"
            and type(receipt["version"]) is int and receipt["version"] == 1
            and support["format"] == "qlirgo.support-registry"
            and type(support["version"]) is int and support["version"] == 1
            and receipt["target"] == target and target in TARGETS
            and receipt["registry"] == support["source"] == REGISTRY
            and receipt["qlirgo_version"] == versions.qlirgo and support["package_version"] == versions.support
            and support["package"] == SUPPORT_NAME and set(receipt["installed"]) == set(TOOLS),
            "Registry handoff has the wrong build, packages, tools or target")
    if tracking_required(versions):
        check_tracking(receipt.get("cargo_tracking"), versions, target, receipt["rustc"])
    qlirgo = receipt["qlirgo_archive"]
    identities = {
        f"qlirgo-{versions.qlirgo}.crate": (qlirgo["sha256"], qlirgo["size"]),
        f"{SUPPORT_NAME}-{versions.support}.crate": (support["archive_sha256"], support["archive_size"]),
    }
    for name in TOOLS:
        tool = receipt["installed"][name]
        digest = tool["sha256"]
        require(isinstance(digest, str) and digest.startswith("sha256:"), "Expected a SHA-256 tool identity")
        identities["bin/" + name] = (digest.removeprefix("sha256:"), tool["size"])
    return identities


def check_handoff(path, expected_sha256, target, versions=DEFAULT_VERSIONS):
    """Authenticate the input separately. This checks its bytes without extracting or running tools."""
    require(path.is_file() and not path.is_symlink(), "Expected a regular registry handoff archive")
    with path.open("rb") as raw:
        require(hashlib.file_digest(raw, "sha256").hexdigest() == expected_sha256,
                "Registry handoff SHA-256 differs from the supplied digest")
        raw.seek(0)
        with tarfile.open(fileobj=raw, mode="r:", ignore_zeros=True) as archive:
            members = archive.getmembers()
            require(members and members[0].name == RECEIPT, "Missing registry build receipt")
            for entry in members:
                mode = 0o755 if entry.name.startswith("bin/") else 0o644
                require(entry.type == tarfile.REGTYPE and entry.mode == mode,
                        "Invalid registry handoff entry type or mode: " + entry.name)
            with archive.extractfile(members[0]) as content:
                receipt = json.load(content, object_pairs_hook=unique_object)
            identities = payload_identities(receipt, target, versions)
            require([entry.name for entry in members[1:]] == list(identities),
                    "Unexpected registry handoff inventory")
            for entry in members[1:]:
                digest, size = identities[entry.name]
                with archive.extractfile(entry) as content:
                    require(type(size) is int and size > 0 and entry.size == size
                            and hashlib.file_digest(content, "sha256").hexdigest() == digest,
                            "Registry handoff bytes differ from the verified build: " + entry.name)
    return receipt


def retain_handoff(output, receipt, cache, bin_dir, versions=DEFAULT_VERSIONS):
    """Stage and recheck the complete handoff before linking it into an unused destination."""
    if tracking_required(versions):
        require(capture_tracking(bin_dir.parent, versions, receipt["target"], receipt["rustc"])
                == receipt.get("cargo_tracking"), "Cargo tracking changed before handoff")
    with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
        staged = Path(temporary) / "registry.tar"
        with tarfile.open(staged, "w:", format=tarfile.USTAR_FORMAT) as archive:
            data = (json.dumps(receipt, indent=2, sort_keys=True) + "\n").encode()
            entry = tarfile.TarInfo(RECEIPT)
            entry.size = len(data)
            archive.addfile(entry, io.BytesIO(data))
            for name in payload_identities(receipt, receipt["target"], versions):
                binary = name.startswith("bin/")
                source = bin_dir / Path(name).name if binary else cache / name
                require(source.is_file() and not source.is_symlink(), "Invalid handoff input: " + name)
                entry = tarfile.TarInfo(name)
                entry.mode = 0o755 if binary else 0o644
                with source.open("rb") as content:
                    entry.size = os.fstat(content.fileno()).st_size
                    archive.addfile(entry, content)
        with staged.open("rb") as content:
            digest = hashlib.file_digest(content, "sha256").hexdigest()
        require(check_handoff(staged, digest, receipt["target"], versions) == receipt,
                "Registry handoff does not contain the verified receipt")
        size = staged.stat().st_size
        os.link(staged, output)
    return dict(sha256=digest, size=size)


def compare_builds(left, right, versions):
    """Compare authenticated build receipts. This cannot issue or transfer qualification."""
    target = left["target"]
    before, after = (payload_identities(receipt, target, versions) for receipt in (left, right))
    return dict(
        format="qlirgo.registry-build-comparison", version=1, target=target,
        packages={k: before[k] == after[k] for k in before if k.endswith(".crate")},
        source_commit_matches=left["qlirgo_commit"] == right["qlirgo_commit"],
        compiler_matches=left["rustc"] == right["rustc"],
        cargo_tracking_matches=(left["cargo_tracking"] == right["cargo_tracking"]
                                if tracking_required(versions) else None),
        executables={name: dict(before=left["installed"][name], after=right["installed"][name],
                                identical=before["bin/" + name] == after["bin/" + name])
                     for name in TOOLS},
        installed_qualification="not_assessed", receipt_transfer=False,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_version_arguments(parser, DEFAULT_VERSIONS)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--sha256", required=True, help="Independently retained handoff archive SHA-256")
    parser.add_argument("--target", required=True, choices=TARGETS)
    parser.add_argument("--compare-with", type=Path, help="Second retained build for a read-only comparison")
    parser.add_argument("--compare-sha256", help="Independently retained SHA-256 of the second archive")
    args = parser.parse_args()
    if (args.compare_with is None) != (args.compare_sha256 is None):
        parser.error("Supply --compare-with and --compare-sha256 together")
    try:
        versions = RegistryVersions(args.qlirgo_version, args.support_version)
        report = check_handoff(args.archive, args.sha256, args.target, versions)
        if args.compare_with is not None:
            other = check_handoff(args.compare_with, args.compare_sha256, args.target, versions)
            report = compare_builds(report, other, versions)
            report.update(handoff_sha256=[args.sha256, args.compare_sha256])
    except (KeyError, OSError, RuntimeError, TypeError, ValueError, tarfile.TarError) as error:
        parser.exit(1, f"Registry handoff verification failed: {error}\n")
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
