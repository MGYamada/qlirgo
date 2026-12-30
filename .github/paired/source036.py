"""Extract the exact candidate for isolated, non-publishing pair rehearsals."""

import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib

PEER = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(PEER / "scripts"))
from verify_publication import linked_support_version, tagged_release

VERSION = "0.3.6"
HELPER = "examples/provision_verified_pair.rs"
INSTALLER = "8189d3bb62771ba22e503ecd87335c429156786563e88b2ba5b5d46266bc5f3d"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git(*args):
    return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=PEER).decode().strip()


def replace(file, old, new):
    text = file.read_text()
    if text.count(old) != 1:
        raise ValueError(f"Unexpected candidate version in {file.name}")
    file.write_text(text.replace(old, new))


def extract(destination, commit, tag=None):
    """Use the exact reviewed commit. Never restamp a tagged release or change the helper."""
    if not re.fullmatch("[0-9a-f]{40}", commit) or git("cat-file", "-t", commit) != "commit":
        raise ValueError("Expected a full candidate commit")
    if tag is not None:
        if not re.fullmatch("[0-9a-f]{40}", tag) or git("rev-parse", "refs/tags/v" + VERSION) != tag:
            raise ValueError("Unexpected tag object")
        signed, manifest = tagged_release(PEER, VERSION)
        if signed != commit or linked_support_version(manifest) != VERSION:
            raise ValueError("Wrong signed release or support identity")
    with tempfile.TemporaryDirectory() as tmp:
        archive = Path(tmp) / "candidate.tar"
        git("archive", "--format=tar", "-o", str(archive), commit)
        with tarfile.open(archive, "r:") as tar:
            tar.extractall(destination, filter="data")
    helper = destination / HELPER
    if sha(helper.read_bytes()) != INSTALLER:
        raise ValueError("The selected installer needs a new review")
    manifest = destination / "Cargo.toml"
    config = tomllib.loads(manifest.read_text())
    version = config["package"]["version"]
    support = linked_support_version(config)
    if config["package"]["name"] != "qlirgo" or version != support:
        raise ValueError("Inconsistent package selection")
    if tag is None and version == "0.3.5":
        # Only for a pre-freeze experiment before the next support crate is published.
        old, new = f'version = "{version}"', f'version = "{VERSION}"'
        replace(manifest, old, new)
        replace(manifest, "/qlirgo/" + version + '"', "/qlirgo/" + VERSION + '"')
        prefix = 'name = "qlirgo"\n'
        replace(destination / "Cargo.lock", prefix + old, prefix + new)
        for tool in ("qlilint", "qlifmt", "qlidoc"):
            replace(destination / "qrates" / tool / "Qlirgo.toml", old, new)
    elif version != VERSION:
        raise ValueError("Unreviewed package")
    return dict(commit=commit, tag=tag, helper=INSTALLER, version=VERSION, support=support,
                staged=version != VERSION, lock=sha((destination / "Cargo.lock").read_bytes()))
