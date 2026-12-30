"""Exercise the elan host selection and checksum gate without a network."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


GITHUB = Path(__file__).resolve().parents[1] / ".github"


class PinnedElanTests(unittest.TestCase):
    def test_workflows_select_the_controller_action(self):
        for workflow, path in (("ci", "controller"), ("v034-pair", "peer"),
                               ("v035-pair", "peer"), ("v035-source-pair", "controller")):
            body = (GITHUB / "workflows" / (workflow + ".yml")).read_text()
            self.assertIn(f"uses: ./{path}/.github/actions/pinned-elan", body)
            self.assertNotIn("leanprover/lean-action", body)
            self.assertNotIn("elan-init.sh", body)
        self.assertIn("../pinned-elan/install.sh", (GITHUB / "actions/beta-kernel/action.yml").read_text())

    def test_damaged_archive_never_reaches_tar(self):
        script = GITHUB / "actions/pinned-elan/install.sh"
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "lean-toolchain").write_text("leanprover/lean4:v4.35.0\n")
            commands = {
                "uname": 'if [ "$1" = -s ]; then echo "$SYSTEM"; else echo "$ARCH"; fi',
                "curl": '''while [ "$1" != "--output" ]; do shift; done
printf corrupt > "$2"
echo "$3"''',
                "tar": "touch extracted; exit 1",
            }
            for name, body in commands.items():
                (root / name).write_text("#!/bin/sh\nset -eu\n" + body + "\n")
                (root / name).chmod(0o700)
            for system, arch, target in (("Linux", "x86_64", "x86_64-unknown-linux-gnu"),
                                         ("Darwin", "x86_64", "x86_64-apple-darwin"),
                                         ("Darwin", "arm64", "aarch64-apple-darwin")):
                env = dict(os.environ, PATH=work + os.pathsep + os.environ["PATH"], RUNNER_TEMP=work,
                           SYSTEM=system, ARCH=arch, HOME=work)
                result = subprocess.run(["bash", script, "lean-toolchain"], cwd=root, env=env,
                                        capture_output=True, text=True, timeout=10)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"/download/v4.5.0/elan-{target}.tar.gz", result.stdout)
                self.assertIn("FAILED", result.stdout)
                self.assertFalse((root / "extracted").exists())


if __name__ == "__main__":
    unittest.main()
