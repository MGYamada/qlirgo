"""Expand the upstream graph contract corpus. No resolver or checker is invoked."""

import argparse
from copy import deepcopy
import hashlib
import json
from pathlib import Path

CORPUS = Path(__file__).resolve().parents[1] / "tests/fixtures/qrate-graph.json"


def digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return "sha256:" + hashlib.sha256(data.encode()).hexdigest()


def manifest(name):
    return (f'schema-version = 2\n\n[qrate]\nname = "{name}"\nversion = "0.1.0"\n'
            'edition = "2026"\n\n[source]\nroot = "src"\n\n[tests]\nroot = "tests"\n'
            '\n[docs]\nroot = "docs"\n')


def expand(corpus, case):
    sources = deepcopy(corpus["modules"])
    edges = deepcopy(corpus["direct"])
    if case.get("app_algebra"):
        edges["app"].append("algebra")
    if "replace" in case:
        name, module, old, new = case["replace"]
        if sources[name][module].count(old) != 1:
            raise ValueError(f"{case['id']}: ambiguous edit")
        sources[name][module] = sources[name][module].replace(old, new)
    if "append" in case:
        name, module, suffix = case["append"]
        sources[name][module] += suffix

    nodes = {}

    def capture(name, ancestors):
        if name in ancestors:
            raise ValueError("cyclic graph")
        if name in nodes:
            return nodes[name]["instance"]
        direct = {alias: capture(alias, ancestors | {name}) for alias in sorted(edges[name])}
        node = {
            "name": name, "edition": "2026", "direct": direct,
            "manifest": {"path": "Qlirgo.toml", "utf8": manifest(name)},
            "modules": {key: {"path": f"src/{key}.qli", "utf8": text}
                        for key, text in sources[name].items()},
        }
        nodes[name] = {**node, "instance": digest(node)}
        return nodes[name]["instance"]

    root = capture(corpus["root"], set())
    subject = {"root": root, "instances": nodes}
    expected = {"subject": digest(subject)}
    if "error" in case:
        code, name, module, token = case["error"]
        file = nodes[name]["modules"][module]
        data = file["utf8"].encode()
        if data.count(token.encode()) != 1:
            raise ValueError(f"{case['id']}: ambiguous diagnostic span")
        start = data.index(token.encode())
        expected.update(status="rejected", diagnostic={
            "class": code, "instance": nodes[name]["instance"], "module": module,
            "path": file["path"], "span": [start, start + len(token.encode())],
        })
    else:
        origins = {}
        for reference, definition in case["origins"].items():
            name, module, item = definition.split("::")
            origins[reference] = [nodes[name]["instance"], module, item]
        expected.update(status="accepted", origins=origins)
    return {"id": case["id"], "subject": subject, "expected": expected}


def cases():
    corpus = json.loads(CORPUS.read_bytes())
    return [expand(corpus, case) for case in corpus["cases"]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=[entry["id"] for entry in cases()])
    args = parser.parse_args()
    print(json.dumps([entry for entry in cases() if args.case in (None, entry["id"])], indent=2))
