#!/usr/bin/env python3
"""Verify a published qlirgo registry build from independently approved package identities."""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tarfile
import tempfile
import tomllib

from qleisli_dependency import (
    REGISTRY, SUPPORT_NAME, check_declaration, locked_checksum, require, support_registry_receipt, unique_object,
    verify_registry_archive,
)
from registry_handoff import TARGETS, capture_tracking, retain_handoff, tracking_required
from release_version import RegistryVersions, add_version_arguments
from verify_release import DEFAULT_VERSIONS, TOOLS, files_under, invoke, sha256

RUST = "1.85.0"


def cargo_toolchain():
    def tool(name):
        result = subprocess.check_output(["rustup", "which", "--toolchain", RUST, name], text=True).strip()
        return Path(result).resolve(strict=True)

    cargo, rustc = tool("cargo"), tool("rustc")
    require(cargo.parent == rustc.parent, "Cargo and rustc must resolve to the same reviewed Rust toolchain")
    return cargo, rustc


def cached_qlirgo(cargo_home, versions):
    registry = cargo_home / "registry"
    basename = f"qlirgo-{versions.qlirgo}"
    archives = sorted((registry / "cache").glob(f"*/{basename}.crate"))
    require(len(archives) == 1, "Expected exactly one cached registry qlirgo archive")
    archive = archives[0]
    return archive, registry / "src" / archive.parent.name / basename


def archive_inputs(source, expected_commit):
    vcs = json.loads((source / ".cargo_vcs_info.json").read_bytes(), object_pairs_hook=unique_object)
    git = vcs["git"]
    require(vcs.get("path_in_vcs") == "" and git.get("sha1") == expected_commit and git.get("dirty", False) is False,
            "qlirgo registry package does not identify the reviewed clean source commit")
    return source / "Cargo.toml"


def installed_tools(prefix, target, compiler, environment, versions=DEFAULT_VERSIONS):
    record = json.loads((prefix / ".crates2.json").read_bytes(), object_pairs_hook=unique_object)
    packages = record["installs"]
    key = f"qlirgo {versions.qlirgo} ({REGISTRY})"
    require(set(packages) == {key}, "Expected one exact crates.io qlirgo installation")
    install = packages[key]
    require(install["target"] == target and install["rustc"] == compiler
            and install["profile"] == "release" and install["version_req"] == "=" + versions.qlirgo
            and sorted(install["bins"]) == sorted(TOOLS),
            "Cargo installation recorded a different version, build or binary set")
    bin_dir = prefix / "bin"
    files = files_under(bin_dir)
    require(set(files) == set(TOOLS), "Registry install did not produce exactly the four companion tools")
    result = {}
    for name in TOOLS:
        envelope = invoke(bin_dir / name, ["--version"], environment, name)
        report = envelope["result"]
        identity = report.get("tool", report)
        digest = sha256(files[name])
        require(envelope["command"] == "version" and (identity["name"], identity["version"]) == (name, versions.qlirgo)
                and identity["qleisli_version"] == versions.support and identity["executable_sha256"] == digest,
                f"{name} does not report the expected executable, product and linked Qleisli version")
        result[name] = dict(sha256=digest, size=len(files[name]))
    require(files_under(bin_dir) == files, "Installed tools changed during identity checks")
    return result


def verify(work, target, qlirgo_commit, qlirgo_sha256, support_sha256, versions=DEFAULT_VERSIONS):
    require(target in TARGETS, "Expected one supported registry build target")
    require(re.fullmatch(r"[0-9a-f]{40}", qlirgo_commit), "Supply the reviewed qlirgo Git commit")
    require(all(re.fullmatch(r"[0-9a-f]{64}", digest) for digest in (qlirgo_sha256, support_sha256)),
            "Supply both approved registry archive SHA-256 digests")

    for parent in (work, *work.parents):
        for name in ("config", "config.toml"):
            path = parent / ".cargo" / name
            require(not path.exists() and not path.is_symlink(), "Cargo configuration above temporary checkout: " + str(path))
    cargo, rustc = cargo_toolchain()
    home = work / "home"
    cargo_home = work / "cargo"
    tmp = work / "tmp"
    prefix = work / "installed"
    for directory in (home, cargo_home, tmp):
        directory.mkdir()
    environment = dict(HOME=str(home), CARGO_HOME=str(cargo_home), RUSTC=str(rustc),
                       PATH=os.pathsep.join((str(cargo.parent), os.defpath)), TMPDIR=str(tmp), LC_ALL="C")
    compiler = subprocess.check_output([rustc, "-vV"], env=environment, cwd=work, text=True)
    require(f"release: {RUST}" in compiler.splitlines() and f"host: {target}" in compiler.splitlines(),
            "The selected Rust toolchain must be the reviewed native MSRV build host")

    def run(*args):
        return subprocess.check_output([cargo, *args], env=environment, cwd=work)

    run("info", "--registry", "crates-io", f"qlirgo@{versions.qlirgo}")
    archive, source = cached_qlirgo(cargo_home, versions)
    files = verify_registry_archive(archive, source, qlirgo_sha256, package="qlirgo crate")
    manifest = archive_inputs(source, qlirgo_commit)
    configuration = tomllib.loads(manifest.read_text(encoding="utf-8"))
    package = configuration["package"]
    require((package["name"], package["version"]) == ("qlirgo", versions.qlirgo),
            "The registry package does not match the requested qlirgo release")
    check_declaration(configuration, SUPPORT_NAME, versions.support)
    require(locked_checksum(manifest, SUPPORT_NAME, versions.support, caller_version=versions.qlirgo) == support_sha256,
            "Support lock checksum differs from the approved registry archive")
    run("fetch", "--locked", "--target", target, "--manifest-path", manifest)
    metadata = json.loads(run("metadata", "--frozen", "--format-version=1", "--filter-platform", target,
                              "--manifest-path", manifest), object_pairs_hook=unique_object)

    def support_receipt():
        return support_registry_receipt(metadata, manifest, cargo_home, support_sha256,
                                        qlirgo_version=versions.qlirgo, support_version=versions.support)

    support = support_receipt()
    run("install", "qlirgo", "--registry", "crates-io", "--version", f"={versions.qlirgo}",
        "--locked", "--bins", "--target", target, "--root", prefix)
    tools = installed_tools(prefix, target, compiler, environment, versions)
    require(verify_registry_archive(archive, source, qlirgo_sha256, package="qlirgo crate") == files
            and support_receipt() == support,
            "Registry build inputs changed during installation")
    report = dict(format="qlirgo.published-registry-build", version=1, qlirgo_version=versions.qlirgo,
                  registry=REGISTRY, target=target, rustc=compiler,
                  host=platform.platform(), qlirgo_commit=qlirgo_commit,
                  qlirgo_archive=dict(sha256=qlirgo_sha256, size=archive.stat().st_size),
                  support=support, installed=tools)
    if tracking_required(versions):
        report["cargo_tracking"] = capture_tracking(prefix, versions, target, compiler)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_version_arguments(parser, DEFAULT_VERSIONS)
    parser.add_argument("--target", required=True, choices=TARGETS)
    parser.add_argument("--qlirgo-commit", required=True)
    parser.add_argument("--qlirgo-sha256", required=True)
    parser.add_argument("--support-sha256", required=True)
    parser.add_argument("--retain-archive", type=Path,
                        help="New tar file for the verified crates, installed tools and build receipt")
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix="qlirgo-published-registry-") as directory:
            work = Path(directory).resolve()
            versions = RegistryVersions(args.qlirgo_version, args.support_version)
            report = verify(work, args.target, args.qlirgo_commit, args.qlirgo_sha256, args.support_sha256, versions)
            if os.environ.get("GITHUB_ACTIONS") == "true":
                report["producer"] = dict(workflow_ref=os.environ["GITHUB_WORKFLOW_REF"],
                                          workflow_sha=os.environ["GITHUB_WORKFLOW_SHA"],
                                          run_id=int(os.environ["GITHUB_RUN_ID"]),
                                          attempt=int(os.environ["GITHUB_RUN_ATTEMPT"]))
            if args.retain_archive is not None:
                archive, _ = cached_qlirgo(work / "cargo", versions)
                report["handoff"] = retain_handoff(args.retain_archive, report, archive.parent,
                                                    work / "installed/bin", versions)
    except (KeyError, OSError, RuntimeError, ValueError, subprocess.SubprocessError, tarfile.TarError) as error:
        parser.exit(1, f"Published registry build verification failed: {error}\n")
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
