#!/usr/bin/env python3
"""Product release spelling and its explicit bundled-qrate base version."""

import argparse
from dataclasses import dataclass
from datetime import date
from pathlib import Path
import re
import tomllib

PATTERN = r"(?P<base>(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*))(?:-(?P<channel>alpha|beta)(?:\.(?P<revision>[1-9][0-9]*))?)?"


def parse_version(product):
    match = re.fullmatch(PATTERN, product) if isinstance(product, str) else None
    if match is None:
        raise ValueError("Expected canonical MAJOR.MINOR.PATCH[-alpha[.N]|-beta[.N]] (N >= 1)")
    return match


def qrate_version(product):
    return parse_version(product)["base"]


def release_channel(product):
    return parse_version(product)["channel"] or "stable"


def is_prerelease(product):
    return release_channel(product) != "stable"


def release_order(product):
    version = parse_version(product)
    return (
        tuple(map(int, version["base"].split("."))),
        ("alpha", "beta", "stable").index(release_channel(product)),
        int(version["revision"] or 0),
    )


@dataclass(frozen=True)
class RegistryVersions:
    """The product and its independently pinned support dependency."""
    qlirgo: str
    support: str

    def __post_init__(self):
        for version in (self.qlirgo, self.support):
            if release_order(version) < release_order("0.3.2"):
                raise ValueError("Registry builds require qlirgo and qleisli-tooling 0.3.2 or later")

    @property
    def qrate(self):
        return qrate_version(self.qlirgo)


def add_version_arguments(parser, defaults=None):
    parser.add_argument("--qlirgo-version", default=defaults.qlirgo if defaults else None,
                        help="Exact qlirgo product version")
    parser.add_argument("--support-version", default=defaults.support if defaults else None,
                        help="Exact linked qleisli-tooling version")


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
    parser.add_argument("--channel", action="store_true")
    parser.add_argument("--check-upgrade", nargs=2, metavar=("PREVIOUS", "CANDIDATE"))
    parser.add_argument("--check-changelog", type=Path, metavar="SOURCE_ROOT")
    args = parser.parse_args()
    try:
        if args.check_upgrade is not None:
            previous, candidate = args.check_upgrade
            if release_order(previous) >= release_order(candidate):
                raise ValueError("The previous release must be older than the target release.")
        elif args.channel and args.version is not None:
            print(release_channel(args.version))
        elif args.check_changelog is not None:
            print(check_changelog(args.check_changelog, args.version))
        elif args.version is not None:
            print(qrate_version(args.version))
        else:
            parser.error("Supply a version or --check-changelog SOURCE_ROOT")
    except (OSError, ValueError) as error:
        parser.error(str(error))
