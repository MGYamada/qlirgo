#!/usr/bin/env python3
"""Capture the pinned Clippy inventory as developer-side comparison data."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess

from verify_release import require, sha256


RUST_RELEASE = "1.100.1"
RUST_COMMIT = "20ddd01716a87c0fcf06ae4752d85a4abc15bcdf"
CLIPPY_VERSION = "0.1.100"
SOURCE_FILES = ("declared_lints.rs", "deprecated_lints.rs", "conf.rs")
BASELINE = Path(__file__).resolve().parents[1] / "docs/qlilint-clippy-baseline.json"


def text_output(binary, *arguments):
    return subprocess.run(
        [str(binary), *arguments], check=True, capture_output=True, encoding="utf-8",
        env=dict(os.environ, LC_ALL="C", CLICOLOR="0"), timeout=30,
    ).stdout


def runtime_catalog(help_text):
    checks, groups = help_text.split("Lint checks loaded by this crate:\n", 1)[1].split(
        "Lint groups loaded by this crate:\n", 1)
    lints = {}
    for line in checks.splitlines():
        if not line.lstrip().startswith("clippy::"):
            continue
        name, level, _ = line.split(maxsplit=2)
        name = name.removeprefix("clippy::").replace("-", "_")
        require(name not in lints and level in ("allow", "warn", "deny", "forbid"),
                f"Invalid or repeated Clippy lint {name}")
        lints[name] = {"default_level": level, "groups": []}
    known_groups = set()
    for line in groups.splitlines():
        if not line.lstrip().startswith("clippy::"):
            continue
        group, members = line.split(maxsplit=1)
        group = group.removeprefix("clippy::").replace("-", "_")
        require(group not in known_groups, f"Repeated Clippy group {group}")
        known_groups.add(group)
        for member in members.split(", "):
            identifier = member.removeprefix("clippy::").replace("-", "_")
            require(member.startswith("clippy::") and identifier in lints,
                    f"Unknown member {member} in group {group}")
            require(group not in lints[identifier]["groups"], f"Repeated member {member} in {group}")
            lints[identifier]["groups"].append(group)
    require(lints and known_groups, "Clippy did not report lint rules and groups")
    for lint in lints.values():
        lint["groups"].sort()
    return lints, sorted(known_groups)


def source_catalog(sources):
    declared = re.findall(r"^    crate::[\w:]+::([A-Z0-9_]+)_INFO,$",
                          sources["declared_lints.rs"], re.MULTILINE)
    require(declared and len(declared) == len(set(declared)), "Invalid Clippy source registrations")
    history = sources["deprecated_lints.rs"].split("DEPRECATED(DEPRECATED_VERSION) = [", 1)[1]
    removed, renamed = history.split("RENAMED(RENAMED_VERSION) = [", 1)
    pattern = r'^    \("clippy::([a-z0-9_]+)", "((?:[^"\\]|\\.)*)"\),$'
    removed_ids = [name for name, _ in re.findall(pattern, removed, re.MULTILINE)]
    renamed_pairs = re.findall(pattern, renamed, re.MULTILINE)
    require(len(removed_ids) == len(set(removed_ids)) == removed.count("#[clippy::version =")
            and len(dict(renamed_pairs)) == len(renamed_pairs) == renamed.count("#[clippy::version ="),
            "Could not account for all Clippy history entries")
    conf = sources["conf.rs"].split("\ndefine_Conf! {\n", 1)[1].split("\n}\n", 1)[0]
    keys = re.findall(r'^    [a-z0-9_]+\("([a-z0-9-]+)"\):', conf, re.MULTILINE)
    require(keys and len(keys) == len(set(keys)), "Invalid Clippy configuration keys")
    return {name.lower() for name in declared}, sorted(removed_ids), dict(renamed_pairs), sorted(keys)


def verified_tools(bin_dir):
    rustc = bin_dir / "rustc"
    driver = bin_dir / "clippy-driver"
    cargo_clippy = bin_dir / "cargo-clippy"
    binaries = (rustc, driver, cargo_clippy)
    binary_sha256 = {binary.name: sha256(binary.read_bytes()) for binary in binaries}
    rustc_version = text_output(rustc, "-vV")
    require(f"release: {RUST_RELEASE}" in rustc_version.splitlines()
            and f"commit-hash: {RUST_COMMIT}" in rustc_version.splitlines(), "Wrong Rust revision")
    clippy_version = text_output(driver, "--version").strip()
    require(re.fullmatch(rf"clippy {re.escape(CLIPPY_VERSION)} \({RUST_COMMIT[:10]} [0-9-]+\)",
                         clippy_version), "Wrong exact Clippy build: " + clippy_version)
    return binary_sha256, rustc_version, clippy_version


def capture(bin_dir, source_dir):
    binary_sha256, rustc_version, clippy_version = verified_tools(bin_dir)
    driver, cargo_clippy = bin_dir / "clippy-driver", bin_dir / "cargo-clippy"
    sources = {name: (source_dir / name).read_bytes() for name in SOURCE_FILES}
    checks = text_output(driver, "-W", "help")
    cargo_help = text_output(cargo_clippy, "--help")
    driver_help = text_output(driver, "--help")
    lints, groups = runtime_catalog(checks)
    declared, removed, renamed, keys = source_catalog({name: data.decode() for name, data in sources.items()})
    require(set(lints) == declared, "Clippy runtime and source lint inventory differ: "
            + ", ".join(sorted(set(lints).symmetric_difference(declared))))
    require(all(sha256((bin_dir / name).read_bytes()) == digest for name, digest in binary_sha256.items()),
            "A comparison executable changed during capture")
    inventory = {
        "rust_release": RUST_RELEASE, "rust_commit": RUST_COMMIT, "clippy_version": CLIPPY_VERSION,
        "source_sha256": {name: sha256(data) for name, data in sources.items()},
        "groups": groups, "lints": lints, "renamed_lints": renamed, "removed_lints": removed,
        "configuration_keys": keys,
    }
    evidence = {
        "rustc_version": rustc_version, "clippy_version": clippy_version,
        "binary_sha256": binary_sha256,
        "lint_help": checks, "cargo_clippy_help": cargo_help, "clippy_driver_help": driver_help,
    }
    return inventory, evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--source-dir", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--write-baseline", action="store_true")
    args = parser.parse_args()
    inventory, evidence = capture(args.bin_dir.resolve(strict=True), args.source_dir)
    if args.write_baseline:
        BASELINE.write_text(json.dumps(inventory, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    else:
        require(inventory == json.loads(BASELINE.read_text(encoding="utf-8")),
                "The exact Clippy inventory differs from the checked-in baseline")
    with args.evidence.open("x", encoding="utf-8") as output:
        json.dump(evidence, output, indent=2, sort_keys=True)
        output.write("\n")
    print(f"Matched {len(inventory['lints'])} active Clippy lints against the exact Rust source")


if __name__ == "__main__":
    main()
