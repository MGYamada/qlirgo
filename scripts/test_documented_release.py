"""Check current release references separately from immutable historical notes."""

from hashlib import sha256
from pathlib import Path
import tomllib
import unittest

from distribution import TARGETS, TOOLS, bundle_name

ROOT = Path(__file__).resolve().parents[1]


def document(name):
    return " ".join((ROOT / "docs" / name).read_text(encoding="utf-8").split())


class DocumentedRelease(unittest.TestCase):
    def test_current_pin_and_manual_follow_the_cargo_manifests(self):
        root = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        version = root["package"]["version"]
        linked = root["workspace"]["dependencies"]["qleisli"]
        for tool in ("qlidoc", "qlifmt", "qlilint"):
            project = tomllib.loads((ROOT / "rust" / tool / "Cargo.toml").read_text(encoding="utf-8"))
            self.assertEqual(project["dependencies"]["qleisli"], linked, tool)
        for name in ("qlilint-clippy-compatibility.md", "adoption-plan.md",
                     "qrate-development.md", "qrate-extraction-plan.md", "specification.md"):
            with self.subTest(name=name):
                self.assertIn(f"`{linked['version']}`", document(name))
        self.assertIn(f"Status for qlirgo {version}.", document("specification.md"))
        manual = (ROOT / "manual/src/index.md").read_text(encoding="utf-8")
        self.assertIn(f"This manual follows the {version} release.", manual)

    def test_install_examples_pin_the_exact_installer_and_release(self):
        version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
        digest = sha256((ROOT / "install.sh").read_bytes()).hexdigest()
        for name, marker in [("README.md", f"/download/v{version}/install.sh"),
                             ("manual/src/installation.md", f"version={version}")]:
            with self.subTest(name=name):
                text = (ROOT / name).read_text(encoding="utf-8")
                self.assertIn(marker, text)
                self.assertIn(digest + " install.sh | shasum -a 256 -c -", text)
                self.assertIn(f"/Library/Qleisli/{version}/bin/qleisli-kernel", text)
        for name in ("README.md", "README.crates.md", "manual/src/installation.md"):
            with self.subTest(name=name):
                self.assertIn(f"](https://github.com/MGYamada/qlirgo/releases/tag/v{version})",
                              (ROOT / name).read_text(encoding="utf-8"))
        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        self.assertIn(f"](https://crates.io/crates/qlirgo/{version})", readme)
        self.assertIn(f'sh install.sh --version {version} --prefix "$HOME/.local/qlirgo-{version}"', readme)
        self.assertIn(f'export PATH="$HOME/.local/qlirgo-{version}/bin:$PATH"', readme)
        for name in ("README.crates.md", "manual/src/installation.md"):
            with self.subTest(name=name):
                self.assertIn(f"install qlirgo --version '={version}' --locked --bins",
                              (ROOT / name).read_text(encoding="utf-8"))

    def test_public_support_and_unix_locks_match_the_release(self):
        from qleisli_dependency import REGISTRY, SUPPORT_NAME, SUPPORT_SHA256, SUPPORT_VERSION

        self.assertIn(SUPPORT_SHA256, document("releasing.md"))
        for folder in (".", "rust/qlidoc", "rust/qlifmt", "rust/qlilint"):
            with self.subTest(folder=folder):
                root = ROOT / folder
                manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
                self.assertEqual(manifest["package"]["version"], SUPPORT_VERSION)
                if folder == ".":
                    self.assertEqual(manifest["package"]["publish"], ["crates-io"])
                else:
                    self.assertIs(manifest["package"]["publish"], False)
                self.assertFalse({"patch", "replace"}.intersection(manifest))
                locked = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))["package"]
                self.assertEqual([p["name"] for p in locked if "source" not in p], [manifest["package"]["name"]])
                unix = manifest["target"]["cfg(unix)"]["dependencies"]
                rustix, = [p for p in locked if p["name"] == "rustix"]
                self.assertEqual(unix["rustix"]["version"], "=" + rustix["version"])
                self.assertEqual(rustix["source"], REGISTRY)
                support, = [p for p in locked if p["name"] == SUPPORT_NAME]
                self.assertEqual((support["version"], support["source"], support["checksum"]),
                                 (SUPPORT_VERSION, REGISTRY, SUPPORT_SHA256))
                self.assertEqual(rustix["version"], "1.1.6")
                libc, = [p for p in locked if p["name"] == "libc"]
                self.assertEqual((libc["version"], libc["source"]), ("0.2.191", REGISTRY))

        policy = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        ignored = policy["advisories"].get("ignore", [])
        self.assertNotIn("RUSTSEC-2026-0486", [i if isinstance(i, str) else i["id"] for i in ignored])

    def test_release_names_and_independent_schemas(self):
        distribution = document("specification.md").split("## Published binary distribution and installation", 1)[1]
        distribution = distribution.split("## ", 1)[0]
        target = next(iter(TARGETS))
        distribution = distribution.replace("<target>", target)
        archive = bundle_name(target, "<version>")
        for text in [f"`{archive}.tar.gz`", f"`lib/qlirgo/releases/{archive}/`", "`lib/qlirgo/current`",
                     *(f"`bin/{tool}`" for tool in TOOLS)]:
            self.assertIn(text, distribution)
        for obsolete in ("lib/qargo/", "bin/qargo", "bin/qlippy", "qargo-<version>"):
            self.assertNotIn(obsolete, distribution)
        self.assertIn("`qlilint.result` version 1", document("naming-migration.md"))
        extraction = document("qrate-extraction-plan.md")
        self.assertIn("`qlirgo.result` and `qlirgo.build-record` version 2", extraction)
        self.assertIn("child result version 1", extraction)


if __name__ == "__main__":
    unittest.main()
