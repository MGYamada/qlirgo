"""Offline exercises for the proposed public-read and coverage rules.

Only synthetic responses enter this model. It cannot fetch, dispatch, sign,
install, or qualify a pair. No existing release plan authorizes these rules.
"""
from dataclasses import dataclass
from email.utils import parsedate_to_datetime
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from paired_inputs import PHASES, RUNNERS, encode, native_target, pin, require
from pair035_inputs import CONTROLLER, PUBLICATION, build_record, publication

READS = ("approval", "release", "latest", "artifact")
TRANSPORT = {6, 7, 18, 28, 52, 55, 56, 92}
TRANSIENT_HTTP = {408, 429, 500, 502, 503, 504}


@dataclass(frozen=True)
class Reply:
    curl: int
    status: int | None
    seconds: int = 1
    retry_after: str | None = None
    verified: bool = True


def delay(header, now):
    if header is None:
        return 2
    require(0 < len(header) <= 64, "Invalid Retry-After")
    if header.isascii() and header.isdecimal():
        return max(1, int(header))
    when = parsedate_to_datetime(header)
    require(when.tzinfo is not None, "Ambiguous Retry-After")
    return max(1, int(when.timestamp()) - now)


def rehearse_read(endpoint, replies, check, events, *, start=100, expires=160, attempts=3, budget=30):
    """Exercise one read with a virtual clock. Values here are test inputs only."""
    require(endpoint in READS and 1 <= attempts <= 3 and 1 <= budget <= 30, "Outside rehearsal scope")
    now, stop = start, min(start + budget, expires)
    for index in range(attempts):
        require(now < stop and check(now), "Approval withdrawn, expired or changed")
        require(index < len(replies), "Missing read result")
        response = replies[index]
        require(type(response.curl) is int and 0 <= response.curl <= 255
                and (response.status is None or type(response.status) is int and 100 <= response.status <= 599)
                and type(response.seconds) is int and response.seconds >= 0, "Invalid read result")
        now += response.seconds
        event = dict(stage="acquisition", endpoint=endpoint, attempt=index + 1,
                     elapsed=now - start, curl_exit=response.curl, http_status=response.status)
        event["outcome"] = "failed"
        events.append(event)
        require(now < stop and check(now), "Approval withdrawn, expired or changed")
        require(response.verified is True, "Input verification failed")
        if response.curl == 0 and response.status == 200:
            event["outcome"] = "success"
            return
        if response.status is not None and response.status >= 300:
            retry = response.status in TRANSIENT_HTTP and response.curl in {0, 22, *TRANSPORT}
        else:
            retry = response.curl in TRANSPORT
        require(retry and index + 1 < attempts, "Permanent failure or attempt limit")
        wait = delay(response.retry_after, now)
        require(now + wait < stop, "Retry exceeds budget or expiry")
        event["delay"] = wait
        now += wait


@dataclass(frozen=True)
class Observation:
    inputs: str
    target: str
    mode: str
    run: int
    job: int
    runner: str
    receipt: str


def remaining(plan, previous, approved, events):
    """Model review of separately authenticated receipts under explicit permission."""
    phase, route = plan["phase"], plan["route"]
    require(phase in PHASES and route in ("crates_io", "prebuilt")
            and plan["hosts"] and set(plan["hosts"]) <= RUNNERS.keys(), "Unknown plan")
    identity = pin(encode(plan))
    needed = {(target, mode) for target in plan["hosts"] for mode in PHASES[phase]}
    runners, jobs, receipts = set(), set(), set()
    for record in previous:
        key = record.target, record.mode
        event = dict(target=record.target, mode=record.mode, run=record.run, job=record.job)
        if record.inputs != identity or record not in approved:
            events.append(dict(event, outcome="rejected"))
            raise ValueError("Unapproved or changed evidence")
        if (key not in needed or record.runner in runners or (record.run, record.job) in jobs
                or record.receipt in receipts):
            events.append(dict(event, outcome="duplicate_or_out_of_scope"))
            raise ValueError("Duplicate, reused runner or wrong operation")
        require(record.run > 0 and record.job > 0 and record.runner and record.receipt, "Missing evidence")
        runners.add(record.runner)
        jobs.add((record.run, record.job))
        receipts.add(record.receipt)
        needed.remove(key)
        events.append(dict(event, outcome="skip_verified"))
    require(set(previous) == set(approved), "Incomplete evidence set")
    return [dict(target=host, companion=native_target(route, host), runner=RUNNERS[host], mode=mode)
            for host, mode in sorted(needed)]


def scenario(target, route):
    fixed = publication()
    return dict(phase="installed", route=route, hosts={target: build_record(fixed, target, route)},
                challenge="synthetic", product=fixed["peer"]["commit"], qleisli_controller=CONTROLLER,
                publication_sha256=PUBLICATION, controller="synthetic", parents=["synthetic"])


def main():
    events = []
    rehearse_read("approval", [Reply(56, None), Reply(0, 200)], lambda now: True, events)
    plan = scenario("aarch64-apple-darwin", "prebuilt")
    inputs = pin(encode(plan))
    online = Observation(inputs, "aarch64-apple-darwin", "online", 1, 1, "host-a", pin(b"online"))
    offline = Observation(inputs, online.target, "fresh_offline", 2, 2, "host-b", pin(b"offline"))
    rows = remaining(plan, [online], {online}, events)
    require([row["mode"] for row in rows] == ["fresh_offline"], "Repeated online measurement")
    missing = remaining(plan, [online, offline], {online, offline}, [])
    print(json.dumps(dict(synthetic=True, release_authority=False, events=events,
                          network_retries=sum("delay" in event for event in events),
                          extra_dispatches_for_read=0, additional_owner_decisions_for_read=0,
                          follow_up_plan_reviews=1, follow_up_matrix=rows,
                          repeated_online=sum(row["mode"] == "online" for row in rows),
                          remaining_after_recovery=missing), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
