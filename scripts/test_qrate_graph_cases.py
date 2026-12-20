"""Check the fixture contract and the pinned graph frontend sources."""

import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest

from qrate_graph_cases import cases, digest


class GraphCases(unittest.TestCase):
    def setUp(self):
        entries = cases()
        self.rows = {entry["id"]: entry for entry in entries}
        self.assertEqual(len(self.rows), len(entries))

    def test_upstream_graph_module(self):
        # MGYamada/Qleisli c716988419531a0905a7aecc02ef2f8771f1297f, src/
        directory = Path(__file__).resolve().parents[1] / "qrates/qlilint/src/adapter"
        expected = {
            "qrate_graph.rs": "dc4bc601d401e8a903dde4977e1e97d33763525cb45fb7f8e53c0cf51ce1421e",
            "qrate_graph/binding.rs": "8c49fe5c527abf149af5b6379fdfc57252cf2dfb5a1a64d0f163a4613e2d934e",
            "qrate_graph/modules.rs": "4bbbf04068a9c21e630f0f9c9e9e1b175555007ecf2796e39abd070c85c242e4",
            "qrate_graph/variants.rs": "bd2ad7b2a1996e8584c9d16ba3b6973d6170957eb2638823b8db53f7c1315fcf",
        }
        self.assertEqual({p.relative_to(directory).as_posix() for p in directory.rglob("*.rs")},
                         set(expected))
        for name, identity in expected.items():
            self.assertEqual(hashlib.sha256((directory / name).read_bytes()).hexdigest(), identity)

    def test_closed_captures(self):
        for row in self.rows.values():
            subject = row["subject"]
            self.assertEqual(digest(subject), row["expected"]["subject"])
            nodes = subject["instances"]
            self.assertEqual(set(nodes), {"app", "gates", "algebra"})
            self.assertEqual(subject["root"], nodes["app"]["instance"])
            for name, node in nodes.items():
                manifest = tomllib.loads(node["manifest"]["utf8"])
                self.assertEqual(manifest["schema-version"], 2)
                self.assertEqual(manifest["qrate"]["name"], name)
                self.assertEqual(manifest["qrate"]["edition"], node["edition"])
                self.assertEqual(node["edition"], "2026")
                for alias, target in node["direct"].items():
                    self.assertEqual(target, nodes[alias]["instance"])
                self.assertEqual(node["instance"], digest({
                    key: value for key, value in node.items() if key != "instance"
                }))

    def test_only_the_edge_changes(self):
        before = self.rows["transitive-qualified"]
        after = self.rows["declared-qualified"]
        for row, declared in [(before, False), (after, True)]:
            nodes = row["subject"]["instances"]
            self.assertEqual("algebra" in nodes["app"]["direct"], declared)
            self.assertEqual(set(nodes["gates"]["direct"]), {"algebra"})
        left, right = (row["subject"]["instances"] for row in (before, after))
        for name in ("gates", "algebra"):
            self.assertEqual(left[name], right[name])
        self.assertEqual(left["app"]["modules"], right["app"]["modules"])
        self.assertNotEqual(left["app"]["instance"], right["app"]["instance"])
        self.assertEqual(before["expected"]["diagnostic"]["class"], "undeclared_dependency")
        self.assertEqual(after["expected"]["status"], "accepted")

    def test_defining_instance_and_local_namespace(self):
        row = self.rows["reexport-and-local"]
        nodes = row["subject"]["instances"]
        self.assertEqual(set(nodes["app"]["direct"]), {"gates"})
        origins = row["expected"]["origins"]
        for alias in ["app::main::State", "gates::api::State"]:
            self.assertEqual(origins[alias], [nodes["algebra"]["instance"], "api", "State"])
        self.assertEqual(origins["app::main::gates::local"][0], nodes["app"]["instance"])
        self.assertEqual(origins["app::main::@gates::api::run"][0], nodes["gates"]["instance"])

    def test_original_error_sites(self):
        errors = {
            "transitive-import": ("undeclared_dependency", "app", "@algebra::api::State"),
            "transitive-qualified": ("undeclared_dependency", "app", "@algebra::api::keep"),
            "private-direct": ("private_item", "app", "@algebra::api::hidden"),
            "private-reexport": ("private_item", "gates", "@algebra::api::hidden"),
            "local-is-not-external": ("unresolved_item", "app", "@gates::local"),
            "nominal-mismatch": ("type_mismatch", "app", "@gates::api::run(q)"),
            "unused-dependency-type": ("type_mismatch", "algebra", "0"),
            "unused-dependency-ownership": ("ownership", "gates", "(v, v)"),
        }
        self.assertEqual(set(errors), {key for key, row in self.rows.items()
                                      if row["expected"]["status"] == "rejected"})
        for key, (kind, name, token) in errors.items():
            row = self.rows[key]
            node = row["subject"]["instances"][name]
            diag = row["expected"]["diagnostic"]
            file = node["modules"][diag["module"]]
            self.assertEqual((diag["class"], diag["instance"], diag["path"]),
                             (kind, node["instance"], file["path"]))
            start, end = diag["span"]
            self.assertEqual(file["utf8"].encode()[start:end].decode(), token)
            self.assertNotEqual(row["subject"]["root"],
                                self.rows["reexport-and-local"]["subject"]["root"])


def local_controls(binary):
    # A single-qrate projection exercises ordinary bodies only. It has no
    # external visibility or direct-edge semantics and cannot qualify the graph.
    for row in cases():
        if row["id"] not in {"reexport-and-local", "declared-qualified", "nominal-mismatch",
                             "unused-dependency-type", "unused-dependency-ownership"}:
            continue
        nodes = row["subject"]["instances"]
        with tempfile.TemporaryDirectory() as tmp:
            project = Path(tmp)
            for folder in ("src", "tests", "docs"):
                (project / folder).mkdir()
            (project / "Qlirgo.toml").write_bytes(nodes["app"]["manifest"]["utf8"].encode())
            for name, node in nodes.items():
                for key, module in node["modules"].items():
                    target = {"algebra": "alg", "gates": "facade"}.get(name, key)
                    source = module["utf8"].replace("@algebra::api::", "alg::")
                    source = source.replace("@gates::api::", "facade::")
                    (project / "src" / f"{target}.qli").write_bytes(source.encode())
            result = subprocess.run([binary, "check", "--format=json"], cwd=project,
                                    capture_output=True, timeout=90)
            report = json.loads(result.stdout)
            error = row["expected"].get("diagnostic")
            if error:
                path = {"app": "main", "gates": "facade", "algebra": "alg"}
                origin, = (name for name, node in nodes.items() if node["instance"] == error["instance"])
                first = report["diagnostics"][0]
                passed = (result.returncode == 1 and first["id"] == error["class"]
                          and first["primary"]["path"] == f"src/{path[origin]}.qli")
            else:
                passed = result.returncode == 0 and report["result"]["qleisli_check"]["status"] == "passed"
            if not passed:
                raise RuntimeError(f"{row['id']}: {report}")
            print(f"{row['id']}: single-qrate control passed")


if __name__ == "__main__":
    import sys
    if len(sys.argv) == 3 and sys.argv[1] == "--local-controls":
        local_controls(Path(sys.argv[2]).resolve(strict=True))
    else:
        unittest.main()
