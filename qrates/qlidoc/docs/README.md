# qlidoc

qlidoc generates Markdown and HTML from Qleisli source syntax. It is
one of the three standard qlirgo qrates, alongside qlinties and qlifmt. Its Rust
engine, CLI and Rust tests are qrate inputs. Cargo configuration lives in the
independent Rust workspace.

```text
qlidoc <file-or-source-root|--stdlib> [--output=PATH] [--output-format=markdown|html|both] [--document-private-items] [--format=json]
```

The default output is
`target/qlidoc/<source-id>/<executable-sha256>/<public-or-all>/` beneath the
working directory, with the `sha256:` prefix omitted from directory names.
Specify an output outside the selected source root. Each complete output
contains an index and a module page for each source file. Markdown is the
default. HTML includes a local stylesheet. Selecting HTML or both adds
`-html` or `-both` to the default output directory name. Output is published
atomically without replacement. Identical directories are reused. Conflicting
contents, extra entries, symlinks, and special files cause an error.

Generate both formats for the Qleisli 0.3.0 standard library embedded in the
executable. Without `--output`, the default directory name gains a `stdlib-`
prefix.

```sh
qlidoc --stdlib --output-format=both --output=stdlib-api
```

Open `stdlib-api/index.html` or `stdlib-api/index.md`. Prelude reexports link
to their declarations. Declarations link to numbered listings of the bundled
source under `source/std/`. HTML follows the system color scheme and uses
distinct colors for `qif`, `qfor`, and `qmatch` and for `if`, `for`, and
`match`. The same highlighting applies to `qli` fences in doc comments.

Module documentation and public declaration signatures and comments are
included by default. `--document-private-items` also includes private
declarations. Both inner and outer documentation comments are supported.
Ordinary comments inside signatures are retained. Module pages exist even
when they have no visible declarations. Source filenames determine module
names and links; relative paths and file bytes determine source identity.

Use relative Markdown links to refer to another generated module. For example,
`[Peer](peer.md)` links to the sibling module page in either output format.
In HTML, `peer.md#decl-identity` uses the generated declaration anchor. Links
to other Markdown files keep their extension, and links copied into the HTML
index are resolved from the module page.

Only syntax is parsed. Generating documentation does not establish typing,
ownership, contract validity or mathematical correctness. Documentation
examples are never executed. Author-written qrate documentation is a separate
input and is not copied into these generated pages.

All handled JSON responses use the independent `qlidoc.result` version 1
envelope. Documentation results contain `source_count`, `source_id`,
`qleisli_check`, `tool`, `document_private_items`, `artifact_path` and a sorted
`files` array of relative paths and raw-byte SHA-256 digests. When explicitly
selected, the format is recorded in `output_format`. The `--stdlib` result
records the embedded library version, edition, and manifest digest under
`bundled_std`. The checker step records `syntax_only` or `no_sources`.
Parse failures retain the input and tool identity. A successful publication
or reuse sets `artifact_path`. Exit codes are 0 for success, 1 for execution
errors and 2 for usage errors.

Rust development uses the independent `rust/qlidoc/` Cargo workspace with its
own manifest, lockfile and Rust toolchain declaration. Transfer that directory
together with this qrate and the neutral `tool-support/` sources; see [independent development](../../../docs/qrate-development.md)
for extraction, dependency capture and verification without the original checkout.
