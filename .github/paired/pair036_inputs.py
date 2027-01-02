"""Check owner-selected v0.3.6 pair trials against the retained public installations."""
import base64
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paired_inputs as common
from paired_inputs import HERE, PEER, ROOT, PHASES, assets, clock, encode, git, pin, read, require
from check_v036_requirements import check
from v034_native import record_inputs
from v034_transfer import digest
from native_companion import GNU, TARGETS
import v036_pair as pair
import v036_public as public
from verify_v036_acquisition import signed_pair_inputs

CONTROLLER = "ac051cf77a6e00dafb42f62d5476f6af8ef3ecf2"
BASE = "6769b66f6bbbba2ecf87463f1ce9c25c93490b64"
APPROVAL = "9be0efe1c79b4e6c41f1513163ac2351cb2631b9"
REVIEW = "repos/MGYamada/Qleisli/issues/comments/8285592514"
COMPANION = "20695332aa5516852f56332d4c82b4bdf27ba496"
AUTHORITY = "sha256:76ab651d34425bd9c6cc42aa44d19710dc6e8205b5ab0e325e1bde7f34637948"
PUBLICATION = "sha256:7e330a2e7fc404a4cf2bb1a443dd9e7bef23de51820065d41e64103bfbf9da39"
WORKFLOW = "MGYamada/qlirgo/.github/workflows/v036-pair.yml@refs/heads/main"
KEYS = {"format", "version", "controller", "qleisli_controller", "publication_sha256",
        "challenge", "phase", "route", "hosts"}


def publication():
    raw = read(HERE / "v036-published.json")
    require(pin(raw) == PUBLICATION, "Changed published inputs")
    fixed = assets.decode(raw)
    release, peer = fixed["release"], fixed["peer"]
    public.decision(release)
    require(fixed["format"] == "qlirgo.v036-published-inputs" and fixed["version"] == 1
            and release["id"] == pair.RELEASE_ID and release["tag_object"] == pair.TAG_OBJECT
            and peer["commit"] == COMPANION and peer["id"] == 507446445
            and peer["tag_object"] == assets.SIGNED_RELEASES[assets.V036.qlirgo]
            and set(peer["assets"]) == assets.layout(assets.V036)[3]
            and set(fixed["hosts"]) == set(TARGETS), "Wrong published products")
    return fixed


def _curl_version(curl, env):
    try:
        version = subprocess.run(curl + ["--version"], env=env, timeout=5, capture_output=True)
    except (OSError, subprocess.TimeoutExpired):
        return "unknown"
    match = re.match(rb"curl ([0-9]+\.[0-9]+\.[0-9]+) ", version.stdout)
    return match[1].decode("ascii") if version.returncode == 0 and match else "unknown"


def _report_approval_get(client, code, start, metadata):
    """Keep diagnostics separate from the approval bytes and decision."""
    def number(value, pattern=rb"[0-9]{1,12}"):
        return value.decode("ascii") if re.fullmatch(pattern, value) else "unknown"

    elapsed_ms = (time.monotonic_ns() - start) // 1_000_000
    parts = metadata.split(b"\n")
    if len(parts) != 6 or parts[-1]:
        parts = [b""] * 5
    status = number(parts[0], rb"[0-9]{3}")
    protocol = number(parts[1], rb"[0-9](?:\.[0-9])?")
    print(f"approval_get curl={client} exit={code} http_status={status} "
          f"http_version={protocol} elapsed_ms={elapsed_ms} remaining={number(parts[2])} "
          f"reset_utc_epoch={number(parts[3])} retry_after_seconds={number(parts[4])}",
          file=sys.stderr, flush=True)


def comment(path):
    require(path == REVIEW, "Different requirements review")
    env = {"LC_ALL": "C"}
    curl = ["/usr/bin/curl", "--disable"]
    client = _curl_version(curl, env)
    # curl 8.7.1 can report exit 56 for an HTTP/2 error under --fail.
    fields = ("%{stderr}%{http_code}\n%{http_version}\n%header{x-ratelimit-remaining}\n"
              "%header{x-ratelimit-reset}\n%header{retry-after}\n")
    start = time.monotonic_ns()
    try:
        result = subprocess.run(curl + [
            "--no-netrc", "--silent", "--fail", "--proto", "=https",
            "--max-time", "25", "--max-filesize", "1048576", "--write-out", fields,
            "https://api.github.com/" + REVIEW], timeout=30, env=env, capture_output=True)
    except subprocess.TimeoutExpired as exc:
        _report_approval_get(client, "timeout", start, b"")
        raise subprocess.TimeoutExpired("approval GET", exc.timeout) from None
    _report_approval_get(client, result.returncode, start, result.stderr)
    if result.returncode:
        raise subprocess.CalledProcessError(result.returncode, "approval GET")
    return result.stdout


def approval(plan):
    for ancestor in (public.SOURCE, BASE, APPROVAL):
        git(ROOT, "merge-base", "--is-ancestor", ancestor, "HEAD")
    ack = check(ROOT, BASE, APPROVAL, candidate=public.SOURCE, api=comment)
    require(ack["requirements_sha256"] == pair.REQUIREMENTS, "Different requirements approval")
    audit = assets.decode(git(ROOT, "show", BASE + ":release/v0.3.6-requirements.json"))["scope"]["source_audit"]
    require(plan["peer"]["support"]["sha256"] == "sha256:" + audit["support_package_sha256"],
            "Wrong approved support package")
    assets.tag(PEER, plan["peer"], versions=assets.V036)
    helper = "examples/provision_verified_pair.rs"
    require(pin(git(PEER, "show", COMPANION + ":" + helper)) == pin(read(PEER / helper)) == pair.INSTALLER,
            "Different provisioning helper")


def build_record(fixed, target, route):
    expected = fixed["hosts"][target]["builds"][route]
    executables = {name: expected["files"]["bin/" + name] for name in assets.TOOLS}
    return dict(expected, executables=executables, support_crate=fixed["peer"]["support"])


def trust_root(plan, target):
    """Both trial passes and replay use the same published files and controller pair."""
    return dict(format="qlirgo.v036-pair-trust", version=1, publication_sha256=PUBLICATION,
                controller=plan["controller"], qleisli_controller=CONTROLLER, source=public.SOURCE,
                requirements_sha256=pair.REQUIREMENTS, target=target, route=plan["route"], key_sha256=AUTHORITY)


def operation(plan, target):
    return dict(phase=plan["phase"], route=plan["route"], target=target)


def arguments(directory, host):
    return SimpleNamespace(records=directory, policy=directory / "policy.json", policy_sha256=host["policy_sha256"],
                           key=directory / "authority.pub", signature=directory / "policy.sig")


def bind(plan, target, policy, snapshot, host, build):
    pair.check_selection(policy, snapshot)
    installed = plan["phase"] == "installed"
    require(policy["stage"] == ("installed" if installed else "pair")
            and policy["max_offline_seconds"] == 86_400, "Different stage or offline lifetime")
    require(policy["os_abi"] == host["os_abi"] and policy["key_sha256"] == AUTHORITY
            and policy["clock"] == "system_utc"
            and all(snapshot[k] == v for k, v in host["parents"].items())
            and snapshot["support_crate"] == build["support_crate"] == plan["peer"]["support"]
            and snapshot["companion_asset"] == build["companion_asset"]
            and all(snapshot["executables"][k] == v for k, v in build["executables"].items())
            and pin(encode(build)) == host["build_sha256"], "Different pair, archive, parent or clock policy")
    if policy["stage"] == "pair":
        require(policy["trust_root_id"] == pin(encode(trust_root(plan, target)))
                and policy["companion_build_id"] == host["build_sha256"]
                and policy["time_source_id"] == host["time_source_id"], "Different trust root, build or clock")


def documents(plan, target, host, build):
    with tempfile.TemporaryDirectory() as temp:
        trial = plan["phase"] != "installed"
        directory = record_inputs(Path(temp), host, plan["phase"] == "pair_replay", published=trial)
        policy, snapshot, revocations, _ = signed_pair_inputs(arguments(directory, host), **operation(plan, target))
        if trial:
            prior = assets.decode(read(directory / "previous-replay.json"))
            require(revocations["issued_at"] > prior["revocations_as_of"], "Stale pair revocations")
        # The upstream verifier bounds both signed windows independently.
        bind(plan, target, policy, snapshot, host, build)


def matrix(raw, expected, current, other):
    require(0 < len(raw) <= 48_000 and digest(raw) == expected, "Unexpected qualification plan")
    plan = assets.decode(raw)
    require(set(plan) == KEYS and plan["format"] == "qlirgo.v036-pair-plan"
            and type(plan["version"]) is int and plan["version"] == 1 and plan["phase"] in PHASES
            and plan["route"] in ("crates_io", "prebuilt") and re.fullmatch("[a-f0-9]{32}", plan["challenge"])
            and plan["controller"] == current and common.OID.fullmatch(current)
            and plan["qleisli_controller"] == other == CONTROLLER and plan["publication_sha256"] == PUBLICATION
            and type(plan["hosts"]) is dict and 0 < len(plan["hosts"]) <= len(TARGETS), "Wrong published pair plan")
    fixed = publication()
    plan.update(release=fixed["release"], peer=fixed["peer"], source=public.SOURCE,
                requirements_sha256=pair.REQUIREMENTS)
    rows = []
    phase = plan["phase"]
    for target, host in plan["hosts"].items():
        companion = common.native_target(plan["route"], target)
        selected = fixed["hosts"][target]
        fields = {"documents", "policy_sha256", "parents"}
        if target != GNU:
            fields.add("apple_team")
            require(pin(host["apple_team"].encode("ascii")) == selected["apple_team_sha256"], "Different Apple team")
        require(set(host) == fields, "Unreviewed host overrides")
        build = build_record(fixed, target, plan["route"])
        host.update(artifact=selected["artifact"], os_abi=selected["os_abi"], platform_sha256=selected["platform_sha256"],
                    build_sha256=pin(encode(build)), clock="system_utc", authority_sha256=AUTHORITY,
                    time_source_id=clock.source_id("installed" if phase == "installed" else "pair"))
        common.validate_host(target, host, phase, authority=AUTHORITY)
        documents(plan, target, host, build)
        rows.extend(dict(target=target, companion=companion, runner=common.RUNNERS[target], mode=mode)
                    for mode in PHASES[phase])
    return plan, rows


def inputs():
    e = os.environ
    require(Path.cwd() == ROOT and PEER == ROOT / "peer" and e["GITHUB_REPOSITORY"] == assets.REPO
            and e["GITHUB_REPOSITORY_ID"] == "1395987276" and e["GITHUB_EVENT_NAME"] == "workflow_dispatch"
            and e["GITHUB_REF_PROTECTED"] == "true" and e["GITHUB_REF"] == "refs/heads/main"
            and e["GITHUB_ACTOR_ID"] == "26708589" and e["GITHUB_ACTOR"] == e["GITHUB_TRIGGERING_ACTOR"] == "MGYamada"
            and e["GITHUB_RUN_ATTEMPT"] == "1" and e["GITHUB_WORKFLOW_REF"] == WORKFLOW,
            "Expected original owner dispatch on protected main")
    head = git(PEER, "rev-parse", "HEAD").decode().strip()
    require(head == e["GITHUB_SHA"] == e["GITHUB_WORKFLOW_SHA"], "Different qlirgo controller")
    upstream = git(ROOT, "rev-parse", "HEAD").decode().strip()
    return matrix(base64.b64decode(e["PAIR_PLAN"], validate=True), e["PLAN_SHA256"], head, upstream)


def job():
    plan, rows = inputs()
    target, mode = os.environ["TARGET"], os.environ["MODE"]
    require(any(r["target"] == target and r["mode"] == mode for r in rows), "Job outside plan")
    work = Path(os.environ["MEASURE"])
    common.trial.private(work)
    require(work.stat().st_mode & 0o077 == 0 and work.stat().st_uid == os.getuid() != 0, "Wrong work directory")
    return plan, target, mode, work


def main():
    os.umask(0o077)
    if sys.argv[1:] == ["matrix"]:
        plan, rows = inputs()
        approval(plan)
        run = common.positive(int(os.environ["GITHUB_RUN_ID"]))
        raw = public.audit(plan, os.environ["PLAN_SHA256"], run)
        common.put(Path(os.environ["RUNNER_TEMP"]) / "qleisli-downloads.json", raw)
        with open(os.environ["GITHUB_OUTPUT"], "a") as out:
            print("matrix=" + encode(dict(include=rows)).decode().strip(), file=out)
            print("source=" + public.SOURCE, file=out)
            print("commit=" + COMPANION, file=out)
            print("phase=" + plan["phase"], file=out)
            print("audit=" + digest(raw), file=out)
    elif sys.argv[1:] == ["retain"]:
        plan, target, _, work = job()
        common.retained(work, target, plan["hosts"][target]["artifact"])
    else:
        raise SystemExit("Expected matrix or retain")


if __name__ == "__main__":
    main()
