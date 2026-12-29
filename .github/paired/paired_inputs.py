"""Bind the selected qlirgo and Qleisli release checkouts, assets and archived build."""
import base64
import os
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
PEER = HERE.parents[1]
ROOT = PEER.parent
sys.path[:0] = [str(HERE), str(PEER / "scripts"), str(ROOT / "scripts")]
import paired_archives as assets
from check_release_ready import require
from check_v034_requirements import check
from v034_companion import GNU, encode, pin
from verify_v032_acquisition import verify_statement
from verify_v033_acquisition import check_policy
from verify_v034_acquisition import NAMESPACE, statement
from v034_inputs import PUBLIC, RUNNERS, positive
from v034_transfer import digest, read, put
import v034_public as upstream
import v034_clock as clock
import v034_trial as trial

SOURCE = "fb62005f5dc2adac4e0027a49aeb7d62f7073aa5"
BASE = "5d27b85ac75808d73671fe2fabd7d23dd3231fed"
APPROVAL = "5b39c5f399e45bba453f396b2e55665842375878"
REQUIREMENTS = "8099fcdbe1e05004fe3b9c37f4d1d98a3e0a7ce09d913c6dc27473a06a667226"
SUPPORT_PIN = "sha256:2e342f95d23092d91a99e0df5c6c091d0f1d55e41413d12f57134fabccbf6337"
AUTHORITY = "sha256:248ade796cf86de0fdafc30fa9c5adc0446baa8fda1301334c50e622ef1d59f1"
REVIEW = "repos/MGYamada/Qleisli/issues/comments/7886580201"
UPSTREAM_SIGNER = "SHA256:QWVs8Wi6ZZ16642m70iyTTalybTcwSIBez0RtS7A+Q4"
PHASES = {"pair_initial": ("online", "fresh_offline"), "pair_replay": ("replay",),
          "installed": ("online", "fresh_offline")}
KEYS = {"format", "version", "challenge", "phase", "route", "controller", "qleisli_controller",
        "source", "requirements_sha256", "release", "peer", "hosts"}
PIN = re.compile("sha256:[0-9a-f]{64}")
OID = re.compile("[0-9a-f]{40}")


def git(root, *args):
    return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=root, timeout=30)


def comment(path):
    require(path == REVIEW, "Different requirements review")
    args = ["/usr/bin/curl", "--disable", "--no-netrc", "--silent", "--fail",
            "--proto", "=https", "--max-time", "25", "--max-filesize", "1048576",
            "https://api.github.com/" + REVIEW]
    return assets.public_read(subprocess.check_output, args, timeout=30, env={"LC_ALL": "C"})


def approval():
    for ancestor in (SOURCE, BASE, APPROVAL):
        git(ROOT, "merge-base", "--is-ancestor", ancestor, "HEAD")
    ack = check(ROOT, BASE, APPROVAL, candidate=SOURCE, api=comment)
    require(ack["requirements_sha256"] == REQUIREMENTS
            and ack["source_tree"] == git(ROOT, "rev-parse", SOURCE + "^{tree}").decode().strip(),
            "Wrong Qleisli approval")
    raw = git(ROOT, "show", BASE + ":release/v0.3.4-requirements.json")
    scope = assets.decode(raw)["scope"]
    require(digest(raw) == REQUIREMENTS
            and SUPPORT_PIN == "sha256:" + scope["source_audit"]["support_package_sha256"],
            "Wrong approved support package")
    return scope


def native_target(route, target):
    require(target in RUNNERS and route in ("crates_io", "prebuilt"), "Unexpected pairing")
    return target.replace("-gnu", "-musl") if target == GNU and route == "prebuilt" else target


def validate_host(target, host, stage, *, authority=AUTHORITY):
    fields = {"artifact", "os_abi", "build_sha256", "platform_sha256", "authority_sha256", "policy_sha256",
              "documents", "time_source_id", "clock", "parents"}
    if target != GNU:
        fields.add("apple_team")
        require(re.fullmatch("[A-Z0-9]{10}", host["apple_team"]), "Unexpected Apple team")
    docs = PUBLIC | ({"previous-replay.json"} if stage != "installed" else set())
    if stage == "pair_replay":
        docs.add("issued.json")
    require(set(host) == fields and set(host["documents"]) == docs and host["authority_sha256"] == authority
            and host["clock"] == "system_utc" and host["time_source_id"] == clock.source_id(
                "installed" if stage == "installed" else "pair")
            and type(host["os_abi"]) is str and host["os_abi"].strip(), "Wrong authority, host or records")
    parents = ("candidate_id", "public_id") + (("pair_id",) if stage == "installed" else ())
    require(set(host["parents"]) == set(parents) and len(set(host["parents"].values())) == len(parents)
            and all(PIN.fullmatch(v) for v in host["parents"].values()), "Wrong reviewed prerequisites")
    for key in ("build_sha256", "platform_sha256", "policy_sha256"):
        require(PIN.fullmatch(host[key]), "Expected a pinned build, platform and policy")
    spec = host["artifact"]
    require(set(spec) == {"run", "attempt", "id", "head", "handoff", "zip", "report"} and OID.fullmatch(spec["head"]),
            "Unexpected Cargo handoff selection")
    for key in ("run", "attempt", "id"):
        positive(spec[key])
    for key in ("handoff", "zip", "report"):
        assets.ensure_identity(spec[key], (1 if key == "report" else 128) << 20)


def verify_documents(plan, target, host):
    documents = {}
    for name, text in host["documents"].items():
        raw = base64.b64decode(text, validate=True)
        require(0 < len(raw) < 65536, "Unexpected acquisition document size")
        documents[name] = raw
    policy, snapshot, revoked = (documents[name + ".json"] for name in ("policy", "snapshot", "revocations"))
    key = documents["authority.pub"]
    require(pin(key) == AUTHORITY and pin(policy) == host["policy_sha256"], "Unselected issuer or policy")
    verify_statement(NAMESPACE, key, documents["policy.sig"], statement(policy, snapshot, revoked))
    rules = assets.decode(policy)
    check_policy(rules, assets.VERSION)
    stage = "installed" if plan["phase"] == "installed" else "pair"
    require(rules["stage"] == stage and rules["route"] == plan["route"] and rules["target"] == target
            and rules["companion_target"] == native_target(plan["route"], target)
            and rules["key_sha256"] == AUTHORITY and rules["snapshot_sha256"] == pin(snapshot)
            and rules["revocations_sha256"] == pin(revoked) and rules["source_commit"] == SOURCE
            and rules["requirements_sha256"] == "sha256:" + REQUIREMENTS
            and rules["os_abi"] == host["os_abi"] and rules["max_offline_seconds"] == 86400,
            "Different installed or trial scope")
    snap = assets.decode(snapshot)
    require(all(snap[k] == v for k, v in host["parents"].items()), "Wrong qualification lineage")
    if stage == "pair":
        require(rules["time_source_id"] == host["time_source_id"]
                and snap["test_scope"]["previous_replay_id"] == pin(documents["previous-replay.json"]),
                "Different public replay or clock")
    if plan["phase"] == "pair_replay":
        require(rules["replay_sha256"] == pin(documents["issued.json"]), "Unselected pair record")
    else:
        require("replay_sha256" not in rules, "Unexpected replay authorization")


def matrix(raw, expected, current, other):
    require(0 < len(raw) <= 48_000 and digest(raw) == expected, "Unexpected qualification plan")
    plan = assets.decode(raw)
    phase = plan["phase"]
    require(set(plan) == KEYS and plan["format"] == "qlirgo.v034-pair-plan"
            and type(plan["version"]) is int and plan["version"] == 1 and phase in PHASES
            and re.fullmatch("[a-f0-9]{32}", plan["challenge"]) and plan["source"] == SOURCE
            and plan["requirements_sha256"] == REQUIREMENTS and plan["controller"] == current
            and plan["qleisli_controller"] == other and OID.fullmatch(current) and OID.fullmatch(other),
            "Unexpected release controllers, source or phase")
    upstream.decision(plan["release"])
    require(plan["release"]["tag_fingerprint"] == UPSTREAM_SIGNER, "Wrong Qleisli release signer")
    peer = plan["peer"]
    require(set(peer) == {"commit", "tag_object", "id", "assets", "support", "companion"}
            and OID.fullmatch(peer["commit"]) and OID.fullmatch(peer["tag_object"])
            and positive(peer["id"]) and set(peer["assets"]) == assets.NAMES, "Wrong companion release")
    assets.ensure_identity(peer["support"])
    assets.ensure_identity(peer["companion"])
    require(peer["support"]["sha256"] == SUPPORT_PIN and type(plan["hosts"]) is dict
            and 0 < len(plan["hosts"]) <= 3, "Different support archive or no selected hosts")
    matrix_rows = []
    for target, host in plan["hosts"].items():
        companion = native_target(plan["route"], target)
        validate_host(target, host, phase)
        verify_documents(plan, target, host)
        for mode in PHASES[phase]:
            matrix_rows.append(dict(target=target, companion=companion, runner=RUNNERS[target], mode=mode))
    return plan, matrix_rows


def inputs():
    e = os.environ
    require(Path.cwd() == ROOT and PEER == ROOT / "peer" and e["GITHUB_REPOSITORY"] == assets.REPO
            and e["GITHUB_REPOSITORY_ID"] == "1395987276" and e["GITHUB_EVENT_NAME"] == "workflow_dispatch"
            and e["GITHUB_REF_PROTECTED"] == "true" and e["GITHUB_REF"] == "refs/heads/main"
            and e["GITHUB_ACTOR_ID"] == "26708589" and e["GITHUB_ACTOR"] == "MGYamada"
            and e["GITHUB_RUN_ATTEMPT"] == "1", "Expected owner dispatch on protected main")
    head = git(PEER, "rev-parse", "HEAD").decode().strip()
    require(head == e["GITHUB_SHA"] == e["GITHUB_WORKFLOW_SHA"], "Different qlirgo controller")
    qhead = git(ROOT, "rev-parse", "HEAD").decode().strip()
    return matrix(base64.b64decode(e["PAIR_PLAN"], validate=True), e["PLAN_SHA256"], head, qhead)


def job():
    plan, rows = inputs()
    target, mode = os.environ["TARGET"], os.environ["MODE"]
    require(any(r["target"] == target and r["mode"] == mode for r in rows), "Job outside plan")
    work = Path(os.environ["MEASURE"])
    trial.private(work)
    require(work.stat().st_mode & 0o077 == 0 and work.stat().st_uid == os.getuid() != 0, "Wrong work directory")
    return plan, target, mode, work


def retained(work, target, selection):
    def api(path):
        return subprocess.check_output(["gh", "api", "repos/" + assets.REPO + "/actions/" + path], timeout=240)
    require(not any(work.iterdir()), "Expected fresh installation directory")
    run, artifact = "runs/" + str(selection["run"]), "artifacts/" + str(selection["id"])
    assets.producer(assets.decode(api(run)), assets.decode(api(artifact)), selection, target)
    payload = api(artifact + "/zip")
    data, _ = assets.retained(payload, selection)
    folder = work / "retained"
    folder.mkdir(mode=0o700)
    put(folder / assets.TAR, data)
    put(folder / "input.zip", payload)


def restore(work, selection):
    folder = work / "retained"
    payload = read(folder / "input.zip", assets.LIMIT)
    data, report = assets.retained(payload, selection)
    require(data == read(folder / assets.TAR, assets.LIMIT), "Changed handoff")
    put(folder / assets.REPORT, encode(report))


def main():
    os.umask(0o077)
    if sys.argv[1:] == ["matrix"]:
        plan, rows = inputs()
        approval()
        assets.tag(PEER, plan["peer"], versions=assets.VERSIONS)
        assets.public_read(upstream.preflight, plan["release"], SOURCE)
        with open(os.environ["GITHUB_OUTPUT"], "a") as out:
            print("matrix=" + encode(dict(include=rows)).decode().strip(), file=out)
            print("source=" + SOURCE, file=out)
            print("commit=" + plan["peer"]["commit"], file=out)
            print("phase=" + plan["phase"], file=out)
    elif sys.argv[1:] == ["retain"]:
        plan, target, _, work = job()
        retained(work, target, plan["hosts"][target]["artifact"])
    else:
        raise SystemExit("Expected matrix or retain")


if __name__ == "__main__":
    main()
