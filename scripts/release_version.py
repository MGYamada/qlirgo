#!/usr/bin/env python3
"""Product release spelling and its explicit bundled-qrate base version."""

import argparse
from datetime import date
from pathlib import Path
import re
import tomllib

PATTERN = r"(?P<base>(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*))(?P<beta>-beta(?:\.[1-9][0-9]*)?)?"


def qrate_version(product):
    match = re.fullmatch(PATTERN, product) if isinstance(product, str) else None
    if match is None:
        raise ValueError("Expected canonical MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-beta[.N] (N >= 1)")
    return match["base"]


def is_beta(product):
    qrate_version(product)
    return "-" in product


def check_changelog(root, expected=None):
    version = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    qrate_version(version)
    if expected is not None and expected != version:
        raise ValueError(f"Release version {expected} differs from Cargo.toml version {version}")
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    headings = re.findall(rf"^## qlirgo {re.escape(version)}(?:[ \t]+(.*)|$)", changelog, re.MULTILINE)
    if len(headings) != 1 or not re.fullmatch(r"— [0-9]{4}-[0-9]{2}-[0-9]{2}", headings[0]):
        raise ValueError(f"CHANGELOG.md requires one dated heading: ## qlirgo {version} — YYYY-MM-DD")
    try:
        date.fromisoformat(headings[0].removeprefix("— "))
    except ValueError as error:
        raise ValueError(f"Invalid release date in CHANGELOG.md for qlirgo {version}") from error
    return version


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", nargs="?")
    parser.add_argument("--check-changelog", type=Path, metavar="SOURCE_ROOT")
    args = parser.parse_args()
    try:
        if args.check_changelog is not None:
            print(check_changelog(args.check_changelog, args.version))
        elif args.version is not None:
            print(qrate_version(args.version))
        else:
            parser.error("Supply a version or --check-changelog SOURCE_ROOT")
    except (OSError, ValueError) as error:
        parser.error(str(error))
