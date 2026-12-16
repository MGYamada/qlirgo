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

# Qleisli v0.3.3, 27f99702d. Compare the outer public asset AND the extracted
# executable against the reviewed release inventory. This development fixture
# neither provisions an end-user pair nor authorizes offline acquisition.
HOSTS = {
    ("Linux", "x86_64"): (
        "x86_64-unknown-linux-gnu",
        "5854ed574e1b48ee8f2941d1327c19d498874a0da83026396de4d8b0bd4c81d2",
        "940b127e157fd28e790f997720b447b055b399852911bb9d927c086bd05db152",
    ),
    ("Darwin", "arm64"): (
        "aarch64-apple-darwin",
        "4b42865842aac89dc5453c76ad2522a264943ada8d6868c4aad96fcdb251c9cb",
        "53b4d67de0ff17a7ecdab9987e6d719aa5ca135df20c4319255171931829bfea",
    ),
    ("Darwin", "x86_64"): (
        "x86_64-apple-darwin",
        "3d3443d11064ea53b3ff94c347d998b556e0db8102ec97463f265714d5605f83",
        "f78f1efe6069317991bf55b4ead5a0f8f870ec0d4209c014eef808d2edadeba1",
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
        label = f"qleisli-0.3.3-{target}/bin/qleisli-kernel"
        with tarfile.open(asset, "r:gz") as archive:
            member, = (item for item in archive if item.name == label)
            if not member.isfile():
                raise ValueError("Expected a regular native checker")
            with archive.extractfile(member) as source, destination.open("xb") as output:
                shutil.copyfileobj(source, output)


def prepare(output, host, local=None):
    target, package_hash, kernel_hash = HOSTS[host]
    suffix = ".pkg" if host[0] == "Darwin" else ".tar.gz"
    filename = f"qleisli-0.3.3-{target}{suffix}"
    output.mkdir()
    with tempfile.TemporaryDirectory(dir=output) as work:
        scratch = Path(work)
        asset = scratch / filename if local is None else local / filename
        if local is None:
            subprocess.run(["curl", "--disable", "--fail", "--silent", "--show-error", "--location",
                            "--proto", "=https", "--retry", "3", "--output", asset,
                            f"https://github.com/MGYamada/Qleisli/releases/download/v0.3.3/{filename}"],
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
