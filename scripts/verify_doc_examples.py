#!/usr/bin/env python3
"""Verify explicitly annotated examples in selected Markdown artifacts."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import re
import tempfile

from verify_release import PRODUCT_VERSION, QLEISLI_VERSION, input_id, invoke, native_environment, require, sha256, unique_object
from verify_review_records import validate


MARKER = "<!-- qlirgo-example"
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
QUOTE = re.compile(r" {0,3}>[ \t]?")
IDENTIFIER = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
SOURCE_PATH = re.compile(r"(?:[a-zA-Z0-9_-]+/)*[a-zA-Z0-9_-]+\.qli")
EXPECTATIONS = {"check", "reject", "syntax", "illustrative"}
AMBIGUOUS_REJECTION_IDS = {"invalid_ir"}


@dataclass(frozen=True)
class Example:
    id: str
    edition: str
    expectation: str
    diagnostic: str | None
    files: tuple[tuple[str, bytes], ...]


def annotation(line, document, number):
    location = f"{document}:{number}"
    require(line.startswith(MARKER + " ") and line.endswith(" -->"), f"Invalid example annotation at {location}")
    data = json.loads(line[len(MARKER) + 1:-4], object_pairs_hook=unique_object)
    require(isinstance(data, dict), f"Expected an example object at {location}")
    expectation = data.get("expect")
    if expectation == "run":
        return data
    require(isinstance(expectation, str) and expectation in EXPECTATIONS, f"Unsupported expectation at {location}")
    keys = {"id", "edition", "expect", "files"}
    if expectation == "reject":
        keys.add("diagnostic")
    require(set(data) == keys, f"Incorrect annotation fields at {location}")
    require(isinstance(data["id"], str) and IDENTIFIER.fullmatch(data["id"]), f"Invalid example ID at {location}")
    require(data["edition"] == "2026", f"An explicit edition of 2026 is required at {location}")
    labels = data["files"]
    require(isinstance(labels, list) and labels and
            all(isinstance(label, str) and SOURCE_PATH.fullmatch(label) for label in labels) and
            len({label.lower() for label in labels}) == len(labels), f"Invalid or repeated source paths at {location}")
    if expectation == "reject":
        diagnostic = data["diagnostic"]
        require(isinstance(diagnostic, str) and re.fullmatch(r"[a-z][a-z_]*", diagnostic),
                f"Invalid compiler diagnostic ID at {location}")
        require(diagnostic not in AMBIGUOUS_REJECTION_IDS,
                f"Compiler diagnostic {diagnostic!r} can denote a checker failure at {location}")
    return data


def closes_fence(line, opening):
    delimiter = FENCE.match(line.rstrip("\r\n"))
    return delimiter is not None and delimiter[1].startswith(opening) and not delimiter[2].strip(" \t")


LIST = re.compile(r" {0,3}(?:[-+*]|[0-9]{1,9}[.)])(?:\t|[ ]{1,4}(?! )|[ ]|$)")


def continuation(line, containers):
    """Match existing quote markers (None) and list indentation widths."""
    offset = 0
    for index, width in enumerate(containers):
        if width is None:
            marker = QUOTE.match(line, offset)
            if marker is None:
                return containers[:index], line[offset:]
            offset = marker.end()
        elif line.startswith(" " * width, offset):
            offset += width
        elif not line[offset:].strip():
            offset += len(line[offset:]) - len(line[offset:].lstrip(" \t"))
        else:
            return containers[:index], line[offset:]
    return containers, line[offset:]


def opening_containers(line, parents):
    result = list(parents)
    offset = 0
    while True:
        marker = QUOTE.match(line, offset)
        if marker:
            result.append(None)
        else:
            marker = LIST.match(line, offset)
            if marker is None:
                break
            # Tab stops are relative to the original line, including any
            # outer list markers, not the start of this nested marker.
            column = sum(width or 0 for width in parents)
            before = (" " * column + line[:offset]).expandtabs(4)
            result.append(len((before + marker[0]).expandtabs(4)) - len(before))
        offset = marker.end()
    return tuple(result), line[offset:]


def examples_from(document, content, expected_lines=None):
    selected = []
    # Split on Markdown line endings and retain them in the captured examples.
    lines = [line.decode("utf-8") for line in content.splitlines(keepends=True)]
    cursor = 0
    fence = None
    html_end = None
    containers = ()
    while cursor < len(lines):
        start = cursor
        line = lines[cursor].rstrip("\r\n")
        cursor += 1
        parents, line = continuation(line, containers)
        if html_end is not None:
            if parents == containers:
                if html_end.search(line):
                    html_end = None
                if not line.lstrip(" ").startswith(MARKER):
                    continue
            else:
                html_end = None
        if fence is not None:
            if parents == containers:
                if closes_fence(line, fence):
                    fence = None
                continue
            # A fence ends at its container boundary. Process this same
            # line again as content of the surviving parents.
            fence = None
        containers, line = opening_containers(line, parents)
        # Fences in raw HTML do not open Markdown code blocks.
        stripped = line.lstrip(" ")
        if len(line) - len(stripped) <= 3:
            if stripped.startswith("<!--") and not stripped.startswith(MARKER):
                html_end = re.compile(r"--!?>")
            elif re.match(r"<(?:pre|script|style|textarea)(?:\s|>|$)", stripped, re.I):
                html_end = re.compile(r"</(?:pre|script|style|textarea)>", re.I)
            elif re.match(r"</?(?:address|article|aside|base|basefont|blockquote|body|caption|center|col|"
                          r"colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|"
                          r"form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|"
                          r"menu|menuitem|nav|noframes|ol|optgroup|option|p|param|search|section|summary|"
                          r"table|tbody|td|tfoot|th|thead|title|tr|track|ul)(?:\s|/?>|$)", stripped, re.I) or \
                    re.fullmatch(r"</?[A-Za-z][\w-]*(?:\s[^<>]*)?/?>[ \t]*", stripped):
                html_end = re.compile(r"^[ \t]*$")
            if html_end is not None and not stripped.startswith(MARKER):
                if html_end.search(line):
                    html_end = None
                if not line.lstrip(" ").startswith(MARKER):
                    continue
        delimiter = FENCE.match(line)
        if delimiter and (delimiter[1].startswith("~") or "`" not in delimiter[2]):
            fence = delimiter[1]
            continue
        if not line.lstrip().startswith(MARKER):
            continue
        selected.append(start + 1)
        data = annotation(stripped, document, start + 1)
        if data["expect"] == "run":
            # This expectation belongs to qlirgo doc --test.
            continue

        def quoted(index):
            enclosing, text = continuation(lines[index], containers)
            require(enclosing == containers, f"Example {data['id']} leaves its block quote or list item at {document}:{index + 1}")
            return text

        files = []
        for label in data["files"]:
            while cursor < len(lines) and not quoted(cursor).strip():
                cursor += 1
            require(cursor < len(lines) and quoted(cursor).rstrip("\r\n") == "```qli",
                    f"Expected a qli fence for {label} in {data['id']}")
            cursor += 1
            source = []
            while cursor < len(lines):
                text = quoted(cursor)
                if closes_fence(text, "```"):
                    break
                source.append(text)
                cursor += 1
            require(source and cursor < len(lines), f"Empty or unclosed qli fence for {label} in {data['id']}")
            files.append((label, "".join(source).encode("utf-8")))
            cursor += 1
        yield Example(data["id"], data["edition"], data["expect"], data.get("diagnostic"), tuple(files))

    if expected_lines is not None:
        require(selected == expected_lines,
                f"Annotation selection differs from qlidoc at {document}: {selected} vs {expected_lines}")


def annotation_inventory(root, documents, bin_dir):
    binary = (bin_dir / "qlidoc").resolve(strict=True)
    digest = sha256(binary.read_bytes())
    markers = {}
    for label, content in documents.items():
        path = document_path(root, label)
        report = invoke(binary, ["--example-lines", str(path)], {}, "qlidoc")
        result = report["result"]
        identity = result["tool"]
        lines = result["lines"]
        require(report["command"] == "example-lines" and identity["name"] == "qlidoc"
                and identity["version"] == PRODUCT_VERSION
                and identity["executable_sha256"] == digest and identity["qleisli_version"] == QLEISLI_VERSION
                and result["markdown_id"] == input_id("qlidoc.markdown.v1", {path.name: content})
                and isinstance(lines, list) and all(type(line) is int and line > 0 for line in lines),
                f"Incorrect annotation inventory at {label}")
        markers[label] = lines
    require(sha256(binary.read_bytes()) == digest, "qlidoc changed during annotation selection")
    return markers


def document_path(root, label):
    require(label.endswith(".md") and all(part not in ("", ".", "..") for part in label.split("/"))
            and "\\" not in label, f"Invalid Markdown path: {label}")
    path = root
    for component in label.split("/"):
        path /= component
        require(not path.is_symlink(), f"Unexpected Markdown link: {label}")
    require(path.is_file(), f"Missing Markdown file: {label}")
    return path


def observe(example, tool, identity, environment, checker):
    files = dict(example.files)
    source_id = input_id("qleisli.source.v1", files)
    record = {
        "edition": example.edition,
        "expectation": {"kind": example.expectation, "diagnostic": example.diagnostic},
        "source_id": source_id,
        "files": {label: sha256(content) for label, content in sorted(files.items())},
    }
    if example.expectation == "illustrative":
        return {**record, "observation": {"status": "not_run", "reason": "illustrative"}}

    with tempfile.TemporaryDirectory(prefix="qlirgo-doc-example-") as work:
        qrate = Path(work)
        for label, content in example.files:
            file = qrate / "src" / label
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(content)
        if example.expectation == "syntax":
            report = invoke(tool, [str(qrate / "src")], environment, "qlifmt")
            expected_step = {"status": "not_run", "reason": "syntax_only"}
            require(report["command"] == "fmt", f"Wrong syntax tool response for {example.id}")
        else:
            manifest = (
                f'schema-version = 2\n[qrate]\nname = "{example.id}"\nversion = "0.1.0"\n'
                f'edition = "{example.edition}"\n[source]\nroot = "src"\n'
                '[tests]\nroot = "tests"\n[docs]\nroot = "docs"\n'
            ).encode("utf-8")
            (qrate / "tests").mkdir()
            (qrate / "docs").mkdir()
            manifest_path = qrate / "Qlirgo.toml"
            manifest_path.write_bytes(manifest)
            expected_exit = int(example.expectation == "reject")
            report = invoke(tool, ["check", f"--manifest-path={manifest_path}"], environment,
                            "qlirgo", expected_exit=expected_exit)
            require(report["command"] == "check", f"Wrong checking response for {example.id}")
            if expected_exit:
                expected_sources = {f"src/{label}" for label in files}
                diagnostics = report["diagnostics"]
                require(len(diagnostics) == 1 and diagnostics[0]["category"] == "compiler"
                        and diagnostics[0]["severity"] == "error"
                        and diagnostics[0]["id"] == example.diagnostic
                        and isinstance(diagnostics[0]["primary"], dict)
                        and diagnostics[0]["primary"].get("path") in expected_sources,
                        f"Expected a compiler rejection in the example sources for {example.id}: {diagnostics}")
            expected_step = ({"status": "failed", "reason": "compiler_error"} if expected_exit else
                             {"status": "passed", "reason": None})
            result = report["result"]
            require(isinstance(result, dict) and
                    result["source_configuration_id"] == input_id("qlirgo.source-configuration.v1", {"Qlirgo.toml": manifest}) and
                    result["input_id"] == input_id("qlirgo.qrate.v1", {
                        "Qlirgo.toml": manifest, **{f"src/{label}": content for label, content in files.items()},
                    }), f"Wrong qrate configuration binding for {example.id}")
            record["manifest_sha256"] = sha256(manifest)
            record["effective_std"] = result["effective_std"]
            record["selected_checker_sha256"] = checker

        result = report["result"]
        require(isinstance(result, dict) and result["source_count"] == len(files) and
                result["source_id"] == source_id and result["tool"] == identity and
                result["qleisli_check"] == expected_step, f"Unbound example result for {example.id}")
    return {**record, "observation": {"outcome": report["outcome"], "qleisli_check": expected_step,
                                     "diagnostic_ids": [item["id"] for item in report["diagnostics"]],
                                     "tool": identity}}


def verify(root, labels, bin_dir):
    require(root.is_dir() and not root.is_symlink(), "Select a real Markdown root directory")
    root = root.resolve()
    require(len(labels) == len(set(labels)), "Repeated Markdown path")
    documents = {label: document_path(root, label).read_bytes() for label in sorted(labels)}
    markers = annotation_inventory(root, documents, bin_dir)
    inventory = [(label, example) for label, content in documents.items()
                 for example in examples_from(label, content, markers[label])]
    ids = {example.id for _, example in inventory}
    require(inventory and len(ids) == len(inventory), "Expected annotations with distinct example IDs")
    environment = {}
    kernel = None
    kernel_digest = None
    if any(example.expectation in ("check", "reject") for _, example in inventory):
        kernel, environment = native_environment()
        kernel_digest = sha256(kernel.read_bytes())
    binaries = {}
    identities = {}
    for name, expectations in (("qlirgo", ("check", "reject")), ("qlifmt", ("syntax",))):
        if any(example.expectation in expectations for _, example in inventory):
            binary = (bin_dir / name).resolve(strict=True)
            digest = sha256(binary.read_bytes())
            version = invoke(binary, ["--version"], environment, name)
            identity = version["result"] if name == "qlirgo" else version["result"]["tool"]
            require(version["command"] == "version" and identity["name"] == name and
                    identity["executable_sha256"] == digest and identity["qleisli_version"] == QLEISLI_VERSION,
                    f"Unexpected tool identity for {name}")
            binaries[name] = binary
            identities[name] = identity
    require(len({(identity["version"], identity["profile"]) for identity in identities.values()}) <= 1,
            "Select executables from the same product release")
    records = {}
    for label, example in inventory:
        name = {"check": "qlirgo", "reject": "qlirgo", "syntax": "qlifmt"}.get(example.expectation)
        record = observe(example, binaries.get(name), identities.get(name), environment, kernel_digest)
        record.update(document=label, document_sha256=sha256(documents[label]))
        subject = json.dumps({"id": example.id, **record}, sort_keys=True, separators=(",", ":")).encode("utf-8")
        records[example.id] = {"subject_id": input_id("qlirgo.documentation-example.v1", {"subject.json": subject}),
                               **record}
    for label, content in documents.items():
        require(document_path(root, label).read_bytes() == content, f"Markdown changed during verification: {label}")
    require(kernel is None or sha256(kernel.read_bytes()) == kernel_digest, "Selected checker changed during verification")
    for name, binary in binaries.items():
        require(sha256(binary.read_bytes()) == identities[name]["executable_sha256"], f"Tool changed during verification: {name}")
    return {"format": "qlirgo.documentation-examples", "version": 1,
            "execution": "unavailable", "examples": records}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--document", action="append", required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--review", type=Path, action="append", default=[])
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = verify(args.root, args.document, args.bin_dir)
        reviews = [validate(path, report["examples"]) for path in args.review]
        require(len({(review["example_id"], review["identity_basis"]) for review in reviews}) == len(reviews),
                "Repeated example review reference")
        report["reviews"] = reviews
        with args.output.open("x", encoding="utf-8") as output:
            output.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    except (RuntimeError, OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
