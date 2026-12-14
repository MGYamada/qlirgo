"""Select the pinned developer checker without installing or running package scripts."""

import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile

# Qleisli v0.3.2, c194dfdaf. Compare the outer public asset AND the extracted
# executable against the reviewed release inventory. This development fixture
# neither provisions an end-user pair nor authorizes offline acquisition.
HOSTS = {
    ("Linux", "x86_64"): (
        "x86_64-unknown-linux-gnu",
        "7c061e384797cfaefef5f0e38895c58fdcbc815a899b8a8d21737454c5f03c01",
        "dd3bd69dc1cd3f747adb4ec008a10a5860851af745029f75290c1788e5ac78bd",
    ),
    ("Darwin", "arm64"): (
        "aarch64-apple-darwin",
        "f659259ebe2a8a8d6cb57aa3bde17732061f7f860cb61be2be78247d7a224f31",
        "cf106f7241352a64c9631a365ff42b1f5be74c6c69cd492c23cef77313949381",
    ),
    ("Darwin", "x86_64"): (
        "x86_64-apple-darwin",
        "9e68350bb8e4385b58527d4c01f1db0dc714ec249875fdd6c0a7162a874d65c4",
        "36206ba97ca64bf5c105269f5396c261c2a5a717f586a0290ad36193c4c57571",
    ),
}


def check(path, expected):
    if not path.is_file() or path.is_symlink():
        raise ValueError(f"Invalid release file {path.name}")
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError(f"Unexpected SHA-256 for {path.name}")


def extract(asset, target, destination, scratch):
    if target.endswith("-apple-darwin"):
        expanded = scratch / "expanded"
        subprocess.run(["pkgutil", "--expand-full", asset, expanded], check=True)
        kernel, = expanded.rglob("bin/qleisli-kernel")
        if kernel.is_symlink() or not kernel.is_file():
            raise ValueError("Missing regular checker in installer")
        shutil.copyfile(kernel, destination)
    else:
        label = f"qleisli-0.3.2-{target}/bin/qleisli-kernel"
        with tarfile.open(asset, "r:gz") as archive:
            member, = (item for item in archive if item.name == label)
            if not member.isfile():
                raise ValueError("Expected a regular native checker")
            with archive.extractfile(member) as source, destination.open("xb") as output:
                shutil.copyfileobj(source, output)


def prepare(output, host, local=None):
    target, package_hash, kernel_hash = HOSTS[host]
    suffix = ".pkg" if host[0] == "Darwin" else ".tar.gz"
    filename = f"qleisli-0.3.2-{target}{suffix}"
    output.mkdir()
    with tempfile.TemporaryDirectory(dir=output) as work:
        scratch = Path(work)
        asset = scratch / filename if local is None else local / filename
        if local is None:
            subprocess.run(["curl", "--disable", "--fail", "--silent", "--show-error", "--location",
                            "--proto", "=https", "--retry", "3", "--output", asset,
                            f"https://github.com/MGYamada/Qleisli/releases/download/v0.3.2/{filename}"],
                           check=True)
        check(asset, package_hash)
        checker = scratch / "qleisli-kernel"
        extract(asset, target, checker, scratch)
        check(checker, kernel_hash)
        checker.chmod(0o755)
        if host[0] == "Darwin":
            subprocess.run(["codesign", "--verify", "--strict", checker], check=True)
        (output / "bin").mkdir()
        checker.rename(output / "bin" / checker.name)
    record = dict(target=target, asset=filename, asset_sha256=package_hash, kernel_sha256=kernel_hash)
    (output / "manifest.json").write_text(json.dumps(record, indent=2) + "\n")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]), (platform.system(), platform.machine()))
