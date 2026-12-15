"""Keep historical formatter identities separate from the candidate."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import compare_qlifmt as comparison


class FormatterComparison(unittest.TestCase):
    def test_baseline_reference_and_candidate_require_their_own_linked_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            versions = {
                "old": ("0.2.3", "0.3.0"),
                "reference": ("0.2.5", "0.3.0"),
                "new": (comparison.PRODUCT_VERSION, comparison.QLEISLI_VERSION),
            }
            for label in versions:
                (root / label).mkdir()
                for name in comparison.TOOLS:
                    (root / label / name).write_bytes(f"{label}/{name}".encode())

            def version_report(binary, args, environment, name):
                self.assertEqual(args, ["--version"])
                product, linked = versions[binary.parent.name]
                identity = dict(name=name, version=product, qleisli_version=linked, profile="finite-v0",
                                executable_sha256=comparison.sha256(binary.read_bytes()))
                return {"result": {"tool": identity} if name == "qlifmt" else identity}

            with patch.object(comparison, "invoke", side_effect=version_report), \
                    patch.object(comparison, "CASES", ()), \
                    patch.object(comparison, "rustfmt_observations"), \
                    patch.object(comparison, "candidate_buffer_observations"), \
                    patch.object(comparison, "verify_editor_format"), \
                    patch.object(comparison, "verify_formatter_config"):
                def run():
                    return comparison.compare(root / "old", root / "new", root / "rustfmt",
                                              reference_standard=root / "reference")

                report = run()
                self.assertEqual(report["baseline"]["qlirgo"]["qleisli_version"], "0.3.0")
                self.assertEqual(report["reference_standard"]["qlifmt"]["qleisli_version"], "0.3.0")
                for label, (product, linked) in versions.copy().items():
                    with self.subTest(label=label), self.assertRaisesRegex(RuntimeError, "Unexpected identity"):
                        versions[label] = (product, "0.0.0")
                        run()
                    versions[label] = (product, linked)

    def test_differences_outside_the_documented_import_layout_still_fail(self):
        with self.assertRaisesRegex(RuntimeError, "Layout changed"):
            comparison.compare_release("layout", "qlifmt", "0.2.3", {}, {"changed": True}, [])
        malformed = {"check": {"report": {"result": {"formatted_source_id": "unexpected"}}}}
        with self.assertRaisesRegex(RuntimeError, "Unexpected grouped import layout"):
            comparison.compare_release("comments_crlf", "qlirgo", "0.2.3", malformed, malformed, [])
