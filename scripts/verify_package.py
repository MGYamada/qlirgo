#!/usr/bin/env python3
"""Verify the standalone crates.io archive and installed standard bundle."""

import argparse
import json
from pathlib import Path, PurePosixPath
import subprocess
import tarfile
import tempfile

from qleisli_dependency import EXPECTED, REGISTRY, SUPPORT_NAME, SUPPORT_VERSION
from verify_release import DOCUMENTATION_URL, PRODUCT_VERSION, QLEISLI_VERSION, QRATES, TOOLS, files_under, qrate_inputs, require, verify


def check_packaged_dependency(dependencies, version):
    require(version in (EXPECTED, "0.3.2", "0.3.3", "0.3.4", "0.3.5", SUPPORT_VERSION), "Unreviewed companion release")
    name, rename = ("qleisli", None) if version == EXPECTED else (SUPPORT_NAME, "qleisli")
    linked = [dep for dep in dependencies if dep["name"] in ("qleisli", SUPPORT_NAME)
              or dep.get("rename") == "qleisli"]
    require(len(linked) == 1 and linked[0]["name"] == name and linked[0].get("rename") == rename
            and linked[0]["req"] == "=" + version and linked[0]["source"] == REGISTRY
            and linked[0].get("kind") is None and linked[0].get("target") is None
            and not linked[0].get("optional"),
            "Incorrect registry Qleisli dependency or alias")


def verify_package(source_root, archive_path, bin_dir, qleisli_source_root=None):
    require(qleisli_source_root is not None, "Package verification requires explicit --qleisli-source-root")
    source_root = source_root.resolve()
    prefix = "qlirgo-" + PRODUCT_VERSION
    with tarfile.open(archive_path, "r:gz") as archive:
        packaged = {}
        for entry in archive.getmembers():
            path = PurePosixPath(entry.name)
            require(entry.isfile(), "Nonregular package entry: " + entry.name)
            require(not path.is_absolute() and path.parts[0] == prefix, "Incorrect package root")
            require(all(part not in (".", "..") for part in path.parts), "Unsafe package path")
            label = path.relative_to(prefix).as_posix()
            require(label not in packaged, "Repeated package entry: " + label)
            packaged[label] = archive.extractfile(entry).read()

    expected = {}
    for directory in ("src", "tool-support", "tests", "docs", "scripts"):
        for label, content in files_under(source_root / directory).items():
            if not {"target", "__pycache__", ".DS_Store"}.intersection(PurePosixPath(label).parts):
                expected[directory + "/" + label] = content
    for name in QRATES:
        inputs, _ = qrate_inputs(source_root / "qrates" / name)
        for label, content in inputs.items():
            expected["qrates/" + name + "/" + label] = content
    for label in ("README.md", "README.crates.md", "CHANGELOG.md", "LICENSE", "NOTICE",
                  "AGENTS.md", "QRATEBOUNDARY.md", "install.sh"):
        expected[label] = (source_root / label).read_bytes()
    expected["Cargo.toml.orig"] = (source_root / "Cargo.toml").read_bytes()
    different = [label for label, content in expected.items() if packaged.get(label) != content]
    require(not different, "Packaged source differs from the candidate or is missing: "
            + ", ".join(different[:10]))
    require(set(packaged) <= set(expected) | {"Cargo.toml", "Cargo.lock", ".cargo_vcs_info.json"},
            "Unexpected files in crates.io package")
    require("Cargo.lock" in packaged and "Cargo.toml" in packaged, "Missing package manifests")
    for name in QRATES:
        require(not any(label.startswith("qrates/" + name + "/") and label.endswith(".qlt")
                        for label in packaged), "Unexpected QLT input")

    with tempfile.TemporaryDirectory(prefix="qlirgo-package-check-") as directory:
        root = Path(directory)
        for label, content in packaged.items():
            destination = root / label
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(content)
        output = subprocess.run(
            ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version=1",
             "--manifest-path=" + str(root / "Cargo.toml")],
            capture_output=True, check=True,
        )
        packages = json.loads(output.stdout)["packages"]
        require(len(packages) == 1, "Package requires private workspace members")
        package = packages[0]
        require(package["name"] == "qlirgo" and package["version"] == PRODUCT_VERSION,
                "Incorrect package identity")
        require(package["documentation"] == DOCUMENTATION_URL,
                "Package must declare its documentation URL for crates.io search results")
        require(package["readme"] == "README.crates.md",
                "Package must select README.crates.md for crates.io")
        require(package["rust_version"] == "1.85", "Incorrect package MSRV")
        bins = {target["name"] for target in package["targets"] if "bin" in target["kind"]}
        require(bins == set(TOOLS), "Package must install all four executables")
        require(all(dependency.get("path") is None for dependency in package["dependencies"]),
                "Unresolved path dependency")
        require(all(dependency["source"] is not None for dependency in package["dependencies"]),
                "Dependency is not available from a registry")
        check_packaged_dependency(package["dependencies"], QLEISLI_VERSION)
        require(set(files_under(bin_dir.resolve())) == set(TOOLS), "Incorrect installed executable set")

    verify(source_root, bin_dir, qleisli_source_root)
    print("Package verification passed: complete candidate sources, registry-only dependencies, "
          "and four installed executables.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--crate", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--qleisli-source-root", type=Path, required=True)
    args = parser.parse_args()
    verify_package(args.source_root, args.crate, args.bin_dir, args.qleisli_source_root)


if __name__ == "__main__":
    main()
