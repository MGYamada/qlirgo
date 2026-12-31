"""Bounded pre-installation reads under the Qleisli rehearsal policy.

There is no production dispatch, installation or release entry point. As in the
historical workflows, the enclosing trusted controller supplies observations
of the checkouts and current owner approval independently of downloaded data.
"""

from collections.abc import Callable
from dataclasses import dataclass, field
from email.utils import parsedate_to_datetime
import os
import re
import time

import v036_public_read as web
import v036_review as review
from v036_review import digest, identity, require
from verify_v033_acquisition import ARCHIVES, check_asset
from verify_v036_acquisition import verify_pair

HOSTS = {
    "aarch64-apple-darwin": ("macos-15", "macOS", "ARM64"),
    "x86_64-apple-darwin": ("macos-15-intel", "macOS", "X64"),
    "x86_64-unknown-linux-gnu": ("ubuntu-24.04", "Linux", "X64"),
}
OWNER = {
    "GITHUB_REPOSITORY": "MGYamada/qlirgo",
    "GITHUB_REPOSITORY_ID": "1395987276",
    "GITHUB_EVENT_NAME": "workflow_dispatch",
    "GITHUB_REF_PROTECTED": "true",
    "GITHUB_REF": "refs/heads/main",
    "GITHUB_ACTOR_ID": "26708589",
    "GITHUB_ACTOR": "MGYamada",
    "GITHUB_TRIGGERING_ACTOR": "MGYamada",
    "GITHUB_RUN_ATTEMPT": "1",
    "GITHUB_WORKFLOW_REF": "MGYamada/qlirgo/.github/workflows/v036-pair.yml@refs/heads/main",
    "RUNNER_ENVIRONMENT": "github-hosted",
}


@dataclass(frozen=True)
class State:
    """Fresh independently observed commits, signed files and original observations."""
    revisions: dict
    documents: dict
    approval: review.Signed
    history: tuple[review.Interrupted, ...]


@dataclass(frozen=True)
class Authority:
    plan: dict
    approval_id: str
    owner_key: bytes
    observer_key: bytes
    refresh: Callable[[], State]
    verify_original: Callable[[bytes, dict, dict], bool]
    run: int
    _started: dict = field(default_factory=dict, init=False, repr=False, compare=False)
    _sealed: dict = field(default_factory=dict, init=False, repr=False, compare=False)

    def claim(self, target, mode, runner, events):
        """One acquisition per selected job in this controller. Failures also consume it."""
        cell = (target, mode)
        if cell in self._started or runner in self._started.values():
            events.append(dict(stage="acquisition", target=target, mode=mode, outcome="duplicate"))
            raise ValueError("reused runner or job has already started")
        self._started[cell] = runner

    def _record_seal(self, target, mode, runner, at):
        """Bind this simulation's final observations to successful local handoffs."""
        cell = (target, mode)
        require(self._started.get(cell) == runner and cell not in self._sealed, "unclaimed or duplicate seal")
        self._sealed[cell] = (self.run, self.approval_id, identity(self.plan), runner, at)

    def inspect(self, events, *, final=None):
        """Rebuild from current signed files. Neither the matrix nor a prior success is trusted."""
        state = self.refresh()
        env = os.environ
        commit = state.revisions["qlirgo_controller"]
        require(all(env.get(k) == v for k, v in OWNER.items())
                and re.fullmatch("[1-9][0-9]{0,18}", env.get("GITHUB_RUN_ID", ""))
                and type(self.run) is int and int(env["GITHUB_RUN_ID"]) == self.run
                and env.get("GITHUB_SHA") == env.get("GITHUB_WORKFLOW_SHA") == commit,
                "expected original owner dispatch and protected checkouts")
        limits = self.plan["reads"]
        current = review.plan(state.revisions, self.plan["phase"], self.plan["route"], state.documents,
                              **{k: limits[k] for k in ("resources", "attempts", "seconds")})
        require(identity(current) == identity(self.plan), "plan, revision or approval inputs changed")
        decision = review.authorize(current, state.approval, self.owner_key, self.approval_id, int(time.time()))
        history_audit = []
        try:
            scope = review.recovery(current, state.history, self.owner_key, self.observer_key,
                                    self.verify_original, int(time.time()), history_audit)
        finally:
            # Separate historical verification from this run's skips and measurements.
            events.extend(e for e in history_audit
                          if e.get("stage") == "history" or e["outcome"] in {"failed", "duplicate"})
        received = [row for prior in state.history for row in prior.records]
        complete = final is not None
        if complete:
            require({digest(s.raw) for s, _ in received} == set(decision["accepted"]),
                    "previous observations changed")
            received.extend(final)
        observed = {}

        def recheck(raw, record, host):
            if record["run"] == self.run:
                observed[record["target"], record["mode"]] = record["runner"], record["started"]
            return self.verify_original(raw, record, host)

        missing = review.verify_set(current, decision, received, self.observer_key, recheck,
                                    int(time.time()), events, scope=scope, complete=complete)
        for entry in events:
            if entry.get("outcome") == "accepted":
                require((entry["run"] == self.run) == (entry["record"] not in decision["accepted"]),
                        "wrong or reused dispatch")
        if complete:
            for cell, (runner, started) in observed.items():
                seal = self._sealed.get(cell)
                require(seal and seal[:4] == (self.run, self.approval_id, identity(current), runner)
                        and seal[4] <= started, "measurement lacks a matching prior acquisition seal")
        require(decision["issued_at"] <= time.time() < decision["expires_at"], "validation expired")
        return state, decision, missing

    def matrix(self, events):
        audit = []
        try:
            _, _, missing = self.inspect(audit)
            return [row | dict(runner=HOSTS[row["target"]][0], route=self.plan["route"],
                               phase=self.plan["phase"]) for row in missing]
        except Exception:
            audit.append(dict(stage="matrix", outcome="failed"))
            raise
        finally:
            events.extend(audit)

    def finish(self, fresh, events):
        audit = []
        try:
            self.inspect(audit, final=tuple(fresh))
        except Exception:
            if not audit or audit[-1]["outcome"] not in {"failed", "duplicate"}:
                audit.append(dict(stage="coverage", outcome="failed"))
            raise
        finally:
            events.extend(audit)


def transient(reply):
    """An explicit permanent HTTP error always wins over a transport symptom."""
    if reply.status is not None and reply.status != 200:
        return reply.status in {408, 429, 500, 502, 503, 504} and reply.code in {0, 22, 6, 7, 18, 28, 52, 55, 56, 92}
    return reply.code in {6, 7, 18, 28, 52, 55, 56, 92}


def retry_delay(reply, attempt, now):
    value = reply.retry_after
    if value is None:
        return 2 ** (attempt - 1)
    if re.fullmatch("[0-9]{1,8}", value):
        return int(value)
    require(web.http_date(value), "invalid retry delay")
    return max(0, parsedate_to_datetime(value).timestamp() - now)


class Acquisition:
    """A one-shot read ledger per fresh job. Close permanently on any failure."""
    def __init__(self, authority, events):
        self.authority, self.events = authority, events
        self.open, self.used, self.present = True, set(), set()
        self.job = tuple(os.environ.get(k, "") for k in ("TARGET", "MODE", "PHASE", "ROUTE", "GITHUB_RUN_ID", "RUNNER_NAME"))
        self.last_wall, self.last_tick = time.time(), time.monotonic()
        self.check(initial=True)
        authority.claim(self.job[0], self.job[1], self.job[-1], events)

    def now(self):
        wall, tick = time.time(), time.monotonic()
        require(wall >= self.last_wall and tick >= self.last_tick, "clock moved backwards")
        self.last_wall, self.last_tick = wall, tick
        return wall, tick

    def check(self, initial=False):
        events = []
        try:
            state, decision, missing = self.authority.inspect(events)
            target, mode, phase, route, run, runner = self.job
            current = self.authority.plan
            require((phase, route) == (current["phase"], current["route"])
                    and dict(target=target, mode=mode) in missing, "job outside the approved matrix")
            require((os.environ.get("RUNNER_OS"), os.environ.get("RUNNER_ARCH")) == HOSTS[target][1:]
                    and re.fullmatch("[A-Za-z0-9._-]{1,128}", runner)
                    and all(event.get("runner") != runner for event in events)
                    and self.job == tuple(os.environ.get(k) for k in
                        ("TARGET", "MODE", "PHASE", "ROUTE", "GITHUB_RUN_ID", "RUNNER_NAME")),
                    "changed operation or reused runner")
            for name, field in ARCHIVES.items():
                path = getattr(state.documents[target], field)
                if path.exists() or path.is_symlink() or name in self.present:
                    check_asset(current["hosts"][target]["packages"][name], path)
                    self.present.add(name)
            require(self.now()[0] < decision["expires_at"], "review expired")
            if initial:
                self.events.extend(events)
            return state, decision["expires_at"]
        except Exception:
            self.events.extend(events)
            self.events.append(dict(stage="review", outcome="failed"))
            raise

    def read(self, category, url):
        # Record refusals before an attempt without copying untrusted strings to logs.
        refusal = dict(stage="acquisition", outcome="failed",
                       category=category if type(category) is str and category in review.READS else "invalid")
        try:
            require(self.open, "acquisition already closed")
            self.open = False
            qualified = self.authority.plan["reads"]
            require(type(url) is str and refusal["category"] != "invalid", "public read not permitted")
            key = digest(url.encode("utf-8"))
            found = [r for r in qualified["resources"] if r["url_id"] == key and r["category"] == category]
            require(len(found) == 1, "public read not permitted")
            if key in self.used:
                refusal["outcome"] = "duplicate"
                raise ValueError("read permission already consumed")
            self.used.add(key)
            resource = found[0]
            wall, start = self.now()
        except Exception:
            self.events.append(refusal)
            raise
        end = start + qualified["seconds"]
        for attempt in range(1, qualified["attempts"] + 1):
            event = dict(stage="acquisition", category=category, attempt=attempt, outcome="failed",
                         curl_exit=None, http_status=None, elapsed_ms=0,
                         decision=self.authority.approval_id, run=int(self.job[4]))
            self.events.append(event)
            try:
                _, expiry = self.check()
                now, tick = self.now()
                remaining = min(expiry - now, end - tick, wall + qualified["seconds"] - now)
                require(remaining >= 0.01, "read budget exhausted")
                reply = web.get(url, resource["limit"], remaining)
                event.update(curl_exit=reply.code, http_status=reply.status)
                self.check()
                now, tick = self.now()
                budget = min(expiry - now, end - tick, wall + qualified["seconds"] - now)
                require(budget > 0, "read expired")
                if reply.code == 0 and reply.status == 200:
                    require(0 < len(reply.body) <= resource["limit"]
                            and digest(reply.body) == resource["sha256"], "different public bytes")
                    require(self.now()[1] < end and self.last_wall < min(expiry, wall + qualified["seconds"]),
                            "verification expired")
                    event["outcome"] = "verified"
                    self.open = True
                    return reply.body
                require(transient(reply) and attempt < qualified["attempts"], "terminal public read failure")
                delay = retry_delay(reply, attempt, now)
                require(delay < budget, "retry outside review window")
                event.update(outcome="retry", delay_ms=int(delay * 1000))
                time.sleep(delay)
            finally:
                event["elapsed_ms"] = max(0, int((time.monotonic() - start) * 1000))
        raise ValueError("no permitted attempts")

    def seal(self):
        """Recheck actual archive bytes, close before installation or offline measurement."""
        require(self.open, "acquisition already closed")
        self.open = False
        target, _, phase, route, _, _ = self.job
        event = dict(stage="seal", outcome="failed")
        self.events.append(event)
        state, expiry = self.check()
        verified = verify_pair(state.documents[target], phase=phase, route=route, target=target)
        _, latest = self.check()
        # expires_at is the derived handoff deadline, not a signed file. A
        # shorter owner window must reach the actual installer as well.
        verified["expires_at"] = min(verified["expires_at"], expiry, latest)
        at = int(self.now()[0])
        require(verified["acquired_at"] <= at < verified["expires_at"], "handoff already expired")
        self.authority._record_seal(target, self.job[1], self.job[-1], at)
        event.update(outcome="verified", target=target, mode=self.job[1], runner=self.job[-1], at=at,
                     run=self.authority.run, decision=self.authority.approval_id, handoff=identity(verified))
        return verified
