"""Compare unpublished source builds and local installs before the registry transition.

Run from the disposable stage_v036.py checkout. The native binaries are real.
Only the signed workflow requests, downloads and observation records are simulated.
"""

import argparse
from functools import partial
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from source036 import PEER, VERSION, extract, git, sha
from check_installer036 import check
from compare_builds036 import build_environment, compare
from distribution import PRODUCT_VERSION, TARGETS, TOOLS, verify_installation, write_archive
from qleisli_dependency import package_files, verify_registry_archive
from release_version import RegistryVersions
from stage_v036 import LOCKS, require, stage
from verify_release import invoke


def package(root, upstream):
    from check_distribution import extract_checked
    from stage_qlirgo_support import verify_package
    from stage_v036_support import projection

    files, selection = projection(upstream)
    source = root / "support"
    extract_checked(files, source)
    env = build_environment(root, source, False)
    subprocess.run(["cargo", "package", "--frozen", "--no-verify"], cwd=source, env=env, check=True)
    crate = root / "target" / "package" / f"qleisli-tooling-{VERSION}.crate"
    data = crate.read_bytes()
    verified = verify_package(data, files, VERSION)
    require(len(verified) == 311 and selection["version"] == VERSION, "different support package")
    selection.update(archive_sha256=sha(data), packaged_files=len(verified))
    return crate, verified, selection


def linked(root, source, selected, *, support, remap=False):
    """Keep the dependency under each fresh workspace so Cargo can use a relative source identity."""
    from check_distribution import extract_checked

    crate, files, receipt = support
    require(selected["version"] == selected["support"] == VERSION and selected["lock"] == LOCKS["."]
            and not selected["staged"] and selected["tag"] is None, "expected matched unpublished inputs")
    directory = source / f"qleisli-tooling-{VERSION}"
    extract_checked(files, directory)
    verified = verify_registry_archive(crate, directory, receipt["archive_sha256"], package="unpublished support")
    cargo = ["cargo", "--config", "patch.crates-io.qleisli-tooling.path=" + json.dumps(str(directory))]
    env = build_environment(root, source, remap)
    metadata = json.loads(subprocess.check_output([*cargo, "metadata", "--frozen", "--format-version=1"],
                                                  cwd=source, env=env))
    dep, = [p for p in metadata["packages"] if p["name"] == "qleisli-tooling"]
    require(dep["version"] == VERSION and dep["source"] is None
            and Path(dep["manifest_path"]) == directory / "Cargo.toml", "different support resolution")
    locked, = [p for p in tomllib.loads((source / "Cargo.lock").read_text())["package"]
               if p["name"] == "qleisli-tooling"]
    require(locked["version"] == VERSION and "source" not in locked and "checksum" not in locked,
            "expected a locked local dependency")
    require(package_files(directory) == verified, "support changed during resolution")
    selected.update(support_archive=receipt["archive_sha256"], support_commit=receipt["commit"])
    return cargo, env


def exercise(source, target, archive, binaries):
    """Verify actual installed bytes and structured version output with local fixture responses."""
    checks = []

    def check_bin(directory):
        for name, data in binaries.items():
            executable = directory / name
            require(executable.read_bytes() == data, "different installed tool: " + name)
            report = invoke(executable, ["--version"], dict(os.environ, PATH=""), name)
            tool = report["result"].get("tool", report["result"])
            require(report["format"] == name + ".result" and report["command"] == "version"
                    and tool["name"] == name and tool["version"] == tool["qleisli_version"] == VERSION
                    and tool["executable_sha256"] == "sha256:" + sha(data), "different executable report")
        checks.append({name: sha(data) for name, data in binaries.items()})

    verify_installation(source, archive, target, RegistryVersions(VERSION, VERSION), check_bin)
    require(len(checks) == 2 and checks[0] == checks[1], "missing archive or installer verification")
    return checks[1]


def build(root, commit, target, remap, support):
    source = root / "input"
    selected = extract(source, commit)
    cargo, env = linked(root, source, selected, support=support, remap=remap)
    command = [*cargo, "build", "--frozen", "--release", "--bins", "--target", target, "-v"]
    process = subprocess.run(command, cwd=source, env=env, stderr=subprocess.PIPE, text=True)
    if process.returncode:
        # Retain diagnostics, never dump Cargo's entire verbose environment.
        print("\n".join(s for s in process.stderr.splitlines() if s.startswith("error"))[-2000:],
              file=sys.stderr)
        raise ValueError("source build failed")
    metadata = {}
    for line in process.stderr.splitlines():
        match = re.search(r"--crate-name ([a-zA-Z0-9_]+) .*? -C metadata=([a-f0-9]+)", line)
        if match and match[1] in {*TOOLS, "qleisli_tooling", "qlirgo_tools"}:
            require(match[1] not in metadata, "duplicate build metadata")
            metadata[match[1]] = match[2]
    require(set(metadata) == {*TOOLS, "qleisli_tooling", "qlirgo_tools"}, "missing build metadata")
    require(sha((source / "Cargo.lock").read_bytes()) == selected["lock"], "different build lock")
    verify_registry_archive(support[0], source / f"qleisli-tooling-{VERSION}", selected["support_archive"])
    release = root / "target" / target / "release"
    binaries = {name: (release / name).read_bytes() for name in TOOLS}
    archive = write_archive(source, release, target, root / "artifacts")
    installed = exercise(source, target, archive, binaries)
    return selected, binaries, dict(metadata=metadata, archive=sha(archive.read_bytes()), installed=installed)


def compare_pair(root, commit, target, remap, support):
    left, right = [root / name for name in ("first", "other")]
    one, a, first = build(left, commit, target, remap, support)
    two, b, second = build(right, commit, target, remap, support)
    require(one == two, "source or support changed across builds")
    tools = {name: compare(a[name], b[name], left, right) for name in TOOLS}
    return dict(selection=one, remap=remap, first=first, second=second, tools=tools,
                same_build=all(item["identical"] for item in tools.values()),
                same_archive=first["archive"] == second["archive"], shared_cache=False,
                installed_qualified=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("controller")
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("output", type=Path)
    options = parser.parse_args()
    upstream = options.upstream.resolve(strict=True)
    sys.path.insert(0, str(upstream / "scripts"))
    from v036_review import encode, identity

    require(PRODUCT_VERSION == VERSION and not git("status", "--porcelain"),
            "use a clean unpublished companion checkout")
    commit = git("rev-parse", "HEAD")
    require(stage(PEER, options.controller) == commit, "unexpected companion source transition")
    rustc = subprocess.check_output(["rustc", "-vV"], text=True).strip()
    cargo = subprocess.check_output(["cargo", "-V"], text=True).strip()
    host, = re.findall(r"^host: (.+)$", rustc, re.M)
    expected = options.target.replace("-linux-musl", "-linux-gnu")
    require(host == expected and rustc.startswith("rustc 1.99.1 ") and cargo.startswith("cargo 1.99.1 "),
            "different Rust toolchain or runner architecture")
    controller = subprocess.check_output(["git", "--no-replace-objects", "rev-parse", "HEAD"],
                                         cwd=upstream, text=True).strip()
    require(not subprocess.check_output(["git", "status", "--porcelain"], cwd=upstream),
            "expected a clean upstream controller")
    options.output.mkdir(parents=True)

    def save(name, report):
        with (options.output / name).open("xb") as out:
            out.write(encode(report))
        return identity(report)

    with tempfile.TemporaryDirectory() as tmp:
        support = package(Path(tmp).resolve(), upstream)
        pins = dict(qleisli_controller=controller, qlirgo_controller=options.controller,
                    qleisli=support[2]["commit"], qlirgo=commit)
        helper, plans, recovery = check(commit, with_recovery=True, revisions=pins,
                                        link=partial(linked, support=support),
                                        targets=tuple(dict.fromkeys([host, options.target])))
        records = {k: save(k, obj) for k, obj in (("plans.json", plans), ("installer.json", helper),
                                                  ("recovery.json", recovery))}
        comparisons = []
        for remap in (False, True):
            with tempfile.TemporaryDirectory() as pair:
                result = compare_pair(Path(pair).resolve(), commit, options.target, remap, support)
                require(result["selection"] == helper["selection"], "different source for installer and builds")
                comparisons.append(result)
                print("remap", remap, "tools", sum(v["identical"] for v in result["tools"].values()),
                      "archive", result["same_archive"], flush=True)
        require(not git("status", "--porcelain"), "changed rehearsal checkout")
        save("source.json", dict(format="qlirgo.v036-unpublished-source", version=1, revisions=pins,
             target=options.target, support=support[2], rustc=rustc, cargo=cargo, records=records,
             strip=os.environ.get("CARGO_PROFILE_RELEASE_STRIP", "manifest"),
             deployment_target=os.environ.get("MACOSX_DEPLOYMENT_TARGET"),
             comparisons=comparisons, fixture_installations=True, installed_qualified=False,
             release_authority=False))


if __name__ == "__main__":
    main()
