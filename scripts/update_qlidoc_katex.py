"""Refresh the offline qlidoc assets from the pinned npm tarball, without executing it."""

import base64
import hashlib
from pathlib import Path
import re
import sys
import tarfile


DEST = Path(__file__).resolve().parents[1] / "qrates/qlidoc/src/render/katex"
SHA256 = "24da5a599eb2fcede2e270b99a6ff48bca816beecc95feeb84e8cccbd1bb34fd"


def update(path):
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != SHA256:
            raise ValueError("Expected the pinned katex-0.19.1.tgz")
        stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r:gz") as archive:
            def read(name):
                return archive.extractfile("package/dist/" + name).read()

            def embed(match):
                data = base64.b64encode(read(match[1])).decode("ascii")
                return f'url(data:font/woff2;base64,{data}) format("woff2")'

            css, count = re.subn(
                r'url\((fonts/[^)]+\.woff2)\) format\("woff2"\),url\([^}]+',
                embed,
                read("katex.min.css").decode("utf-8"),
            )
            if count != 20 or css.count("url(") != count:
                raise ValueError("Review the upstream font inventory")
            (DEST / "katex.min.css").write_bytes(css.encode("utf-8"))
            (DEST / "katex.min.js").write_bytes(read("katex.min.js"))


if __name__ == "__main__":
    update(Path(sys.argv[1]))
