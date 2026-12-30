# qlidoc

qlidoc generates Markdown and HTML from Qleisli source syntax. It is
one of the three standard qlirgo qrates, alongside qlilint and qlifmt. Its Rust
engine, CLI and Rust tests are qrate inputs. Cargo configuration lives in the
independent Rust workspace.

```text
qlidoc <file.qli|file.md|source-root|--stdlib> [--output=PATH] [--output-format=markdown|html|both] [--document-private-items] [--include-source] [--proofs=PATH] [--format=json]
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

For release verification, `qlidoc --example-lines FILE.md --format=json`
lists one-based annotation lines using the documentation example parser.
It reads one Markdown file without generating a site or running examples.

Render a standalone Markdown file as HTML with `qlidoc README.md`. Open the
generated index or `guides/README.html` in the output directory. Managed
`qlirgo doc --output-format=html` also renders Markdown under the qrate's
`[docs].root`, including when the source root is empty. The HTML index links
to the guides and API modules.

For equations in `//!` and `///` comments or Markdown guides, use
`$...$`, `$$...$$` or a `math` fence. For example, `$H\ket{0}=\ket{+}$`
uses the built-in ket notation. The other macros are `\bra{x}`,
`\braket{x}{y}`, `\proj{x}`, `\adj{U}` and `\Tr`. Code spans and
ordinary fences preserve literal dollars. HTML typesets math in the
browser with bundled KaTeX and fonts, with the TeX readable without
JavaScript. Markdown output preserves the written notation.

Use `qlidoc deploy SITE --target=github-pages --report=PATH --output=PATH`
with the saved JSON report from HTML-only generation to validate and prepare
a Pages artifact. See the
[project deployment workflow](../../../manual/src/documentation.md#publish-project-documentation).

Use `qlirgo doc --test README.md` for explicit executable examples from a
single file or `qlirgo doc --test` for a qrate's documentation. See the
[executable example format](../../../docs/specification.md#executable-markdown-examples).
These commands compare actual simulator outcomes with the declared result.

Generate both formats for the Qleisli 0.3.2 standard library embedded in the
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
or press `/` to find a declaration by name, qualified path, kind, signature,
or brief description. Put a phrase in double quotes or filter by language.
Unquoted names and paths of four or more characters tolerate one spelling
edit, including an adjacent transposition. A reexport with a unique documented
target opens its original declaration. The complete All items list works
without JavaScript.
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

Documentation generation performs syntax extraction. The stdlib pages can
also display checks and runs recorded separately by the developer verifier.
The HTML renderer treats handwritten Markdown as a separate input role.

## Standard library verification records

Open **Stdlib verification records** from the stdlib index or follow the entry
from `std::gate::id`, `std::gate::cnot`, or `std::transform::qft2`.
The identity and Bell-pair examples show ordinary check results separately from
exact simulator-output comparisons. The Fourier theorem entry shows the Lean
proposition, parameters, premises, axioms, and replay environment. Its link
to `qft2` is editorial. The Lean replay checks the theorem module with its
pinned imports. The current proof record uses Lean and Mathlib 4.35.0 and
identifies its Qleisli source commit separately from the execution examples.

The [release checklist](../../../docs/releasing.md#replaying-the-stdlib-verification-record)
describes how to regenerate and compare the record. A missing or mismatched
record is shown as such. Rendering these pages starts no checker, simulator,
or Lean process.

## Comparison with Rustdoc

The comparison uses Rustdoc 1.100.1 (`20ddd0171`) from the stable Rust
toolchain. Its search supports item kinds and type-aware signatures,
including argument and return types. qlidoc indexes the written Qleisli
signature, item kind, qualified name, and brief description, with literal
phrases and one-edit matching. Both provide local reference pages, theme
selection, source links, and direct declaration links.
See [Rustdoc search](https://doc.rust-lang.org/rustdoc/read-documentation/search.html).

Rustdoc can compile and run selected Rust code blocks as documentation tests.
qlirgo's explicit documentation test mode checks and runs annotated examples
with declared outcomes. qlidoc also displays independent verification records
for the two bundled examples. Lean replay provides the named
theorem record. QLT draft headers remain reference entries.
See [Rustdoc documentation tests](https://doc.rust-lang.org/rustdoc/write-documentation/documentation-tests.html).

## Result protocol

All handled JSON responses use the independent `qlidoc.result` version 1
envelope. Documentation results contain `source_count`, `source_id`,
`qleisli_check`, `tool`, `document_private_items`, `artifact_path` and a sorted
`files` array of relative paths and raw-byte SHA-256 digests. When explicitly
selected, the format is recorded in `output_format`. The `--stdlib` result
records the embedded library version, edition, and manifest digest under
`bundled_std`. The checker step records `syntax_only` or `no_sources`.
HTML results additionally record `documentation_input_id`, `include_source`,
and `include_proofs`. This identity binds the documentation settings and the
exact captured QLI, QLT from each root, and selected Lean inputs. For
`--stdlib`, the HTML identity also binds the embedded verification plan and
record. Parse
failures retain the input and tool identity. A successful publication
or reuse sets `artifact_path`. Exit codes are 0 for success, 1 for execution
errors and 2 for usage errors.

Rust development uses the independent `rust/qlidoc/` Cargo workspace with its
own manifest, lockfile and Rust toolchain declaration. Transfer that directory
together with this qrate and the neutral `tool-support/` sources; see [independent development](../../../docs/qrate-development.md)
for extraction, dependency capture and verification without the original checkout.
