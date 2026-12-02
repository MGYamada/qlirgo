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

| rustfmt stable capability | qlifmt 0.2.4 | Later comparison |
| --- | --- | --- |
| Format files and emit files or stdout, read stdin, check and diff | One file or source root, bounded stdin and raw stdout, check and diff. JSON binds the exact buffer and candidate. | Explicit file lists and file stdout use the same candidate engine. |
| Files with differences, backup, color, quiet and verbose output | Bound JSON has changed paths. | Compare human file lists, explicit backups and output controls. |
| Config path, CLI overrides, default/current/minimal config and config help | Explicit independent style selection and command help. | Compare config precedence, discovery within an input boundary and effective option provenance. |
| Parser `edition` and `style_edition` | Qrates explicitly declare the supported Qleisli edition. `legacy` and `standard` are independent layout selections. | Keep legacy selectable after switching the default in 0.2.6. |
| `max_width`, `hard_tabs`, `tab_spaces`, `newline_style`, `use_small_heuristics` | Both layouts use four spaces, width 100 and the captured line-ending convention. | Compare the applicable width, indentation and line-ending choices. |
| `fn_call_width`, `struct_lit_width`, `struct_variant_width`, `array_width`, `chain_width`, `short_array_element_width_threshold`, `attr_fn_like_width` | Standard style lays out record fields and uses the existing line-width target. | Verify the Qleisli equivalents for calls, records and access chains. Record grammar limits for Rust arrays, tuple variants with payloads and function-like attribute arguments. |
| `single_line_if_else_max_width`, `single_line_let_else_max_width`, `fn_params_layout`, `fn_args_layout` | Existing layout wraps long signatures. | Compare applicable parameter layouts and short conditionals. Rust `let-else` has no Qleisli 0.3.0 form. |
| `match_arm_leading_pipes`, `match_block_trailing_comma`, `use_field_init_shorthand` | Preserve the written syntax and member order. Standard style breaks coherent arms onto separate lines. | Leading pipes and field shorthand have no equivalent in the exact-label and record-value grammar. Check optional commas independently for each applicable arm form. |
| `reorder_imports`, `remove_nested_parens` | Preserve import order and all parentheses. | Offer individually enabled changes after defining safe cases and a preview. |
| `hex_literal_case`, `reorder_modules`, `merge_derives`, `use_try_shorthand`, `force_explicit_abi` | Qleisli 0.3.0 has no such Rust literal, module declaration, derive, try macro or ABI declaration. | Check against the fixed grammar when closing the comparison. |
| `disable_all_formatting` and skip controls | A caller can omit a formatting request. | Compare a reproducible skip policy for applicable files and syntax. |

The 0.2.5 editor workflow compares expansion and machine-readable changes.
Qlifmt's regular CLI reports the expanded lines and the exact UTF-8 byte
replacement, including CRLF. The local probe replays the edit into the
captured input and rejects a retry with a stale source identity. See the
[editor contract](specification.md#editor-selections-and-byte-edits).
The [rustfmt JSON emitter](https://github.com/rust-lang/rust/blob/1.100.1/src/tools/rustfmt/src/emitter/json.rs)
reports original and replacement line ranges.

## Syntax-changing operations

Qleisli 0.3.0 parses grouping as the inner expression with an extended span.
Unit and tuple parentheses construct different nodes. A candidate nested
parenthesis removal needs whole-module parsing, a comparison that ignores only
source spans, and preservation of comments and their attachments. The grammar
and binding context must still agree across the changed boundary. See
the [parser](https://github.com/MGYamada/Qleisli/blob/v0.3.0/src/frontend/parser.rs).

Grouped imports expand to leaves in written order, sharing a statement span.
Resolution looks up each qualified path, reports collisions and duplicate names,
and records module edges in that order. An import reorder needs to account for
visible bindings, public reexports and doc attachment. Even distinct leaf
names can encounter unresolved targets in syntax-valid input and change the
order of errors. Start by evaluating uncommented private imports with distinct
names, one explicit module path and fully established bindings. The proof
obligation for a syntax-only request remains open for each transform. See the
[resolver](https://github.com/MGYamada/Qleisli/blob/v0.3.0/src/frontend/resolve.rs).

## Reproduce the observations

Use the verified 0.2.3 release archive, a built candidate bundle, and the fixed
Rust component installed with its corresponding Rust runtime libraries.

```sh
python3 -B scripts/compare_qlifmt.py \
  --baseline-bin-dir /absolute/path/to/released-0.2.3/bin \
  --candidate-bin-dir /absolute/path/to/candidate/bin \
  --rustfmt /absolute/path/to/rustfmt \
  --output /absolute/path/to/formatter-comparison.json
```

The evidence records rustfmt help, configuration help and an executable case
with pinned editions. For the dirty stdin fixture, rustfmt emits a diff and
exits 0. Qlifmt exits 1 with `formatting_required` when checking a dirty
buffer, so editor and CI callers can detect a difference by status. The
comparison checks default qlifmt and qlirgo fmt on empty,
formatted, unformatted, CRLF and syntax-invalid input. It checks exit status,
diagnostics, diffs, snapshot identity and the resulting file bytes. Tool
identities are validated against their respective executables before comparison.
It also records input size, output size and five timings for the new editor
buffer path on a small input and on a 1 MiB input. Timing and peak resident size
from a host profiler are machine-specific. Use the same host, builds and inputs
when measuring the next release.

Supply `--nightly-rustfmt /absolute/path/to/nightly/rustfmt` to also record
the selected file ranges, JSON changes, and stdout candidate from a nightly
binary. Both comparison executables are identified by version and SHA-256.
