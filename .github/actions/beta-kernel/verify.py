"""Bind the official Qleisli kernel and crate to the locked compiler sources."""
import hashlib
import json
from pathlib import Path
import platform
import re
import sys
import tarfile
import tomllib

HOSTS = {("Linux", "x86_64"): "x86_64-unknown-linux-gnu",
         ("Darwin", "arm64"): "aarch64-apple-darwin"}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def association(source, work, lock, commit):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("Expected the exact published Qleisli tag commit")
    package = tomllib.loads((source / "Cargo.toml").read_text())["package"]
    version = package["version"]
    if package["name"] != "qleisli" or version not in ("0.3.0", "0.3.1"):
        raise ValueError("Unsupported published Qleisli compiler")
    crate = work / f"qleisli-{version}.crate"
    packages = tomllib.loads(lock.read_text())["package"]
    matching = [entry for entry in packages if entry["name"] == "qleisli"]
    if len(matching) != 1 or matching[0].get("version") != version or (
            matching[0].get("source") != "registry+https://github.com/rust-lang/crates.io-index" or
            matching[0].get("checksum") != digest(crate)):
        raise ValueError("Official Qleisli crate bytes differ from the registry lock")
    vcs = json.loads((source / ".cargo_vcs_info.json").read_bytes())
    if vcs["git"]["sha1"] != commit or vcs["git"].get("dirty", False):
        raise ValueError("Linked crate does not identify the exact published sources")
    return version


def verify(source, work, lock, output, commit, target):
    version = association(source, work, lock, commit)
    if target == "source":
        return
    host = (platform.system(), platform.machine())
    if HOSTS.get(host) != target:
        raise ValueError("Unsupported published Qleisli kernel host")
    prefix = "qleisli-kernel-" + version + "-" + target
    archive = work / (prefix + ".tar.gz")
    checksum = digest(archive)
    line = f"{checksum}  {archive.name}"
    if (work / "SHA256SUMS").read_text().splitlines().count(line) != 1:
        raise ValueError("Unexpected stable kernel archive identity")

    # Only the selected, checksum-verified archive can reach extraction.
    with tarfile.open(archive, "r:gz") as bundle:
        members = bundle.getmembers()
        if len({member.name for member in members}) != len(members) or not all(
            member.isfile() and not Path(member.name).is_absolute()
            and Path(member.name).parts[0] == prefix and ".." not in Path(member.name).parts
            for member in members
        ):
            raise ValueError("Unexpected kernel archive member")
        work = output.parent / prefix
        work.mkdir()
        bundle.extractall(output.parent, filter="data")
    manifest_path = work / "manifest.json"
    manifest = json.loads(manifest_path.read_bytes())
    dist = json.loads((work / "distribution.json").read_bytes())
    if (dist["source_commit"], dist["target"], dist["package_version"], dist["bundle_manifest_sha256"]) != (
            commit, target, version, digest(manifest_path)):
        raise ValueError("Native distribution manifest differs from the selected stable release")
    if (manifest["package_version"], manifest["platform"], manifest["machine"],
            manifest["validation"]["lane"], manifest["validation"]["fresh_replay"]) != (
            version, *host, "full", True) or manifest.get("protocol") != "qleisli.native-result 4":
        raise ValueError("Expected a complete audited native stable release bundle")
    if manifest["toolchain"] != (source / "lean-kernel/lean-toolchain").read_text().strip():
        raise ValueError("Native checker used a different Lean toolchain from the linked source")
    for relative, expected in manifest["sources"].items():
        if digest(source / relative) != expected:
            raise ValueError("Linked source differs from the native release: " + relative)
    for relative, expected in manifest["files"].items():
        if digest(work / relative) != expected:
            raise ValueError("Released kernel payload differs: " + relative)
    work.rename(output)
    print(f"Selected {target} kernel from {commit}, archive SHA-256 {checksum}")


if __name__ == "__main__":
    verify(*(Path(arg) for arg in sys.argv[1:5]), *sys.argv[5:])
