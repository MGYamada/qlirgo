#!/usr/bin/env python3
"""Replay the two-selection experiment without a checker or a project checkout."""
# Copyright 2026 Qleisli Project Contributors. SPDX-License-Identifier: Apache-2.0

import argparse
import difflib
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

RUSTFMT = "rustfmt 1.11.0-stable (20ddd01716 2026-11-25)"
APPLE_ARM64 = "adf7958ddaf9e5bd9b0734ad2c0c640731b906acddc80874d6558cfc9f118a8e"
COMMON = """fn outside(b:TYPE)->TYPE{b}
/// First λ
fn left(a:TYPE)->TYPE{
a}
fn middle(m:TYPE)->TYPE{m}
// unchanged π
fn right(x:TYPE)->TYPE{x}
fn end(z:TYPE)->TYPE{z}
"""
QUANTUM = """/// 論理 λ
pub unitary fn apply_pair[const U:Op<Bit,Phase>,const V:Op<Bit>](q:Q<Bit>)->Q<Bit> requires Applicable(U),Adjointable(U),Controllable(V){
let q=apply[conjugate_op(tensor_op(checked_op(provider,Phase),controlled(V)),then_op(power(U,2),adjoint(V)))](q);
q}
// preserve π
fn outside(b:Bit)->Bit{b}
/// Coherent branches
unitary fn choose(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{
qmatch(s,q){1=>then_op(power(x,2),adjoint(z)),/* ζ */0=>{qif(s,q){0=>z,1=>x}}}}
use partner::gates::provider;
"""


def check(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(text):
    return text.replace("\n", "\r\n").encode()


def run(command, directory, data=b"", expected=0):
    response = subprocess.run(command, cwd=directory, input=data, capture_output=True,
                              env=dict(os.environ, QLEISLI_KERNEL="/absent"), timeout=30)
    check(response.returncode == expected, (command, response.returncode,
                                            response.stderr[:500], response.stdout[:300]))
    return response.stdout, response.stderr


def counts(before, after, requested):
    original, candidate = before.splitlines(True), after.splitlines(True)
    touched = set()
    for kind, start, end, _, _ in difflib.SequenceMatcher(
            None, original, candidate, autojunk=False).get_opcodes():
        if kind != "equal":
            touched.update(range(start + 1, end + 1))
    return dict(requested=requested, touched=sorted(touched),
                outside=sorted(touched.difference(requested)),
                candidate=sha(after), idempotent=True)


def compare_qlifmt(exe, directory, before, requested):
    path = directory / "main.qli"
    path.write_bytes(before)
    args = [f"--line-range={n}:{n}" for n in requested]
    preview = [*args, "--edits", "--emit=diff", "--format=json"]
    def report(label, extra=(), code=0):
        return json.loads(run([exe, label, *preview, *extra], directory, before, code)[0])["result"]
    buffer, file, ci = report("-"), report(path), report(path, ["--check"], 1)
    for key in ("edits", "selection", "format_config", "selection_summary"):
        check(buffer[key] == file[key] == ci[key], key)
    check(file["diff"] == ci["diff"] and file["preview_id"] == ci["preview_id"], "CI mismatch")
    check(path.read_bytes() == before, "preview wrote the file")
    candidate = before
    stop = len(before)
    for edit in reversed(file["edits"]):
        a, b = edit["start"], edit["end"]
        check(0 <= a <= b <= stop, "unordered edits")
        candidate = candidate[:a] + edit["replacement"].encode() + candidate[b:]
        stop = a
    check(candidate == buffer["formatted"].encode(), "edited buffer differs")
    patch = run([exe, path, *args, "--emit=diff"], directory)[0]
    check(patch == file["diff"].encode(), "terminal patch differs")
    run(["git", "apply", "--whitespace=nowarn", "-"], directory, patch)
    check(candidate == path.read_bytes(), "applied patch differs")
    path.write_bytes(before)
    run([exe, path, *args, "--apply-preview=" + file["preview_id"]], directory)
    check(path.read_bytes() == candidate, "explicit apply differs")
    mapped = []
    for region in file["selection"]["regions"]:
        block = region["formatted"]
        first = candidate[:block["start"]].count(b"\n") + 1
        last = candidate[:block["end"] - 1].count(b"\n") + 1
        mapped.append(f"--line-range={first}:{last}")
    run([exe, path, *mapped, "--check", "--summary"], directory)
    return dict(**counts(before, candidate, requested), summary=file["selection_summary"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rustfmt", type=Path, required=True)
    parser.add_argument("--rustfmt-sha256", default=APPLE_ARM64)
    parser.add_argument("--qlifmt", type=Path, required=True)
    options = parser.parse_args()
    rust, qli = options.rustfmt.resolve(), options.qlifmt.resolve()
    check(sha(rust.read_bytes()) == options.rustfmt_sha256, "rustfmt binary identity")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        check(run([rust, "--version"], root)[0].decode().strip() == RUSTFMT, "rustfmt version")
        (root / "rustfmt.toml").write_text('edition = "2024"\nstyle_edition = "2024"\n')
        requests = [3, 7]
        before = encode(COMMON.replace("TYPE", "bool"))
        ranges = json.dumps([{"file": "stdin", "range": [n, n]} for n in requests])
        _, stderr = run([rust, "--file-lines", ranges], root, before, 1)
        check(b"Unrecognized option" in stderr and b"file-lines" in stderr, "unexpected range behavior")
        command = [rust, "--edition", "2024", "--style-edition", "2024",
                   "--config", "newline_style=Windows"]
        after = run(command, root, before)[0]
        check(b"\n" not in after.replace(b"\r\n", b""), "rustfmt changed line endings")
        check(run(command, root, after)[0] == after, "rustfmt second pass")
        result = dict(rustfmt_sha256=options.rustfmt_sha256, qlifmt_sha256=sha(qli.read_bytes()),
                      rustfmt_full=counts(before, after, requests),
                      qlifmt=compare_qlifmt(qli, root, encode(COMMON.replace("TYPE", "Bit")), requests),
                      quantum=compare_qlifmt(qli, root, encode(QUANTUM), [2, 9]))
        print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
