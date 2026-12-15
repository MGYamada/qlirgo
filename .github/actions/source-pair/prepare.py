"""Qualify the locked source rehearsal independently of release/registry CI."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

UPSTREAM = Path(".upstream-033").resolve()
COMMIT = "8bb367def720ff1365769667aea0fd0382720be2"
TREE = "5c31870c9976683a6585329335c4f63e3fef7c9c"
ARCHIVE = "1ecb4ad672d0cf490aab93326caf3e02cb76773adf9e4177656d0c7a13e4c02e"
VERSION = "0.3.3"


def run(*args, cwd=Path(".")):
    return subprocess.check_output(args, cwd=cwd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--toolchain", choices=["1.85.0", "1.99.1"], required=True)
    parser.add_argument("--audit", action="store_true")
    args = parser.parse_args()
    if run("git", "rev-parse", "HEAD", cwd=UPSTREAM).decode().strip() != COMMIT or run(
        "git", "status", "--porcelain", cwd=UPSTREAM
    ):
        raise SystemExit("The source lane requires the clean, pinned Qleisli revision")
    sys.path.insert(0, str(UPSTREAM / "scripts"))
    from check_distribution import extract_checked, require, verify_extracted_source
    from check_qlirgo_support import WORKSPACES, linked_lock, linked_manifest, verify_resolution
    from stage_qlirgo_support import support_files, verify_package, verify_v033_unix_pins

    temp = Path(os.environ["RUNNER_TEMP"]).resolve()
    files, receipt = support_files(UPSTREAM, COMMIT)
    require(receipt["source_tree"] == TREE and receipt["product_version"] == VERSION, "Wrong Qleisli tree")
    source = temp / "staged-source"
    extract_checked(files, source)
    run("cargo", "+1.99.1", "package", "--locked", "--no-verify", cwd=source)
    archive = (source / "target/package/qleisli-tooling-0.3.3.crate").read_bytes()
    require(hashlib.sha256(archive).hexdigest() == ARCHIVE, "Wrong staged support archive")
    packaged = verify_package(archive, files, VERSION)
    package = Path(".support-033").resolve()
    extract_checked(packaged, package)
    # The audit action runs in a container with a different workspace mount.
    # Use a relative Cargo path there. Developer tests retain a clean source root.
    config = Path(".cargo") if args.audit else temp / "source-cargo"
    config.mkdir()
    location = package.name if args.audit else str(package)
    (config / "config.toml").write_text(
        '[patch.crates-io]\nqleisli-tooling = { path = ' + json.dumps(location) + ' }\n'
    )
    if not args.audit:
        os.environ["CARGO_HOME"] = str(config)
    print("Qleisli:", COMMIT, TREE, "qleisli-tooling:", ARCHIVE)
    for workspace in WORKSPACES:
        path = Path(workspace)
        manifest = (path / "Cargo.toml").read_text()
        lock = (path / "Cargo.lock").read_bytes()
        data = tomllib.loads(manifest)
        require(data["package"]["publish"] is False, "Source rehearsal must remain unpublished")
        verify_v033_unix_pins(data, lock, companion=workspace)
        _, old = linked_manifest(manifest, workspace, VERSION, package)
        require(linked_lock(lock, old, VERSION, packaged["Cargo.lock"].data) == lock, "Unexpected lock change")
        cargo = ["cargo", "+" + args.toolchain]
        run(*cargo, "fetch", "--locked", cwd=path)
        metadata = json.loads(run(*cargo, "metadata", "--format-version=1", "--all-features", "--frozen", cwd=path))
        verify_resolution(metadata, package, VERSION)
        require(not any("gmp" in p["name"].lower() or p.get("links") == "gmp" for p in metadata["packages"]),
                "Unexpected GMP dependency in the source companion")
        require((path / "Cargo.lock").read_bytes() == lock, "Cargo changed a pinned lock")
        print(workspace, hashlib.sha256(lock).hexdigest())
    verify_extracted_source(packaged, package)
    if not args.audit:
        with Path(os.environ["GITHUB_ENV"]).open("a") as output:
            print(f"CARGO_HOME={config}", file=output)
            print(f"QLEISLI_SOURCE_ROOT={package}", file=output)


if __name__ == "__main__":
    main()
