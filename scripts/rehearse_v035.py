#!/usr/bin/env python3
"""Verify the source pair, prepare an isolated Cargo home and record native trials."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

from stage_v035 import LOCKS, VERSION, check_hex, check_peer, companion, require

ROOT = Path(__file__).resolve().parents[1]

# The replay precedes the commit that selects its own companion. Compare the
# build, std and proof inputs against that checkout without requiring history.
REPLAY_INPUTS = ("Cargo.lock", "Cargo.toml", "build.rs", "lean", "lean-kernel", "qptl", "rinf-gmp", "src", "stdlib")
REPLAY_TREE = "890567baba946d391bec34f68fa70876fc11c191d094c93aa8eae2bf9d5c1d33"


def run(*args, cwd=ROOT, **kwargs):
    return subprocess.check_output(args, cwd=cwd, **kwargs)


def git(root, *args):
    return run("git", "--no-replace-objects", *args, cwd=root).decode().strip()


def digest(content):
    return sha256(content).hexdigest()


def clean(root, commit):
    require(git(root, "rev-parse", "HEAD") == check_hex(commit)
            and not git(root, "status", "--porcelain"), "Expected a clean, pinned checkout in " + str(root))
    return git(root, "rev-parse", "HEAD^{tree}")


def check_replay_inputs(upstream, commit):
    listing = run("git", "--no-replace-objects", "ls-tree", commit, "--", *REPLAY_INPUTS, cwd=upstream)
    require(digest(listing) == REPLAY_TREE, "Qleisli inputs changed since the qlidoc replay")


def prepare(args):
    from qrate_project import audit
    from release_version import RegistryVersions

    upstream = args.upstream_root.resolve(strict=True)
    work = args.work.resolve()
    expected = check_hex(args.archive_sha256, 64)
    tree = clean(ROOT, args.companion)
    peer_tree = clean(upstream, args.upstream)
    check_replay_inputs(upstream, args.upstream)
    pin = (upstream / ".github/ci/qleisli-companion.toml").read_bytes()
    check_peer(tomllib.loads(pin.decode()), args.companion)
    fixture = "tests/fixtures/source_edit_v1/cases.json"
    require((ROOT / fixture).read_bytes() == (upstream / fixture).read_bytes(), "Source edit vectors differ")
    require(not work.is_relative_to(ROOT) and not work.is_relative_to(upstream), "Use a separate work directory")
    work.mkdir()
    # Only the exact peer selected above supplies the support crate recipe.
    sys.path.insert(0, str(upstream / "scripts"))
    from check_distribution import extract_checked, verify_extracted_source
    from check_qlirgo_support import WORKSPACES, linked_lock, linked_manifest, support_pin, verify_resolution
    from stage_qlirgo_support import support_files, verify_package, verify_v033_unix_pins

    require(support_pin(pin, VERSION) == companion(args.companion), "Upstream selected another pair")
    require(set(WORKSPACES) == set(LOCKS), "Different support workspace inventory")
    audit(ROOT, versions=RegistryVersions(VERSION, VERSION))
    files, receipt = support_files(upstream, args.upstream)
    require(receipt["product_version"] == VERSION and receipt["source_tree"] == peer_tree
            and receipt["source_commit"] == args.upstream, "Unexpected support source identity")
    staged = work / "source"
    extract_checked(files, staged)
    run("cargo", "+1.99.1", "package", "--locked", "--no-verify", cwd=staged)
    archive = (staged / "target/package/qleisli-tooling-0.3.5.crate").read_bytes()
    require(digest(archive) == expected, "Packaged support digest differs from the reviewed candidate")
    packaged = verify_package(archive, files, VERSION)
    package = work / "support"
    extract_checked(packaged, package)
    cargo_home = work / "cargo"
    cargo_home.mkdir()
    (cargo_home / "config.toml").write_text(
        '[patch.crates-io]\nqleisli-tooling = { path = ' + json.dumps(str(package)) + ' }\n'
    )
    cargo = ["cargo", "+" + args.toolchain]
    env = dict(os.environ, CARGO_HOME=str(cargo_home))
    evidence = work / "evidence"
    evidence.mkdir()
    for workspace, expected_lock in LOCKS.items():
        root = ROOT / workspace
        manifest = (root / "Cargo.toml").read_text()
        data = tomllib.loads(manifest)
        lock = (root / "Cargo.lock").read_bytes()
        require(data["package"]["publish"] is False and data["package"]["version"] == VERSION
                and digest(lock) == expected_lock, "Wrong companion inputs in " + workspace)
        verify_v033_unix_pins(data, lock, companion=workspace)
        _, old = linked_manifest(manifest, workspace, VERSION, package)
        require(linked_lock(lock, old, VERSION, packaged["Cargo.lock"].data) == lock,
                "Unexpected support lock rewrite")
        run(*cargo, "fetch", "--locked", cwd=root, env=env)
        raw = run(*cargo, "metadata", "--frozen", "--all-features", "--format-version=1", cwd=root, env=env)
        metadata = json.loads(raw)
        verify_resolution(metadata, package, VERSION)
        local = [p["name"] for p in metadata["packages"] if p["source"] is None]
        require(sorted(local) == sorted([data["package"]["name"], "qleisli-tooling"]), "Unexpected local package")
        require(not any("gmp" in p["name"].lower() or p.get("links") == "gmp" for p in metadata["packages"]),
                "Unexpected GMP dependency in the source companion")
        require((root / "Cargo.lock").read_bytes() == lock, "Cargo changed the original lock")
        (evidence / (data["package"]["name"] + ".json")).write_bytes(raw)
    verify_extracted_source(packaged, package)
    clean(ROOT, args.companion)
    clean(upstream, args.upstream)
    result = {
        "companion": companion(args.companion), "companion_tree": tree, "upstream": args.upstream,
        "upstream_tree": peer_tree, "tooling_crate_sha256": expected,
        "rustc": run("rustc", "+" + args.toolchain, "-vV").decode(),
    }
    (evidence / "selection.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


def exercise(args):
    from distribution import archive_files, verify_installation, write_archive
    from release_version import RegistryVersions
    from verify_release import PRODUCT_VERSION, native_environment, verify_source_pair

    work = args.work.resolve(strict=True)
    evidence = work / "evidence"
    selection = json.loads((evidence / "selection.json").read_bytes())
    require(PRODUCT_VERSION == VERSION, "Only the unpublished 0.3.5 pair is supported")
    require(clean(ROOT, selection["companion"]["commit"]) == selection["companion_tree"], "Wrong trial source")
    versions = RegistryVersions(VERSION, VERSION)
    checker, _ = native_environment()
    kernel = digest(checker.read_bytes())

    def verify_runtime(directory):
        verify_source_pair(ROOT, directory, work / "support")

    binaries = args.bin_dir.resolve(strict=True)
    verify_runtime(binaries)
    path = write_archive(ROOT, binaries, args.target, work / "artifacts")
    files = archive_files(ROOT, path, args.target)
    require(all((binaries / name[4:]).read_bytes() == content
                for name, content in files.items() if name.startswith("bin/")), "Archive executables differ")
    archive_digest = digest(path.read_bytes())
    verify_installation(ROOT, path, args.target, versions, verify_runtime)
    require(digest(path.read_bytes()) == archive_digest and digest(checker.read_bytes()) == kernel,
            "The checker or companion changed during the installation trial")
    clean(ROOT, selection["companion"]["commit"])
    result = {
        "selection": selection, "target": args.target, "checker_sha256": kernel,
        "archive": path.name, "archive_sha256": archive_digest,
        "files": {name: digest(content) for name, content in sorted(files.items())},
        "installation": "temporary prefix, local installer responses, explicit external checker",
        "publication": False,
    }
    (evidence / "installation.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    operations = parser.add_subparsers(required=True)
    prepare_args = operations.add_parser("prepare")
    prepare_args.add_argument("--upstream-root", type=Path, required=True)
    prepare_args.add_argument("--companion", required=True)
    prepare_args.add_argument("--upstream", required=True)
    prepare_args.add_argument("--archive-sha256", required=True)
    prepare_args.add_argument("--toolchain", choices=["1.85.0", "1.99.1"], required=True)
    prepare_args.set_defaults(run=prepare)
    trial_args = operations.add_parser("exercise")
    trial_args.add_argument("--bin-dir", type=Path, required=True)
    trial_args.add_argument("--target", required=True)
    trial_args.set_defaults(run=exercise)
    for subparser in (prepare_args, trial_args):
        subparser.add_argument("--work", type=Path, required=True)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
