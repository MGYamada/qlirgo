#!/usr/bin/env python3
"""Verify source-release executables; never part of a qlirgo runtime operation."""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import tempfile
import tomllib

from qrate_project import audit
from qleisli_dependency import SUPPORT_VERSION
from release_version import RegistryVersions, add_version_arguments, qrate_version


QRATES = ("qlilint", "qlifmt", "qlidoc")
TOOLS = ("qlirgo", *QRATES)
# Release orchestration reads one authority; component declarations stay literal.
PRODUCT_VERSION = tomllib.loads((Path(__file__).resolve().parents[1] / "Cargo.toml").read_text())["package"]["version"]
QLEISLI_VERSION = SUPPORT_VERSION
DEFAULT_VERSIONS = RegistryVersions(PRODUCT_VERSION, QLEISLI_VERSION)

QRATE_VERSION = qrate_version(PRODUCT_VERSION)
DOCUMENTATION_URL = "https://docs.rs/qlirgo/" + PRODUCT_VERSION

# Tagged releases and later pre-bump development builds can share a version.
# Identify the frozen catalog by its tagged source, never by a binary's output.
PUBLISHED_032_RULES_SHA256 = "01dd516d6f824b6bde5eb119d714a1757bb5c42159f2d397ee139f7996298b14"
PUBLISHED_033_RULES_SHA256 = "a962e03b60cf69b4e1c66722b5eb58c86fbee043a63b05d3ce8ec489c433d073"
PUBLISHED_035_RULES_SHA256 = "75b94e085dce227e42747f86f2ba4bdb0b9eb505fcecdb7d7a9b49c80e6cff4f"
PUBLISHED_034_RULES_SHA256 = "c215fc514cd829ab5b3e8e4983bb62edec616a5ed85ad0d5d4160c0865321303"


def additional_lint_rules(source_root, product_version):
    rules = source_root / "qrates/qlilint/src/rules.rs"
    digest = hashlib.sha256(rules.read_bytes()).hexdigest()
    if product_version == "0.3.2" and digest == PUBLISHED_032_RULES_SHA256:
        return {}
    phase_and_bit = {
        "adjoint_of_standard_phase": "allow",
        "bit_equality_products": "allow",
        "bit_inequality_products": "allow",
        "hadamard_conjugation": "allow",
        "inverse_standard_phases": "allow",
        "phase_before_z_measurement": "allow",
        "phase_on_fresh_zero": "allow",
        "power_of_standard_phase": "allow",
        "repeated_hadamard": "allow",
        "repeated_standard_phase": "allow",
    }
    if product_version == "0.3.3" and digest == PUBLISHED_033_RULES_SHA256:
        return phase_and_bit
    gate_context = {
        **phase_and_bit,
        "gate_before_discard": "allow",
        "mixed_standard_phases": "allow",
        "phase_sandwich": "allow",
        "x_before_z_measurement": "allow",
        "x_conjugated_phase": "allow",
        "x_on_fresh_plus": "allow",
    }
    if product_version == "0.3.4" and digest == PUBLISHED_034_RULES_SHA256:
        return gate_context
    readout_and_masks = {
        **gate_context,
        "bit_conflicting_products": "allow",
        "bit_repeated_pair": "allow",
        "bit_xor_nested_complement": "allow",
        "phase_on_fresh_one": "allow",
        "x_before_x_measurement": "allow",
        "z_before_x_measurement": "allow",
    }
    if product_version == "0.3.5" and digest == PUBLISHED_035_RULES_SHA256:
        return readout_and_masks
    return {
        **readout_and_masks,
        "bit_masked_parity": "allow",
        "bit_opposite_parities": "allow",
        "bit_overlapping_products": "allow",
        "bit_product_xor_parity": "allow",
        "discard_after_reset": "allow",
        "gate_before_reset": "allow",
        "hadamard_between_paulis": "allow",
        "measure_after_reset": "allow",
        "pauli_before_y_measurement": "allow",
        "repeated_reset": "allow",
        "reset_on_fresh_zero": "allow",
        "scalar_before_observation": "allow",
    }


def verify_versions(root, expected=None):
    release = tomllib.loads((root / "Cargo.toml").read_text())["package"]["version"]
    require(isinstance(release, str), "Root release version must be literal")
    try:
        base = qrate_version(release)
    except ValueError as error:
        raise RuntimeError(str(error)) from error
    if expected is not None:
        require(release == expected, "Distribution expectation differs from root release version")
    for name in QRATES:
        require((root / f"qrates/{name}/Qlirgo.toml").read_bytes() == (root / f"qrates/{name}/Qargo.toml").read_bytes(), "Transitional manifests differ: " + name)
        for label, section in ((f"qrates/{name}/Qlirgo.toml", "qrate"), (f"rust/{name}/Cargo.toml", "package")):
            data = tomllib.loads((root / label).read_text())
            require(data[section]["version"] == (base if section == "qrate" else release), "Release version mismatch: " + label)
    return release


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def files_under(root):
    files = {}
    require(root.is_dir() and not root.is_symlink(), "Invalid directory: " + str(root))
    for path in sorted(root.rglob("*")):
        require(not path.is_symlink(), "Unexpected symlink: " + str(path))
        if path.is_file():
            files[path.relative_to(root).as_posix()] = path.read_bytes()
    return files


def sha256(content):
    return "sha256:" + hashlib.sha256(content).hexdigest()


def input_id(domain, files):
    digest = hashlib.sha256()

    def size(value):
        digest.update(value.to_bytes(8, "big"))

    encoded_domain = domain.encode("utf-8")
    size(len(encoded_domain))
    digest.update(encoded_domain)
    size(len(files))
    for label, content in sorted(files.items()):
        encoded_label = label.encode("utf-8")
        size(len(encoded_label))
        digest.update(encoded_label)
        size(len(content))
        digest.update(content)
    return "sha256:" + digest.hexdigest()


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "Repeated JSON field: " + key)
        result[key] = value
    return result


def invoke(binary, args, environment, expected_tool, expected_exit=0, *, source=None, expected_warnings=()):
    require(expected_tool in TOOLS, "Expected tool must be explicit")
    output = subprocess.run(
        [str(binary), *args, "--format=json"],
        env=environment,
        capture_output=True,
        timeout=60,
        input=source,
    )
    require(output.returncode == expected_exit, "Unexpected exit for " + str(args) + ": " + repr(output.stdout) + repr(output.stderr))
    require(not output.stderr, "Unexpected stderr: " + repr(output.stderr))
    require(output.stdout.endswith(b"\n") and output.stdout.count(b"\n") == 1, "Expected one JSON envelope")
    report = json.loads(output.stdout, object_pairs_hook=unique_object)
    require(type(report) is dict and report.get("format") == expected_tool + ".result", "Incorrect result format")
    require(type(report.get("version")) is int and report["version"] == (2 if expected_tool == "qlirgo" else 1), "Incorrect result schema")
    require(report["outcome"] == ("ok" if expected_exit == 0 else "error"), "Incorrect outcome")
    if expected_exit == 0:
        actual = tuple((item["id"], item["severity"]) for item in report["diagnostics"])
        require(actual == tuple((code, "warning") for code in expected_warnings), "Unexpected diagnostic")
    return report


def verify_buffer_format(binary, environment, tool):
    source = b"pub use std::gate::{z,x};\r\n"
    expected = b"pub use std::gate::{z, x};\r\n"
    arguments = ["-"]
    raw = subprocess.run([str(binary), *arguments], input=source, env=environment,
                         capture_output=True, timeout=60)
    require(raw.returncode == 0 and raw.stdout == expected and not raw.stderr,
            "Formatter buffer did not emit only the candidate bytes")
    report = invoke(binary, arguments, environment, "qlifmt", source=source)
    result = report["result"]
    require(report["command"] == "fmt-buffer" and result["tool"] == tool
            and result["source_count"] == 1 and result["style"] == "standard"
            and result["source_id"] == input_id("qleisli.source.v1", {"stdin.qli": source})
            and result["formatted_source_id"] == input_id("qleisli.source.v1", {"stdin.qli": expected})
            and result["qleisli_check"] == {"status": "not_run", "reason": "syntax_only"}
            and result["formatted"] == expected.decode() and result["changed_files"] == ["stdin.qli"]
            and result["updated_files"] == [], "Formatter buffer metadata does not match the candidate")


def editor_position(source, offset):
    """Convert a captured UTF-8 byte offset to a zero-based editor position."""
    previous, _, column = source[:offset].rpartition(b"\n")
    line = previous.count(b"\n") + 1 if b"\n" in source[:offset] else 0
    return line, len(column.decode("utf-8").encode("utf-16-le")) // 2


def editor_offset(source, position):
    """Translate an editor position on the same LF/CRLF snapshot back to bytes."""
    line, column = position
    lines = source.split(b"\n")
    units = lines[line].decode("utf-8").encode("utf-16-le")
    prefix = units[:column * 2].decode("utf-16-le").encode("utf-8")
    return sum(len(previous) + 1 for previous in lines[:line]) + len(prefix)


def verify_editor_format(binary, environment, tool):
    prefix = b"fn before(b:Bit)->Bit{b}\r\n"
    suffix = b"fn after(b:Bit)->Bit{b}\n"
    docs = "/// \u96ea\U0001f600\r\n".encode("utf-8")
    source = prefix + docs + b"fn selected(b:Bit)->Bit{\r\nb}\r\n" + suffix
    expected = prefix + docs + b"fn selected(b: Bit) -> Bit {\r\n    b\r\n}\r\n" + suffix
    before_id = input_id("qleisli.source.v1", {"stdin.qli": source})
    after_id = input_id("qleisli.source.v1", {"stdin.qli": expected})
    arguments = ["-", "--style=standard", "--line-range=4:4", "--edits",
                 "--expect-source-id=" + before_id]
    report = invoke(binary, arguments, environment, "qlifmt", source=source)
    result = report["result"]
    require(report["command"] == "fmt-buffer" and result["tool"] == tool
            and result["source_id"] == before_id and result["formatted_source_id"] == after_id
            and result["formatted"].encode("utf-8") == expected and result["updated_files"] == []
            and result["line_range"] == {"requested": {"start": 4, "end": 4}, "expanded": {"start": 2, "end": 4}},
            "Formatter editor range and candidate are not bound to the captured buffer")
    edits = result["edits"]
    require(isinstance(edits, list) and len(edits) == 1
            and set(edits[0]) == {"start", "end", "replacement"}, "Incorrect formatter byte edit")
    edit = edits[0]
    start, end = edit["start"], edit["end"]
    require(type(start) is int and type(end) is int and len(prefix) <= start <= end <= len(source) - len(suffix)
            and source[start - 1:start + 1] != b"\r\n" and source[end - 1:end + 1] != b"\r\n"
            and source[:start] + edit["replacement"].encode("utf-8") + source[end:] == expected,
            "Formatter byte edit changed bytes outside the selection or did not replay")
    positions = [editor_position(source, boundary) for boundary in (start, end)]
    editor_start, editor_end = (editor_offset(source, position) for position in positions)
    require(editor_start == start and editor_end == end
            and source[:editor_start] + edit["replacement"].encode() + source[editor_end:] == expected,
            "UTF-16 editor coordinates did not replay the formatter result")
    after_emoji = len(prefix + docs.rstrip(b"\r\n"))
    require(editor_position(source, after_emoji) == (1, 7)
            and editor_offset(source, (1, 7)) == after_emoji,
            "UTF-16 editor conversion did not account for a CRLF line and a surrogate pair")

    stale = invoke(binary, arguments, environment, "qlifmt", expected_exit=1, source=expected)
    require([item["id"] for item in stale["diagnostics"]] == ["source_changed"]
            and stale["result"]["source_id"] == after_id
            and all(stale["result"][field] is None for field in ("edits", "formatted", "formatted_source_id")),
            "Formatter offered edits for a stale buffer")
    return {"source_id": before_id, "formatted_source_id": after_id,
            "line_range": result["line_range"], "edits": edits, "editor_positions": positions,
            "stale_diagnostic": "source_changed"}


def verify_formatter_config(binary, environment, tool):
    """Require the same candidate for a configured file, check and editor buffer."""
    source = "/// \u96ea\U0001f600\r\nfn f(b:Bit)->Bit{b}\r\n".encode()
    expected = "/// \u96ea\U0001f600\nfn f(b: Bit) -> Bit {\n  b\n}\n".encode()
    settings = b"tab_spaces = 2\nnewline_style = 'lf'\n"
    with tempfile.TemporaryDirectory(prefix="qlifmt-config-") as directory:
        base = Path(directory)
        config = base / "qlifmt.toml"
        path = base / "stdin.qli"
        config.write_bytes(settings)
        path.write_bytes(source)
        overrides = ["--config-option=max_width=80"]
        preview = invoke(binary, [str(path), *overrides, "--emit=stdout"], environment, "qlifmt")
        editor = invoke(binary, ["-", f"--config={config}", *overrides, "--edits"],
                        environment, "qlifmt", source=source)
        check = invoke(binary, [str(path), *overrides, "--check"], environment, "qlifmt", 1)
        results = [report["result"] for report in (preview, editor, check)]
        config_id = input_id("qlifmt.configuration.v1", {"qlifmt.toml": settings})
        source_id = input_id("qleisli.source.v1", {"stdin.qli": source})
        formatted_id = input_id("qleisli.source.v1", {"stdin.qli": expected})
        for result in results:
            require(result["source_id"] == source_id and result["formatted_source_id"] == formatted_id
                    and result["tool"] == tool and result["updated_files"] == []
                    and result["format_config"]["config_id"] == config_id
                    and result["format_config"]["origins"]["tab_spaces"] == "file"
                    and result["format_config"]["origins"]["max_width"] == "command_line",
                    "Configured editor, file preview and check disagree")
        require(results[0]["formatted"].encode() == results[1]["formatted"].encode() == expected
                and [item["id"] for item in check["diagnostics"]] == ["formatting_required"],
                "Formatter check or preview did not report the configured candidate")
        [edit] = results[1]["edits"]
        start, end = (editor_offset(source, editor_position(source, edit[key])) for key in ("start", "end"))
        require(source[:start] + edit["replacement"].encode() + source[end:] == expected,
                "Configured editor preview did not replay to the checked candidate")

        config.write_text("unknown_setting = true\n", encoding="utf-8")
        invalid = invoke(binary, [str(path), "--check"], environment, "qlifmt", 1)
        require(invalid["result"] is None
                and [item["id"] for item in invalid["diagnostics"]] == ["invalid_format_config"],
                "Check did not report invalid formatter configuration separately")
        config.write_bytes(settings)
        path.write_bytes(b"fn incomplete(")
        syntax = invoke(binary, [str(path), "--check"], environment, "qlifmt", 1)
        require(syntax["result"]["formatted_source_id"] is None
                and [item["id"] for item in syntax["diagnostics"]] == ["parse"]
                and path.read_bytes() == b"fn incomplete(",
                "Check did not report a syntax failure without changing the file")
    return {"configuration_id": config_id, "source_id": source_id, "formatted_source_id": formatted_id,
            "check_diagnostic": "formatting_required", "config_diagnostic": "invalid_format_config",
            "syntax_diagnostic": "parse"}


def expected_std(source_root, *, expected_product=QLEISLI_VERSION, expected_package="qleisli"):
    """Compare an explicitly associated source distribution, not binary provenance.

    Parse only the current literal sole-registry grammar. A registry refactor
    requires an explicit verifier update rather than a partial inventory.
    """
    root = source_root.resolve(strict=True)
    inputs = {}
    for label in ("Cargo.toml", "stdlib/Qlirgo.toml", "src/frontend/source.rs"):
        path = root / label
        require(path.is_file() and not path.is_symlink(), "Nonregular intended source input: " + label)
        inputs[label] = path.read_bytes()
    package = tomllib.loads(inputs["Cargo.toml"].decode("utf-8"))["package"]
    require(package.get("name") == expected_package, "Intended source package is not Qleisli")
    product = package["version"]
    manifest = tomllib.loads(inputs["stdlib/Qlirgo.toml"].decode("utf-8"))
    require(product == expected_product, "Unexpected intended Qleisli source version")
    require(type(manifest.get("schema-version")) is int and manifest["schema-version"] == 2,
            "Incorrect std manifest schema")
    require(manifest.get("qrate", {}).get("name") == "std" and
            manifest["qrate"].get("version") == product and
            manifest["qrate"].get("edition") == "2026", "Incorrect full Qleisli/std pair")
    registry = inputs["src/frontend/source.rs"].decode("utf-8")
    blocks = re.findall(r'static SOURCES: &\[BundledSource\] = &\[(.*?)\n        \];', registry, re.DOTALL)
    require(len(blocks) == 1, "Expected the single literal bundled registry")
    require(registry.count('include_str!("../../stdlib/Qlirgo.toml")') == 1,
            "Expected actual embedded std manifest")
    entry = re.compile(r'\s*BundledSource\s*\{\s*name: "(std::[a-z_][a-z0-9_]*)",\s*'
                       r'path: "(<bundled>/std/[a-z_][a-z0-9_]*\.qli)",\s*'
                       r'text: include_str!\("(\.\./\.\./stdlib/src/[a-z_][a-z0-9_]*\.qli)"\),\s*\},')
    position, modules, labels = 0, {}, set()
    while blocks[0][position:].strip():
        match = entry.match(blocks[0], position)
        require(match is not None, "Unsupported or incomplete literal bundled registry")
        name, location, include = match.groups()
        suffix = name.removeprefix("std::") + ".qli"
        label = include.removeprefix("../../")
        require(location == "<bundled>/std/" + suffix and label == "stdlib/src/" + suffix,
                "Noncanonical bundled source association")
        require(name not in modules and label not in labels, "Duplicate bundled module")
        path = root / label
        require(path.is_file() and not path.is_symlink(), "Nonregular bundled source: " + label)
        content = path.read_bytes()
        content.decode("utf-8")
        modules[name], inputs[label] = content, content
        labels.add(label)
        position = match.end()
    require(modules, "Empty bundled registry")
    discovered_files = files_under(root / "stdlib/src")
    for path in (root / "stdlib/src").rglob("*"):
        require(path.is_dir() or path.is_file(), "Nonregular std inventory entry: " + str(path))
    discovered = {"stdlib/src/" + label for label in discovered_files if label.endswith(".qli")}
    require(labels == discovered, "Bundled registry and complete std .qli inventory differ")
    constituents = {"manifest:std": inputs["stdlib/Qlirgo.toml"]}
    constituents.update({"module:" + name: content for name, content in modules.items()})
    value = {"qleisli_version": product, "std": {
        "name": "std", "version": product, "edition": "2026",
        "manifest_sha256": sha256(inputs["stdlib/Qlirgo.toml"]),
        "modules": [{"name": name, "sha256": sha256(content)} for name, content in sorted(modules.items())],
        "content_id": input_id("qlirgo.bundled-std.v1", constituents)}}
    return value, {label: sha256(content) for label, content in sorted(inputs.items())}


def source_configuration(expected):
    """Managed owning manifest fallback plus source-root/nested precedence."""
    manifest = tomllib.loads(expected["Qlirgo.toml"].decode("utf-8"))
    prefix = manifest["source"]["root"] + "/"
    result = {"Qlirgo.toml": expected["Qlirgo.toml"]}
    for label, content in sorted(expected.items()):
        if label.startswith(prefix) and PurePosixPath(label).name == "Qlirgo.toml":
            result[label[len(prefix):]] = content
    return result


def require_environment(result, std, configuration, checker, source_count):
    require(type(result.get("source_count")) is int and result["source_count"] == source_count, "Incorrect environment source count")
    require(result.get("effective_std") == std, "Effective std differs from intended source distribution")
    require(result.get("source_configuration_id") == input_id("qlirgo.source-configuration.v1", configuration),
            "Source configuration binding mismatch")
    native = result.get("native_decisions")
    require("native_decisions" in result, "Missing native decision scope")
    if source_count == 0:
        require(native is None, "Empty input acquired native decisions")
        return
    keys = {"checker_identity", "checker_paths", "count", "requests_checked", "complete",
            "entry_request_checked", "concrete_ir_roots", "source_preservation_verified"}
    require(type(native) is dict and set(native) == keys, "Incorrect native decision fields")
    require(native["checker_identity"] == "unpinned" and native["source_preservation_verified"] is False,
            "Native metadata claimed attestation or source preservation")
    require(type(native["count"]) is int and type(native["requests_checked"]) is int and
            0 < native["requests_checked"] <= native["count"] <= (1 << 64) - 1, "Incorrect native counters")
    require(type(native["complete"]) is bool and native["complete"], "Incomplete tiny-smoke native observations")
    require(native["entry_request_checked"] is None, "Library smoke acquired an entry request")
    paths = native["checker_paths"]
    require(type(paths) is list and all(type(path) is str for path in paths) and
            paths == sorted(set(paths)) and paths == [str(checker)], "Unexpected observed native checker path")
    roots = native["concrete_ir_roots"]
    require(type(roots) is dict and set(roots) == {"local", "bundled"} and
            all(type(value) is int and 0 <= value <= (1 << 64) - 1 for value in roots.values()), "Incorrect concrete-root counters")
    require(roots["local"] == 1 and roots["bundled"] > 0 and
            native["count"] >= roots["local"] + roots["bundled"], "Tiny-smoke roots lack native decisions")


def require_no_environment(result, configuration=None):
    require("effective_std" not in result and "native_decisions" not in result,
            "Syntax/child result claimed parent acceptance environment")
    if configuration is None:
        require("source_configuration_id" not in result, "Unexpected source configuration field")
    else:
        require(result.get("source_configuration_id") == input_id("qlirgo.source-configuration.v1", configuration),
                "Parent lint configuration binding mismatch")


def verify_build_record(record, name, expected_input_id, source_count, tool, result, versions=DEFAULT_VERSIONS):
    check = {"status": "passed", "reason": None} if source_count else {"status": "not_run", "reason": "no_sources"}
    expected = {"format": "qlirgo.build-record", "version": 2, "input_id": expected_input_id,
                "qrate": {"name": name, "version": versions.qrate}, "source_count": source_count,
                "qleisli_check": check, "profile": "finite-v0", "tool": tool,
                "effective_std": result["effective_std"], "source_configuration_id": result["source_configuration_id"],
                "native_decisions": result["native_decisions"],
                "steps": [{"name": "manifest", "status": "passed", "reason": None},
                          {"name": "snapshot", "status": "passed", "reason": None},
                          {"name": "qleisli", **check},
                          {"name": "QLT", "status": "not_run", "reason": "backend_unavailable"},
                          {"name": "qlidoc", "status": "not_run", "reason": "not_requested"},
                          {"name": "build", "status": "passed", "reason": None}]}
    require(type(record.get("version")) is int and type(record.get("source_count")) is int and
            json.dumps(record, sort_keys=True, allow_nan=False) == json.dumps(expected, sort_keys=True, allow_nan=False),
            "Stale, mixed, or incomplete build record")


def qrate_inputs(qrate, versions=DEFAULT_VERSIONS):
    expected = {name: (qrate / name).read_bytes() for name in ("Qlirgo.toml", "Qargo.toml")}
    require(expected["Qlirgo.toml"] == expected["Qargo.toml"], "Transitional manifest bytes differ")
    for root_name in ("src", "tests", "docs"):
        for label, content in files_under(qrate / root_name).items():
            expected[root_name + "/" + label] = content
    name = qrate.name
    manifest = expected["Qlirgo.toml"].decode("utf-8")
    require(re.search(r'^schema-version\s*=\s*2\s*$', manifest, re.MULTILINE), "Incorrect qrate manifest schema")
    require(re.search(r'^name\s*=\s*"' + name + r'"\s*$', manifest, re.MULTILINE), "Incorrect qrate name")
    require(re.search(r'^version\s*=\s*"' + re.escape(versions.qrate) + r'"\s*$', manifest, re.MULTILINE), "Incorrect qrate version")
    require(re.search(r'^edition\s*=\s*"2026"\s*$', manifest, re.MULTILINE), "Qleisli edition must be explicit: " + name)
    for label in ("src/lib.rs", "src/bin/" + name + ".rs", "src/smoke.qli"):
        require(label in expected, "Missing qrate input: " + name + "/" + label)
    require(any(label.startswith("tests/") and label.endswith(".rs") for label in expected), "Missing Rust tests: " + name)
    require(not any(label.endswith(".qlt") for label in expected), "Unexpected QLT input: " + name)
    require(not (qrate / "Cargo.toml").exists(), "Developer Cargo configuration belongs outside the qrate")
    sources = {label[len("src/"):]: content for label, content in expected.items() if label.startswith("src/") and label.endswith(".qli")}
    require(list(sources) == ["smoke.qli"], "Unexpected management smoke sources: " + name)
    return expected, sources


def verify_doc(qrate, report, expected_input_id, tools):
    result = report["result"]
    expected_path = qrate / "target/qlidoc" / expected_input_id.removeprefix("sha256:") / tools["qlidoc"]["executable_sha256"].removeprefix("sha256:") / "public"
    artifact = (qrate / result["artifact_path"]).resolve()
    require(artifact == expected_path.resolve(), "Incorrect documentation output binding")
    generated = files_under(artifact)
    require(set(generated) == {"index.md", "modules/smoke.md"}, "Incorrect documentation file set")
    require(b"identity" in generated["modules/smoke.md"], "Missing public declaration documentation")
    require(result["files"] == [{"path": label, "sha256": sha256(content)} for label, content in sorted(generated.items())], "Documentation file digest mismatch")
    require(result["document_private_items"] is False, "Default documentation must be public-only")
    return generated


def verify_snapshot(snapshot, expected):
    require(files_under(snapshot) == expected, "Snapshot differs from declared original inputs")
    for name in ("src", "tests", "docs"):
        require((snapshot / name).is_dir(), "Missing snapshot root: " + name)


def native_environment():
    kernel = os.environ.get("QLEISLI_KERNEL")
    require(kernel and Path(kernel).is_absolute(), "Set QLEISLI_KERNEL to an explicit compatible native checker")
    checker = Path(kernel).resolve(strict=True)
    str(checker).encode("utf-8")
    require(checker.is_file() and os.access(checker, os.X_OK), "Native checker is not executable")
    # Match the actual execution input to the canonical expected path. The
    # Kernel preserves the selected spelling; it does not normalize reports.
    return checker, dict(os.environ, QLEISLI_KERNEL=str(checker))


def verify_qrate(qrate, binaries, tools, environment, std, checker, versions=DEFAULT_VERSIONS):
    expected, sources = qrate_inputs(qrate, versions)
    expected_input_id = input_id("qlirgo.qrate.v1", expected)
    expected_source_id = input_id("qleisli.source.v1", sources)
    configuration = source_configuration(expected)
    manifest = "--manifest-path=" + str(qrate / "Qlirgo.toml")
    guide_warnings = ("doc_guides_omitted",) if any(
        label.startswith("docs/") and label.endswith(".md") for label in expected
    ) else ()
    reports = {}
    for command, selected_tool in (("check", "qlirgo"), ("build", "qlirgo"), ("lint", "qlilint"), ("fmt", "qlifmt"), ("doc", "qlidoc")):
        args = [command, manifest]
        if command == "lint":
            args.append("--deny-warnings")
        elif command == "fmt":
            args.append("--check")
        report = invoke(binaries["qlirgo"], args, environment, "qlirgo",
                        expected_warnings=guide_warnings if command == "doc" else ())
        require(report["format"] == "qlirgo.result" and report["command"] == command, "Incorrect command envelope")
        result = report["result"]
        check = {"status": "not_run", "reason": "syntax_only"} if command in ("fmt", "doc") else {"status": "passed", "reason": None}
        require(result["source_count"] == 1 and result["qleisli_check"] == check, "Incorrect source processing step")
        require(result["input_id"] == expected_input_id and result["source_id"] == expected_source_id, "Input/source identity mismatch")
        require("verified" not in result, "Unexpected proof claim")
        require(result["tool"] == tools[selected_tool], "Selected tool identity mismatch")
        if command in ("check", "build"):
            require_environment(result, std, configuration, checker, 1)
        else:
            require_no_environment(result, configuration if command == "lint" else None)
        if selected_tool != "qlirgo":
            require(result["orchestrator"] == tools["qlirgo"], "Orchestrator identity mismatch")
        if command == "fmt":
            require(result["check"] is True and result["changed_files"] == [] and result["updated_files"] == [] and result["diff"] == "", "Bundled source must already be formatted")
            require(result["formatted_source_id"] == expected_source_id, "Formatting changed canonical input")
        reports[command] = report

    spaced_check = invoke(binaries["qlirgo"], ["check", "--manifest-path", str(qrate / "Qlirgo.toml")], environment, "qlirgo")
    require(spaced_check == reports["check"], "Space-separated manifest path changed the check result")

    artifact = (qrate / reports["build"]["result"]["artifact_path"]).resolve()
    require((qrate / "target/qlirgo").resolve() in artifact.parents, "Build artifact escaped output root")
    snapshot = artifact / "snapshot"
    verify_snapshot(snapshot, expected)
    module_index = json.loads((artifact / "module-index.json").read_bytes())
    require(module_index == [{"name": "smoke", "path": "smoke.qli", "declarations": [{"name": "identity", "kind": "unitary"}]}], "Incorrect public module index")
    record = json.loads((artifact / "build-record.json").read_bytes(), object_pairs_hook=unique_object)
    verify_build_record(record, qrate.name, expected_input_id, 1, tools["qlirgo"], reports["build"]["result"], versions)
    require(reports["check"]["result"]["native_decisions"] == reports["build"]["result"]["native_decisions"],
            "Check/build native observation scopes differ")
    require(invoke(binaries["qlirgo"], ["build", manifest], environment, "qlirgo") == reports["build"], "Repeated build changed")
    require(files_under(snapshot) == expected, "Repeated build changed snapshot")

    documentation = verify_doc(qrate, reports["doc"], expected_input_id, tools)
    repeated = invoke(binaries["qlirgo"], ["doc", manifest], environment, "qlirgo",
                      expected_warnings=guide_warnings)
    require(repeated == reports["doc"], "Repeated documentation result changed")
    require(verify_doc(qrate, repeated, expected_input_id, tools) == documentation, "Repeated documentation bytes changed")

    report = invoke(binaries["qlirgo"], ["test", manifest], environment, "qlirgo", expected_exit=1)
    require(report["diagnostics"][0]["id"] == "backend_unavailable", "Unavailable QLT did not fail explicitly")
    require(report["result"]["input_id"] == expected_input_id, "Unavailable QLT lost input binding")
    require(report["result"]["backend"] == {"name": "QLT", "status": "unavailable", "reason": "not_implemented"}, "Incorrect unavailable QLT record")

    for name in ("qlilint", "qlifmt"):
        args = [str(qrate / "src")]
        args.append("--deny-warnings" if name == "qlilint" else "--check")
        report = invoke(binaries[name], args, environment, name)
        require(report["format"] == name + ".result" and report["result"]["tool"] == tools[name], "Incorrect standalone tool identity")
        require(report["result"]["source_id"] == expected_source_id, "Standalone source binding mismatch")
        require_no_environment(report["result"])
    with tempfile.TemporaryDirectory(prefix="qlidoc-release-output-") as output_root:
        destination = Path(output_root).resolve() / "docs"
        args = [str(qrate / "src"), "--output=" + str(destination)]
        report = invoke(binaries["qlidoc"], args, environment, "qlidoc")
        require(report["format"] == "qlidoc.result" and report["result"]["tool"] == tools["qlidoc"], "Incorrect standalone documentation identity")
        require(report["result"]["source_id"] == expected_source_id, "Standalone documentation source mismatch")
        require_no_environment(report["result"])
        require(files_under(destination) == documentation, "Standalone and qlirgo documentation differ")
        spaced_args = [str(qrate / "src"), "--output", str(destination)]
        require(invoke(binaries["qlidoc"], spaced_args, environment, "qlidoc") == report, "Space-separated output changed repeated documentation")


def verify_std_documentation(binary, environment, tool, std, qleisli_source_root):
    bundled = std["std"]
    modules = [module["name"].removeprefix("std::") for module in bundled["modules"]]
    sources = {
        "std/" + name + ".qli": (qleisli_source_root / "stdlib" / "src" / (name + ".qli")).read_bytes()
        for name in modules
    }
    with tempfile.TemporaryDirectory(prefix="qlidoc-release-stdlib-") as directory:
        destination = Path(directory).resolve() / "api"
        report = invoke(binary, ["--stdlib", "--output-format=both", "--output=" + str(destination)],
                        environment, "qlidoc")
        result = report["result"]
        require(report["command"] == "doc" and result["tool"] == tool, "Incorrect std documentation identity")
        require(result["bundled_std"] == {key: bundled[key] for key in ("version", "edition", "manifest_sha256")}
                and result["source_count"] == len(modules)
                and result["source_id"] == input_id("qleisli.source.v1", sources),
                "Documentation does not bind the intended std sources")
        require(result["qleisli_check"] == {"status": "not_run", "reason": "syntax_only"}
                and result["output_format"] == "both" and not result["document_private_items"],
                "Unexpected std documentation mode")
        require(Path(result["artifact_path"]).resolve() == destination, "Incorrect std documentation output path")
        generated = files_under(destination)
        expected = {"index.md", "index.html", "search.html", "evidence.md", "evidence.html",
                    "assets/qlidoc.css", "assets/qlidoc.js"}
        expected.update(f"{section}/std/{name}.{extension}" for name in modules
                        for section in ("modules", "source") for extension in ("md", "html"))
        require(set(generated) == expected, "Incomplete std documentation inventory")
        require(result["files"] == [{"path": label, "sha256": sha256(content)}
                                    for label, content in sorted(generated.items())],
                "Incorrect std documentation artifact digests")
        for extension in ("md", "html"):
            require(f"modules/std/gate.{extension}#decl-id".encode() in generated[f"modules/std/prelude.{extension}"],
                    "Missing std prelude declaration link")
            for module, anchor in (("gate", "identity-measurement"), ("gate", "bell-pair"),
                                   ("transform", "lean-proof")):
                require(f"evidence.{extension}#{anchor}".encode() in generated[f"modules/std/{module}.{extension}"],
                        "Missing stdlib verification record link: " + anchor)
        html = generated["evidence.html"]
        require(html.count(b"<dt>Execution</dt><dd>Matched</dd>") == 2
                and html.count(b"<dt>Ordinary check</dt><dd>Passed</dd>") == 2
                and b"<dt>Lean replay</dt><dd>Verified</dd>" in html
                and b"Qleisli.QftGraph.check_fourier" in html,
                "Missing, failed, or stale stdlib evidence")
        require(b'<span class="kw-quantum">qfor</span>' in generated["source/std/transform.html"],
                "Missing quantum syntax highlighting in the bundled source")


def verify_markdown_documentation(binaries, tools, environment, render_environment):
    with tempfile.TemporaryDirectory(prefix="qlirgo-release-guide-") as directory:
        root = Path(directory).resolve()
        document = root / "README.md"
        document.write_text(
            '# Release guide\n\n'
            '<!-- qlirgo-example {"id":"zero","edition":"2026","expect":"run",'
            '"files":["example.qli"],"entry":"example::emit_bit","bits":"0"} -->\n'
            '```qli\npub observe fn emit_bit() -> Bit { measure_z(init0()) }\n```\n',
            encoding="utf-8",
        )
        output = root / "html"
        rendered = invoke(binaries["qlidoc"], [str(document), "--output=" + str(output)],
                          render_environment, "qlidoc")["result"]
        require(rendered["tool"] == tools["qlidoc"] and rendered["source_count"] == 0
                and rendered["qleisli_check"] == {"status": "not_run", "reason": "no_sources"}
                and b"Release guide" in (output / "guides/README.html").read_bytes(),
                "Standalone Markdown must generate HTML without source checking")
        report = invoke(binaries["qlirgo"], ["doc", "--test", str(document)], environment, "qlirgo")
        result = report["result"]
        require(report["command"] == "doc-test" and result["tool"] == tools["qlirgo"]
                and result["document_id"] == input_id("qlirgo.doctest.markdown.v1", {"README.md": document.read_bytes()})
                and result["summary"] == {"status": "passed", "selected": 1, "matched": 1}
                and result["examples"][0]["observed"] == {"0": 1.0},
                "Installed qlirgo did not verify the named Markdown example")


def verify_empty_test(binary, manifest, environment, native_marker):
    report = invoke(binary, ["test", "--manifest-path", str(manifest)], environment, "qlirgo", expected_exit=1)
    require(report["diagnostics"][0]["id"] == "backend_unavailable", "Empty qrate enabled QLT")
    require(not native_marker.exists(), "Empty input invoked the native checker")


def qrate_inputs_empty(root):
    expected = {"Qlirgo.toml": (root / "Qlirgo.toml").read_bytes()}
    for name in ("src", "tests", "docs"):
        require(not files_under(root / name), "Empty fixture acquired inputs")
    return expected, {}


def verify_project_workflow(binary, environment):
    doctor = invoke(binary, ["doctor"], environment, "qlirgo")["result"]
    require([item["status"] for item in doctor["checks"]] == ["ready"] * 4,
            "Installed bundle failed its readiness checks")
    with tempfile.TemporaryDirectory(prefix="qlirgo-starter-") as directory:
        project = Path(directory) / "first qrate"
        created = invoke(binary, ["new", str(project), "--name=first"], environment, "qlirgo")
        require(created["command"] == "new" and created["result"]["name"] == "first",
                "Unexpected starter result")
        selection = ["--manifest-path", str(project / "Qlirgo.toml")]
        metadata = invoke(binary, ["metadata", *selection], environment, "qlirgo")["result"]
        require(metadata["qrate"] == {"name": "first", "version": "0.1.0", "edition": "2026"},
                "Unexpected starter metadata")
        original = (project / "Qlirgo.toml").read_bytes()
        preview = invoke(binary, ["set-version", "0.1.1", "--dry-run", *selection], environment, "qlirgo")["result"]
        require(not preview["written"] and (project / "Qlirgo.toml").read_bytes() == original,
                "Version preview changed the manifest")
        changed = invoke(binary, ["set-version", "0.1.1", *selection], environment, "qlirgo")["result"]
        require(changed["written"] and changed["previous_version"] == "0.1.0",
                "Version update did not report the expected change")
        adopted = Path(directory) / "adopted"
        adopted.mkdir()
        invoke(binary, ["init", str(adopted)], environment, "qlirgo")
        require((adopted / "Qlirgo.toml").is_file(), "Adoption did not create a manifest")
        for command in (["check"], ["build"], ["lint"], ["fmt", "--check"],
                        ["doc", "--output-format=html"], ["doc", "--test"]):
            completed = invoke(binary, [*command, *selection], environment, "qlirgo")
            if command == ["doc", "--test"]:
                require(len(completed["result"]["examples"]) == 1, "Starter example did not execute")


def verify(source_root, bin_dir, qleisli_source_root=None, versions=DEFAULT_VERSIONS):
    _verify(source_root, bin_dir, qleisli_source_root, versions, rehearsal=False)


def verify_source_pair(source_root, bin_dir, qleisli_source_root):
    """Exercise the same runtime checks on a pinned, unpublished companion."""
    version = tomllib.loads((source_root / "Cargo.toml").read_text())["package"]["version"]
    if version == "0.3.6":
        from stage_v036 import LOCKS, VERSION
    else:
        require(version == "0.3.5", "Unsupported rehearsal version")
        from stage_v035 import LOCKS, VERSION
    for workspace, digest in LOCKS.items():
        lock = source_root / workspace / "Cargo.lock"
        require(hashlib.sha256(lock.read_bytes()).hexdigest() == digest, "Source pair lock drift: " + workspace)
    _verify(source_root, bin_dir, qleisli_source_root, RegistryVersions(VERSION, VERSION), rehearsal=True)


def check_publication_mode(manifest, *, rehearsal):
    value = tomllib.loads(manifest)["package"]["publish"]
    if rehearsal:
        require(value is False, "Source pair must remain unpublished")
    else:
        require(value == ["crates-io"] and re.search(r'^publish\s*=\s*\["crates-io"\]\s*$', manifest, re.MULTILINE),
                "Qlirgo package must target crates.io")


def _verify(source_root, bin_dir, qleisli_source_root, versions, *, rehearsal):
    require(qleisli_source_root is not None, "Developer verification requires explicit --qleisli-source-root")
    std, source_pins = expected_std(qleisli_source_root, expected_product=versions.support, expected_package="qleisli-tooling")
    checker, native_env = native_environment()
    source_root = source_root.resolve()
    bin_dir = bin_dir.resolve()
    verify_versions(source_root, versions.qlirgo)
    audit(source_root, versions=versions)
    for label in (
        "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "LICENSE", "NOTICE", "README.md", "README.crates.md",
        "CHANGELOG.md", "install.sh", "docs/specification.md", "docs/releasing.md",
        "docs/toolchains.md", "docs/ecosystem-policy.md", "docs/qrate-extraction-plan.md",
        "docs/qrate-development.md", "AGENTS.md", "QRATEBOUNDARY.md",
        *[f"rust/{name}/{file}" for name in QRATES for file in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml")],
    ):
        require((source_root / label).is_file(), "Missing source-release input: " + label)
    for label in ("Cargo.toml", *["rust/" + name + "/Cargo.toml" for name in QRATES]):
        manifest = (source_root / label).read_text(encoding="utf-8")
        require(re.search(r'^version\s*=\s*"' + re.escape(versions.qlirgo) + r'"\s*$', manifest, re.MULTILINE), "Incorrect developer product version: " + label)
        require(re.search(r'^rust-version\s*=\s*"1\.85"\s*$', manifest, re.MULTILINE), "Incorrect MSRV: " + label)
        if label == "Cargo.toml":
            require(re.search(r'^name\s*=\s*"qlirgo"\s*$', manifest, re.MULTILINE), "Incorrect crates.io package name")
            check_publication_mode(manifest, rehearsal=rehearsal)
        else:
            require(re.search(r'^publish\s*=\s*false\s*$', manifest, re.MULTILINE), "Internal developer package must remain unpublished: " + label)
        require(re.search(r'^unsafe_code\s*=\s*"forbid"\s*$', manifest, re.MULTILINE), "Unsafe code must remain forbidden: " + label)
    binaries = {name: bin_dir / name for name in TOOLS}

    with tempfile.TemporaryDirectory(prefix="qlirgo-release-developer-traps-") as trap_directory:
        trap_root = Path(trap_directory)
        markers = {name: trap_root / (name + "-was-started") for name in ("cargo", "rustdoc")}
        environment = dict(native_env, PATH=str(trap_root))
        for name, marker in markers.items():
            variable = "QLIRGO_" + name.upper() + "_TRAP"
            trap = trap_root / name
            trap.write_text('#!/bin/sh\nprintf started > "$' + variable + '"\nexit 99\n', encoding="utf-8")
            trap.chmod(0o755)
            environment[variable] = str(marker)
            environment[name.upper()] = str(trap)
        tools = {}
        for name, binary in binaries.items():
            report = invoke(binary, ["--version"], environment, name)
            require(report["format"] == name + ".result" and report["command"] == "version", "Incorrect version envelope")
            tool = report["result"].get("tool", report["result"])
            require(tool["name"] == name and tool["version"] == versions.qlirgo, "Incorrect product version")
            require(tool["qleisli_version"] == versions.support and tool["profile"] == "finite-v0", "Incorrect compiler/profile")
            require(tool["executable_sha256"] == sha256(binary.read_bytes()), "Incorrect executable identity")
            tools[name] = tool
        verify_project_workflow(binaries["qlirgo"], environment)
        catalog = invoke(binaries["qlilint"], ["--list-rules"], environment, "qlilint")
        require(catalog["command"] == "list-rules", "Incorrect rule catalog command")
        policy = catalog["result"]
        rules_sha = hashlib.sha256((source_root / "qrates/qlilint/src/rules.rs").read_bytes()).hexdigest()
        frozen = versions.qlirgo in {"0.3.2", "0.3.3", "0.3.4"} or (
            versions.qlirgo == "0.3.5" and rules_sha == PUBLISHED_035_RULES_SHA256)
        require(policy["catalog_version"] == (12 if frozen else 14) and policy["tool"] == tools["qlilint"],
                "Incorrect catalog identity")
        if not frozen:
            require(all(type(rule.get("requires_check")) is bool for rule in policy["rules"])
                    and sum(rule["requires_check"] for rule in policy["rules"]) == 35,
                    "Incorrect checked rule coverage")
        require([group["id"] for group in policy["groups"]] == ["idiom", "complexity", "resource"], "Incorrect rule groups")
        defaults = {
            "absolute_paths": "allow", "bit_annihilator": "allow", "bit_complement": "allow",
            "bit_identity": "allow",
            "bit_xor_one": "allow", "coherent_same_arms": "allow", "double_inverse": "warning", "double_negation": "allow",
            "empty_static_fold": "allow", "eq_op": "allow", "if_known_bit_branch": "allow", "if_not_else": "allow",
            "if_repeated_condition": "allow", "if_same_then_else": "allow",
            "let_and_return": "allow", "let_underscore_untyped": "allow", "let_unit_value": "allow",
            "literal_bit_expression": "allow", "literal_if_condition": "allow", "literal_match_scrutinee": "allow",
            "literal_static_arithmetic": "allow", "literal_static_if_condition": "allow",
            "match_same_arms": "allow", "needless_bool": "allow", "nested_bit_repetition": "allow",
            "redundant_locals": "allow",
            "redundant_repeat_one": "warning", "redundant_repeat_zero": "allow",
            "redundant_static_arithmetic": "allow",
            "redundant_static_comparison": "allow", "single_arm_match": "allow",
            "static_multiply_zero": "allow", "static_nat_zero_comparison": "allow", "static_self_subtraction": "allow",
            "unchanged_static_fold_carry": "allow",
            "unit_arg": "allow", "unused_classical_parameter": "allow", "unused_import": "warning",
            "bit_factor_common_operand": "allow",
            "bit_mixed_absorption": "allow",
            "bit_nested_complement": "allow",
            "bit_xor_negated_operands": "allow",
            "if_bit_xor": "allow",
            "if_fixed_bit_result": "allow",
            "immediate_record_projection": "allow",
            "nested_literal_static_arithmetic": "allow",
            "single_iteration_static_fold": "allow",
            "static_affine_comparison": "allow",
            "static_if_same_result": "allow",
            "static_nat_upper_bound_comparison": "allow",
            "static_repeated_addend": "allow",
            "unused_static_fold_index": "allow",
            "unused_static_local": "allow",
            "unused_static_parameter": "allow",
            "bit_complemented_conjunctions": "allow",
            "bit_duplicate_conjunction": "allow",
            "bit_xor_shared_operand": "allow",
            "finish_unit_round_trip": "allow",
            "fresh_bit_immediately_consumed": "allow",
            "if_bit_mask": "allow",
            "if_complemented_condition": "allow",
            "let_tuple_and_return": "allow",
            "match_variant_identity": "allow",
            "merge_adjacent_imports": "allow",
            "redundant_unit_statement": "allow",
            "shadowed_by_literal_binding": "allow",
            "single_member_import_group": "allow",
            "split_join_round_trip": "allow",
            "static_factor_common_nat": "allow",
            "static_offset_cancellation": "allow",
            "static_shifted_comparison": "allow",
            "symbolic_empty_static_fold": "allow",
            "symbolic_single_iteration_static_fold": "allow",
            "trivial_static_requirement": "allow",
            "unchanged_static_tuple_carry": "allow",
            "unused_classical_local": "allow",
            "adjoint_of_standard_involution": "allow",
            "if_bit_or": "allow",
            "power_of_standard_involution": "allow",
            "redundant_standard_identity": "allow",
            "reflexive_static_requirement": "allow",
            "scaled_static_comparison": "allow",
            "bit_conditional_select": "allow",
            "repeated_standard_involution": "allow",
            **additional_lint_rules(source_root, versions.qlirgo),
        }
        require([rule["id"] for rule in policy["rules"]] == sorted(defaults), "Incorrect rule inventory")
        require(all(rule["promotion"] == "advisory" and rule["default_severity"] == defaults[rule["id"]]
                    for rule in policy["rules"]), "Incorrect advisory rule policy")
        require("qleisli_check" not in policy and "verified" not in policy, "Rule catalog claimed checking")
        explanation_environment = dict(environment, QLEISLI_KERNEL=str(trap_root / "absent-kernel"))
        for rule in policy["rules"]:
            explained = invoke(binaries["qlilint"], ["--explain", rule["id"]], explanation_environment, "qlilint")
            result = explained["result"]
            require(explained["command"] == "explain" and set(result) == {"catalog_version", "explanation", "tool"}
                    and result["catalog_version"] == policy["catalog_version"] and result["tool"] == tools["qlilint"],
                    "Incorrect explanation result")
            explanation = result["explanation"]
            require(set(explanation) == {"id", "description", "rationale", "correction", "example", "corrected_example"}
                    and all(explanation[key] == rule[key] for key in ("id", "description", "rationale"))
                    and isinstance(explanation["correction"], str) and explanation["correction"]
                    and isinstance(explanation["example"], str) and explanation["example"]
                    and (explanation["corrected_example"] is None
                         or isinstance(explanation["corrected_example"], str) and explanation["corrected_example"]),
                    "Unexpected rule explanation")
        for name in QRATES:
            verify_qrate(source_root / "qrates" / name, binaries, tools, environment, std, checker, versions)
            require(not any(marker.exists() for marker in markers.values()), "Runtime invoked developer Cargo or Rustdoc")
        verify_buffer_format(binaries["qlifmt"], explanation_environment, tools["qlifmt"])
        verify_editor_format(binaries["qlifmt"], explanation_environment, tools["qlifmt"])
        verify_formatter_config(binaries["qlifmt"], explanation_environment, tools["qlifmt"])
        verify_std_documentation(binaries["qlidoc"], explanation_environment, tools["qlidoc"], std, qleisli_source_root)
        verify_markdown_documentation(binaries, tools, environment, explanation_environment)
        require(not any(marker.exists() for marker in markers.values()), "Formatting or documentation invoked Cargo or Rustdoc")

        with tempfile.TemporaryDirectory(prefix="qlirgo-release-empty-") as directory:
            root = Path(directory)
            for name in ("src", "tests", "docs"):
                (root / name).mkdir()
            manifest = root / "Qlirgo.toml"
            manifest.write_text('schema-version = 2\n[qrate]\nname = "empty"\nversion = "'
                                + versions.qrate + '"\nedition = "2026"\n[source]\nroot = "src"\n'
                                '[tests]\nroot = "tests"\n[docs]\nroot = "docs"\n', encoding="utf-8")
            # A rejecting trap establishes no native invocation for valid empties;
            # it never supplies acceptance and is not used for nonempty inputs.
            marker = trap_root / "empty-native-was-started"
            native_trap = trap_root / "empty-native-trap"
            native_trap.write_text('#!/bin/sh\nprintf started > "$QLIRGO_EMPTY_NATIVE_TRAP"\nexit 99\n', encoding="utf-8")
            native_trap.chmod(0o755)
            empty_environment = dict(environment, QLEISLI_KERNEL=str(native_trap), QLIRGO_EMPTY_NATIVE_TRAP=str(marker))
            configuration = {"Qlirgo.toml": manifest.read_bytes()}
            empty_inputs, _ = qrate_inputs_empty(root)
            for command in ("check", "build", "lint", "fmt", "doc"):
                report = invoke(binaries["qlirgo"], [command, "--manifest-path", str(manifest)], empty_environment, "qlirgo")
                require(report["result"]["source_count"] == 0, "Empty root acquired sources")
                require(report["result"]["qleisli_check"] == {"status": "not_run", "reason": "no_sources"},
                        "Empty root claimed Qleisli checking")
                if command in ("check", "build"):
                    require_environment(report["result"], std, configuration, checker, 0)
                else:
                    require_no_environment(report["result"], configuration if command == "lint" else None)
                if command == "build":
                    artifact = root / report["result"]["artifact_path"]
                    verify_snapshot(artifact / "snapshot", empty_inputs)
                    record = json.loads((artifact / "build-record.json").read_bytes(), object_pairs_hook=unique_object)
                    verify_build_record(record, "empty", input_id("qlirgo.qrate.v1", empty_inputs), 0, tools["qlirgo"], report["result"], versions)
                require(not marker.exists(), "Empty input invoked the native checker")
            verify_empty_test(binaries["qlirgo"], manifest, empty_environment, marker)
            require(not any(marker.exists() for marker in markers.values()), "Empty runtime invoked Cargo or Rustdoc")

    require(expected_std(qleisli_source_root, expected_product=versions.support, expected_package="qleisli-tooling") == (std, source_pins), "Intended Qleisli/std source inputs changed during verification")
    print("Scope: developer comparison with the explicitly intended Qleisli/std sources; no binary-source attestation, child std attestation, registry resolution, or new release authorization.")
    print(f"Source verification passed: four {versions.qlirgo} executables, three complete qrates, advisory rule catalog, both path-option forms, checked smoke sources, stable snapshots/builds, canonical formatting, deterministic Markdown, bundled std Markdown and HTML, unavailable QLT, and no Cargo/Rustdoc invocation.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_version_arguments(parser, DEFAULT_VERSIONS)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--qleisli-source-root", type=Path, required=True,
                        help="Explicit intended Qleisli dependency source distribution; not binary attestation")
    args = parser.parse_args()
    verify(args.source_root, args.bin_dir, args.qleisli_source_root,
           RegistryVersions(args.qlirgo_version, args.support_version))


if __name__ == "__main__":
    main()
