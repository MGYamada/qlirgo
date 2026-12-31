"""Compare clean, frozen builds of the same packaged sources. No installation."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from source036 import VERSION, extract, sha

TOOLS = ("qlirgo", "qlilint", "qlifmt", "qlidoc")


def registry(home, lock):
    """Seed only locked public archives and their sparse index entries. No credentials or sources."""
    registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
    for index in (registry / "index").glob("index.crates.io-*"):
        dest = home / "registry" / "index" / index.name
        cache = home / "registry" / "cache" / index.name
        cache.mkdir(parents=True)
        dest.mkdir(parents=True)
        shutil.copyfile(index / "config.json", dest / "config.json")
        for item in tomllib.loads(lock.read_text())["package"]:
            if "source" not in item:
                continue
            if item["source"] != "registry+https://github.com/rust-lang/crates.io-index":
                raise ValueError("Only the public locked registry is supported")
            name, version = item["name"], item["version"]
            if len(name) < 3:
                prefix = str(len(name))
            elif len(name) == 3:
                prefix = "3/" + name[0]
            else:
                prefix = name[:2] + "/" + name[2:4]
            entry = Path(".cache") / prefix.lower() / name.lower()
            if (index / entry).is_file():
                (dest / entry.parent).mkdir(parents=True, exist_ok=True)
                shutil.copyfile(index / entry, dest / entry)
            archive = registry / "cache" / index.name / f"{name}-{version}.crate"
            if archive.is_file():
                data = archive.read_bytes()
                if sha(data) != item["checksum"]:
                    raise ValueError("Unexpected cached package")
                (cache / archive.name).write_bytes(data)


def build_environment(root, source, remap, shared_cache=False):
    target = root / "target"
    env = dict(os.environ, CARGO_INCREMENTAL="0", CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE="true")
    for key in ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_ENCODED_RUSTFLAGS", "RUSTFLAGS"):
        env.pop(key, None)
    if not shared_cache:
        registry(root / "cargo", source / "Cargo.lock")
        env["CARGO_HOME"] = str(root / "cargo")
    if remap:
        env["CARGO_ENCODED_RUSTFLAGS"] = f"--remap-path-prefix={root}=/build"
    return env


def build(root, commit, tag, remap, shared_cache):
    source = root / "input"
    selection = extract(source, commit, tag)
    target = root / "target"
    env = build_environment(root, source, remap, shared_cache)
    subprocess.run(["cargo", "package", "--frozen", "--no-verify"], cwd=source, env=env, check=True)
    package = target / "package" / f"qlirgo-{VERSION}.crate"
    with tarfile.open(package, "r:gz") as tar:
        tar.extractall(root, filter="data")
    tree = root / f"qlirgo-{VERSION}"
    lock = (tree / "Cargo.lock").read_bytes()
    support, = [dep for dep in tomllib.loads(lock.decode())["package"] if dep["name"] == "qleisli-tooling"]
    if support["version"] != selection["support"]:
        raise ValueError("Unreviewed support crate")
    selection.update(package=sha(package.read_bytes()), support_sha256=support["checksum"], package_lock=sha(lock))
    subprocess.run(["cargo", "build", "--release", "--bins", "--frozen"], cwd=tree, env=env, check=True)
    return selection, {tool: (target / "release" / tool).read_bytes() for tool in TOOLS}


def compare(a, b, left, right):
    # Equal length prefixes keep binary offsets intact. This is diagnostic only.
    def profile(binary, prefix):
        return dict(sha256=sha(binary), bytes=len(binary), path_mentions=binary.count(prefix))

    paths = [os.fsencode(root) for root in (left, right)]
    return dict(first=profile(a, paths[0]), second=profile(b, paths[1]), identical=a == b,
                equal_after_path_replacement=a.replace(paths[0], b"<build>") == b.replace(paths[1], b"<build>"))


def comparison(options, remap):
    with tempfile.TemporaryDirectory() as tmp:
        left, right = [Path(tmp).resolve() / name for name in ("first", "other")]
        one, a = build(left, options.commit, options.tag_object, remap, options.shared_cache)
        two, b = build(right, options.commit, options.tag_object, remap, options.shared_cache)
        if one != two:
            raise ValueError("Package, source or lock changed across clean builds")
        tools = {tool: compare(a[tool], b[tool], left, right) for tool in TOOLS}
        return dict(package=one, remap=remap, shared_cache=options.shared_cache,
                    strip=os.environ.get("CARGO_PROFILE_RELEASE_STRIP", "manifest"),
                    rustc=subprocess.check_output(["rustc", "-vV"], text=True).strip(),
                    cargo=subprocess.check_output(["cargo", "-V"], text=True).strip(),
                    tools=tools, same_build=all(x["identical"] for x in tools.values()),
                    installed_qualified=False)


def compare_settings(options):
    original = comparison(options, options.remap)
    yield original
    if options.also_remap:
        remapped = comparison(options, True)
        for key in ("package", "strip", "rustc", "cargo", "shared_cache"):
            if original[key] != remapped[key]:
                raise ValueError("Different inputs across path settings: " + key)
        yield remapped


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("commit")
    parser.add_argument("--tag-object")
    parser.add_argument("--output", type=Path)
    settings = parser.add_mutually_exclusive_group()
    settings.add_argument("--remap", action="store_true")
    settings.add_argument("--also-remap", action="store_true",
                          help="repeat both clean builds with the same inputs and remapped paths")
    parser.add_argument("--shared-cache", action="store_true")
    options = parser.parse_args()
    reports = []
    for report in compare_settings(options):
        reports.append(report)
        print(json.dumps(report, indent=2, sort_keys=True), flush=True)
    if options.output:
        with options.output.open("x", encoding="utf-8") as out:
            json.dump(reports, out, sort_keys=True, indent=2)
            out.write("\n")


if __name__ == "__main__":
    main()
