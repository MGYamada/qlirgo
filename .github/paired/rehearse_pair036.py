"""Exercise every single-job interruption with disposable keys and simulated reads.

This command has no live dispatch, network, installation or release mode.
"""
from collections import Counter
import json
import os
from pathlib import Path
import sys

if __name__ == "__main__":
    upstream = Path(sys.argv.pop(1)).resolve()
    sys.path[:0] = [str(Path(__file__).resolve().parent), str(upstream / "scripts")]

import pair036 as pair
from test_pair036 import BODY, OK, URLS, Session
from v036_public_read import Response
from v036_review import PHASES, READS, ROUTES, TARGETS, cells, digest, identity, require


def exercise(phase, route, missing, resource, on_seal, revisions=None):
    """Keep the initial successes. Only the absent cell gets a new runner."""
    with Session(phase, route, missing=[missing], expires=147, revisions=revisions) as fx:
        prior, = fx.state.history
        target, mode = cells(fx.plan)[missing]
        review, complete = [], []
        rows = fx.guard.matrix(review)
        require(rows == [dict(phase=phase, route=route, target=target, mode=mode,
                              runner=pair.HOSTS[target][0])], "wrong follow-up matrix")
        skipped = {(e["target"], e["mode"]) for e in review if e["outcome"] == "skip_verified"}
        require(skipped == set(cells(fx.plan)) - {(target, mode)}, "wrong inherited coverage")
        require(not any((r["target"], r["mode"]) in skipped for r in rows), "repeated measurement")

        job = fx.select(rows[0])
        # Exercise all endpoints. Only the failed one can be repeated.
        answers, expected = [], []
        for category, url in URLS.items():
            if category == resource:
                answers.append(Response(56, None))
                expected.append(url)
            answers.append(OK)
            expected.append(url)
        fx.get.side_effect = answers
        for category, url in URLS.items():
            require(job.read(category, url) == BODY, "different response")
        verified = job.seal()
        seal, = [e for e in fx.events if e.get("stage") == "seal"]
        require(seal == dict(stage="seal", outcome="verified", run=fx.guard.run,
                             decision=fx.guard.approval_id, runner=os.environ["RUNNER_NAME"],
                             target=target, mode=mode, at=141, handoff=identity(verified)),
                "missing or different acquisition seal")
        require(verified["target"] == target and verified["route"] == route
                and (verified["acquired_at"], verified["expires_at"]) == (141, 147),
                "wrong archive selection or handoff deadline")
        if on_seal:
            on_seal(fx, target, verified)
        require([c.args[0] for c in fx.get.call_args_list] == expected, "unexpected read sequence")
        attempts = [e for e in fx.events if e.get("stage") == "acquisition"]
        retries = [e for e in attempts if e["outcome"] == "retry"]
        require(len(attempts) == len(expected) and len(retries) == 1 and retries[0]["category"] == resource
                and {e["decision"] for e in attempts} == {fx.guard.approval_id}
                and {e["run"] for e in attempts} == {fx.guard.run}, "retry changed approval or run")
        require([(e["category"], e["attempt"]) for e in attempts if e["outcome"] == "verified"]
                == [(key, 2 if key == resource else 1) for key in READS], "incorrect attempt accounting")

        try:
            fx.guard.finish([], [])
        except ValueError as error:
            require("incomplete coverage" in str(error), "unexpected incomplete result")
        else:
            raise ValueError("accepted an unmeasured job")
        fx.advance(1)
        measurement = fx.record(missing, run=fx.guard.run, runner=os.environ["RUNNER_NAME"],
                                started=141, completed=142)
        fx.guard.finish([measurement], complete)
        accepted = [e for e in complete if e["outcome"] == "accepted"]
        require(len(accepted) == len(cells(fx.plan))
                and {e["record"] for e in accepted if e["run"] == prior.run}
                == {digest(s.raw) for s, _ in prior.records}
                and [e["record"] for e in accepted if e["run"] == fx.guard.run]
                == [digest(measurement[0].raw)], "wrong final coverage")
        require(fx.get.call_count == len(expected), "read after seal")
        return dict(phase=phase, route=route, target=target, mode=mode, plan=identity(fx.plan),
                    previous=dict(run=prior.run, decision=prior.approval_id, unmeasured=prior.unmeasured),
                    review=review, attempts=attempts, seal=seal, complete=accepted, recovered=resource,
                    handoff=identity(verified), acquired_at=verified["acquired_at"],
                    expires_at=verified["expires_at"])


def rehearse(on_seal=None, *, revisions=None):
    results = []
    for phase, modes in PHASES.items():
        for route in ROUTES:
            for index in range(len(TARGETS) * len(modes)):
                results.append(exercise(phase, route, index, READS[len(results) % len(READS)], on_seal, revisions))
    required = {(p, r, t, m) for p, modes in PHASES.items() for r in ROUTES for t in TARGETS for m in modes}
    require({tuple(row[k] for k in ("phase", "route", "target", "mode")) for row in results}
            == required and len(results) == 30, "incomplete rehearsal")
    attempts = [a for r in results for a in r["attempts"]]
    followups = [a for r in results for a in r["complete"] if a["run"] != r["previous"]["run"]]
    counts = dict(scenarios=len(results), read_attempts=len(attempts),
                  retries=Counter(a["category"] for a in attempts if a["outcome"] == "retry"),
                  extra_retry_decisions=sum(len({a["decision"] for a in r["attempts"]}) - 1 for r in results),
                  extra_retry_dispatches=sum(len({a["run"] for a in r["attempts"]}) - 1 for r in results),
                  follow_up_decisions=len({a["decision"] for a in attempts}),
                  follow_up_dispatches=sum(len({a["run"] for a in r["attempts"]}) for r in results),
                  retained=sum(len(r["complete"]) for r in results) - len(followups),
                  measured=Counter(a["mode"] for a in followups),
                  repeated=sum((a["target"], a["mode"]) != (r["target"], r["mode"])
                               for r, a in zip(results, followups, strict=True)))
    return dict(format="qlirgo.v036-recovery-rehearsal", version=1, synthetic=True,
                installed_qualified=False, release_authority=False, counts=counts, results=results)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("expected upstream checkout and a new output path")
    report = rehearse()
    with Path(sys.argv[1]).open("x", encoding="utf-8") as output:
        json.dump(report, output, sort_keys=True, separators=(",", ":"))
        output.write("\n")
    print(json.dumps(report["counts"], sort_keys=True))
