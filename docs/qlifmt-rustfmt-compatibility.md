# qlifmt compatibility with rustfmt

The fixed comparison is rustfmt 1.11.0 from Rust 1.100.1, with Rust parser and
style editions both set to 2024. The qlifmt regression baseline is the published
qlirgo 0.2.3 bundle. See the [rustfmt CLI at the fixed tag](https://github.com/rust-lang/rust/blob/1.100.1/src/tools/rustfmt/src/bin/main.rs)
and its [stable and unstable settings](https://github.com/rust-lang/rust/blob/1.100.1/src/tools/rustfmt/src/config/mod.rs).

On aarch64-apple-darwin, the official component archive
`rustfmt-1.100.1-aarch64-apple-darwin.tar.xz` has SHA-256
`714c9d5f41eaaaf4b436b0880eec137a19daf98966514eeba435fdb040ea18e1`.
The verified executable has SHA-256
`adf7958ddaf9e5bd9b0734ad2c0c640731b906acddc80874d6558cfc9f118a8e`
and reports `rustfmt 1.11.0-stable (20ddd01716 2026-11-25)`. The
[published qlirgo bundle and checksums](https://github.com/MGYamada/qlirgo/releases/tag/v0.2.3)
identify the qlifmt executable used for the old behavior comparison. Record the
actual executable digests for the host under test.

## Capability inventory

| rustfmt stable capability | qlifmt 0.2.6 |
| --- | --- |
| File lists, stdout, stdin, check and diff | File lists, directory inputs and stdin share candidate validation. Stdout output accepts one source. |
| Files with differences, backup, color, quiet and verbose output | Standalone qlifmt supports each. Managed formatting supports backups and checks. |
| Configuration path, overrides and configuration views | Explicit TOML or discovery in one source directory, plus overrides and per-setting provenance. Views include default, current and minimal. |
| Parser edition and style edition | Qrate manifests explicitly declare the Qleisli edition. The separate layout choices are standard and legacy. |
| Maximum width, tabs, newline conventions and small heuristics | All are configurable. Width counts Unicode scalars and uses the configured tab width for indentation. |
| Call, record literal and access chain widths | Optional widths apply to recognized named calls, simple record literals and named field accesses. Qleisli has no direct counterparts for Rust array expressions, payload variants or function-like attribute arguments. |
| Parameter layout and short conditions | A vertical parameter layout and atomic runtime conditions are supported. Qleisli has no Rust let-else expression. |
| Arm pipes, trailing commas and field initialization shorthand | Layout preserves written tokens by default. An opt-in transform adds the optional comma after a terminal block arm in `match` and `qmatch`. Rust arm pipes and field shorthand have no counterpart in the linked grammar. |
| Import ordering and nested parentheses | Independently enabled, with scope and validation defined below. |
| Hex case, module reordering, derive merging, try shorthand and ABI | The corresponding literal, declaration, derive, macro and ABI constructs are absent from the linked grammar. |
| Skip formatting | `disable_all_formatting` retains all captured bytes after syntax validation. There is no per-item skip attribute. |

The 0.2.5 editor workflow compares expansion and machine-readable changes.
Qlifmt's regular CLI reports the expanded lines and the exact UTF-8 byte
replacement, including CRLF. The local probe replays the edit into the
captured input and rejects a retry with a stale source identity. See the
[editor contract](specification.md#editor-selections-and-byte-edits).
The [rustfmt JSON emitter](https://github.com/rust-lang/rust/blob/1.100.1/src/tools/rustfmt/src/emitter/json.rs)
reports original and replacement line ranges.

## Syntax-changing operations

Qleisli 0.3.0 parses grouping as the inner expression with an extended
span. Unit and tuples have different nodes. The opt-in parenthesis
transform is limited to uncommented atomic function results and preserves
one grouping pair. It reparses the proposed module and checks the atom and
documentation. See the [linked parser](https://github.com/MGYamada/Qleisli/blob/v0.3.0/src/frontend/parser.rs).

Grouped imports expand to leaves in written order and share a statement
span. The opt-in reorder covers a sole private group of distinct linked
`std::gate` exports. It requires an explicit prelude opt-out, checks
top-level names for collisions, and compares the reparsed import paths and
documentation. The formatter emits a diagnostic when it skips an ineligible
transform. See the [formatter specification](specification.md#opt-in-token-transformations).

## Reproduce the observations

Use the verified 0.2.3 release archive, a built candidate bundle, and the fixed
Rust component installed with its corresponding Rust runtime libraries.

```sh
python3 -B scripts/compare_qlifmt.py \
  --baseline-bin-dir /absolute/path/to/released-0.2.3/bin \
  --candidate-bin-dir /absolute/path/to/candidate/bin \
  --reference-standard-bin-dir /absolute/path/to/released-0.2.5/bin \
  --rustfmt /absolute/path/to/rustfmt \
  --output /absolute/path/to/formatter-comparison.json
```

The evidence records rustfmt help, configuration help and an executable case
with pinned editions. For the dirty stdin fixture, rustfmt emits a diff and
exits 0. Qlifmt exits 1 with `formatting_required` when checking a dirty
buffer, so editor and CI callers can detect a difference by status. The
comparison checks the candidate's legacy mode against published 0.2.3 and
the standard default against explicit standard on empty, formatted,
unformatted, CRLF and syntax-invalid input. The optional published 0.2.5
reference verifies its explicit standard mode on the shared fixtures. The
comparison runs both qlifmt and qlirgo fmt and checks exit status,
diagnostics, diffs, snapshot identity and the resulting file bytes. Tool
identities are validated against their respective executables before comparison.
The 0.2.3 baseline and 0.2.5 reference both link Qleisli 0.3.0. The candidate
must report its own pinned Qleisli release.

Since [0.3.1](https://github.com/MGYamada/qlirgo/commit/a25a9c7ea071107bf4302d0e4477e6d15c3bc454),
a grouped import keeps an inline block comment beside its neighbors in both
styles. The `comments_crlf` fixture checks the exact old and new byte digests,
diffs and source identities. It records both observations in
`known_layout_changes` for each entry point and selected reference. All
remaining fields must agree, and other layout differences fail the comparison.
The editor probe replays edits using UTF-16 positions and compares the configured
candidate across editor, file preview and check modes. The CI probe distinguishes
formatting changes, syntax failures and configuration failures by diagnostic ID.
It also records input size, output size and five timings for the new editor
buffer path on a small input and on a 1 MiB input. Timing and peak resident size
from a host profiler are machine-specific. Use the same host, builds and inputs
when measuring the next release.

Supply `--nightly-rustfmt /absolute/path/to/nightly/rustfmt` to also record
the selected file ranges, JSON changes, and stdout candidate from a nightly
binary. Both comparison executables are identified by version and SHA-256.

## Two disjoint selections

[Issue #180](https://github.com/MGYamada/qlirgo/issues/180) adds an editor
and CI comparison. On Apple Silicon the pinned stable rustfmt above
rejected `--file-lines` with exit 1. We ran its full stdin formatter with
both editions set to 2024 and `newline_style=Windows` so that CRLF conversion
alone would not count as a change. Both tools received UTF-8 comments,
two selected functions and dirty unselected siblings. The separate quantum
case has `requires`, operation access, nested control and adjoint expressions,
a coherent `qmatch`, an inline comment and an external import.

| Task | Requested original lines | Replaced or deleted original lines | Of those, outside the request | Second pass |
| --- | --- | --- | --- | --- |
| Rust, stable full file | 3, 7 | 1, 3, 4, 5, 7, 8 | 1, 4, 5, 8 | Identical |
| Qleisli, two ranges | 3, 7 | 3, 4, 7 | 4 | Identical |
| Quantum, two ranges | 2, 9 | 2, 3, 4, 8, 9 | 3, 4, 8 | Identical |

The [script](../scripts/compare_qlifmt_ranges.py) counts original lines
using a byte-line comparison. Insertions have no original line. In the
quantum case the expansions include five extra lines. Two are unchanged
documentation comments. The editor edits, CI edits, applied patch and
explicit file write agree. No native checker is needed.

To retain only the requested Rust changes with this stable binary, review
the full diff and manually discard the other changes. For qlifmt, supply
the original ranges, review the two byte edits and pass the preview ID to
write. Use the returned formatted offsets for the second pass. The comparison
covers these examples only.

```sh
python3 -I -B scripts/compare_qlifmt_ranges.py \
  --rustfmt /absolute/path/to/pinned/rustfmt --qlifmt target/debug/qlifmt
```

The measured development qlifmt (Rust 1.99.1, independent engine) had SHA-256
`fbe0c823cf012c86b61171257921f4be65fa7a6d9614f87135be9c65a0c12faa`.
The script prints the binary and candidate digests for each replay.
