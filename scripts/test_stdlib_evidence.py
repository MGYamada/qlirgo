#!/usr/bin/env python3
"""Test the stdlib verifier's result and execution boundaries."""

import os
from pathlib import Path
import sys
import unittest

from verify_stdlib_evidence import compare, distribution, envelope, run


class EvidenceTests(unittest.TestCase):
    def test_distinguishes_deterministic_bit_order(self):
        expected = {"kind": "deterministic", "bits": "01"}
        compare(expected, {"01": 1}, 1e-9)
        for observed in ({"10": 1}, {"01": 0.999999999999}, {"01": 1, "10": 0}):
            with self.assertRaisesRegex(RuntimeError, "Deterministic"):
                compare(expected, observed, 1e-9)

    def test_checks_distribution_support_mass_and_tolerance(self):
        expected = {"kind": "distribution", "probabilities": {"00": 0.5, "11": 0.5}}
        compare(expected, {"00": 0.5000000000000001, "11": 0.5000000000000002}, 1e-9)
        for observed in ({"00": 0.5, "10": 0.5}, {"00": 0.6, "11": 0.4},
                         {"00": 0.5, "11": 0.49}, {"00": float("nan"), "11": 0.5}):
            with self.assertRaisesRegex(RuntimeError, "distribution differs"):
                compare(expected, observed, 1e-9)

    def test_requires_unique_boolean_outcomes(self):
        row = {"bits": [True, False], "probability": 1}
        self.assertEqual(distribution({"distribution": [row]}), {"10": 1})
        invalid = {**row, "bits": [1, False]}
        for rows in ([row, row], [invalid], [{**row, "probability": True}],
                     [{**row, "probability": float("inf")}]):
            with self.assertRaises(RuntimeError):
                distribution({"distribution": rows})

    def test_rejects_unbound_or_failed_transport(self):
        report = b'{"format":"qleisli.result","version":1,"command":"run","outcome":"ok","diagnostics":[],"result":{}}\n'
        self.assertEqual(envelope(report, "qleisli", 1, "run"), {})
        for bad in (report.replace(b'"version":1', b'"version":true'),
                    report.replace(b'"outcome":"ok"', b'"outcome":"error"'),
                    report.replace(b'"command":"run"', b'"command":"sample"'),
                    report.replace(b'"version":1', b'"version":2,"version":1'), report * 2):
            with self.assertRaises(RuntimeError):
                envelope(bad, "qleisli", 1, "run")

    def test_enforces_time_and_output_bounds(self):
        with self.assertRaisesRegex(RuntimeError, "Timed out"):
            run([sys.executable, "-c", "import time; time.sleep(5)"], Path.cwd(), os.environ, timeout=0.1)
        with self.assertRaisesRegex(RuntimeError, "Output exceeds"):
            run([sys.executable, "-c", "print('x' * 1200000)"], Path.cwd(), os.environ)


if __name__ == "__main__":
    unittest.main()
