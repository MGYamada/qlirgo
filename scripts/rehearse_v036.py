#!/usr/bin/env python3
"""Check an unpublished source pair and its temporary, offline installer fixture."""

import argparse
from contextlib import redirect_stdout
from hashlib import file_digest
import json
from pathlib import Path
import shutil
import sys
import tempfile
import tomllib

from distribution import TARGETS, archive_files, verify_installation
from qleisli_dependency import package_files, verify_registry_archive
from rehearse_v035 import REPLAY_INPUTS, clean, git
from release_version import RegistryVersions
from stage_v036 import LOCKS, PLAN, RECORD, DRIVER, VERSION, check_hex, check_replay, companion, require
from verify_release import TOOLS, native_environment, unique_object, verify_source_pair


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def selection(args, kernel):
    tree = clean(args.source_root, args.companion)
    upstream = args.qleisli_root
    peer = check_hex(args.upstream)
    pin = tomllib.loads(git(upstream, "show", peer + ":.github/ci/qleisli-companion.toml"))
    require(pin["format"] == 1 and pin["support-pair"][VERSION] == companion(args.companion),
            "Different upstream source selection")
    source = args.source_root
    plan = (source / PLAN).read_bytes()
    replay = check_hex(json.loads(plan)["qleisli_commit"])
    check_replay(plan, (source / RECORD).read_bytes(), replay, "sha256:" + digest(source / DRIVER))
    require(not git(upstream, "diff", "--no-ext-diff", "--name-only", replay, peer, "--", *REPLAY_INPUTS),
            "Qleisli build or proof inputs changed since the replay")
    receipt = json.loads(args.receipt.read_bytes(), object_pairs_hook=unique_object)
    require(receipt["format"] == "qleisli.qlirgo-support-local-check" and receipt["version"] == 1
            and receipt["product_version"] == VERSION and receipt["source_commit"] == peer
            and receipt["source_tree"] == git(upstream, "rev-parse", peer + "^{tree}")
            and receipt["companion_commit"] == args.companion and receipt["kernel_sha256"] == digest(kernel)
            and receipt["support_package_sha256"] == digest(args.crate), "Different local source check")
    require(set(receipt["workspaces"]) == set(LOCKS), "Incomplete workspace coverage")
    for workspace, expected in LOCKS.items():
        checked = receipt["workspaces"][workspace]
        require(checked["original_lock_sha256"] == checked["linked_lock_sha256"] == expected
                and digest(source / workspace / "Cargo.lock") == expected, "Different lock: " + workspace)
    require(digest(args.archive) == check_hex(args.archive_sha256, 64), "Different binary archive")
    files = archive_files(source, args.archive, args.target, VERSION)
    for name in TOOLS:
        require((args.bin_dir / name).read_bytes() == files["bin/" + name], "Different executable: " + name)
    return dict(companion_tree=tree, companion=args.companion, upstream=peer, replay=replay,
                archive_sha256=args.archive_sha256, checker_sha256=receipt["kernel_sha256"],
                crate_sha256=receipt["support_package_sha256"], local_check_sha256=digest(args.receipt),
                executables={name: digest(args.bin_dir / name) for name in TOOLS})


def exercise(args):
    checker, _ = native_environment()
    selected = selection(args, checker)
    support = args.receipt.parent / "support"
    # The installed test uses the release build. The support-check receipt
    # identifies its separate development build and cannot qualify these bytes.
    with tempfile.TemporaryDirectory() as tmp:
        package = Path(tmp) / ("qleisli-tooling-" + VERSION)
        before = package_files(support)
        shutil.copytree(support, package, symlinks=True)
        expected = verify_registry_archive(args.crate, package, selected["crate_sha256"], package="local crate")
        require(before == expected, "Different unpacked support bytes")

        def runtime(directory):
            verify_source_pair(args.source_root, directory, package)

        runtime(args.bin_dir)
        verify_installation(args.source_root, args.archive, args.target, RegistryVersions(VERSION, VERSION), runtime)
        require(package_files(package) == package_files(support) == before, "Changed source during exercise")
    require(selection(args, checker) == selected, "Rehearsal inputs changed")
    return dict(selection=selected, target=args.target, installed_qualification=False, publication=False,
                scope="Temporary installer responses and an explicit development checker")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source-root", "qleisli-root", "receipt", "crate", "bin-dir", "archive"):
        parser.add_argument("--" + name, required=True, type=lambda path: Path(path).resolve(strict=True))
    for name in ("companion", "upstream", "archive-sha256"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--target", choices=TARGETS, required=True)
    args = parser.parse_args()
    # The workflow saves stdout as exercise.json. Keep shared verifier logs visible.
    with redirect_stdout(sys.stderr):
        report = exercise(args)
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
