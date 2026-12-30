# qlifmt

qlifmt is the Qleisli formatter in the standard qlirgo bundle.

```text
qlifmt <file-or-source-root|-> [--style=legacy|standard] [--check] [--format=json]
```

The default invocation formats all captured `.qli` files before changing any
source. `--check` prints a bounded, line-oriented diff without changing files and
returns 1 when formatting is required. Parsing failures also return 1; usage
errors return 2. Empty source roots succeed.

Use `qlifmt - --style=standard` to format an unsaved buffer from stdin. Stdout
contains only the candidate. Use `--format=json` to also read the input identity,
effective style, and diagnostics under the label `stdin.qli`. Close stdin
after supplying the buffer and use the completed candidate after exit 0.

For editor integration, select an inclusive, one-based line range and
request a JSON preview with UTF-8 byte offsets.

```sh
qlifmt - --style=standard --line-range=4:4 --edits --format=json < buffer.qli
```

The result records the requested and expanded lines in `line_range`.
Expansion covers complete source items and attached documentation.
`edits` contains the replacement slice when formatting is needed.
Compare the current buffer with `source_id` before applying the replacement.
Pass an expected identity with `--expect-source-id` to reject an outdated
request. The same options accept a single .qli file. A file preview with
`--edits` leaves the file untouched. When a complete selection can be
verified before an isolated trailing syntax error, the preview returns the
byte edit with a `format_selection_recovered` warning. See the
[editor contract](../../../docs/specification.md#editor-selections-and-byte-edits).

Repeat `--line-range` for disjoint selections. Preview the byte edits and
their structural reasons with `--edits --format=json`. A multi-range file
write requires the same arguments with `--apply-preview=ID` in place of
the preview options. See the [measured comparison](../../../docs/qlifmt-rustfmt-compatibility.md#two-disjoint-selections).

Both styles use four spaces and a target line width of 100 Unicode scalar
characters. Long indivisible tokens and comments may exceed that target. All
syntax token spellings, comment bodies and comment order are preserved. The
first newline in layout whitespace selects LF or CRLF for the formatted
layout. If there is no layout newline, formatting uses LF.
The default `standard` style keeps short, uncommented grouped imports
together and gives nominal members, record fields and coherent arms their own
lines. Use `--style=legacy` with `qlifmt` or `qlirgo fmt` for compatibility with
the v0.2.3 layout.

Formatting parses the linked Qleisli syntax and validates token/comment preservation
and documentation attachment. It does not require or imply type, ownership,
contract or quantum verification. Qlirgo freezes inputs and validates the child
formatter response before applying it. Direct qlifmt invocations likewise check
that every current input still matches the captured bytes before the first
write. Each replacement requires a writable regular file owned by the effective
user, with owner write permission and a single hard link. After executable
verification and optional backup sync, the formatter rechecks the source bytes,
metadata and directory before each atomic rename. Concurrent writes are still
possible between the last check and the rename. Permission bits for reading,
writing and execution are preserved. The new file inherits normal group and ACL
settings from the filesystem. File-specific ACLs and extended attributes are
discarded. A failure reports the prefix of files already updated. Symlinks and
nonregular sources are rejected.

The qrate contains the formatter engine, CLI and Rust tests, plus a small
`smoke.qli` management sample. Developer Cargo manifests are outside this qrate.
Qlirgo never invokes Cargo to build or test these sources.

Rust development uses the independent `rust/qlifmt/` Cargo workspace with its
own manifest, lockfile and Rust toolchain declaration. Transfer that directory
together with this qrate and the neutral `tool-support/` sources; see [independent development](../../../docs/qrate-development.md)
for extraction, dependency capture and verification without the original checkout.
