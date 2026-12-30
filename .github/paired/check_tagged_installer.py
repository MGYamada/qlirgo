"""Compare authenticated synthetic workflow inputs with the tagged Rust authorization function.

Run from the pair CI checkout with the pinned upstream scripts next to peer/.
The harness never calls the installer entry point or prepares an installation.
"""
import ast
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_pair035 as workflow
from pair035_inputs import COMPANION, PEER, assets, encode, operation, pair, pin, publication, require
from v034_pair_use import FIELDS, tools_path


def original_limit():
    """Read the pre-#406 conjunct without executing the old workflow."""
    source = subprocess.check_output(
        ["git", "--no-replace-objects", "show",
         "fbca38ebc2b1ca7c4c2fb3c987f609b5c165d606:.github/paired/pair035_inputs.py"], cwd=PEER)
    bind, = [node for node in ast.parse(source).body if isinstance(node, ast.FunctionDef) and node.name == "bind"]
    check = bind.body[1].value.args[0]
    require(isinstance(check, ast.BoolOp) and isinstance(check.op, ast.And), "Missing historical conditions")
    rule, = [v for v in check.values if isinstance(v, ast.Compare)
             and ast.unparse(v.left) == "policy['max_offline_seconds']"]
    require(len(rule.ops) == 1 and isinstance(rule.ops[0], ast.Eq), "Unexpected historical limit")
    limit = ast.literal_eval(rule.comparators[0])
    require(limit == 3600, "Wrong historical controller")
    return limit


def requests(target, route, phase):
    fixtures = workflow.PublishedInputs()
    fixtures.setUp()
    try:
        raw, fixture, _ = fixtures.fixture(phase, route, target)
        plan, _ = workflow.matrix(raw)
        acquired = workflow.auth.verify_pair(fixture.args, **operation(plan, target))
        installed = phase == "installed"
        require(acquired["max_offline_seconds"] == (86_400 if installed else 3_600),
                "Unexpected acquisition lifetime")
        work = Path("/work")
        prefix = work / "installed" if target == workflow.GNU else Path("/Library/Qleisli") / workflow.VERSION
        handoff = dict(schema=1, upstream_prefix=str(prefix), companion_bin=str(tools_path(work, route)),
                       **{k: acquired[k] for k in FIELDS})
        request = dict(stage=acquired["stage"], product_version=fixture.snap["product_version"],
                       expires_at=acquired["expires_at"], handoff=handoff,
                       package=workflow.native.upstream(target, version=workflow.VERSION))
        now, end = acquired["acquired_at"], acquired["expires_at"]
        cases = [(request, now, installed), (request, end - 1, installed), (request, end, False)]
        if installed:
            cases += [
                (request | {"stage": "pair"}, now, False),
                (request | {"product_version": "0.3.4"}, now, False),
                (request | {"handoff": handoff | {"max_offline_seconds": original_limit()}}, now, False),
                (request | {"handoff": handoff | {"route": "prebuilt" if route == "crates_io" else "crates_io"}},
                 now, False),
                (request | {"handoff": handoff | {"target": "unexpected"}}, now, False),
            ]
        return cases
    finally:
        fixtures.doCleanups()


HARNESS = r'''

#[test]
fn workflow_authorization_boundaries() {
    let cases: Vec<(serde_json::Value, u64, bool)> =
        serde_json::from_slice(include_bytes!("workflow-cases.json")).unwrap();
    assert!(!cases.is_empty());
    for (index, (value, now, expected)) in cases.into_iter().enumerate() {
        let bytes = serde_json::to_vec(&value).unwrap();
        let digest = format!("sha256:{:x}", Sha256::digest(&bytes));
        assert_eq!(authorize(Path::new("/work"), &bytes, &digest, now).is_ok(),
                   expected, "workflow request {index}");
    }
}
'''


def main():
    peer = publication()["peer"]
    assets.tag(PEER, peer, versions=assets.V035)
    require(peer["commit"] == COMPANION, "Wrong tagged installer revision")
    cases = [case for target in workflow.TARGETS for route in ("crates_io", "prebuilt")
             for phase in workflow.selected.PHASES for case in requests(target, route, phase)]
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp) / "source"
        archive = Path(temp) / "tag.tar"
        subprocess.run(["git", "--no-replace-objects", "archive", "--format=tar", "-o", archive, COMPANION],
                       cwd=PEER, check=True)
        with tarfile.open(archive, "r:") as tar:
            tar.extractall(source, filter="data")
        helper = source / "examples/provision_verified_pair.rs"
        require(pin(helper.read_bytes()) == pair.INSTALLER, "Wrong tagged helper")
        helper.with_name("workflow-cases.json").write_bytes(encode(cases))
        with helper.open("a") as out:
            out.write(HARNESS)
        subprocess.run(["cargo", "test", "--frozen", "--example", "provision_verified_pair",
                        "workflow_authorization_boundaries"], cwd=source, check=True)
    print(f"Checked {len(cases)} synthetic requests against the v0.3.5 authorization function.")


if __name__ == "__main__":
    main()
