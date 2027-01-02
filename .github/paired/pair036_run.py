"""Check exactly one published route, target and approved operation on a fresh host."""
import os
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pair036_inputs as selected
from pair036_inputs import PEER, assets, clock, common, encode, git, pair, pin, public, read, require
from v034_install import launch
from v034_native import legacy_control, platform_record, record_inputs, upstream
from v034_transfer import SECRET, put
from native_companion import ARCHIVE, GNU
from v036_pair import SUPPORT, VERSION
from verify_v036_acquisition import verify_pair


def installation(work, report, plan, host):
    target = report["target"]
    installed = plan["phase"] == "installed"
    directory = record_inputs(work, host, report["mode"] == "replay", published=not installed)
    args = selected.arguments(directory, host)
    args.upstream = work / report["package"]
    args.companion = work / ARCHIVE
    args.support = work / SUPPORT
    reference = clock.reference("installed" if installed else "pair")
    acquired = verify_pair(args, **selected.operation(plan, target))
    sample = clock.sample()
    snapshot = assets.decode(read(directory / "snapshot.json"))
    selected.bind(plan, target, acquired, snapshot, host, report["build"])
    # The schema-1 clock source is selected by the reviewed dispatch.
    timing = dict(acquired, time_source_id=host["time_source_id"])
    clock.check(reference, timing, sample)
    report.update(clock_reference=reference, clock_acquired=sample, acquisition=acquired)
    helper = work / "pair-installer"
    if installed:
        common.trial.private(helper)
        report.update(installer_sha256=pin(read(helper, 256 << 20)),
                      installer_source_sha256=pin(read(PEER / "examples/provision_verified_pair.rs")),
                      installer_target=acquired["companion_target"])
    else:
        require(not os.path.lexists(helper), "Installer supplied during a trial")
    pair.check_report(report, snapshot)
    report["trial"] = launch(work, report, snapshot)
    report["clock_finished"] = clock.sample()
    clock.check(reference, timing, sample, report["clock_finished"])


def run():
    os.umask(0o077)
    require(not any(os.environ.get(k) for k in ("GITHUB_TOKEN", "GH_TOKEN", "QLEISLI_KERNEL", SECRET,
                                                 "QLEISLI_V035_TRANSFER_KEY", "QLEISLI_V036_TRANSFER_KEY",
                                                 "QLIRGO_INSTALLED_PAIR")),
            "Unexpected credential or override")
    plan, target, mode, work = selected.job()
    host = plan["hosts"][target]
    require(git(work / "product", "rev-parse", "HEAD").decode().strip() == public.SOURCE
            and not git(work / "product", "status", "--porcelain"), "Changed upstream source")
    platform = platform_record(work, target)
    require(pin(encode(platform)) == host["platform_sha256"], "Different platform from reviewed public replay")
    report = {key: plan[key] for key in ("controller", "qleisli_controller", "source", "requirements_sha256",
                                         "publication_sha256", "phase", "route", "challenge")}
    run_id = common.positive(int(os.environ["GITHUB_RUN_ID"]))
    plan_id = os.environ["PLAN_SHA256"]
    report.update(format=pair.FORMAT, version=1, attempt=1, release_authority=False, run_id=run_id, platform=platform,
                  target=target, mode=mode, started=int(time.time()), plan_sha256=plan_id,
                  package=upstream(target, version=VERSION), registry=host["artifact"])
    selected.approval(plan)
    common.restore(work, host["artifact"])
    public.acquire(plan, target, work, plan_id, run_id, os.environ["AUDIT_SHA256"])
    report["public"] = public.observation(plan, target, work, plan_id, run_id)
    report["build"], report["companion"] = assets.prepare(PEER, work, plan, target, host["artifact"], versions=assets.V036)
    require(pin(encode(report["build"])) == host["build_sha256"], "Different companion installation")
    legacy = legacy_control(work, target)
    report.update(legacy_receipt=legacy, legacy_sha256=legacy["checker_sha256"])
    if target != GNU:
        report["apple_team"] = host["apple_team"]
    installation(work, report, plan, host)
    report["completed"] = int(time.time())
    require(report["completed"] >= report["started"], "Clock regressed")
    put(work / "observation.json", encode(report))
    print("Checked", target, plan["route"], mode, pin(encode(report)))


if __name__ == "__main__":
    run()
