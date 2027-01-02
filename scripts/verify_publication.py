#!/usr/bin/env python3
"""Bind the published tag, registry archives and binary inventory to one review."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

from distribution import verify_published_assets
from qleisli_dependency import SUPPORT_NAME, check_declaration
from release_version import is_prerelease, release_order


# Only these pre-registry releases need their own historical verification code.
HISTORICAL_COMMITS = {
    "0.3.0-alpha": "39c150e3bd088a988f2074f39b9f9a03c0be4b3d",
    "0.3.0-beta": "f4a82e76ea59433bf63e2d6d701515114e410de5",
    "0.3.0": "9cd03f101bd00eb159b81f325d6bdf198c57f85e",
    "0.3.1": "6a66ec45a68c20a87d29519c982871e09457dd51",
}

# Recorded at publication. SHA256SUMS covers the three archives and install.sh.
REVIEWED_032 = {
    "qlirgo_commit": "1c9d0e07290b3e7f1694e2d09518eae8199f451c",
    "qlirgo_sha256": "f4451146b585dcaa859228e42b576c95987d84be5987de236f7698550a90be06",
    "support_sha256": "7a309f2b0107dd2e3ccb41538e50c8f618f4df06389b3963c59db88c0f87ca93",
    "checksums_sha256": "80aa2bbd9840a41ef4c628ec6d62c379770421fc5d00b25715c5c733152aeb12",
}


# The first signed release predates scripts/release-signers. Keep its trust
# root independent of the current checkout, including during a key rotation.
BOOTSTRAP_SIGNERS = (
    b'qlirgo-release namespaces="git" ssh-ed25519 '
    b'AAAAC3NzaC1lZDI1NTE5AAAAIIgpL5lRlKjySpUjmNvGUZDcG2wQDcYWI7w2sracpb9K\n'
)
# First version carrying each independently reviewed inventory. A new file
# may authorize the NEXT release, never the tag that introduces it.
SIGNER_INVENTORIES = {
    "0.3.4": "8ab9c5f0060eddbc0954b94fadaf7c862b3e761fc56a8a6a72c6ac8bbe6174b0",
}
# Pin published tag objects, never an untrusted enumeration of local tags.
# Append a reviewed release here before using it as a predecessor.
SIGNED_RELEASES = {
    "0.3.4": "c20ab5554ca20adcec4218ac1c89dc1f9d5e853d",
    "0.3.5": "f45b0c1e29b7b5a1bf4844133d81dcf79d03bb5d",
    "0.3.6": "8b6a3160627124b6273c032c6ede4802c2c872aa",
}


def signer_digest(version):
    ranges = [v for v in SIGNER_INVENTORIES if release_order(v) <= release_order(version)]
    return SIGNER_INVENTORIES[max(ranges, key=release_order)] if ranges else None


def check_signed_object(repository, version, commit, signers):
    """Read the next signer set only after verifying the tag with the prior one."""
    ref = f"refs/tags/v{version}"
    git = ["git", "--no-replace-objects"]
    oid = subprocess.check_output([*git, "show-ref", "--verify", "--hash", ref],
                                  cwd=repository, text=True).strip()
    if version in SIGNED_RELEASES and oid != SIGNED_RELEASES[version]:
        raise ValueError("Release tag object differs from the reviewed publication")
    if subprocess.check_output([*git, "cat-file", "-t", oid], cwd=repository) != b"tag\n":
        raise ValueError("Expected an annotated release tag")
    tag = subprocess.check_output([*git, "cat-file", "tag", oid], cwd=repository)
    if not tag.startswith(f"object {commit}\ntype commit\ntag v{version}\n".encode()):
        raise ValueError("Wrong release tag name or direct commit")
    markers = re.findall(rb"^-----BEGIN (.*SIGNATURE|PGP MESSAGE)-----$", tag, re.MULTILINE)
    if markers != [b"SSH SIGNATURE"]:
        raise ValueError("Expected a single SSH signature on the release tag")
    with tempfile.TemporaryDirectory() as directory:
        allowed = Path(directory).resolve() / "allowed"
        allowed.write_bytes(signers)
        check = subprocess.run([*git, "-c", "gpg.ssh.program=ssh-keygen",
                                "-c", f"gpg.ssh.allowedSignersFile={allowed}",
                                "-c", "gpg.minTrustLevel=fully", "verify-tag", "--raw", oid],
                               cwd=repository, capture_output=True)
    if check.returncode:
        raise ValueError("Release tag signature did not verify against the pinned signers")
    digest = signer_digest(version)
    if digest is None:
        return signers
    inventory = subprocess.check_output(
        [*git, "show", f"{commit}:scripts/release-signers"], cwd=repository)
    if hashlib.sha256(inventory).hexdigest() != digest:
        raise ValueError("Release signer inventory differs from the reviewed pin")
    return inventory


def verify_signature(repository, version, commit):
    """Verify the preceding signed inventories, independently of --previous."""
    signers = BOOTSTRAP_SIGNERS
    git = ["git", "--no-replace-objects"]
    previous = None
    for release in sorted(SIGNED_RELEASES, key=release_order):
        if release_order(release) >= release_order(version):
            break
        parent = subprocess.check_output(
            [*git, "rev-parse", "--verify", SIGNED_RELEASES[release] + "^{commit}"],
            cwd=repository, text=True).strip()
        if previous and subprocess.run([*git, "merge-base", "--is-ancestor", previous, parent],
                                       cwd=repository).returncode:
            raise ValueError("Signed inventories are outside the release history")
        signers = check_signed_object(repository, release, parent, signers)
        previous = parent
    if previous and subprocess.run([*git, "merge-base", "--is-ancestor", previous, commit],
                                   cwd=repository).returncode:
        raise ValueError("The preceding signer inventory is outside the release history")
    check_signed_object(repository, version, commit, signers)


def tagged_release(repository, version):
    """Read the tagged manifest without checking out or importing tagged code."""
    release_order(version)
    commit = subprocess.check_output(
        ["git", "--no-replace-objects", "rev-parse", "--verify", f"refs/tags/v{version}^{{commit}}"],
        cwd=repository, text=True,
    ).strip()
    if subprocess.run(["git", "--no-replace-objects", "merge-base", "--is-ancestor", commit, "HEAD"], cwd=repository).returncode:
        raise ValueError("The release tag is outside the verifier's history")
    expected = REVIEWED_032["qlirgo_commit"] if version == "0.3.2" else HISTORICAL_COMMITS.get(version)
    if expected and commit != expected:
        raise ValueError("The release tag differs from the recorded publication")
    manifest = tomllib.loads(subprocess.check_output(["git", "--no-replace-objects", "show", f"{commit}:Cargo.toml"],
                                                     cwd=repository, text=True))
    package = manifest["package"]
    if package["name"] != "qlirgo" or package["version"] != version:
        raise ValueError("Tagged Cargo.toml differs from the requested qlirgo version")
    # Only known unsigned releases with an exact historical commit have an exception.
    if expected is None:
        verify_signature(repository, version, commit)
    return commit, manifest


def linked_support_version(manifest):
    pin = manifest["workspace"]["dependencies"]["qleisli"]["version"]
    version = pin.removeprefix("=")
    release_order(version)
    check_declaration(manifest, SUPPORT_NAME, version)
    return version


def bind_tag(version, previous, commit, supplied):
    registry = release_order(version) >= release_order("0.3.2")
    if version == "0.3.2":
        previous = previous or "0.3.1"
    if previous and release_order(previous) >= release_order(version):
        raise ValueError("The previous release must be older than the target release.")
    outputs = dict(registry="true" if registry else "false", previous=previous, commit=commit)
    if not registry:
        if HISTORICAL_COMMITS.get(version) != commit:
            raise ValueError("Historical verification requires a recorded release commit")
        if any(supplied.values()):
            raise ValueError("Registry review inputs require qlirgo 0.3.2 or later")
        return outputs
    for key, recorded in REVIEWED_032.items():
        value = supplied.get(key)
        if version == "0.3.2":
            if value and value != recorded:
                raise ValueError(f"{key} differs from the published 0.3.2 record")
            value = recorded
        if not re.fullmatch("[0-9a-f]{%d}" % len(recorded), value or ""):
            raise ValueError(f"Supply the reviewed {key} in lowercase hexadecimal")
        if key == "qlirgo_commit":
            if value != commit:
                raise ValueError("The release tag differs from the reviewed qlirgo commit")
        else:
            outputs[key] = value
    return outputs


def verify_latest(version, previous, latest_tag, before_promotion=False, *, pinned_only=False):
    """Keep public qualification separate from checking a promoted default."""
    release_order(version)
    if pinned_only:
        if before_promotion:
            raise ValueError("Pinned-only and before-promotion checks are mutually exclusive")
        return
    if not latest_tag:
        raise ValueError("Strict verification requires the observed Latest tag")
    if before_promotion:
        retained = {"0.3.3": "0.3.2", "0.3.4": "0.3.3", "0.3.5": "0.3.4", "0.3.6": "0.3.5"}
        if version not in retained or previous != retained[version] or latest_tag != "v" + previous:
            raise ValueError("Before promotion verify the release against its retained default")
    elif (latest_tag == "v" + version) == is_prerelease(version):
        raise ValueError("Latest selection differs from the release channel")


def verify_downloads(version, release, directory, checksums_sha256):
    if (release["tag_name"] != "v" + version or release["draft"] is not False
            or release["prerelease"] is not is_prerelease(version)):
        raise ValueError("Unexpected published release tag or status")
    verify_published_assets(directory, version)
    if release_order(version) < release_order("0.3.2"):
        return
    expected = {path.name for path in directory.iterdir()}
    for asset in release["assets"]:
        name = asset["name"]
        if name not in expected:
            raise ValueError("Unexpected or repeated release asset")
        expected.remove(name)
        path = directory / name
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if (asset["state"] != "uploaded" or asset["size"] != path.stat().st_size
                or asset["digest"] != "sha256:" + digest):
            raise ValueError(f"Published file differs from the GitHub metadata for {name}")
        if name == "SHA256SUMS" and digest != checksums_sha256:
            raise ValueError("SHA256SUMS differs from the reviewed candidate")
    if expected:
        raise ValueError("Incomplete release metadata")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    tag = commands.add_parser("tag")
    tag.add_argument("version")
    tag.add_argument("--source", type=Path, required=True)
    tag.add_argument("--previous", default="")
    for key in REVIEWED_032:
        tag.add_argument("--" + key.replace("_", "-"))
    latest = commands.add_parser("latest")
    latest.add_argument("version")
    latest.add_argument("--previous", required=True)
    latest.add_argument("--latest-tag")
    latest.add_argument("--pinned-only", action="store_true")
    latest.add_argument("--before-promotion", action="store_true")
    assets = commands.add_parser("assets")
    assets.add_argument("version")
    assets.add_argument("--directory", type=Path, required=True)
    assets.add_argument("--metadata", type=Path, required=True)
    assets.add_argument("--checksums-sha256", required=True)
    args = parser.parse_args()
    if args.command == "latest":
        verify_latest(args.version, args.previous, args.latest_tag, args.before_promotion,
                      pinned_only=args.pinned_only)
    elif args.command == "tag":
        commit, manifest = tagged_release(args.source, args.version)
        reviewed = {key: getattr(args, key) for key in REVIEWED_032}
        outputs = bind_tag(args.version, args.previous, commit, reviewed)
        if outputs["registry"] == "true":
            outputs["support_version"] = linked_support_version(manifest)
        if outputs["previous"]:
            outputs["previous_commit"], _ = tagged_release(args.source, outputs["previous"])
        for key, value in outputs.items():
            print(f"{key}={value}")
    else:
        verify_downloads(args.version, json.loads(args.metadata.read_bytes()), args.directory, args.checksums_sha256)


if __name__ == "__main__":
    main()
