"""Run the captured graph corpus and lock workflow through the actual CLI."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

from qrate_graph_cases import cases, manifest


def materialize(base, row):
    nodes = row["subject"]["instances"]
    for name, node in nodes.items():
        root = base / name
        for sub in ("src", "tests", "docs"):
            (root / sub).mkdir(parents=True)
        text = node["manifest"]["utf8"]
        if node["direct"]:
            text += "[dependencies]\n" + "".join(
                f'{alias} = {{ path = "../{alias}" }}\n' for alias in node["direct"])
        (root / "Qlirgo.toml").write_bytes(text.encode())
        for module in node["modules"].values():
            (root / module["path"]).write_bytes(module["utf8"].encode())


class GraphCLI(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.home = Path(home.name)
        self.cases = {row["id"]: row for row in cases()}

    def cli(self, root, *args, status=0):
        proc = subprocess.run([BINARY, *args, "--format=json"], cwd=root,
                              capture_output=True, timeout=180)
        self.assertEqual(proc.returncode, status, (args, proc.stdout[:1200], proc.stderr))
        report = json.loads(proc.stdout)
        self.assertEqual((report["version"], report["command"]), (2, args[0]))
        return report

    def rejected(self, app, *args, code):
        report = self.cli(app, *args, status=1)
        self.assertEqual(report["diagnostics"][0]["id"], code, report["diagnostics"])
        return report["diagnostics"][0]

    def empty_qrate(self, relative, name, deps=""):
        d = self.home / relative
        for sub in ("src", "tests", "docs"):
            (d / sub).mkdir(parents=True)
        (d / "Qlirgo.toml").write_text(manifest(name) + deps)
        return d

    def test_root_tools_preserve_external_paths(self):
        self.cli(self.home, "new", "app")
        self.cli(self.home, "new", "lib")
        app = self.home / "app"
        with (app / "Qlirgo.toml").open("a") as file:
            file.write('\n[dependencies]\nlib = { path = "../lib" }\n')
        source = app / "src/lib.qli"
        formatted = ("pub unitary fn pass(q: Q<Bit>) -> Q<Bit> {\n"
                     "    @lib::lib::identity(q)\n}\n")
        source.write_text(formatted)
        checked = self.cli(app, "check", "--trial")["result"]
        self.assertEqual(checked["source_count"], 2)
        self.assertEqual(checked["qleisli_check"]["status"], "passed")
        for args in [("fmt", "--check"), ("lint",), ("doc",)]:
            result = self.cli(app, *args)["result"]
            self.assertEqual(result["source_count"], 1)
            self.assertEqual(result["qleisli_check"], {"status": "not_run", "reason": "syntax_only"})
        source.write_text(formatted.replace("    ", ""))
        self.cli(app, "fmt")
        self.assertEqual(source.read_text(), formatted)
        self.cli(app, "fmt", "--check")
        self.cli(app, "check", "--trial")
        self.assertFalse((app / "Qlirgo.lock").exists())

    def test_root_module_checker_transitions(self):
        app = self.empty_qrate("app", "app")
        module = app / "src/main.qli"
        lock = app / "Qlirgo.lock"
        self.cli(app, "lock")
        empty = lock.read_bytes()
        self.assertNotIn(b"native-checker", empty)
        module.write_text("pub observe fn main() -> Bit { 1 }\n")
        self.rejected(app, "check", code="lock_drift")
        self.cli(app, "check", "--trial")
        self.assertEqual(lock.read_bytes(), empty)
        self.cli(app, "lock", "--update")
        full = lock.read_bytes()
        self.assertIn(b"native-checker", full)
        module.write_text("pub observe fn main() -> Bit { 0 }\n")
        self.cli(app, "check", "--locked")
        self.assertEqual(lock.read_bytes(), full)
        module.unlink()
        diagnostic = self.rejected(app, "check", code="lock_drift")
        self.assertIn("(native-checker)", diagnostic["message"])
        self.cli(app, "check", "--trial")
        self.assertEqual(lock.read_bytes(), full)
        self.cli(app, "lock", "--update")
        self.assertEqual(lock.read_bytes(), empty)
        self.cli(app, "check")

    def test_trial_with_unusable_lock_and_no_dependencies(self):
        app = self.empty_qrate("solo", "solo")
        lock = app / "Qlirgo.lock"
        lock.write_bytes(bytes(1_100_000))
        self.assertIn("graph", self.cli(app, "check", "--trial")["result"])
        self.assertEqual(lock.stat().st_size, 1_100_000)
        self.rejected(app, "check", code="limit")
        lock.unlink()
        lock.symlink_to("absent")
        self.cli(app, "check", "--trial")
        self.assertTrue(lock.is_symlink())
        self.rejected(app, "check", code="input")
        lock.unlink()
        lock.mkdir()
        self.cli(app, "check", "--trial")
        self.assertTrue(lock.is_dir())
        self.rejected(app, "check", code="input")

    def test_upgraded_frontend_and_local_edits(self):
        app = self.empty_qrate("app", "app", '[dependencies]\nalpha={path="../alpha"}\nbeta={path="../beta"}\n')
        alpha = self.empty_qrate("alpha", "alpha")
        self.empty_qrate("beta", "beta")
        self.cli(app, "lock")
        lock = app / "Qlirgo.lock"
        text = lock.read_text()
        data = tomllib.loads(text)
        for row in data["qrate"]:
            if "instance-id" in row:
                text = text.replace(row["instance-id"], "sha256:" + "1" * 64)
        lock.write_text(text)
        self.rejected(app, "check", code="lock_drift")
        old = text.replace(f'frontend = "{data["frontend"]}"', 'frontend = "0.3.4"')
        old = old.replace(data["std-content-id"], "sha256:" + "2" * 64)
        lock.write_text(old)
        d = self.rejected(app, "check", code="lock_toolchain")
        self.assertIn(f'Recorded with 0.3.4, checking with {data["frontend"]}', d["message"])
        for name in ("alpha", "beta"):
            self.assertNotIn(name, d["message"])
        for malformed in (old + old[old.rfind("[[qrate]]"):],
                          old.replace("instance-id", "unknown-id")):
            lock.write_text(malformed)
            self.rejected(app, "check", code="lock_drift")
        lock.write_text(old)
        (alpha / "docs/note").write_text("edited")
        d = self.rejected(app, "check", code="lock_drift")
        self.assertIn("alpha", d["message"])
        self.assertNotIn("beta", d["message"])
        self.assertEqual(lock.read_text(), old)

    def test_nested_manifest_context(self):
        app = self.empty_qrate("app", "app", '[dependencies]\nlib={path="../lib"}\n')
        lib = self.empty_qrate("lib", "lib")
        valid = 'schema-version=2\n[qrate]\nedition="2026"\n'
        for directory, label in (("tests", "Qlirgo.toml"), ("docs", "Qargo.toml"), ("src", "Qlirgo.toml")):
            fixture = lib / directory / "fixture" / label
            fixture.parent.mkdir()
            fixture.write_text(valid)
            self.cli(app, "check", "--trial")
            for text, line in [("# old fixture\nnot toml", 2), ("schema-version=1", 1),
                               (valid.replace("2026", "2027"), 3), (valid + "[dependencies]\n", 4)]:
                with self.subTest(text=text, fixture=fixture):
                    fixture.write_text(text)
                    d = self.rejected(app, "check", "--trial", code="invalid_graph")
                    self.assertIn("app -> lib", d["message"])
                    self.assertEqual(d["primary"]["path"], f"../lib/{directory}/fixture/{label}")
                    self.assertEqual(d["primary"]["line"], line)
                    self.assertTrue(d["suggestion"])
            fixture.unlink()

    @unittest.skipUnless(sys.platform == "darwin", "macOS firmlink")
    def test_lock_overlap_across_firmlink(self):
        lib = self.empty_qrate("lib", "lib").resolve()
        alias = Path("/System/Volumes/Data") / lib.relative_to("/")
        if not alias.exists() or not alias.samefile(lib) or alias.resolve() == lib:
            self.skipTest("test directory has no distinct data volume spelling")
        app = lib / "tests/app"
        via_data = os.path.relpath(alias, app)
        self.empty_qrate("lib/tests/app", "app", f'[dependencies]\nlib={{path="{via_data}"}}\n')
        (app / "Qlirgo.toml").rename(app / "Example.toml")
        self.assert_lock_overlap(app, "lib", "--manifest-path=Example.toml")

    def test_alias_package_hint(self):
        self.empty_qrate("my-gates", "my-gates")
        app = self.empty_qrate("app", "app", '[dependencies]\nmy_gates = { path = "../my-gates" }\n')
        d = self.rejected(app, "lock", code="dependency_resolution")
        self.assertIn('package = "my-gates"', d["message"])

    def test_dependency_artifacts_explain_drift(self):
        lib = self.empty_qrate("lib", "lib")
        app = self.empty_qrate("app", "app", '[dependencies]\nlib = { path = "../lib" }\n')
        self.cli(app, "lock")
        lock = (app / "Qlirgo.lock").read_bytes()
        for name in [".DS_Store", "._notes", ".foo.swp", "doc~", "Thumbs.db"]:
            path = lib / "docs" / name
            path.write_text("temporary")
            d = self.rejected(app, "check", code="lock_drift")
            self.assertIn("docs/" + name, d["message"])
            self.assertEqual(lock, (app / "Qlirgo.lock").read_bytes())
            path.unlink()
        self.cli(app, "check")

    def test_locked_root_trial_and_last_dependency(self):
        self.empty_qrate("lib", "lib")
        app = self.empty_qrate("app", "app", '[dependencies]\nlib = { path = "../lib" }\n')
        (app / "src/main.qli").write_text("pub observe fn main() -> Bit { 1 }\n")
        metadata = self.cli(app, "metadata")["result"]
        self.assertEqual(metadata["dependencies"], {"lib": {"path": "../lib"}})
        missing = self.rejected(app, "check", code="lock_missing")
        self.assertIn("qlirgo lock ", missing["suggestion"])
        self.assertNotIn("--update", missing["suggestion"])
        result = self.cli(app, "lock")["result"]
        self.assertEqual(result["qleisli_check"]["reason"], "lock_only")
        lock = app / "Qlirgo.lock"
        old = lock.read_bytes()
        (app / "Qlirgo.toml").write_text(manifest("app"))
        trial = self.cli(app, "check", "--trial")["result"]["graph"]
        self.assertEqual(set(trial["instances"]), {"app"})
        self.assertEqual(lock.read_bytes(), old)
        self.cli(app, "lock", "--update")
        after = lock.read_bytes()
        for option in ("--trial", "--locked"):
            self.assertEqual(self.cli(app, "check", option)["result"]["graph"]["instances"],
                             trial["instances"])
        self.assertEqual(lock.read_bytes(), after)
        lock.write_bytes(after + b"\n")
        self.rejected(app, "check", code="lock_drift")
        self.cli(app, "build")
        self.assertEqual(lock.read_bytes(), after + b"\n")

    @unittest.skipUnless(os.environ.get("QLIRGO_SECOND_BUILD"), "needs a second qlirgo build")
    def test_same_version_different_build(self):
        other = Path(os.environ["QLIRGO_SECOND_BUILD"]).resolve(strict=True)
        app = self.empty_qrate("app", "app", '[dependencies]\nlib = { path = "../lib" }\n')
        lib = self.empty_qrate("lib", "lib")
        (lib / "src/lib.qli").write_text("use std::gate::z; pub fn f() -> Bit { 0 }")
        self.cli(app, "lock")
        lock = app / "Qlirgo.lock"
        original = lock.read_bytes()
        for flags, expected in [((), 1), (("--trial",), 0)]:
            proc = subprocess.run([other, "check", "--format=json", *flags], cwd=app,
                                  capture_output=True, timeout=180)
            self.assertEqual(proc.returncode, expected, (proc.stdout[:1200], proc.stderr))
            if expected:
                diagnostic = json.loads(proc.stdout)["diagnostics"][0]
                self.assertEqual(diagnostic["id"], "lock_toolchain")
                self.assertIn("--trial", diagnostic["suggestion"])
            self.assertEqual(lock.read_bytes(), original)

        def review(binary, *args, expected):
            proc = subprocess.run([binary, "lint", "--review", "--format=json", *args], cwd=app,
                                  capture_output=True, timeout=180)
            self.assertEqual(proc.returncode, expected, (proc.stdout[:1200], proc.stderr))
            report = json.loads(proc.stdout)
            self.assertEqual(report["command"], "lint-review")
            self.assertEqual(report["result"]["qleisli_check"]["status"], "passed")
            self.assertEqual([d["id"] for d in report["diagnostics"]], ["unused_import"])
            return proc.stdout, report["result"]

        saved, before = review(BINARY, expected=0)
        (self.home / "review.json").write_bytes(saved)
        gate = ("--baseline=../review.json", "--deny-new-warnings")
        _, repeated = review(BINARY, *gate, expected=0)
        self.assertEqual(repeated["review"]["comparison"]["existing"], 1)
        _, after = review(other, *gate, expected=1)
        self.assertEqual(before["tool"]["version"], after["tool"]["version"])
        self.assertNotEqual(before["tool"]["executable_sha256"], after["tool"]["executable_sha256"])
        self.assertEqual(after["review"]["comparison"]["status"], "incompatible_toolchain")
        finding, = after["review"]["findings"]
        self.assertEqual(finding["owner"], "lib")
        self.assertEqual(finding["comparison"]["status"], "uncompared")
        self.assertEqual(finding["finding_id"], before["review"]["findings"][0]["finding_id"])
        self.assertEqual(lock.read_bytes(), original)

    def test_checker_digest_and_tool_drift(self):
        app = self.empty_qrate("app", "app")
        (app / "src/lib.qli").write_text("pub fn f() -> Bit { 0 }")
        result = self.cli(app, "lock")["result"]
        lock = app / "Qlirgo.lock"
        text = lock.read_text()
        data = tomllib.loads(text)
        self.assertEqual(data["native-checker"], result["graph"]["checker_sha256"])
        for key in ("native-checker", "frontend-image"):
            lock.write_text(text.replace(data[key], "sha256:" + "a" * 64))
            self.rejected(app, "check", code="lock_toolchain")
            self.cli(app, "check", "--trial")
        lock.write_text(lock.read_text().replace('root = "app"', 'root = "old"'))
        self.rejected(app, "check", code="lock_drift")

    def test_nested_consumer_dependencies(self):
        # The published 0.3.4 frontend restricts source manifests only.
        cargo = Path(__file__).resolve().parents[1] / "Cargo.toml"
        frontend = tomllib.loads(cargo.read_text())["workspace"]["dependencies"]["qleisli"]["version"]
        for root in ("src", "tests", "docs"):
            with self.subTest(root=root):
                name = f"lib_{root}"
                self.empty_qrate(name, name)
                app = self.empty_qrate(f"{name}/{root}/example", "example",
                                       f'[dependencies]\n{name} = {{ path = "../.." }}\n')
                if frontend == "=0.3.4" and root != "src":
                    self.cli(app, "check", "--trial")
                    self.assert_lock_overlap(app, name)
                else:
                    for args in (("check", "--trial"), ("lock",), ("lock", "--update")):
                        d = self.rejected(app, *args, code="invalid_graph")
                        self.assertIn("cannot select dependencies", d["message"])
                        self.assertFalse((app / "Qlirgo.lock").exists())

    def assert_lock_overlap(self, app, name, *selection):
        self.assertFalse((app / "Qlirgo.lock").exists())
        for args in (("lock",), ("lock", "--update")):
            d = self.rejected(app, *args, *selection, code="lock_overlap")
            self.assertIn(name, d["message"])
            self.assertFalse((app / "Qlirgo.lock").exists())

    def test_consumer_lock_inside_dependency_input(self):
        self.empty_qrate("lib", "lib")
        app = self.empty_qrate("lib/tests/example", "example", '[dependencies]\nlib = { path = "../.." }\n')
        # An explicit root file is ordinary captured data in lib's test tree.
        (app / "Qlirgo.toml").rename(app / "Example.toml")
        select = "--manifest-path=Example.toml"
        report = self.cli(app, "check", "--trial", select)["result"]
        self.assertEqual(report["graph"]["instances"]["example"]["selected_manifest"], "Example.toml")
        self.assert_lock_overlap(app, "lib", select)

    def test_large_lock_does_not_replace_previous_bytes(self):
        for i in range(20):
            path = "src/../" * 8500 + f"../q{i+1}"
            deps = f'[dependencies]\nq{i+1} = {{ path = "{path}" }}\n' if i < 19 else ""
            self.empty_qrate(f"q{i}", f"q{i}", deps)
        app = self.home / "q0"
        lock = app / "Qlirgo.lock"
        self.rejected(app, "lock", code="limit")
        self.assertFalse(lock.exists())
        lock.write_bytes(b"old")
        self.rejected(app, "lock", "--update", code="limit")
        self.assertEqual(lock.read_bytes(), b"old")

    def test_shared_layers_reuse_physical_directories(self):
        def edges(level, upper=False):
            names = [f"a{level}", f"b{level}"]
            return "[dependencies]\n" + "".join(
                f'{name} = {{ path = "../{name.upper() if upper else name}" }}\n'
                for name in names)

        app = self.empty_qrate("app", "app", edges(0))
        levels = 4
        for level in range(levels):
            for name in (f"a{level}", f"b{level}"):
                self.empty_qrate(name, name, edges(level + 1) if level + 1 < levels else "")
        result = self.cli(app, "lock")["result"]
        self.assertEqual(len(result["graph"]["instances"]), 1 + 2 * levels)
        original = (app / "Qlirgo.lock").read_bytes()
        (app / "Qlirgo.toml").write_text(manifest("app") + edges(0, upper=True))
        proc = subprocess.run([BINARY, "lock", "--update", "--format=json"], cwd=app,
                              capture_output=True, timeout=30)
        self.assertEqual(proc.returncode, 1, proc.stdout[:1200])
        self.assertEqual(json.loads(proc.stdout)["diagnostics"][0]["id"], "dependency_resolution")
        self.assertEqual((app / "Qlirgo.lock").read_bytes(), original)

    def test_directory_spelling_and_custom_root_alias(self):
        app = self.empty_qrate("app", "other")
        custom = app / "Custom.toml"
        custom.write_text(manifest("app") + '[dependencies]\ngates = {path = "../gates"}\n')
        gates = self.empty_qrate("gates", "gates")
        for ref in ("../app", "../APP"):
            (gates / "Qlirgo.toml").write_text(manifest("gates") +
                f'[dependencies]\nother = {{path = "{ref}"}}\n')
            self.rejected(app, "check", "--trial", "--manifest-path=Custom.toml",
                          code="dependency_resolution")

    def test_dependency_location_resolves_from_root(self):
        lib = self.empty_qrate("deps/lib", "lib")
        app = self.empty_qrate("app", "app", '[dependencies]\nlib = {path = "../deps/lib"}\n')
        (app / "src/lib.qli").write_text("pub unitary fn f(q: Q<Bit>) -> Q<Bit> { @lib::lib::identity(q) }")
        (lib / "src/lib.qli").write_text("pub unitary fn identity(q: Q<Bit>) -> Q<Bit> { let r = q; q }")
        report = self.cli(app, "check", "--trial", status=1)
        self.assertEqual(report["diagnostics"][0]["primary"]["path"], "../deps/lib/src/lib.qli")
        self.assertEqual(report["result"]["graph"]["failure"]["path"], "src/lib.qli")
        proc = subprocess.run([BINARY, "check", "--trial"], cwd=app, capture_output=True)
        self.assertIn(b"../deps/lib/src/lib.qli:", proc.stderr)

    def test_relocated_corpus(self):
        for key, row in self.cases.items():
            with self.subTest(case=key):
                base = self.home / key
                materialize(base, row)
                nodes = row["subject"]["instances"]
                ids = {v["instance"]: k for k, v in nodes.items()}
                locked = self.cli(base / "app", "lock")["result"]
                self.assertIsNone(locked["native_decisions"])
                before = (base / "app/Qlirgo.lock").read_bytes()
                self.assertNotIn(bytes(str(base), "utf-8"), before)
                target = self.home / ("moved-" + key)
                base.rename(target)
                expected = row["expected"]
                error = expected.get("diagnostic")
                report = self.cli(target / "app", "check", status=int(error is not None))
                result = report["result"]
                graph = result["graph"]
                self.assertEqual(graph["instances"], locked["graph"]["instances"])
                self.assertEqual(graph["subject_id"], locked["graph"]["subject_id"])
                self.assertNotEqual(graph["request_id"], locked["graph"]["request_id"])
                self.assertEqual(set(graph["instances"]), set(nodes))
                self.assertEqual((target / "app/Qlirgo.lock").read_bytes(), before)
                for name, node in nodes.items():
                    actual = graph["instances"][name]
                    self.assertEqual(actual["modules"], {k: m["path"] for k, m in node["modules"].items()})
                    self.assertEqual(set(actual["direct"]), set(node["direct"]))
                    for alias, edge in actual["direct"].items():
                        self.assertEqual(edge["instance_id"], graph["instances"][alias]["instance_id"])
                if error:
                    d = report["diagnostics"][0]
                    self.assertIsNone(result["native_decisions"])
                    self.assertEqual(d["id"], error["class"])
                    detail = graph["failure"]
                    self.assertEqual((detail["instance"], detail["module"], detail["path"]),
                                     (ids[error["instance"]], error["module"], error["path"]))
                    self.assertEqual(detail["chain"][-1], detail["instance"])
                    p = d["primary"]
                    relative = Path(error["path"])
                    if detail["instance"] != "app":
                        relative = Path("..") / detail["instance"] / relative
                    self.assertEqual(p["path"], str(relative))
                    self.assertTrue(error["span"][0] <= p["start"] < p["end"] <= error["span"][1], p)
                else:
                    self.assertTrue(result["native_decisions"]["complete"])
                    self.assertGreater(result["native_decisions"]["requests_checked"], 0)
                    for reference, (instance, module, item) in expected["origins"].items():
                        self.assertEqual(graph["origins"][reference], f"{ids[instance]}::{module}::{item}")

    def test_api_change_trial_and_update(self):
        materialize(self.home, self.cases["reexport-and-local"])
        app = self.home / "app"
        lock = app / "Qlirgo.lock"
        self.rejected(app, "check", code="lock_missing")
        self.assertFalse(lock.exists())
        self.cli(app, "lock")
        first = self.cli(app, "check", "--locked")["result"]
        before = lock.read_bytes()
        ignored = self.home / "gates/Qlirgo.lock"
        ignored.write_text("a standalone lock never directs the app")
        api = self.home / "gates/src/api.qli"
        api.write_text("pub use @algebra::api::State;\n"
                       "pub unitary fn run(q: Q<Bit>) -> Q<Bit> { q }\n")
        self.rejected(app, "check", code="lock_drift")
        self.rejected(app, "check", "--trial", code="type_mismatch")
        self.rejected(app, "lock", code="lock_drift")
        self.assertEqual(lock.read_bytes(), before)
        self.cli(app, "lock", "--update")
        after = lock.read_bytes()
        self.assertNotEqual(after, before)
        self.rejected(app, "check", code="type_mismatch")
        main = app / "src/main.qli"
        main.write_text(main.read_text().replace("Q<State>", "Q<Bit>"))
        fixed = self.cli(app, "check")["result"]
        self.assertNotEqual(first["input_id"], fixed["input_id"])
        self.assertEqual(after, lock.read_bytes())
        self.assertEqual(ignored.read_text(), "a standalone lock never directs the app")
        self.rejected(self.home / "gates", "check", code="lock_drift")
        for file in ("docs/readme", "tests/case", "src/non-code.bin"):
            path = self.home / "algebra" / file
            path.write_bytes(b"\x00\xff")
            self.rejected(app, "check", code="lock_drift")
            path.unlink()
        self.assertEqual(after, lock.read_bytes())

    def test_explicit_alias_types_and_empty_roots(self):
        materialize(self.home, self.cases["reexport-and-local"])
        app = self.home / "app"
        m = app / "Qlirgo.toml"
        base = m.read_text().split("[dependencies]")[0]
        for spec in ('std = {path = "../gates"}', 'ops = {package = "std", path = "../gates"}',
                     'ops = {version = "0.1.0"}', 'gates = {path = "../gates", version = "^0.1"}',
                     'gates = {path = "../gates", hash = "untrusted"}', 'gates = {path = "/gates"}'):
            m.write_text(base + "[dependencies]\n" + spec)
            self.rejected(app, "lock", code="invalid_manifest")
        m.write_text(base + '[dependencies]\nops = {path = "../gates", package = "gates"}\n')
        main = app / "src/main.qli"
        main.write_text("/* @invisible::api::run /* @ignored */ */\n"
                        "pub unitary fn run(q: Q<@ops::api::State>) -> Q<@ops::api::State> "
                        "{ @ops::api::run(q) }\n")
        self.cli(app, "lock")
        report = self.cli(app, "check")["result"]
        self.assertEqual(report["graph"]["origins"]["app::main::@ops::api::State"],
                         "algebra::api::State")
        before = (app / "Qlirgo.lock").read_bytes()
        main.write_text("use @ops::api::{State, run};\n"
                        "pub unitary fn keep(q: Q<State>) -> Q<State> { run(q) }\n")
        self.cli(app, "check")
        main.write_text("// 日本語\nuse @gates::api::State;\n")
        d = self.rejected(app, "check", code="undeclared_dependency")
        self.assertEqual(d["primary"]["start"], main.read_bytes().index(b"@"))
        self.assertEqual((app / "Qlirgo.lock").read_bytes(), before)
        for file in (app / "src").glob("*.qli"):
            file.unlink()
        dependency_only = self.cli(app, "check")["result"]
        self.assertEqual(dependency_only["graph"]["root_source_count"], 0)
        self.assertGreater(dependency_only["native_decisions"]["count"], 0)
        for qrate in ("gates", "algebra"):
            (self.home / qrate / "src/api.qli").unlink()
        self.cli(app, "lock", "--update")
        empty = self.cli(app, "check")["result"]
        self.assertEqual(empty["qleisli_check"]["reason"], "no_sources")
        self.assertIsNone(empty["native_decisions"])

    def test_enum_prefix_is_not_always_a_module(self):
        materialize(self.home, self.cases["reexport-and-local"])
        app, algebra = self.home / "app", self.home / "algebra"
        for root in (app, algebra):
            (root / "src/State.qli").write_text("pub classical fn echo(x: Bit) -> Bit { x }\n")
        source = algebra / "src/api.qli"
        source.write_text(source.read_text() + "pub classical fn zero() -> State { State::Zero }\n")
        self.cli(algebra, "check")
        nested = self.home / "gates/src/api"
        nested.mkdir()
        (nested / "State.qli").write_text("pub classical fn other(x: Bit) -> Bit { x }\n")
        source = app / "src/main.qli"
        source.write_text(source.read_text() +
                          "pub classical fn label() -> State { State::Zero }\n"
                          "pub classical fn read(x: State) -> Bit {\n"
                          "    match x { State::Zero => State::echo(0), State::One => 0 }\n}\n"
                          "pub classical fn qualified() -> State { @gates::api::State::One }\n")
        self.cli(app, "lock")
        origins = self.cli(app, "check")["result"]["graph"]["origins"]
        self.assertEqual(origins["app::main::State::echo"], "app::State::echo")
        self.assertEqual(origins["app::main::@gates::api::State::One"], "algebra::api::State")

    def test_custom_manifest_selection_and_grouped_imports(self):
        materialize(self.home, self.cases["reexport-and-local"])
        app = self.home / "app"
        standard = app / "Qlirgo.toml"
        custom = app / "Custom.toml"
        standard.rename(custom)
        select = "--manifest-path=Custom.toml"
        main = app / "src/main.qli"
        main.write_text("use @gates::{api::run, api::State};\n"
                        "pub unitary fn f(q: Q<State>) -> Q<State> { run(q) }\n")
        self.cli(app, "lock", select)
        lock = app / "Qlirgo.lock"
        first = self.cli(app, "check", select)["result"]
        self.assertEqual(first["graph"]["origins"]["app::main::State"], "algebra::api::State")
        self.assertEqual(first["graph"]["instances"]["app"]["selected_manifest"], "Custom.toml")
        standard.write_text(custom.read_text().split("[dependencies]")[0])
        self.rejected(app, "check", select, code="lock_drift")
        self.cli(app, "lock", "--update", select)
        now = self.cli(app, "check", select)["result"]
        self.assertNotEqual(now["input_id"], first["input_id"])
        self.assertEqual(now["graph"]["subject_id"], first["graph"]["subject_id"])
        row = next(n for n in tomllib.loads(lock.read_text())["qrate"] if n["name"] == "app")
        self.assertEqual(row["selected-manifest"], "Custom.toml")
        previous = lock.read_bytes()
        self.rejected(app, "check", code="lock_drift")
        self.assertEqual(lock.read_bytes(), previous)
        for source in (app / "src").glob("*.qli"):
            source.unlink()
        standard.unlink()
        custom.write_text(custom.read_text().split("[dependencies]")[0])
        self.cli(app, "lock", "--update", select)
        empty = self.cli(app, "check", select)["result"]
        self.assertEqual(empty["qleisli_check"]["reason"], "no_sources")

    def test_resolution_and_atomic_update(self):
        materialize(self.home, self.cases["declared-qualified"])
        app = self.home / "app"
        lock = app / "Qlirgo.lock"
        self.cli(app, "lock")
        initial = lock.read_bytes()
        selected = tomllib.loads(initial.decode())
        self.assertEqual(selected["schema-version"], 1)
        nodes = {n["name"]: n for n in selected["qrate"]}
        self.assertEqual(len(selected["qrate"]), 3)
        self.assertNotIn("content-id", nodes["app"])
        for name in ("app", "gates"):
            self.assertIn("algebra", nodes[name]["dependencies"])
        path = self.home / "algebra/Qlirgo.toml"
        path.write_text(manifest("algebra").replace("0.1.0", "0.2.0"))
        self.cli(app, "check", "--trial")
        self.assertEqual(lock.read_bytes(), initial)
        self.cli(app, "lock", "--update")
        previous = lock.read_bytes()
        self.assertNotEqual(initial, previous)
        root = app / "Qlirgo.toml"
        original = root.read_text()
        root.write_text(original.replace('path = "../algebra"', 'path = "../algebra", version = "0.1.0"'))
        for command in (("check", "--trial"), ("lock", "--update")):
            self.rejected(app, *command, code="dependency_version")
        root.write_text(original)
        path.write_text(path.read_text() + '[dependencies]\napp = {path = "../app"}\n')
        diagnostic = self.rejected(app, "lock", "--update", code="dependency_cycle")
        self.assertIn("app -> algebra -> app", diagnostic["message"])
        path.write_text(manifest("algebra").replace("0.1.0", "0.2.0"))
        copy = self.home / "alternative"
        shutil.copytree(path.parent, copy)
        root.write_text(original.replace("../algebra", "../alternative"))
        shared = self.cli(app, "check", "--trial")["result"]["graph"]["instances"]
        self.assertEqual(len(shared), 3)
        for changed, content in [("Qlirgo.toml", manifest("algebra")), ("docs/other", "changed")]:
            f = copy / changed
            f.write_text(content)
            d = self.rejected(app, "lock", "--update", code="dependency_conflict")
            for expected in ("../alternative", "../gates", "../algebra"):
                self.assertIn(expected, d["message"])
            if changed == "Qlirgo.toml":
                f.write_bytes(path.read_bytes())
        root.write_text(original.replace("../algebra", "../missing"))
        self.rejected(app, "lock", "--update", code="dependency_resolution")
        self.assertEqual(lock.read_bytes(), previous)
        root.write_text(original)
        (self.home / "gates/docs/edit").write_text("drift")
        lock.chmod(0o444)
        self.rejected(app, "lock", "--update", code="lock_write")
        self.assertEqual(lock.read_bytes(), previous)
        old = app / "old"
        lock.rename(old)
        lock.symlink_to(old)
        self.cli(app, "lock", "--update", status=1)
        self.assertTrue(lock.is_symlink())
        self.assertEqual(old.read_bytes(), previous)


if __name__ == "__main__":
    BINARY = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main(verbosity=2)
