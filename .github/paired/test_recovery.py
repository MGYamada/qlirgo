"""Offline-only recovery examples for the owner to evaluate before any dispatch."""
from dataclasses import replace
from email.utils import formatdate
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rehearse_recovery as model
from rehearse_recovery import Observation, Reply, encode, pin, rehearse_read, remaining, scenario


class RecoveryTests(unittest.TestCase):
    def test_only_retry_the_interrupted_read(self):
        for endpoint in model.READS:
            for failure in (Reply(56, None), Reply(28, None), Reply(22, 503), Reply(0, 429)):
                events = []
                rehearsed = []
                def revalidate(now):
                    rehearsed.append(now)
                    return True

                rehearse_read(endpoint, [failure, Reply(0, 200)], revalidate, events)
                self.assertEqual(rehearsed, [100, 101, 103, 104])
                self.assertEqual([e["endpoint"] for e in events], [endpoint] * 2)
                self.assertEqual([e["outcome"] for e in events], ["failed", "success"])
                self.assertEqual(events[1]["elapsed"], 4)
                self.assertEqual(set(events[0]), {"stage", "endpoint", "attempt", "elapsed", "curl_exit",
                                                  "http_status", "outcome", "delay"})

    def test_retry_after_and_exclusive_deadline(self):
        for header in ("7", formatdate(108, usegmt=True)):
            replies = [Reply(22, 429, retry_after=header), Reply(0, 200)]
            events = []
            rehearse_read("release", replies, lambda _: True, events, expires=110)
            self.assertEqual(events[0]["delay"], 7)
            for scope in (dict(expires=108), dict(expires=109), dict(budget=8), dict(attempts=1)):
                with self.subTest(scope=scope), self.assertRaises(ValueError):
                    rehearse_read("release", replies, lambda _: True, [], **scope)
        with self.assertRaises(ValueError):
            rehearse_read("artifact", [Reply(56, None)] * 4, lambda _: True, [])

    def test_closed_on_permanent_errors_failed_checks_and_withdrawal(self):
        for failure in (Reply(22, None), Reply(22, 401), Reply(22, 403), Reply(22, 404),
                        Reply(56, 404), Reply(60, None), Reply(0, 200, verified=False),
                        Reply(56, None, verified=False), Reply(0, 302)):
            events = []
            with self.assertRaises(ValueError):
                rehearse_read("approval", [failure, Reply(0, 200)], lambda _: True, events)
            self.assertEqual(len(events), 1)
            self.assertEqual(events[0]["outcome"], "failed")
        for withdrawn_at in (100, 101, 102, 104):
            with self.assertRaisesRegex(ValueError, "withdrawn"):
                rehearse_read("approval", [Reply(56, None), Reply(0, 200)], lambda t: t < withdrawn_at, [])
        for op in ("offline", "install", "test", "sign", "publish", "promote", "verify"):
            with self.assertRaisesRegex(ValueError, "scope"):
                rehearse_read(op, [Reply(56, None), Reply(0, 200)], lambda _: True, [])

    def test_remaining_modes_only_for_identical_approved_observations(self):
        for target in model.RUNNERS:
            for route in ("crates_io", "prebuilt"):
                for phase, modes in model.PHASES.items():
                    plan = scenario(target, route) | {"phase": phase}
                    rows = remaining(plan, [], set(), [])
                    self.assertCountEqual([r["mode"] for r in rows], modes)
                    observed = Observation(pin(encode(plan)), target, modes[0], 1, 2, "a", pin(b"first"))
                    log = []
                    todo = remaining(plan, [observed], {observed}, log)
                    self.assertEqual(log[0]["outcome"], "skip_verified")
                    self.assertEqual([r["mode"] for r in todo], list(modes[1:]))
                    for edited in (plan | {"challenge": "other"}, plan | {"hosts": {target: {}}},
                                   plan | {"phase": "installed" if phase != "installed" else "pair_initial"}):
                        with self.assertRaisesRegex(ValueError, "changed"):
                            remaining(edited, [observed], {observed}, [])
                    with self.assertRaisesRegex(ValueError, "Unapproved"):
                        remaining(plan, [observed], set(), [])
                    with self.assertRaisesRegex(ValueError, "Incomplete"):
                        remaining(plan, [], {observed}, [])

    def test_duplicates_and_reused_runners_cannot_complete_coverage(self):
        host = "aarch64-apple-darwin"
        plan = scenario(host, "prebuilt")
        first = Observation(pin(encode(plan)), host, "online", 10, 3, "a", pin(b"first"))
        second = Observation(first.inputs, host, "fresh_offline", 11, 4, "b", pin(b"second"))
        self.assertEqual(remaining(plan, [first, second], {first, second}, []), [])
        for duplicate in (first, replace(second, receipt=first.receipt), replace(second, runner=first.runner),
                          replace(second, run=first.run, job=first.job), replace(second, mode="replay")):
            events = []
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                remaining(plan, [first, duplicate], {first, duplicate}, events)
            self.assertEqual(events[-1]["outcome"], "duplicate_or_out_of_scope")


if __name__ == "__main__":
    unittest.main()
