#!/usr/bin/env python3
"""Record rustfmt capabilities and compare candidate formatting with released qlifmt."""

import argparse
from copy import deepcopy
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile
import time

from verify_release import PRODUCT_VERSION, QLEISLI_VERSION, input_id, invoke, require, sha256, verify_editor_format, verify_formatter_config


BASELINE_VERSION = "0.2.3"
REFERENCE_VERSION = "0.2.5"
BASELINE_QLEISLI_VERSION = "0.3.0"
RUSTFMT_VERSION = "rustfmt 1.11.0-stable (20ddd01716 2026-11-25)"
TOOLS = ("qlifmt", "qlirgo")
CASES = (
    ("empty_root", {}, 0, 0),
    ("empty_module", {"empty.qli": b""}, 0, 0),
    ("formatted", {"module.qli": b"fn identity(b: Bit) -> Bit {\n    b\n}\n"}, 0, 0),
    ("layout", {"module.qli": b"pub use std::gate::{z,x};struct R{left:Bit,right:Bit}\n"
                             b"fn choose(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{qif(s,q){0=>z,1=>x}}\n",
                "nested/match.qli": b"fn branch(s:Q<Bit>,q:Q<Bit>)->Q<Bit>{qmatch(s,q){1=>x,0=>z}}"},
     1, 0),
    ("comments_crlf", {"module.qli": "//! 雪\r\n/// gate\r\npub use std::gate::{z,/* λ */x};\r\n"
                                     "fn f(a:Bit)->Bit{a}\r\n".encode()}, 1, 0),
    ("syntax_failure", {"a.qli": b"fn f(a:Bit)->Bit{a}", "nested/z.qli": b"fn missing("}, 1, 1),
)
STYLE_SOURCE = b"pub use std::gate::{z,x}; struct R{left:Bit,right:Bit}"
STYLE_EXPECTED = b"pub use std::gate::{z, x};\nstruct R {\n    left: Bit,\n    right: Bit\n}\n"


def identities(directory, version, environment, *, qleisli_version):
    output = {}
    for name in TOOLS:
        binary = directory / name
        version_report = invoke(binary, ["--version"], environment, name)
        result = version_report["result"]
        identity = dict(name=name, version=version, executable_sha256=sha256(binary.read_bytes()),
                        qleisli_version=qleisli_version, profile="finite-v0")
        require(result.get("tool", result) == identity, f"Unexpected identity for {binary}")
        output[name] = identity
    return output


def read_sources(root):
    return {path.relative_to(root).as_posix(): path.read_bytes()
            for path in sorted(root.rglob("*.qli")) if path.is_file()}


def observe(directory, name, tools, root, files, check_exit, apply_exit, environment, style=None):
    root.mkdir()
    for label, content in files.items():
        destination = root / label
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(content)

    arguments = ([str(root)] if name == "qlifmt"
                 else ["fmt", str(root), f"--qlifmt={directory / 'qlifmt'}"])
    if style is not None:
        arguments.append(f"--style={style}")
    steps = [("check", ["--check"], check_exit), ("apply", [], apply_exit)]
    if apply_exit == 0:
        steps.append(("check_again", ["--check"], 0))
    observations = {}
    for label, options, status in steps:
        original = read_sources(root)
        report = invoke(directory / name, [*arguments, *options], environment, name, status)
        result = report["result"]
        if style is not None:
            require(result.pop("style", None) == style, f"Unexpected layout: {name}/{label}")
        require(result["source_id"] == input_id("qleisli.source.v1", original)
                and result["source_count"] == len(original), f"Unexpected source identity: {name}/{label}")
        require(result["tool"] == tools["qlifmt"], "Incorrect formatter executable identity")
        result["tool"] = "qlifmt"
        if name == "qlirgo":
            require(result["orchestrator"] == tools["qlirgo"], "Incorrect orchestrator identity")
            result["orchestrator"] = "qlirgo"
        current = read_sources(root)
        if label != "apply" or status:
            require(current == original, f"Source changed during {name}/{label}")
        else:
            require(result["formatted_source_id"] == input_id("qleisli.source.v1", current),
                    f"Applied output differs from the reported identity: {name}")
        observations[label] = dict(exit=status, report=report,
                                   sources={key: sha256(value) for key, value in current.items()})
    return observations


def checked_comments(observations, *, historical):
    """Check the one documented 0.3.1 layout change before comparing all other fields."""
    items = ["    z,", "    /* λ */", "    x"] if historical else ["    z, /* λ */ x"]
    before = ["pub use std::gate::{z,/* λ */x};", "fn f(a:Bit)->Bit{a}"]
    after = ["pub use std::gate::{", *items, "};", "fn f(a: Bit) -> Bit {", "    a", "}"]
    source = ("\r\n".join(["//! 雪", "/// gate", *after]) + "\r\n").encode()
    expected_id = input_id("qleisli.source.v1", {"module.qli": source})
    diff = (f"--- a/module.qli\n+++ b/module.qli\n@@ -3,2 +3,{len(after)} @@\n"
            + "".join(f"{marker}{line}\n\\ CRLF line ending\n"
                      for marker, lines in (("-", before), ("+", after)) for line in lines))
    checked = deepcopy(observations)
    for step in ("check", "apply", "check_again"):
        record = checked[step]
        result = record["report"]["result"]
        require(result.pop("formatted_source_id") == expected_id, "Unexpected grouped import layout")
        if step == "check":
            require(result.pop("diff") == diff, "Unexpected grouped import diff")
        else:
            require(record.pop("sources") == {"module.qli": sha256(source)}, "Unexpected grouped import bytes")
        if step == "check_again":
            require(result.pop("source_id") == expected_id, "Incorrect formatted import identity")
    return checked


def compare_release(case, name, version, previous, current, changes):
    if case == "comments_crlf":
        require(checked_comments(previous, historical=True) == checked_comments(current, historical=False),
                f"Unexpected change beyond the grouped import layout: {version}/{name}")
        changes.append(dict(case=case, entry_point=name, version=version, since="0.3.1",
                            previous=previous, current=current))
    else:
        require(previous == current, f"Layout changed: {version}/{case}/{name}")


def rustfmt_observations(binary, root, environment):
    def run(arguments, source=None, expected=0):
        result = subprocess.run([str(binary), *arguments], input=source, cwd=root, env=environment,
                                capture_output=True, timeout=60)
        require(result.returncode == expected and not result.stderr,
                f"Unexpected rustfmt result: {arguments} exit={result.returncode} stderr={result.stderr!r}")
        return result.stdout.decode()

    release = run(["--version"]).strip()
    require(release == RUSTFMT_VERSION, f"Expected pinned stable rustfmt, got {release}")
    config = root / "rustfmt.toml"
    config.write_text('edition = "2024"\nstyle_edition = "2024"\n', encoding="utf-8")
    options = ["--config-path", str(config), "--edition", "2024", "--style-edition", "2024"]
    source = b"use std::{io,fmt}; struct Record{x:u8,y:u8} fn choose(x:bool)->bool{match x{true=>false,false=>true}}\n"
    formatted = run([*options, "--emit", "stdout"], source)
    require(formatted == run([*options, "--emit", "stdout"], formatted.encode()), "rustfmt case is not idempotent")
    stdin_diff = run([*options, "--check"], source)
    sample = root / "sample.rs"
    sample.write_bytes(source)
    file_diff = run([*options, "--check", str(sample)], expected=1)
    require(sample.read_bytes() == source and "Diff in " in stdin_diff and "Diff in " in file_diff,
            "rustfmt did not report the original dirty input")
    return dict(version=release, executable_sha256=sha256(binary.read_bytes()), help=run(["--help"]),
                config_help=run(["--help=config"]), settings_sha256=sha256(config.read_bytes()),
                case=dict(source=source.decode(), source_sha256=sha256(source), formatted=formatted,
                          formatted_sha256=sha256(formatted.encode()), stdin_check_exit=0,
                          file_check_exit=1))


def candidate_buffer_observations(binary, root, environment):
    observations = {}
    for label, source in (("editor_buffer", STYLE_SOURCE),
                          ("file_limit", STYLE_SOURCE.ljust(1024 * 1024, b" "))):
        timings = []
        for _ in range(5):
            start = time.perf_counter()
            output = subprocess.run([str(binary), "-"], input=source,
                                    cwd=root, env=environment, capture_output=True, timeout=60)
            timings.append(time.perf_counter() - start)
            require(output.returncode == 0 and not output.stderr and output.stdout == STYLE_EXPECTED,
                    f"Unexpected candidate formatter result for {label}: {output.stderr!r}")
        observations[label] = dict(input_sha256=sha256(source), input_bytes=len(source),
                                   output_sha256=sha256(output.stdout), output_bytes=len(output.stdout),
                                   seconds=timings, median_seconds=statistics.median(timings))
    return observations


def nightly_range_observations(binary, root, environment):
    def run(*arguments):
        output = subprocess.run([str(binary), *arguments], cwd=root, env=environment,
                                capture_output=True, timeout=60)
        require(output.returncode == 0 and not output.stderr,
                f"Unexpected nightly rustfmt result: {arguments} {output.stderr!r}")
        return output.stdout

    version = run("--version").decode("utf-8").strip()
    require("nightly" in version, f"Expected nightly rustfmt, got {version}")
    source = (b"fn before(b:bool)->bool{b}\r\n"
              b"fn selected(b:bool)->bool{\r\nb}\r\n"
              b"fn after(b:bool)->bool{b}\r\n")
    path = root / "range.rs"
    path.write_bytes(source)
    observations = []
    for first, last in ((3, 3), (2, 3)):
        selection = json.dumps([{"file": str(path), "range": [first, last]}])
        options = ("--quiet", "--edition", "2024", "--style-edition", "2024",
                   "--unstable-features", "--file-lines", selection)
        changes = json.loads(run(*options, "--emit", "json", str(path)))
        formatted = run(*options, "--emit", "stdout", str(path))
        require(isinstance(changes, list) and path.read_bytes() == source,
                "Rustfmt returned an invalid preview or changed its input file")
        observations.append({"requested": [first, last], "json": changes,
                             "formatted": formatted.decode("utf-8"), "formatted_sha256": sha256(formatted)})
    return {"version": version, "executable_sha256": sha256(binary.read_bytes()),
            "source": source.decode("utf-8"), "source_sha256": sha256(source), "observations": observations}


def compare(baseline, candidate, rustfmt, nightly=None, reference_standard=None):
    with tempfile.TemporaryDirectory(prefix="qlifmt-comparison-") as directory:
        root = Path(directory).resolve()
        environment = dict(os.environ, QLEISLI_KERNEL=str(root / "absent-kernel"))
        baseline_tools = identities(baseline, BASELINE_VERSION, environment,
                                    qleisli_version=BASELINE_QLEISLI_VERSION)
        candidate_tools = identities(candidate, PRODUCT_VERSION, environment, qleisli_version=QLEISLI_VERSION)
        standard_tools = (identities(reference_standard, REFERENCE_VERSION, environment,
                                     qleisli_version=BASELINE_QLEISLI_VERSION) if reference_standard else None)
        evidence = dict(platform=platform.platform(), baseline=baseline_tools, candidate=candidate_tools,
                        reference_standard=standard_tools, legacy_behavior=[], default_behavior=[], known_layout_changes=[])
        for case, files, check_exit, apply_exit in CASES:
            for name in TOOLS:
                previous = observe(baseline, name, baseline_tools, root / f"{case}-{name}-baseline",
                                   files, check_exit, apply_exit, environment)
                legacy = observe(candidate, name, candidate_tools, root / f"{case}-{name}-legacy",
                                 files, check_exit, apply_exit, environment, style="legacy")
                compare_release(case, name, BASELINE_VERSION, previous, legacy, evidence["known_layout_changes"])
                evidence["legacy_behavior"].append(dict(case=case, entry_point=name, observations=legacy))
                default = observe(candidate, name, candidate_tools, root / f"{case}-{name}-default",
                                  files, check_exit, apply_exit, environment)
                standard = observe(candidate, name, candidate_tools, root / f"{case}-{name}-standard",
                                   files, check_exit, apply_exit, environment, style="standard")
                require(default == standard, f"Default and standard layouts differ: {case}/{name}")
                if standard_tools:
                    prior_standard = observe(reference_standard, name, standard_tools,
                                             root / f"{case}-{name}-prior-standard", files,
                                             check_exit, apply_exit, environment, style="standard")
                    compare_release(case, name, REFERENCE_VERSION, prior_standard, default,
                                    evidence["known_layout_changes"])
                evidence["default_behavior"].append(dict(case=case, entry_point=name, observations=default))
        evidence["rustfmt"] = rustfmt_observations(rustfmt, root, environment)
        evidence["candidate_buffers"] = candidate_buffer_observations(candidate / "qlifmt", root, environment)
        evidence["candidate_editor"] = verify_editor_format(candidate / "qlifmt", environment, candidate_tools["qlifmt"])
        evidence["candidate_configuration"] = verify_formatter_config(candidate / "qlifmt", environment, candidate_tools["qlifmt"])
        if nightly is not None:
            evidence["nightly_ranges"] = nightly_range_observations(nightly, root, environment)
    return evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-bin-dir", required=True, type=Path)
    parser.add_argument("--candidate-bin-dir", required=True, type=Path)
    parser.add_argument("--reference-standard-bin-dir", type=Path)
    parser.add_argument("--rustfmt", required=True, type=Path)
    parser.add_argument("--nightly-rustfmt", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    evidence = compare(args.baseline_bin_dir.resolve(strict=True), args.candidate_bin_dir.resolve(strict=True),
                       args.rustfmt.resolve(strict=True),
                       args.nightly_rustfmt.resolve(strict=True) if args.nightly_rustfmt else None,
                       args.reference_standard_bin_dir.resolve(strict=True) if args.reference_standard_bin_dir else None)
    with args.output.open("x", encoding="utf-8") as stream:
        json.dump(evidence, stream, indent=2, sort_keys=True)
        stream.write("\n")
    print(f"Verified {len(evidence['legacy_behavior'])} legacy and {len(evidence['default_behavior'])} "
          f"standard-default cases. Recorded {len(evidence['known_layout_changes'])} expected layout differences.")


if __name__ == "__main__":
    main()
