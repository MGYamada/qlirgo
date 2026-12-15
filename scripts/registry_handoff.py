#!/usr/bin/env python3
"""Check the exact registry installation retained for later pair qualification."""

import argparse
from dataclasses import dataclass
import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile

from qleisli_dependency import REGISTRY, SUPPORT_NAME, SUPPORT_VERSION, require, unique_object
from release_version import release_order
from verify_release import PRODUCT_VERSION, TOOLS

TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin")
RECEIPT = "registry-build.json"


@dataclass(frozen=True)
class RegistryVersions:
    qlirgo: str = PRODUCT_VERSION
    support: str = SUPPORT_VERSION

    def __post_init__(self):
        for version in (self.qlirgo, self.support):
            require(release_order(version) >= release_order("0.3.2"),
                    "Registry builds require qlirgo and qleisli-tooling 0.3.2 or later")


def add_version_arguments(parser):
    parser.add_argument("--qlirgo-version", default=PRODUCT_VERSION, help="Exact qlirgo product version")
    parser.add_argument("--support-version", default=SUPPORT_VERSION, help="Exact linked qleisli-tooling version")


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


def check_handoff(path, expected_sha256, target, versions=RegistryVersions()):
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


def retain_handoff(output, receipt, cache, bin_dir, versions=RegistryVersions()):
    """Stage and recheck the complete handoff before linking it into an unused destination."""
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_version_arguments(parser)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--sha256", required=True, help="Independently retained handoff archive SHA-256")
    parser.add_argument("--target", required=True, choices=TARGETS)
    args = parser.parse_args()
    try:
        versions = RegistryVersions(args.qlirgo_version, args.support_version)
        report = check_handoff(args.archive, args.sha256, args.target, versions)
    except (KeyError, OSError, RuntimeError, TypeError, ValueError, tarfile.TarError) as error:
        parser.exit(1, f"Registry handoff verification failed: {error}\n")
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
