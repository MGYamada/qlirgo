# qlidoc

qlidoc generates Markdown and HTML from Qleisli source syntax. It is
one of the three standard qlirgo qrates, alongside qlinties and qlifmt. Its Rust
engine, CLI and Rust tests are qrate inputs. Cargo configuration lives in the
independent Rust workspace.

```text
qlidoc <file-or-source-root|--stdlib> [--output=PATH] [--output-format=markdown|html|both] [--document-private-items] [--include-source] [--proofs=PATH] [--format=json]
```

The default output is
`target/qlidoc/<source-id>/<executable-sha256>/<public-or-all>/` beneath the
working directory, with the `sha256:` prefix omitted from directory names.
Specify an output outside the selected source root. Each complete output
contains an index and a module page for each source file. Markdown is the
default. HTML includes a local stylesheet, client script, and All items page.
Selecting HTML or both uses the documentation input identity in the directory
path and adds `-html` or `-both` to the leaf name. Output is published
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
source under `source/std/`. HTML offers System, Light, and Dark appearance
settings and uses
distinct colors for `qif`, `qfor`, and `qmatch` and for `if`, `for`, and
`match`. The same highlighting applies to `qli` fences in doc comments.

Open any generated `index.html` directly from disk, or serve the whole output
directory on a static HTTPS host, including under a path prefix. Open Search
or press `/` to find a declaration by name, qualified path, signature, or
brief description. Put a phrase in double quotes or filter by language. Results link to declaration sections
within reference pages. The complete All items list works without JavaScript.
Copy path copies the qualified declaration name. Copy link uses a
reference-root-relative destination on disk and a full URL on a web host.

HTML and dual output also index supported QLT draft headers from the source
root. Managed documentation scans both `[source].root` and `[tests].root`,
including custom roots and nested files. Source-root QLT pages use `tests/`.
Declared test-root pages use `qrate-tests/` and identify their declarations
with a `[tests] ` prefix, so identical relative paths in the two roots have
distinct reference links.
The supported draft forms are `#[test]` and `#[test(n in 1..=3)]` as in the
Qleisli 0.3.0 design fixtures. The attribute must sit immediately above a
single-line `fn` header with an opening brace and either no parameters or
comma-separated `name: Type` parameters. Descriptions come from adjoining
`///` comments above the attribute. Unsupported test-header lines are
reported on the file's reference page. QLT is draft syntax.

To include proof declarations or full QLI and QLT source pages, select them
explicitly.

```sh
qlidoc src --proofs=proofs --include-source --output-format=both --output=api
qlirgo doc --include-proofs --include-source --output-format=html
```

The standalone `--proofs` path selects a separate directory. The managed
`--include-proofs` flag selects the qrate's top-level `proofs/` directory.
Lean extraction supports unindented, single-line `theorem`, `lemma`, and
`def` headers with a written `:=`, including named namespaces and sections
with modifiers such as `noncomputable`.
It indexes qualified names and signatures. Lean comments, proof bodies and
source listings are excluded. `--include-source` adds complete QLI and QLT
listings, including private text, independently of declaration visibility.
Source-root QLT listings use `test-source/`; declared test-root listings use
`qrate-test-source/`.
The additional options apply only to HTML. QLT tests and Lean proofs do not
run during documentation generation.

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
HTML results additionally record `documentation_input_id`, `include_source`,
and `include_proofs`. This identity binds the documentation settings and the
exact captured QLI, QLT from each root, and selected Lean inputs. Parse
failures retain the input and tool identity. A successful publication
or reuse sets `artifact_path`. Exit codes are 0 for success, 1 for execution
errors and 2 for usage errors.

Rust development uses the independent `rust/qlidoc/` Cargo workspace with its
own manifest, lockfile and Rust toolchain declaration. Transfer that directory
together with this qrate and the neutral `tool-support/` sources; see [independent development](../../../docs/qrate-development.md)
for extraction, dependency capture and verification without the original checkout.
