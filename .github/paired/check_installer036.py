"""Compare Qleisli's signed test inputs with the selected Rust provisioning helper."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from source036 import HELPER, VERSION, extract, sha

HARNESS = r'''

#[test]
fn reviewed_workflow_requests() {
    let cases: Vec<(String, String, u64, bool)> =
        serde_json::from_slice(include_bytes!("requests.json")).unwrap();
    assert!(!cases.is_empty());
    for (i, (raw, pin, now, approved)) in cases.into_iter().enumerate() {
        assert_eq!(
            authorize(Path::new("/work"), raw.as_bytes(), &pin, now).is_ok(),
            approved, "signed workflow case {i}"
        );
    }
}
'''


def requests(fixture, target, sealed=None):
    import verify_v036_acquisition as auth
    from v034_pair_use import FIELDS, tools_path
    from v036_review import DAY, ROUTES, TARGETS, digest, encode, require
    from verify_v033_acquisition import GNU

    selected = dict(phase=fixture.phase, route=fixture.route, target=target)
    args = fixture.inputs[target].args
    acquired = auth.verify_pair(args, **selected)
    start, end = acquired["acquired_at"], acquired["expires_at"]
    installed = fixture.phase == "installed"
    require(acquired["max_offline_seconds"] == DAY and acquired["product_version"] == VERSION
            and acquired["stage"] == ("installed" if installed else "pair"), "workflow differs from review")
    # Exercise both sides of the same signed record's strict expiry boundary.
    fixture.clock.return_value = end - 1
    require(auth.verify_pair(args, **selected)["acquired_at"] == end - 1, "shortened acquisition window")
    fixture.clock.return_value = end
    try:
        auth.verify_pair(args, **selected)
    except ValueError as error:
        require("expired" in str(error), "wrong failure at expiry")
    else:
        raise ValueError("workflow accepted an expired record")
    finally:
        fixture.clock.return_value = start
    if sealed is not None:
        # Recompute the intersection from the newly authenticated acquisition
        # and the independently checked owner grant, then test the actual handoff.
        grant = fixture.grant(fixture.state.approval)
        end = min(end, grant["expires_at"])
        require(start < end and sealed == dict(acquired, expires_at=end), "different sealed handoff")
        acquired = sealed
    work = Path("/work")
    suffix = ".tar.gz" if target == GNU else ".pkg"
    prefix = work / "installed" if target == GNU else Path("/Library/Qleisli") / VERSION
    handoff = dict(schema=1, upstream_prefix=str(prefix), companion_bin=str(tools_path(work, fixture.route)),
                   **{key: acquired[key] for key in FIELDS})
    body = dict(stage=acquired["stage"], product_version=acquired["product_version"], expires_at=end,
                package=f"qleisli-{VERSION}-{target}{suffix}", handoff=handoff)
    cases = []

    def add(value, now=start, approve=False, original=False):
        data = encode(value)
        cases.append((data.decode(), digest(encode(body) if original else data), now, approve))

    add(body, start, installed)
    add(body, end - 1, installed)
    add(body, end)
    add(body, start - 1)
    add(body | {"stage": "pair"})
    add(body | {"product_version": "0.3.5"})
    add(body | {"package": "../asset"})
    add(body | {"expires_at": end + 1}, original=True)
    for change in [dict(route=next(r for r in ROUTES if r != fixture.route)),
                   dict(target=next(t for t in TARGETS if t != target)),
                   dict(companion_target="different"), dict(clock="user"),
                   dict(upstream_prefix="/tmp/other"), dict(companion_bin="/tmp/bin"),
                   dict(max_offline_seconds=3600), dict(max_offline_seconds=DAY - 1),
                   dict(max_offline_seconds=DAY + 1)]:
        add(body | {"handoff": handoff | change})
    return cases


def check(commit, tag=None, *, with_recovery=False, revisions=None, link=None, targets=()):
    """Run the exact selected helper on the requests from each reviewed chain."""
    from test_v036_review import Fixture
    from v036_review import PHASES, ROUTES, TARGETS, encode, identity, require, review_set

    cases, plans = [], []
    for route in ROUTES:
        with Fixture(route=route, revisions=revisions) as fixture:
            for phase in PHASES:
                if phase != "pair_initial":
                    fixture.advance_phase()
                require(fixture.phase == phase, "inconsistent review phase")
                plans.append(fixture.plan)
                for target in TARGETS:
                    cases.extend(requests(fixture, target))
    reviews = dict(review_set(plans), synthetic=True, installed_qualified=False)
    require(len(cases) == 306 and sum(c[-1] for c in cases) == 12, "incomplete ordinary request set")
    recovery = None
    if with_recovery:
        from rehearse_pair036 import rehearse
        recovery = rehearse(lambda fx, target, sealed: cases.extend(requests(fx, target, sealed)),
                            revisions=revisions)
        require(len(cases) == 816 and sum(c[-1] for c in cases) == 36, "incomplete recovery request set")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        source = root / "source"
        selected = extract(source, commit, tag)
        require(tag is None or link is None, "a tagged installer requires registry support")
        command, env = link(root, source, selected) if link else (["cargo"], None)
        helper = source / HELPER
        helper.with_name("requests.json").write_bytes(encode(cases))
        instrumented = helper.read_bytes() + HARNESS.encode()
        helper.write_bytes(instrumented)
        for target in targets or (None,):
            flags = ["--target", target] if target else []
            subprocess.run([*command, "test", "--frozen", "--example", "provision_verified_pair", *flags],
                           cwd=source, env=env, check=True)
        require(helper.read_bytes() == instrumented and sha((source / "Cargo.lock").read_bytes()) == selected["lock"],
                "selected installer or lock changed during rehearsal")
    result = dict(selection=selected, requests=len(cases), authorized=sum(c[-1] for c in cases),
                  request_set=identity(cases), installed_qualified=False)
    if recovery:
        result["recovery"] = identity(recovery)
    if targets:
        result["targets"] = list(targets)
    return result, reviews, recovery


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--tag-object")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--with-recovery", type=Path, metavar="REPORT",
                        help="include all 30 interrupted jobs and write their rehearsal report")
    options = parser.parse_args()
    sys.path.insert(0, str(options.upstream.resolve() / "scripts"))
    from v036_review import encode
    result, _, recovery = check(options.commit, options.tag_object, with_recovery=bool(options.with_recovery))
    if options.with_recovery:
        with options.with_recovery.open("xb") as out:
            out.write(encode(recovery))
    if options.output:
        with options.output.open("xb") as out:
            out.write(encode(result))
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
