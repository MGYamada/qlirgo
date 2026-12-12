#!/usr/bin/env python3
"""Replay qrate versioning against the pinned Git-backed example release."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
from typing import NamedTuple


EXAMPLE_URL = "https://github.com/Qleisli/example.git"
EXAMPLE_VERSION = "0.1.0"
EXAMPLE_COMMIT = "8b176bc06de450383d666fc109b6ae024643430d4edc694d22bbd562eb5a96ad"
CANDIDATE_VERSION = "0.1.1-rc.1"
WORKFLOW = Path(".github/workflows/ci.yml")
MANIFEST = "Qlirgo.toml"
SIGNER = "qrate-version-test@example.invalid"
GIT = ("git", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgSign=false",
       "-c", "tag.gpgSign=false", "-c", "user.name=Qrate version test", "-c", f"user.email={SIGNER}")


class BuildIdentity(NamedTuple):
    input_id: str
    source_id: str
    record: bytes


def require(condition, message):
    if not condition:
        raise ValueError(message)


def run(directory, *args, check=True):
    result = subprocess.run(args, cwd=directory, capture_output=True, text=True, timeout=180,
                            env=dict(os.environ, GIT_TERMINAL_PROMPT="0", LC_ALL="C"))
    if check:
        require(result.returncode == 0,
                f"{' '.join(map(str, args))} exited with {result.returncode}\n"
                f"{result.stdout}{result.stderr}")
    return result


def git(directory, *args):
    return run(directory, *GIT, *args).stdout.strip()


def release_matches(directory, tag, pinned):
    return (git(directory, "rev-parse", "--show-object-format=storage") == "sha256"
            and git(directory, "rev-parse", "--verify", f"{tag}^{{commit}}") == pinned)


def tag_signature(directory, tag):
    require(git(directory, "cat-file", "-t", tag) == "tag", f"{tag} must be an annotated tag")
    signature = git(directory, "for-each-ref", "--format=%(contents:signature)", tag)
    if not signature:
        return "unsigned"
    git(directory, "verify-tag", tag)
    return "verified"


def verify_signed_tag_probe(directory, work):
    key = work / "signature-probe"
    signers = work / "allowed-signers"
    run(work, "ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key)
    git(directory, "-c", "gpg.format=ssh", "-c", f"user.signingKey={key}",
        "tag", "-s", "signature-probe", "-m", "Disposable signature check")
    tag = "refs/tags/signature-probe"
    require(git(directory, "for-each-ref", "--format=%(contents:signature)", tag),
            "The signature probe must contain a signature")
    git(directory, "config", "--local", "gpg.ssh.allowedSignersFile", signers)
    signers.touch()
    try:
        tag_signature(directory, tag)
    except ValueError:
        pass
    else:
        raise ValueError("An unknown SSH signing key was accepted")
    public_key = key.with_suffix(".pub").read_text(encoding="utf-8").strip()
    signers.write_text(f"{SIGNER} {public_key}\n", encoding="utf-8")
    require(tag_signature(directory, tag) == "verified", "The trusted SSH signature was refused")


def qlirgo(binary, directory, command, *args):
    envelope = json.loads(run(directory, binary, command, *args, "--format=json").stdout)
    require(envelope.get("format") == "qlirgo.result" and envelope.get("version") == 2
            and envelope.get("command") == command and envelope.get("outcome") == "ok",
            f"Unexpected qlirgo {command} response: {envelope}")
    return envelope["result"]


def expect_version(binary, directory, version):
    result = qlirgo(binary, directory, "metadata")
    require(result["qrate"] == {"name": "example", "edition": "2026", "version": version},
            f"qlirgo metadata did not report example {version}")


def build(binary, directory, version):
    result = qlirgo(binary, directory, "build")
    require(result["qleisli_check"]["status"] == "passed" and result["native_decisions"]["complete"],
            "The example build must run the native source checks")
    artifact = directory / result["artifact_path"]
    raw_record = (artifact / "build-record.json").read_bytes()
    record = json.loads(raw_record)
    require(record["qrate"] == {"name": "example", "version": version}
            and record["input_id"] == result["input_id"]
            and re.fullmatch(r"sha256:[0-9a-f]{64}", result["input_id"]),
            "The build record must bind the qrate version and SHA-256 input identity")
    snapshot = artifact / "snapshot"
    require((snapshot / MANIFEST).read_bytes() == (directory / MANIFEST).read_bytes()
            and not (snapshot / WORKFLOW).exists(), "Unexpected files in the example snapshot")
    return BuildIdentity(result["input_id"], result["source_id"], raw_record)


def verify(binary, work):
    example = work / "example"
    tag = f"refs/tags/v{EXAMPLE_VERSION}"
    git(work, "init", "--quiet", "--object-format=sha256", example)
    git(example, "-c", "protocol.version=2", "fetch", "--no-tags", "--depth=1",
        EXAMPLE_URL, f"{tag}:{tag}")
    require(release_matches(example, tag, EXAMPLE_COMMIT), "The published example tag differs from its pin")
    print(f"Qleisli/example v{EXAMPLE_VERSION} at {EXAMPLE_COMMIT}, tag {tag_signature(example, tag)}", flush=True)
    git(example, "checkout", "--quiet", "-b", "version-probe", EXAMPLE_COMMIT)
    expect_version(binary, example, EXAMPLE_VERSION)
    stable = build(binary, example, EXAMPLE_VERSION)

    with (example / WORKFLOW).open("ab") as workflow:
        workflow.write(b"\n# Disposable qrate version test.\n")
    git(example, "add", WORKFLOW)
    git(example, "commit", "--quiet", "-m", "Change a tracked file outside qrate inputs")
    workflow_commit = git(example, "rev-parse", "HEAD")
    require(workflow_commit != EXAMPLE_COMMIT
            and git(example, "diff", "--name-only", EXAMPLE_COMMIT, workflow_commit) == str(WORKFLOW)
            and build(binary, example, EXAMPLE_VERSION) == stable,
            "The workflow edit must change the Git commit and preserve the qrate build")

    manifest = example / MANIFEST
    original = manifest.read_bytes()
    preview = qlirgo(binary, example, "set-version", CANDIDATE_VERSION, "--dry-run")
    require(preview == {"manifest": MANIFEST, "previous_version": EXAMPLE_VERSION,
                        "version": CANDIDATE_VERSION, "dry_run": True, "written": False}
            and manifest.read_bytes() == original and not git(example, "status", "--porcelain"),
            "The version preview must preserve the manifest bytes and clean Git state")
    update = qlirgo(binary, example, "set-version", CANDIDATE_VERSION)
    expected = original.replace(f'version = "{EXAMPLE_VERSION}"'.encode(),
                                f'version = "{CANDIDATE_VERSION}"'.encode(), 1)
    require(update == dict(preview, dry_run=False, written=True)
            and manifest.read_bytes() == expected and git(example, "diff", "--name-only") == MANIFEST,
            "The version update must edit only the qrate version literal")
    git(example, "add", MANIFEST)
    git(example, "commit", "--quiet", "-m", "Update the disposable candidate version")
    candidate_commit = git(example, "rev-parse", "HEAD")
    candidate_tag = f"refs/tags/v{CANDIDATE_VERSION}"
    git(example, "tag", "-a", f"v{CANDIDATE_VERSION}", "-m", "Disposable candidate")
    expect_version(binary, example, CANDIDATE_VERSION)
    candidate = build(binary, example, CANDIDATE_VERSION)
    require(candidate_commit != workflow_commit and candidate.input_id != stable.input_id
            and candidate.source_id == stable.source_id,
            "The prerelease must have a new Git and qrate input identity with the same source identity")
    unchanged = qlirgo(binary, example, "set-version", CANDIDATE_VERSION)
    require(unchanged == dict(update, previous_version=CANDIDATE_VERSION, written=False)
            and not git(example, "status", "--porcelain"), "Writing the same version must be a no-op")

    replica = work / "replica"
    git(work, "clone", "--quiet", "--no-local", "--no-checkout", example, replica)
    for ref, commit, version, expected_build in (
        (candidate_tag, candidate_commit, CANDIDATE_VERSION, candidate),
        (tag, EXAMPLE_COMMIT, EXAMPLE_VERSION, stable),
    ):
        require(release_matches(replica, ref, commit), f"The fresh clone must preserve {ref}")
        git(replica, "checkout", "--quiet", "--detach", commit)
        require(build(binary, replica, version) == expected_build,
                f"The fresh clone must reproduce the build record for {ref}")

    git(replica, "tag", "-a", "moved-probe", candidate_commit, "-m", "Disposable tag")
    require(release_matches(replica, "refs/tags/moved-probe", candidate_commit)
            and tag_signature(replica, "refs/tags/moved-probe") == "unsigned",
            "The unsigned probe tag must bind its original commit")
    git(replica, "tag", "-fa", "moved-probe", EXAMPLE_COMMIT, "-m", "Different commit")
    require(not release_matches(replica, "refs/tags/moved-probe", candidate_commit),
            "A tag with a different target must fail its pinned release binding")
    verify_signed_tag_probe(replica, work)

    sha1 = work / "sha1-control"
    sha1.mkdir()
    git(replica, "checkout-index", "--all", f"--prefix={sha1}/")
    git(sha1, "init", "--quiet", "--object-format=sha1")
    git(sha1, "add", "--all")
    git(sha1, "commit", "--quiet", "-m", "Copy the published qrate as a SHA-1 control")
    git(sha1, "tag", "-a", f"v{EXAMPLE_VERSION}", "-m", "Disposable SHA-1 tag")
    sha1_commit = git(sha1, "rev-parse", "HEAD")
    require(len(sha1_commit) == 40 and not release_matches(sha1, tag, sha1_commit),
            "A SHA-1 tag must fail Git-backed release verification")
    require(build(binary, sha1, EXAMPLE_VERSION) == stable,
            "The SHA-1 control must reproduce the same declared qrate inputs")
    cross_format = run(sha1, *GIT, "fetch", "--no-tags", example, "HEAD", check=False)
    require(cross_format.returncode != 0 and "mismatched algorithms" in cross_format.stderr,
            f"A direct fetch into the SHA-1 control must reject the SHA-256 repository: {cross_format.stderr}")
    print("Example version, release pin, input identity, clone and signature checks passed", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qlirgo", required=True, type=Path)
    args = parser.parse_args()
    with TemporaryDirectory(prefix="qlirgo-example-version-") as directory:
        verify(args.qlirgo.resolve(strict=True), Path(directory))


if __name__ == "__main__":
    main()
