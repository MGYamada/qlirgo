"""Rehearse the proposed read and coverage rules. No public network or installations."""

from dataclasses import replace
from email.utils import formatdate
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

if __name__ == "__main__":
    upstream = Path(sys.argv.pop(1)).resolve()
    sys.path[:0] = [str(Path(__file__).resolve().parent), str(upstream / "scripts")]

from test_v036_review import Fixture
import pair036 as pair
from v036_public_read import Response
from v036_review import DAY, PHASES, READS, ROUTES, TARGETS, Signed, digest
import compare_builds036 as builds

URLS = {key: f"https://github.com/MGYamada/qlirgo/{key}" for key in READS}
BODY = b"test payload, never in logs"
OK = Response(0, 200, BODY)
RESOURCES = [dict(category=key, url_id=digest(url.encode()), sha256=digest(BODY), limit=128)
             for key, url in URLS.items()]


class Reproducibility(unittest.TestCase):
    def test_compare_the_same_package_and_toolchain_with_both_path_settings(self):
        options = SimpleNamespace(remap=False, also_remap=True)
        first = dict(package={"commit": "a" * 40, "package": "b" * 64}, strip="manifest",
                     cargo="1.99.1", rustc="1.99.1", shared_cache=False, same_build=False, remap=False)
        other = dict(first, same_build=True, remap=True)
        with patch.object(builds, "comparison", side_effect=[first, other]) as run:
            self.assertEqual(list(builds.compare_settings(options)), [first, other])
            self.assertEqual([call.args[1] for call in run.call_args_list], [False, True])
        for key in ("package", "strip", "cargo", "rustc", "shared_cache"):
            with self.subTest(key=key), patch.object(builds, "comparison",
                                                    side_effect=[first, {**other, key: "changed"}]):
                with self.assertRaisesRegex(ValueError, key):
                    list(builds.compare_settings(options))


class Session(Fixture):
    def __init__(self, phase="installed", route="prebuilt", *, missing=None, expires=None, revisions=None, **options):
        super().__init__(phase, route, revisions=revisions)
        self.plan = self.rebuild(resources=RESOURCES, **options)
        history = ()
        if missing is not None:
            prior = [self.record(i, started=131, completed=134)
                     for i in range(len(pair.review.cells(self.plan))) if i not in missing]
            history = (self.interrupted(prior, missing),)
        decision = self.decision(history, **({} if expires is None else {"expires_at": expires}))
        self.state = pair.State(dict(self.revisions), {t: f.args for t, f in self.inputs.items()}, decision, history)
        self.guard = pair.Authority(self.plan, digest(decision.raw), self.owner, self.observer, lambda: self.state,
                                    self.verify, run=456)
        self.enter_context(patch.dict(os.environ, pair.OWNER | dict(
            TARGET=TARGETS[0], MODE="replay" if phase == "pair_replay" else "online",
            PHASE=phase, ROUTE=route, RUNNER_NAME="new-worker", RUNNER_ARCH="ARM64", RUNNER_OS="macOS",
            GITHUB_RUN_ID="456", GITHUB_SHA=self.revisions["qlirgo_controller"],
            GITHUB_WORKFLOW_SHA=self.revisions["qlirgo_controller"])))
        self.events = []
        self.tick = 2.0
        self.get = self.enter_context(patch.object(pair.web, "get", side_effect=[OK]))
        self.sleep = Mock(side_effect=self.advance)
        # Keep subprocess timeouts and ssh-keygen waits on the real clock.
        self.enter_context(patch.object(pair, "time", SimpleNamespace(
            time=self.clock, monotonic=lambda: self.tick, sleep=self.sleep)))

    def advance(self, delta):
        self.tick += delta
        self.clock.return_value += delta

    def select(self, row):
        _, system, arch = pair.HOSTS[row["target"]]
        os.environ.update(TARGET=row["target"], MODE=row["mode"], RUNNER_OS=system, RUNNER_ARCH=arch,
                          RUNNER_NAME="fresh-" + row["target"] + "-" + row["mode"])
        return self.job()

    def job(self):
        return pair.Acquisition(self.guard, self.events)


class Rehearsal(unittest.TestCase):
    def test_six_plans_thirty_jobs_acquire_once_and_close_before_measurement(self):
        total = 0
        for phase in PHASES:
            for route in ROUTES:
                with Session(phase, route) as fx:
                    rows = fx.guard.matrix([])
                    self.assertEqual(len(rows), len(TARGETS) * len(PHASES[phase]))
                    for row in rows:
                        job = fx.select(row)
                        actual = job.seal()
                        self.assertEqual((actual["target"], actual["route"], actual["max_offline_seconds"]),
                                         (row["target"], route, DAY))
                        with self.assertRaisesRegex(ValueError, "closed"):
                            job.read("artifact", URLS["artifact"])
                        total += 1
                    fx.get.assert_not_called()
        self.assertEqual(total, 30)

    def test_recover_read_and_only_missing_observation(self):
        with Session(missing=[1]) as fx:
            audit = []
            rows = fx.guard.matrix(audit)
            self.assertEqual(rows, [dict(target=TARGETS[0], mode="fresh_offline", runner="macos-15",
                                         phase="installed", route="prebuilt")])
            self.assertEqual(sum(e["outcome"] == "skip_verified" for e in audit), 5)
            with self.assertRaisesRegex(ValueError, "outside"):
                fx.job()  # online already passed
            job = fx.select(rows[0])
            fx.get.side_effect = [Response(56, None), OK, OK, OK, OK]
            for key, url in URLS.items():
                self.assertEqual(job.read(key, url), BODY)
            self.assertEqual([call.args[0] for call in fx.get.call_args_list],
                             [URLS["approval"], *URLS.values()])
            job.seal()
            seal, = [e for e in fx.events if e.get("stage") == "seal"]
            self.assertEqual((seal["at"], seal["decision"], seal["run"], seal["runner"]),
                             (141, fx.guard.approval_id, 456, os.environ["RUNNER_NAME"]))
            final = []
            fx.advance(1)
            fx.guard.finish([fx.record(1, run=456, runner=os.environ["RUNNER_NAME"],
                                       started=141, completed=142)], final)
            reads = [e for e in fx.events if e.get("stage") == "acquisition"]
            self.assertEqual([(e["attempt"], e["outcome"]) for e in reads],
                             [(1, "retry"), (2, "verified")] + [(1, "verified")] * 3)
            self.assertEqual(reads[0]["elapsed_ms"], 1000)
            self.assertEqual(reads[0]["curl_exit"], 56)
            self.assertIsNone(reads[0]["http_status"])
            self.assertEqual(reads[1]["http_status"], 200)
            for private in ("https:", "payload", "secret"):
                self.assertNotIn(private, json.dumps(fx.events))
            approvals = {r["decision"] for r in reads}
            runs = {r["run"] for r in reads}
            self.assertEqual(approvals, {digest(fx.state.approval.raw)})
            self.assertEqual(runs, {456})
            print(json.dumps(dict(synthetic=True, retry_extra_owner_decisions=len(approvals) - 1,
                                  retry_extra_dispatches=len(runs) - 1,
                                  read_retries=sum(e["outcome"] == "retry" for e in reads),
                                  follow_up_reviews=len(approvals), follow_up_dispatches=len(runs), new_jobs=len(rows),
                                  repeated_online=sum(r["mode"] == "online" for r in rows),
                                  remaining=[e for e in final if e["outcome"] == "missing"])))

    def test_transient_classification_and_retry_after(self):
        for status in (408, 429, 500, 502, 503, 504):
            self.assertTrue(pair.transient(Response(22, status)))
        for code in (6, 7, 18, 28, 52, 55, 56, 92):
            self.assertTrue(pair.transient(Response(code, None)))
            self.assertFalse(pair.transient(Response(code, 404)))
        with Session() as fx:
            job = fx.job()
            fx.get.side_effect = [Response(22, 429, retry_after="2"), OK, Response(22, 503,
                                  retry_after=formatdate(146, usegmt=True)), OK, Response(18, 200), OK]
            for kind in ("release", "latest", "artifact"):
                job.read(kind, URLS[kind])
            self.assertEqual([call.args[0] for call in fx.sleep.call_args_list], [2, 4, 1])
            self.assertEqual([call.args[2] for call in fx.get.call_args_list], [30, 28, 30, 26, 30, 29])
            with self.assertRaisesRegex(ValueError, "consumed"):
                job.read("latest", URLS["latest"])
            self.assertEqual(fx.events[-1]["outcome"], "duplicate")
            with self.assertRaises(ValueError):
                job.seal()

    def test_invalid_http_and_changed_bytes_stop(self):
        for response in (Response(22, None), Response(22, 403), Response(56, 404), Response(0, 302),
                         Response(60, 503), Response(22, 429, retry_after="bad-secret"),
                         Response(22, 503, retry_after="30"), Response(0, 200, b"different")):
            with Session() as fx:
                fx.get.side_effect = [response, OK]
                job = fx.job()
                with self.assertRaises(ValueError):
                    job.read("release", URLS["release"])
                self.assertEqual(fx.get.call_count, 1)
                self.assertEqual(fx.events[-1]["outcome"], "failed")
                with self.assertRaisesRegex(ValueError, "closed"):
                    job.read("approval", URLS["approval"])
                self.assertNotIn("secret", json.dumps(fx.events))
                fx.sleep.assert_not_called()

    def test_attempt_limit_budget_and_expiry(self):
        with Session(attempts=2) as fx:
            fx.get.side_effect = [Response(56, None), Response(22, 503), OK]
            with self.assertRaisesRegex(ValueError, "terminal"):
                fx.job().read("artifact", URLS["artifact"])
            self.assertEqual(fx.get.call_count, 2)
            with self.assertRaisesRegex(ValueError, "already started"):
                fx.job()
            self.assertEqual(fx.events[-1]["outcome"], "duplicate")
            with patch.dict(os.environ, MODE="fresh_offline"), self.assertRaisesRegex(ValueError, "reused"):
                fx.job()
            with patch.dict(os.environ, RUNNER_NAME="replacement"), self.assertRaisesRegex(ValueError, "started"):
                fx.job()
            self.assertEqual(fx.get.call_count, 2)
        with Session(attempts=2) as fx:
            fx.clock.return_value = 100 + DAY - 2
            fx.get.side_effect = [Response(22, 429, retry_after="2")]
            with self.assertRaisesRegex(ValueError, "outside"):
                fx.job().read("approval", URLS["approval"])
            self.assertEqual(fx.get.call_args.args[-1], 2)
        with Session(seconds=4) as fx:
            fx.get.side_effect = lambda *_: fx.advance(4) or OK
            with self.assertRaisesRegex(ValueError, "expired"):
                fx.job().read("artifact", URLS["artifact"])

    def test_reauthenticate_before_after_and_between_attempts(self):
        for change in ("withdrawn", "signature", "revoked", "revision", "asset", "expired", "rollback", "during_wait"):
            with Session() as fx:
                def mutate(*_):
                    if change == "withdrawn":
                        fx.state = replace(fx.state, approval=fx.decision(expires_at=145))
                    if change == "signature":
                        src = fx.state.approval
                        fx.state = replace(fx.state, approval=Signed(src.raw, b"bad"))
                    if change == "revoked":
                        f = fx.inputs[TARGETS[0]]
                        f.rev["revoked"] = [digest(b"support")]
                        f.sign()
                    if change == "revision":
                        fx.state.revisions["qlirgo"] = "e" * 40
                    if change == "asset":
                        fx.state.documents[TARGETS[0]].upstream.write_bytes(b"changed")
                    if change == "expired":
                        fx.clock.return_value = DAY + 100
                    if change == "rollback":
                        fx.clock.return_value -= 1
                    if change == "during_wait":
                        fx.sleep.side_effect = lambda _: os.environ.update(GITHUB_RUN_ATTEMPT="2")
                    return Response(56, None)
                fx.get.side_effect = mutate
                with self.assertRaises((ValueError, RuntimeError), msg=change):
                    fx.job().read("latest", URLS["latest"])
                self.assertEqual(fx.get.call_count, 1)
                self.assertEqual(fx.sleep.call_count, int(change == "during_wait"))

    def test_dispatch_runner_url_and_archive_binding(self):
        with Session() as fx:
            for key in (*pair.OWNER, "GITHUB_RUN_ID", "GITHUB_SHA", "GITHUB_WORKFLOW_SHA"):
                with patch.dict(os.environ, {key: "invalid"}), self.assertRaises(ValueError):
                    fx.guard.matrix([])
            for key in ("TARGET", "MODE", "PHASE", "ROUTE", "RUNNER_NAME", "RUNNER_OS", "RUNNER_ARCH"):
                with patch.dict(os.environ, {key: "!"}), self.assertRaises(ValueError):
                    fx.job()
        for category, url in [("install?secret", URLS["approval"]), ("latest", URLS["release"]),
                              ("latest", URLS["latest"] + "?secret")]:
            with Session() as fx:
                with self.assertRaises(ValueError):
                    fx.job().read(category, url)
                self.assertEqual(fx.events[-1]["outcome"], "failed")
                self.assertNotIn("secret", json.dumps(fx.events))
        with Session() as fx:
            job = fx.job()
            fx.state.documents[TARGETS[0]].companion.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                job.seal()
            fx.get.assert_not_called()
            with self.assertRaises(ValueError):
                job.seal()

    def test_transient_read_refreshes_the_original_dispatch_and_respects_shorter_owner_expiry(self):
        with Session(missing=[1], expires=147) as fx:
            job = fx.select(fx.guard.matrix([])[0])
            fx.get.side_effect = [Response(56, None), OK]
            job.read("approval", URLS["approval"])
            self.assertEqual([c.args[2] for c in fx.get.call_args_list], [7, 6])
            self.assertEqual(job.seal()["expires_at"], 147)
        with Session(missing=[1]) as fx:
            job = fx.select(fx.guard.matrix([])[0])
            def withdraw(delay):
                fx.advance(delay)
                prior, = fx.state.history
                fx.state = replace(fx.state, history=(replace(prior, approval_id=digest(b"withdrawn")),))
            fx.get.side_effect = [Response(56, None), OK]
            fx.sleep.side_effect = withdraw
            with self.assertRaisesRegex(ValueError, "withdrawn"):
                job.read("approval", URLS["approval"])
            self.assertEqual(fx.get.call_count, 1)
            with self.assertRaisesRegex(ValueError, "closed"):
                job.seal()
        with Session() as fx, patch.dict(os.environ, GITHUB_RUN_ID="789"):
            with self.assertRaisesRegex(ValueError, "owner dispatch"):
                fx.guard.matrix([])

    def test_final_coverage_needs_this_jobs_successful_handoff(self):
        for refusal in ("unstarted", "reading", "failed", "runner", "early", "fresh"):
            with self.subTest(refusal=refusal), Session(missing=[1]) as fx:
                runner = "unused"
                if refusal != "unstarted":
                    job = fx.select(fx.guard.matrix([])[0])
                    runner = os.environ["RUNNER_NAME"]
                    if refusal == "failed":
                        fx.get.side_effect = [Response(22, 404)]
                        with self.assertRaisesRegex(ValueError, "terminal"):
                            job.read("artifact", URLS["artifact"])
                    elif refusal != "reading":
                        job.seal()
                fx.advance(2)
                result = fx.record(1, run=456, runner="other-fresh" if refusal == "runner" else runner,
                                   started=139 if refusal == "early" else 141, completed=142)
                audit = []
                if refusal == "fresh":
                    fx.guard.finish([result], audit)
                    self.assertEqual(sum(e["outcome"] == "accepted" for e in audit), 6)
                else:
                    with self.assertRaisesRegex(ValueError, "acquisition seal"):
                        fx.guard.finish([result], audit)
                    self.assertEqual(audit[-1], dict(stage="coverage", outcome="failed"))

    def test_final_coverage_requires_originals_and_current_run(self):
        with Session(missing=[1]) as fx:
            stopped, = fx.state.history[0].unmeasured
            for field in ("job", "runner"):
                events = []
                with self.subTest(reused=field), self.assertRaisesRegex(ValueError, "duplicate"):
                    fx.guard.finish([fx.record(1, run=456, **{field: stopped[field]})], events)
                self.assertEqual(events[-1]["outcome"], "duplicate")
            for changes in (dict(run=987), dict(run=123), dict(run=456, runner="host-0"),
                            dict(run=456, phase="pair_initial"), dict(run=456, build_id=digest(b"new"))):
                with self.assertRaises(ValueError):
                    fx.guard.finish([fx.record(1, **changes)], [])
            partial = []
            with self.assertRaises(ValueError):
                fx.guard.finish([], partial)
            self.assertEqual(partial[-1], dict(stage="coverage", outcome="failed"))
            self.assertEqual(sum(e["outcome"] == "missing" for e in partial), 1)
            one = fx.record(1, run=456)
            events = []
            with self.assertRaises(ValueError):
                fx.guard.finish([one, one], events)
            self.assertEqual(events[-1]["outcome"], "duplicate")
            with self.assertRaises(ValueError):
                replace(fx.guard, verify_original=lambda *_: False).matrix([])
            with patch.dict(os.environ, GITHUB_RUN_ID="123"), self.assertRaises(ValueError):
                fx.guard.matrix([])
            with patch.dict(os.environ, RUNNER_NAME="host-0", MODE="fresh_offline"), self.assertRaises(ValueError):
                fx.job()
            with patch.dict(os.environ, RUNNER_NAME="stopped-123-1", MODE="fresh_offline"), self.assertRaises(ValueError):
                fx.job()


if __name__ == "__main__":
    unittest.main()
