"""Exercise authenticated pair inputs with disposable keys and synthetic payloads."""
import base64
from copy import deepcopy
from email.utils import formatdate
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pair036_inputs as selected
import pair036_run as native
from pair036_inputs import assets, clock, common, digest, encode, pair, pin, public
import test_v033_acquisition as fixtures
from native_companion import ARCHIVE, GNU, TARGETS
from v036_pair import SUPPORT, VERSION
import verify_v033_acquisition as shared
import verify_v036_acquisition as auth

HEAD = "a" * 40


def matrix(plan):
    raw = encode(plan)
    return selected.matrix(raw, digest(raw), HEAD, selected.CONTROLLER)


class PublishedInputs(unittest.TestCase):
    def test_original_inventory_and_controller(self):
        fixed = selected.publication()
        self.assertEqual(fixed["peer"]["id"], 507446445)
        self.assertEqual(len(fixed["peer"]["assets"]), 5)
        self.assertEqual(len(fixed["release"]["assets"]), 7)
        ids = set()
        for target, row in fixed["hosts"].items():
            spec = row["artifact"]
            self.assertEqual((spec["run"], spec["attempt"], spec["head"]), (53281074500, 1, selected.COMPANION))
            ids.add(spec["id"])
            for route in ("crates_io", "prebuilt"):
                build = selected.build_record(fixed, target, route)
                files = build["files"]
                extras = {".crates.toml", ".crates2.json"} if route == "crates_io" else {"NOTICE", "LICENSE"}
                self.assertEqual(set(files), extras | {"bin/" + k for k in assets.TOOLS})
                for item in files.values():
                    assets.ensure_identity(item)
                if route == "crates_io":
                    expected = fixed["peer"]["companion"]
                else:
                    companion = common.native_target(route, target)
                    name = assets.bundle_name(companion, VERSION) + ".tar.gz"
                    expected = {k: fixed["peer"]["assets"][name][k] for k in ("bytes", "sha256")}
                self.assertEqual(build["companion_asset"], expected)
        self.assertEqual(len(ids), 3)
        with patch.object(selected, "read", return_value=b"{}"), self.assertRaisesRegex(ValueError, "Changed"):
            selected.publication()
        for workflow, count in (("ci", 1), ("v036-pair", 2)):
            text = (selected.PEER / ".github/workflows" / (workflow + ".yml")).read_text()
            self.assertEqual(text.count("ref: " + selected.CONTROLLER), count)
        self.assertIn("workflow_dispatch:", text)
        self.assertIn('directory="$HOME/qleisli-v036-native"', text)
        self.assertIn('mkdir -m 700 "$directory"', text)
        self.assertNotIn("cp peer/examples/", text)
        self.assertIn("cmp \"$src/examples/provision_verified_pair.rs\"", text)
        self.assertNotIn("secrets.", text)
        self.assertNotIn(": write", text)
        self.assertEqual(text.count("github.token"), 1)
        self.assertIn("if: needs.plan.outputs.phase == 'installed'", text)

    def test_urls_and_default_cannot_cross_versions(self):
        label, api, download, names = assets.layout(assets.V036)
        self.assertEqual(label, "v0.3.6")
        with patch.object(assets.subprocess, "check_output") as fetch:
            for url in (assets.API, assets.DOWNLOAD + "install.sh", assets.layout(assets.V035)[1],
                        api + "?x", download + "../install.sh"):
                with self.assertRaisesRegex(RuntimeError, "anonymous release"):
                    assets.anonymous(url, 30, versions=assets.V036)
            for url in (api, assets.RELEASES + "latest", download + next(iter(names))):
                with self.assertRaisesRegex(RuntimeError, "anonymous release"):
                    assets.anonymous(url, 30)
            fetch.assert_not_called()
        latest = dict(id=499974892, tag_name="v0.3.5", html_url=assets.ORIGIN + "tag/v0.3.5",
                      immutable=True, draft=False, prerelease=False)
        for change in (dict(id=507446445), dict(tag_name=label), dict(html_url=assets.ORIGIN + "tag/" + label),
                       dict(immutable=False), dict(draft=True), dict(prerelease=True)):
            with self.subTest(change=change), patch.object(assets, "tag"), \
                    patch.object(assets, "anonymous", return_value=encode(latest | change)) as fetch:
                with self.assertRaisesRegex(RuntimeError, "default"):
                    assets.release(None, None, {}, versions=assets.V036)
                fetch.assert_called_once_with(assets.RELEASES + "latest", 2 << 20, versions=assets.V036)

    def test_stop_on_the_first_interrupted_v036_read(self):
        command = ["/usr/bin/curl", "--disable", "--no-netrc", "--silent", "--fail"]
        failure = assets.subprocess.CalledProcessError(56, command)
        with patch.object(assets.subprocess, "check_output", side_effect=failure) as fetch:
            with self.assertRaises(assets.subprocess.CalledProcessError):
                assets.anonymous(assets.RELEASES + "latest", 512, versions=assets.V036)
            fetch.assert_called_once()

    def fixture(self, phase="pair_initial", route="crates_io", target=GNU, *, limit=None, windows=None):
        f = fixtures.Acquisition()
        f.verifier = auth
        self.addCleanup(f.doCleanups)
        f.setUp()
        f.policy["max_offline_seconds"] = f.snap["test_scope"]["max_offline_seconds"] = 86_400
        self.enterContext(patch.object(selected, "AUTHORITY", f.policy["key_sha256"]))
        fixed = self.real_inputs()
        fixed["peer"]["support"] = f.snap["support_crate"]
        host = fixed["hosts"][target]
        host["builds"][route]["companion_asset"] = f.snap["companion_asset"]
        name = native.upstream(target, version=VERSION)
        fixed["release"]["assets"][name].update(f.snap["upstream_asset"])
        self.enterContext(patch.object(selected, "publication", return_value=fixed))
        plan = dict(format="qlirgo.v036-pair-plan", version=1, controller=HEAD, qleisli_controller=selected.CONTROLLER,
                    publication_sha256=selected.PUBLICATION, phase=phase, challenge="b" * 32, route=route, hosts={})
        build = selected.build_record(fixed, target, route)
        f.policy.update(source_commit=public.SOURCE, requirements_sha256="sha256:" + pair.REQUIREMENTS)
        f.policy["os_abi"] = f.snap["os_abi"] = host["os_abi"]
        f.advance("public", "candidate")
        f.route("candidate", target, target)
        f.advance("pair", route)
        f.route(route, target, common.native_target(route, target))
        f.rev["issued_at"] = 102
        f.snap["executables"].update(build["executables"])
        scope = f.snap["test_scope"]
        scope.update(time_source_id=clock.source_id("pair"), trust_root_id=pin(encode(selected.trust_root(plan, target))),
                     companion_build_id=pin(encode(build)), max_offline_seconds=86_400)
        f.policy.update({k: v for k, v in scope.items() if k != "previous_replay_id"})
        names = set(common.PUBLIC)
        if phase == "installed":
            for k in shared.BUILDS:
                del f.policy[k]
            f.policy.update(stage="installed", max_offline_seconds=86_400)
            del f.snap["test_scope"]
            f.snap.update(schema=1, pair_id=pin(b"separate decision"))
        else:
            names.add("previous-replay.json")
        if limit is not None:
            f.policy["max_offline_seconds"] = limit
            if phase != "installed":
                scope["max_offline_seconds"] = limit
        if windows is not None:
            for record, seconds in zip((f.snap, f.rev), windows, strict=True):
                record["expires_at"] = record["issued_at"] + seconds
        if phase == "pair_replay":
            names.add("issued.json")
            issued = dict(schema=1, issued_at=130)
            for key, mode in (("online", "online"), ("offline", "fresh_offline")):
                receipt = f.receipt("pair", mode, 124, f.snap["candidate_id"])
                receipt["subject"]["public_id"] = f.snap["public_id"]
                issued[key] = receipt
            f.policy["replay_sha256"] = f.put("issued.json", encode(issued))
        f.sign()
        self.enterContext(patch.dict(pair.SELECTIONS, {target: digest(encode(pair.selection(f.snap)))}))
        self.enterContext(patch.dict(pair.REPLAYS, {target: scope["previous_replay_id"]}))
        files = {n: f.root / n for n in names}
        files.update({"policy.sig": f.args.signature, "authority.pub": f.args.key})
        parents = {k: f.snap[k] for k in shared.IDENTITIES if k in f.snap}
        row = dict(policy_sha256=f.args.policy_sha256, parents=parents,
                   documents={n: base64.b64encode(p.read_bytes()).decode() for n, p in files.items()})
        if target != GNU:
            row["apple_team"] = "T" * 10
            host["apple_team_sha256"] = pin(row["apple_team"].encode())
        plan["hosts"][target] = row
        return plan, f, build

    def setUp(self):
        self.real_inputs = selected.publication

    def test_all_signed_routes_hosts_and_phases(self):
        for target in TARGETS:
            for route in ("crates_io", "prebuilt"):
                for phase, modes in selected.PHASES.items():
                    with self.subTest(target=target, route=route, phase=phase):
                        plan, _, build = self.fixture(phase, route, target)
                        captured, rows = matrix(plan)
                        self.assertEqual([r["mode"] for r in rows], list(modes))
                        self.assertEqual(captured["hosts"][target]["build_sha256"], pin(encode(build)))
                        companion = shared.MUSL if target == GNU and route == "prebuilt" else target
                        self.assertTrue(all(r["companion"] == companion and r["target"] == target for r in rows))

    def historical_helper(self):
        # Exercise the published subject even after the next installer changes.
        helper = selected.git(selected.PEER, "show", selected.COMPANION + ":examples/provision_verified_pair.rs")
        self.assertEqual(pin(helper), pair.INSTALLER)
        return helper

    def test_lifetime_and_independent_windows_in_every_phase(self):
        self.historical_helper()
        for phase in selected.PHASES:
            with self.subTest(phase=phase):
                plan, _, _ = self.fixture(phase, windows=(86_400, 86_400))
                matrix(plan)
                for limit in (3600, 86_399, 86_401):
                    other, _, _ = self.fixture(phase, limit=limit)
                    with self.subTest(limit=limit), self.assertRaisesRegex(ValueError, "offline lifetime"):
                        matrix(other)
                for windows in ((86_401, 86_400), (86_400, 86_401)):
                    other, _, _ = self.fixture(phase, windows=windows)
                    with self.subTest(windows=windows), self.assertRaisesRegex(ValueError, "record validity"):
                        matrix(other)

    def test_changes_before_scheduling(self):
        plan, f, _ = self.fixture()
        matrix(plan)
        for change in (dict(phase="installed"), dict(phase="pair_replay"), dict(route="prebuilt"),
                       dict(phase="public_initial"), dict(format="qlirgo.v035-pair-plan"), dict(version=True),
                       dict(source="c" * 40), dict(controller="d" * 40), dict(qleisli_controller="f" * 40),
                       dict(publication_sha256=pin(b"other")), dict(hosts={}), dict(challenge="old")):
            with self.subTest(change=change), self.assertRaises(ValueError):
                matrix(plan | change)
        with self.assertRaises(ValueError):
            selected.matrix(encode(plan), digest(b"other"), HEAD, selected.CONTROLLER)
        host = plan["hosts"][GNU]
        for extra in ("artifact", "clock", "build_sha256", "authority_sha256", "platform_sha256", "os_abi"):
            with patch.dict(host, {extra: "other"}), self.assertRaises(ValueError):
                matrix(plan)
        for name in (*host["documents"], "private.key", "issued.json"):
            with patch.dict(host["documents"], {name: "e30="}), self.assertRaises(ValueError):
                matrix(plan)
        for k in host["parents"].copy():
            with patch.dict(host["parents"], {k: pin(b"different")}), self.assertRaises(ValueError):
                matrix(plan)
        f.now.return_value = f.rev["expires_at"]
        with self.assertRaisesRegex(ValueError, "expired"):
            matrix(plan)

    def test_previous_acquisition_namespace_is_rejected(self):
        plan, f, _ = self.fixture()
        f.sign("qleisli-v035-acquisition")
        plan["hosts"][GNU]["documents"]["policy.sig"] = base64.b64encode(f.args.signature.read_bytes()).decode()
        with self.assertRaisesRegex(ValueError, "signature"):
            matrix(plan)

    def test_original_owner_workflow_only(self):
        raw = b"{}"
        env = dict(GITHUB_REPOSITORY=assets.REPO, GITHUB_REPOSITORY_ID="1395987276", GITHUB_REF_PROTECTED="true",
                   GITHUB_REF="refs/heads/main", GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_ACTOR="MGYamada",
                   GITHUB_ACTOR_ID="26708589", GITHUB_TRIGGERING_ACTOR="MGYamada", GITHUB_RUN_ATTEMPT="1",
                   GITHUB_WORKFLOW_REF=selected.WORKFLOW, GITHUB_SHA=HEAD, GITHUB_WORKFLOW_SHA=HEAD,
                   PAIR_PLAN=base64.b64encode(raw).decode(), PLAN_SHA256=digest(raw))
        with patch.dict(os.environ, env), patch.object(selected, "ROOT", Path.cwd()), \
                patch.object(selected, "PEER", Path.cwd() / "peer"), patch.object(selected, "matrix") as verify, \
                patch.object(selected, "git", side_effect=[HEAD.encode(), selected.CONTROLLER.encode()]):
            selected.inputs()
            verify.assert_called_once_with(raw, digest(raw), HEAD, selected.CONTROLLER)
            for key in env:
                if key in ("GITHUB_SHA", "GITHUB_WORKFLOW_SHA", "PAIR_PLAN", "PLAN_SHA256"):
                    continue
                with self.subTest(key=key), patch.dict(os.environ, {key: "2"}), self.assertRaises(ValueError):
                    selected.inputs()

    def test_native_acquisition_before_installation(self):
        for phase in selected.PHASES:
            raw, f, build = self.fixture(phase, "prebuilt")
            plan, rows = matrix(raw)
            host = plan["hosts"][GNU]
            sample = dict(utc_ns=137 * clock.SECOND, monotonic_ns=1)
            ref = dict(start=sample, end=sample, date=formatdate(137, usegmt=True), age=0,
                       source_id=clock.source_id(f.policy["stage"]))
            name = native.upstream(GNU, version=VERSION)
            download = public.receipt(plan, GNU, digest(encode(raw)), 42)
            report = dict(selected.operation(plan, GNU), acquisition={}, format=pair.FORMAT, version=1,
                          mode=rows[0]["mode"], release_authority=False, source=public.SOURCE, public=download,
                          requirements_sha256=pair.REQUIREMENTS, build=build, package=name)
            for change in (("none", "asset", "helper") if phase == "installed" else ("none", "asset")):
                with tempfile.TemporaryDirectory() as tmp, patch.object(native.clock, "reference", return_value=ref), \
                        patch.object(native.clock, "sample", return_value=sample), patch.object(native, "launch") as launch, \
                        patch.object(common.trial, "private"):
                    work = Path(tmp)
                    for path, data in ((ARCHIVE, b"companion"), (SUPPORT, b"support"), (name, b"upstream")):
                        (work / path).write_bytes(data)
                    if phase == "installed" or change == "asset":
                        (work / "pair-installer").write_bytes(b"fixture")
                    if phase == "installed" and change == "asset":
                        (work / SUPPORT).write_bytes(b"changed")
                    peer = work / "peer"
                    source = peer / "examples/provision_verified_pair.rs"
                    source.parent.mkdir(parents=True)
                    source.write_bytes(self.historical_helper() + (b"\n" if change == "helper" else b""))
                    with patch.object(native, "PEER", peer):
                        if change == "none":
                            native.installation(work, report, plan, host)
                            launch.assert_called_once_with(work, report, f.snap)
                        else:
                            with self.assertRaises(ValueError) as refusal:
                                native.installation(work, deepcopy(report), plan, host)
                            if change == "helper":
                                self.assertIn("wrong installed helper", str(refusal.exception))
                            launch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
