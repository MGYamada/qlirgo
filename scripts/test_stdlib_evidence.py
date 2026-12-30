#!/usr/bin/env python3
"""Test the stdlib verifier's result and execution boundaries."""

import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from verify_stdlib_evidence import compare, digest, distribution, envelope, run, run_verified_example, verify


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
        self.assertEqual(distribution({"distribution": [row]}, "0.3.0"), {"10": 1})
        invalid = {**row, "bits": [1, False]}
        for rows in ([row, row], [invalid], [{**row, "probability": True}],
                     [{**row, "probability": float("inf")}]):
            with self.assertRaises(RuntimeError):
                distribution({"distribution": rows}, "0.3.0")

    def test_requires_the_paired_runner_schema_and_coefficient_paradigm(self):
        legacy = {"distribution": [{"bits": [False], "probability": 1}]}
        current = {**legacy, "coefficient_paradigm": "R_infty"}
        self.assertEqual(distribution(current, "0.3.1"), {"0": 1})
        self.assertEqual(distribution(current, "0.3.2"), {"0": 1})
        self.assertEqual(distribution(current, "0.3.3"), {"0": 1})
        self.assertEqual(distribution(current, "0.3.4"), {"0": 1})
        self.assertEqual(distribution(current, "0.3.5"), {"0": 1})
        self.assertEqual(distribution(current, "0.3.6"), {"0": 1})
        for payload, version in [(current, "0.3.0"), (legacy, "0.3.1"),
                                 ({**current, "coefficient_paradigm": "other"}, "0.3.1"),
                                 ({**current, "extra": None}, "0.3.2"), (legacy, "0.3.3"),
                                 ({**current, "coefficient_paradigm": "other"}, "0.3.3"),
                                 (legacy, "0.3.4"), (legacy, "0.3.5"),
                                 ({**current, "coefficient_paradigm": "other"}, "0.3.5"),
                                 (legacy, "0.3.6"), ({**current, "extra": None}, "0.3.6"),
                                 ({**current, "coefficient_paradigm": "other"}, "0.3.6"),
                                 (current, "0.3.7")]:
            with self.subTest(payload=payload, version=version):
                with self.assertRaisesRegex(RuntimeError, "distribution schema"):
                    distribution(payload, version)

    def test_aligned_replay_requires_the_reviewed_qlirgo_before_running_tools(self):
        tool = Path(__file__)
        plan = tool.resolve().parents[1] / "qrates/qlidoc/src/evidence/stdlib-plan.json"
        for version in ("0.3.2", "0.3.3", "0.3.4", "0.3.5", "0.3.6"):
            for supplied in (None, "sha256:" + "0" * 64):
                args = SimpleNamespace(plan=plan, lean_bin=tool.parent, checker=tool, qleisli=tool,
                                       qlirgo=tool, qleisli_version=version, checker_sha256=digest(tool),
                                       qleisli_sha256=digest(tool), qlirgo_sha256=supplied)
                with self.subTest(version=version, supplied=supplied), self.assertRaisesRegex(
                        RuntimeError, "Selected qlirgo differs"):
                    verify(args)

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

    def test_packaged_execution_uses_the_observed_sibling_checker(self):
        args = SimpleNamespace(qleisli=Path("/package/bin/qleisli"),
                               checker=Path("/package/bin/qleisli-kernel"))
        root = Path("/example")
        environment = {"QLEISLI_KERNEL": str(args.checker)}

        def report(command, result):
            return (json.dumps(dict(format="qleisli.result", version=1, command=command,
                                    outcome="ok", diagnostics=[], result=result)) + "\n").encode()

        paths = [str(args.checker)]
        native = dict(complete=True, requests_checked=2)
        checked = dict(checker_paths=paths, native_decisions=native)
        observed = {"distribution": [{"bits": [True], "probability": 1}]}
        with patch("verify_stdlib_evidence.run", side_effect=[
            report("check", checked), report("run", observed),
        ]) as invoke:
            self.assertEqual(run_verified_example(args, root, environment), observed)
            for call, command in zip(invoke.call_args_list, ("check", "run")):
                argv, cwd, env = call.args
                self.assertEqual(argv[:2], [args.qleisli, command])
                self.assertIn("--source-bytes=1048576", argv)
                self.assertIn("--project-bytes=1048576", argv)
                self.assertFalse(any(str(argument).startswith("--lean-kernel") for argument in argv))
                self.assertEqual((cwd, env), (root, environment))
        changed = {**checked, "checker_paths": ["/other/checker"]}
        with patch("verify_stdlib_evidence.run", return_value=report("check", changed)) as invoke:
            with self.assertRaisesRegex(RuntimeError, "selected checker"):
                run_verified_example(args, root, environment)
            self.assertEqual(invoke.call_count, 1)


if __name__ == "__main__":
    unittest.main()
