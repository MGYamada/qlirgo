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

# Pin the archive and extracted checker independently. Historical verification
# must use the release that provided the linked qleisli-tooling version.
TARGETS = {
    ("Linux", "x86_64"): "x86_64-unknown-linux-gnu",
    ("Darwin", "arm64"): "aarch64-apple-darwin",
    ("Darwin", "x86_64"): "x86_64-apple-darwin",
}
RELEASES = {
    "0.3.2": {  # Qleisli c194dfdaf
        "x86_64-unknown-linux-gnu": (
            "7c061e384797cfaefef5f0e38895c58fdcbc815a899b8a8d21737454c5f03c01",
            "dd3bd69dc1cd3f747adb4ec008a10a5860851af745029f75290c1788e5ac78bd",
        ),
        "aarch64-apple-darwin": (
            "f659259ebe2a8a8d6cb57aa3bde17732061f7f860cb61be2be78247d7a224f31",
            "cf106f7241352a64c9631a365ff42b1f5be74c6c69cd492c23cef77313949381",
        ),
        "x86_64-apple-darwin": (
            "9e68350bb8e4385b58527d4c01f1db0dc714ec249875fdd6c0a7162a874d65c4",
            "36206ba97ca64bf5c105269f5396c261c2a5a717f586a0290ad36193c4c57571",
        ),
    },
    "0.3.3": {  # Qleisli 27f99702d
        "x86_64-unknown-linux-gnu": (
            "5854ed574e1b48ee8f2941d1327c19d498874a0da83026396de4d8b0bd4c81d2",
            "940b127e157fd28e790f997720b447b055b399852911bb9d927c086bd05db152",
        ),
        "aarch64-apple-darwin": (
            "4b42865842aac89dc5453c76ad2522a264943ada8d6868c4aad96fcdb251c9cb",
            "53b4d67de0ff17a7ecdab9987e6d719aa5ca135df20c4319255171931829bfea",
        ),
        "x86_64-apple-darwin": (
            "3d3443d11064ea53b3ff94c347d998b556e0db8102ec97463f265714d5605f83",
            "f78f1efe6069317991bf55b4ead5a0f8f870ec0d4209c014eef808d2edadeba1",
        ),
    },
    "0.3.4": {  # Qleisli fb62005f5
        "x86_64-unknown-linux-gnu": (
            "bd7eef075f10b889e8d8f2ca6c09c280eedac1ce9ae3ba4e4816a226e9b18b18",
            "981d38cb041c21939075df2837da1e626cdc49eba92bf215668091520313e72f",
        ),
        "aarch64-apple-darwin": (
            "28539379a835c60c995d4418425950dbaa07751f2d4dc9567150098be8aae0dd",
            "12c98f045c58cd19076610f23fdfaa112eb75602dcf7bffb86dd89d79791cdc6",
        ),
        "x86_64-apple-darwin": (
            "426b90c90d09fa237f6f9322e5f937d1afeadfa00cc4828ec2c3857fb3be1338",
            "d5807cf396875c44bb57d5bf9f3e0f1aba87b116c46c9dbda24accd24fdca145",
        ),
    },
    "0.3.5": {  # Qleisli 4312c24f2
        "x86_64-unknown-linux-gnu": (
            "bbf0927d8ecbc28d8e7757ac4975c64f5d71cabf839559efecb4b8007a4009b4",
            "3f4d422ea847641e9d490a52fb90ad29a7a925b335b3e2bbb4f1e32f6b683a5d",
        ),
        "aarch64-apple-darwin": (
            "2726c6139ecf5c3861be29ea1d1eb588c92174a08ee41c16dea14605a4bf7b93",
            "f3d46087ea20bf550c18a0d6e6aaa2901ac524a593c36de5c649703071322118",
        ),
        "x86_64-apple-darwin": (
            "bd7c7f3b4b2a082ffe1167211e4f1896dbd3d2619aadb80ae7b319669ef4e9a1",
            "68cadf12e4cf03663c91c6dd4f90e3766e04a5b266e9aa5d2923ba4efbf4c931",
        ),
    },
    "0.3.6": {  # Qleisli 7b8cbc37c
        "x86_64-unknown-linux-gnu": (
            "55b01f06290d25319d6797a9abf7a51f88fc3606946fbf62aadfb9e52b3316bd",
            "f52d385f57976133771611a735f2d735377071aab0b9123bd2c9a43434ade889",
        ),
        "aarch64-apple-darwin": (
            "a71949fcf08c27baa3c202a5ac19b41ce5eb123a6c4d8e27a952dea35baee9c4",
            "15d60b2f7a345027bd6dbf696fe2b719a5a58c2d77ab1639ffcdcb92c7f0d44c",
        ),
        "x86_64-apple-darwin": (
            "aafb4282b56e5140c9c94c19a961dbaa3e7dbc9009061b3c39cf0cf1e4a6e629",
            "5fd72b943be02ba1e1f62e28927aed64d8b98b627d2c717dad2f70d219f6d645",
        ),
    },
}


def check(path, expected):
    if not path.is_file() or path.is_symlink():
        raise ValueError(f"Invalid release file {path.name}")
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError(f"Unexpected SHA-256 for {path.name}")


def extract(asset, version, target, destination, scratch):
    if target.endswith("-apple-darwin"):
        expanded = scratch / "expanded"
        subprocess.run(["pkgutil", "--expand-full", asset, expanded], check=True)
        kernel, = expanded.rglob("bin/qleisli-kernel")
        if kernel.is_symlink() or not kernel.is_file():
            raise ValueError("Missing regular checker in installer")
        shutil.copyfile(kernel, destination)
    else:
        label = f"qleisli-{version}-{target}/bin/qleisli-kernel"
        with tarfile.open(asset, "r:gz") as archive:
            member, = (item for item in archive if item.name == label)
            if not member.isfile():
                raise ValueError("Expected a regular native checker")
            with archive.extractfile(member) as source, destination.open("xb") as output:
                shutil.copyfileobj(source, output)


def prepare(output, host, version, local=None):
    if version not in RELEASES or host not in TARGETS:
        raise ValueError("Unreviewed Qleisli version or host")
    target = TARGETS[host]
    package_hash, kernel_hash = RELEASES[version][target]
    suffix = ".pkg" if host[0] == "Darwin" else ".tar.gz"
    filename = f"qleisli-{version}-{target}{suffix}"
    output.mkdir()
    with tempfile.TemporaryDirectory(dir=output) as work:
        scratch = Path(work)
        asset = scratch / filename if local is None else local / filename
        if local is None:
            subprocess.run(["curl", "--disable", "--fail", "--silent", "--show-error", "--location",
                            "--proto", "=https", "--retry", "3", "--output", asset,
                            f"https://github.com/MGYamada/Qleisli/releases/download/v{version}/{filename}"],
                           check=True)
        check(asset, package_hash)
        checker = scratch / "qleisli-kernel"
        extract(asset, version, target, checker, scratch)
        check(checker, kernel_hash)
        checker.chmod(0o755)
        if host[0] == "Darwin":
            subprocess.run(["codesign", "--verify", "--strict", checker], check=True)
        (output / "bin").mkdir()
        checker.rename(output / "bin" / checker.name)
    record = dict(target=target, asset=filename, asset_sha256=package_hash, kernel_sha256=kernel_hash)
    (output / "manifest.json").write_text(json.dumps(record, indent=2) + "\n")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]), (platform.system(), platform.machine()), sys.argv[2])
