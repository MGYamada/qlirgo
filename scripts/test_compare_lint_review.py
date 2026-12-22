"""Preserve the reviewed comparison and refuse to overwrite previous evidence."""

import json
from pathlib import Path
import tempfile
import unittest

from compare_lint_review import EXPECTED, save_evidence


class ReviewComparisonTests(unittest.TestCase):
    def test_changed_command_or_result_cannot_be_recorded(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "evidence.json"
            for key in ("steps", "manual_lookups", "outcome"):
                with self.subTest(key=key):
                    observed = json.loads(EXPECTED.read_bytes())
                    observed["tasks"][0].pop(key)
                    with self.assertRaisesRegex(RuntimeError, "observations changed"):
                        save_evidence(path, {"observation": observed})
                    self.assertFalse(path.exists())

    def test_a_second_run_preserves_the_first_capture(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "evidence.json"
            result = {"observation": json.loads(EXPECTED.read_bytes()), "captures": ["first"]}
            save_evidence(path, result)
            with self.assertRaises(FileExistsError):
                save_evidence(path, result | {"captures": ["second"]})
            self.assertEqual(json.loads(path.read_bytes()), result)


if __name__ == "__main__":
    unittest.main()
