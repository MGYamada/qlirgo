"""One public registry or prebuilt rehearsal on an independent native host."""
import os
from pathlib import Path
import sys
import time
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paired_inputs as selected
from paired_inputs import PEER, SOURCE, REQUIREMENTS, assets, clock, upstream, require, read, put, encode, pin
from v034_native import ARCHIVE, GNU, SUPPORT, legacy_control, platform_record, record_inputs
from verify_v034_acquisition import verify
from v034_install import launch
from v034_transfer import SECRET
from v034_pair_use import routes


def bind(plan, report, acquired, snapshot, host, scope):
    target, route, mode = report["target"], plan["route"], report["mode"]
    stage = "installed" if plan["phase"] == "installed" else "pair"
    require(acquired["stage"] == stage and acquired["route"] == route
            and acquired["source_commit"] == SOURCE and acquired["requirements_sha256"] == "sha256:" + REQUIREMENTS
            and acquired["product_version"] == assets.VERSION and acquired["target"] == target
            and acquired["companion_target"] == selected.native_target(route, target)
            and acquired["clock"] == host["clock"] and acquired["max_offline_seconds"] == 86400
            and acquired["key_sha256"] == host["authority_sha256"]
            and acquired["os_abi"] == host["os_abi"] and acquired["policy_sha256"] == host["policy_sha256"]
            and ("replay_sha256" in acquired) == (mode == "replay"), "Inconsistent acquisition policy")
    if stage == "pair":
        require(acquired["time_source_id"] == host["time_source_id"], "Different time policy")
    routes(acquired, snapshot)
    build, package = report["build"], report["public"]["package"]
    require(all(snapshot[k] == v for k, v in host["parents"].items())
            and snapshot["std_content_id"] == scope["source_audit"]["std_content_id"]
            and snapshot["upstream_asset"] == {k: package[k] for k in ("bytes", "sha256")}
            and snapshot["companion_asset"] == build["companion_asset"]
            and snapshot["support_crate"] == build["support_crate"] == plan["peer"]["support"]
            and all(snapshot["executables"][n] == v for n, v in build["executables"].items()),
            "Different archives, binaries or prerequisites")


def installation(work, report, plan, host, scope):
    stage = "installed" if plan["phase"] == "installed" else "pair"
    directory = record_inputs(work, host, report["mode"] == "replay", published=stage == "pair")
    args = SimpleNamespace(policy=directory / "policy.json", policy_sha256=host["policy_sha256"],
                           key=directory / "authority.pub", signature=directory / "policy.sig", records=directory,
                           upstream=work / report["package"], companion=work / ARCHIVE, support=work / SUPPORT)
    reference = clock.reference(stage)
    receipt = verify(args)
    acquired = clock.sample()
    snapshot = assets.decode(read(directory / "snapshot.json"))
    bind(plan, report, receipt, snapshot, host, scope)
    # Installed policies bind system UTC. The dispatch separately approves
    # the installed clock rule, which has no field in a schema-1 snapshot.
    timing = dict(receipt, time_source_id=host["time_source_id"])
    clock.check(reference, timing, acquired)
    report.update(clock_reference=reference, clock_acquired=acquired, acquisition=receipt)
    if stage == "installed":
        helper = work / "pair-installer"
        selected.trial.private(helper)
        report.update(installer_sha256=pin(read(helper, 256 << 20)),
                      installer_source_sha256=pin(read(PEER / "examples/provision_verified_pair.rs")),
                      installer_target=receipt["companion_target"])
    else:
        require(not os.path.lexists(work / "pair-installer"), "Installer supplied during unactivated trial")
    report["trial"] = launch(work, report, snapshot)
    report["clock_finished"] = clock.sample()
    clock.check(reference, timing, acquired, report["clock_finished"])


def run():
    os.umask(0o077)
    require(not any(os.environ.get(k) for k in ("GITHUB_TOKEN", "GH_TOKEN", "QLEISLI_KERNEL", SECRET,
                                                 "QLIRGO_INSTALLED_PAIR")), "Unexpected credential or override")
    plan, target, mode, work = selected.job()
    host = plan["hosts"][target]
    require(selected.git(work / "product", "rev-parse", "HEAD").decode().strip() == SOURCE
            and not selected.git(work / "product", "status", "--porcelain"), "Changed upstream source")
    platform = platform_record(work, target)
    require(pin(encode(platform)) == host["platform_sha256"], "Different platform from reviewed selection")
    report = {key: plan[key] for key in ("controller", "qleisli_controller", "source", "requirements_sha256",
                                         "phase", "route", "challenge")}
    report.update(format="qlirgo.v034-pair-observation", version=1, attempt=1, release_authority=False,
                  run_id=selected.positive(int(os.environ["GITHUB_RUN_ID"])), platform=platform, target=target,
                  mode=mode, started=int(time.time()), plan_sha256=os.environ["PLAN_SHA256"],
                  package=upstream.filename(target), registry=host["artifact"])
    scope = selected.approval()
    selected.restore(work, host["artifact"])
    assets.public_read(upstream.acquire, plan["release"], SOURCE, target, work)
    report["public"] = upstream.observation(plan["release"], target, work)
    report["build"], report["companion"] = assets.prepare(PEER, work, plan, target, host["artifact"])
    require(pin(encode(report["build"])) == host["build_sha256"], "Different paired installation")
    legacy = legacy_control(work, target)
    report.update(legacy_receipt=legacy, legacy_sha256=legacy["checker_sha256"])
    if target != GNU:
        report["apple_team"] = host["apple_team"]
    installation(work, report, plan, host, scope)
    report["completed"] = int(time.time())
    require(report["completed"] >= report["started"], "Clock regressed")
    put(work / "observation.json", encode(report))
    print("Checked", target, plan["route"], mode, pin(encode(report)))


if __name__ == "__main__":
    run()
