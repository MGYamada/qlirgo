# Generate and test documentation

Build a searchable reference for `bit-lab` and give its readers an example
they can run. Reference generation uses syntax and written comments.
Running an example requires the native checker and compares a simulation
against a stated expectation.

## Generate a qrate reference

Add these comments above `identity` in `src/lib.qli`.

```qli
//! Utilities for working with a single qubit.

/// Returns the same quantum owner to the caller.
pub unitary fn identity(q: Q<Bit>) -> Q<Bit> {
    q
}
```

Use `//!` for the module and `///` for each public API item. Add
`src/types.qli` and `src/api.qli` to see how type declarations and
reexports appear in the reference.

<!-- qlirgo-example {"id":"manual-public-type-reexports","edition":"2026","expect":"check","files":["types.qli","api.qli"]} -->

```qli
/// The two possible results of a Bit measurement.
pub enum Outcome {
    Zero,
    One,
}

/// One recorded measurement.
pub struct Reading {
    pub bit: Bit,
}
```

```qli
pub use types::{Outcome, Reading};
```

```sh
qlirgo check
qlirgo build
qlirgo doc --output-format=both
```

Open `index.html` in the directory reported by `doc`. Beta uses the
qrate name as the title. The page links to the modules, the searchable
declaration index and the guides under `[docs].root`. Open `index.md`
for the Markdown reference.

In **Search**, try `identity` or `lib::identity`. Exact short-name and
qualified-path matches rank first. Try `identiy` to see typo tolerance,
or `api::Reading` to find the reexport and open its original declaration.
Filters depend on the declarations in the reference. Beta offers only
languages represented in the index. You can also inspect
`module-index.json` from the build to see the `enum`, `struct` and
`reexport` kinds.

To add private declarations, use `--document-private-items`. For an HTML
reference with complete source listings, including private bodies,
use `--include-source`. Use `--include-proofs` if you have a separate
`proofs/` directory and want to index its written Lean declarations.
These options render material for inspection. QLT draft pages and Lean
headers are indexes of written sources.

## Write equations in an API comment

In builds with KaTeX support, you can put an equation next to the operation
it describes. Keep the definition of `identity` and replace its `///` comment
in `src/lib.qli` with these lines.

```qli
/// The identity preserves every input state $\ket{\psi}$.
///
/// $$
/// I\ket{\psi} = \ket{\psi}.
/// $$
```

Run `qlirgo doc --output-format=both` again. Open `modules/lib.html`
and find the equation under `identity`. Open `modules/lib.md` to see the same
TeX in the Markdown output.

Use `$...$` within a sentence and `$$...$$` for a separate equation.
Put `$$` on its own lines for a multiline derivation. Lines starting with
`+`, `-` or `=` then stay inside the formula. A fenced block labelled
`math` also displays an equation. The same
notation works in `//!` module comments and Markdown guides. Use a
code span to show literal syntax or `\$` to print a dollar sign.

| Write | Meaning |
| --- | --- |
| `\ket{x}` and `\bra{x}` | State and its dual |
| `\braket{x}{y}` | Inner product |
| `\proj{x}` | Projector for a normalized state |
| `\adj{U}` | Adjoint |
| `\Tr(\rho)` | Trace |

The HTML site carries KaTeX and its fonts in the local assets. Keep
the `assets` directory with the pages when copying them. With JavaScript
disabled you can read the TeX directly. If one equation cannot be
rendered, the page shows its source with a dotted underline. This also
applies to custom macro definitions, external links and equations beyond
the size or rendering budget. The search page displays complete formulas
in item summaries and matches their TeX spelling. Rendering
does not check the mathematical claim.

## Publish project documentation

With a v0.3.5 bundle, start in the qrate directory. Generate HTML and save
the JSON report alongside the generated tree.

```sh
qlirgo doc --output-format=html --format=json > doc-report.json
site=$(jq -er '.result.artifact_path' doc-report.json)
qlidoc deploy "$site" --target=github-pages --report=doc-report.json --output=target/pages
```

`qlidoc deploy` prepares the Pages artifact on disk. It checks the complete
set of generated file paths and SHA-256 values in the report. Store the report
outside the site. If the bytes changed, generate a fresh site and report. Use
an empty output location or reuse an identical prepared artifact. Review any
source listings or private declarations you enabled before sharing the site.

The Pages upload needs read access to files and search access to directories
in the prepared artifact. Publish it with a umask such as `022` so the files
and directories are accessible to the upload process.

In **Settings → Pages → Build and deployment**, select **GitHub Actions**.
Save the following as `.github/workflows/project-docs.yml` in the project
repository. Run **Publish project docs** on the default branch when you want
to update the site. The `github-pages` environment reports the public URL,
usually `https://OWNER.github.io/REPOSITORY/`.

```yaml
name: Publish project docs
on: workflow_dispatch
permissions:
  contents: read
concurrency:
  group: project-pages
  cancel-in-progress: false

jobs:
  prepare:
    if: github.ref_name == github.event.repository.default_branch
    runs-on: ubuntu-24.04
    outputs:
      index_sha256: ${{ steps.build.outputs.index_sha256 }}
    steps:
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683
        with:
          persist-credentials: false
      - name: Install the pinned bundle
        run: |
          rustup toolchain install 1.99.1 --profile minimal
          cargo +1.99.1 install qlirgo --version '=0.3.5' --locked --bins --root "$RUNNER_TEMP/qlirgo"
          printf '%s\n' "$RUNNER_TEMP/qlirgo/bin" >> "$GITHUB_PATH"
      - name: Prepare the Pages artifact
        id: build
        run: |
          report="$RUNNER_TEMP/doc-report.json"
          qlirgo doc --output-format=html --format=json > "$report" || { cat "$report" >&2; exit 1; }
          site=$(jq -er '.result.artifact_path' "$report")
          qlidoc deploy "$site" --target=github-pages --report="$report" --output="$RUNNER_TEMP/pages"
          printf 'index_sha256=%s\n' "$(sha256sum "$RUNNER_TEMP/pages/index.html" | cut -d ' ' -f 1)" >> "$GITHUB_OUTPUT"
      - uses: actions/upload-pages-artifact@7b1f4a764d45c48632c6b24a0339c27f5614fb0b # v4
        with:
          path: ${{ runner.temp }}/pages

  deploy:
    needs: prepare
    runs-on: ubuntu-24.04
    permissions:
      pages: write
      id-token: write
    environment:
      name: github-pages
      url: ${{ steps.deployment.outputs.page_url }}
    steps:
      - uses: actions/deploy-pages@d6db90164ac5ed86f2b6aed7e0febac5b3c0c03e # v4
        id: deployment
      - name: Verify the public index
        env:
          PAGE_URL: ${{ steps.deployment.outputs.page_url }}
          INDEX_SHA256: ${{ needs.prepare.outputs.index_sha256 }}
        run: |
          curl --proto '=https' --tlsv1.2 -fsSL --retry 4 "${PAGE_URL%/}/" -o "$RUNNER_TEMP/index.html"
          printf '%s  %s\n' "$INDEX_SHA256" "$RUNNER_TEMP/index.html" | sha256sum --check
```

If the deployment job fails before providing a URL, check the repository's
Pages source and the environment's deployment permissions. The upload and
deployment actions surface provider errors in the job log.

## Run examples in Markdown

Save the following as `docs/coin.md`, including the blockquote markers.
An annotation and its code fence can sit in a Markdown quote or list.

````markdown
# A coin in Qleisli

## 1. Measure once

> Prepare zero, apply a Hadamard gate, then measure.
>
> <!-- qlirgo-example {"id":"coin","edition":"2026","expect":"run","files":["coin.qli"],"entry":"coin::flip","probabilities":{"0":0.5,"1":0.5}} -->
>
> ```qli
> pub observe fn flip() -> Bit {
>     measure_z(h(init0()))
> }
> ```
````

```sh
qlirgo doc --test docs/coin.md
qlirgo doc --test
```

The first command runs only the selected Markdown document, using its
example files and bundled std. The second runs runnable examples from
the qrate's documentation root and makes its local modules available.
If you adapt the example to call `lib::identity`, use the managed form.
The `entry` must name a public function in an example file, with no
arguments or static parameters and a closed classical return value.

Named-entry preparation allows a depth of 16 and up to 1,024 calls.
Enclosing expressions and library calls count too. Branches on measurements
can consume depth quickly. If you see `doc_test_limit`, look at the calls
listed for the entry and simplify nested feedback.

Why does the annotation list two outcomes? The Hadamard gate prepares
an equal superposition. Squaring the magnitude of each amplitude gives
the probabilities that `doc --test` compares.

\\[
\begin{aligned}
  H\ket{0} &= \frac{\ket{0}+\ket{1}}{\sqrt{2}}, \\
  P(0) = P(1) &= \left|\frac{1}{\sqrt{2}}\right|^2 = \frac{1}{2}.
\end{aligned}
\\]

For a deterministic example, use `"bits":"0"` in place of
`probabilities`. Try that change without changing `flip` and rerun
`qlirgo doc --test docs/coin.md`. The command exits 1 and shows the
mismatch. Restore the probability distribution before moving on. Use
`--format=json` to inspect the observed distribution and the separate
verification, execution and comparison statuses.

Small unexpected probabilities still need an exact zero check. For up to
six axes, a discarded bit can be treated like an ignored Z measurement.
Both `discard(b)` and `let _ = measure_z(b)` count that axis. A reset or
classical branch can leave the check unavailable. In that case a small
unexpected probability gives `doc_test_uncertain`.

## Link to a guide section

Save `docs/start-here.md` with this link, regenerate the HTML reference
and follow the link from its Guides section.

```markdown
# Start here

[Measure a coin](coin.md#1-measure-once)
```

```sh
qlirgo doc --output-format=html
```

The link opens the rendered coin guide at **1. Measure once**. Since
alpha, guide headings use GitHub-style fragments. Punctuation such as the
period is removed and repeated headings receive numeric suffixes. When
upgrading from 0.2.9, test published deep links after generating a fresh
reference. Beta reserves an old fragment for its original heading when
an old and a new ID would otherwise point to different headings.

In builds after 0.3.0-beta you can link from a guide to a public declaration
or from a module comment back to a guide. Write the destinations as Markdown
paths relative to the generated page's directory.

```markdown
[Identity operation](../modules/lib.md#decl-identity)
```

```qli
//! [Measure a coin](../guides/coin.md#1-measure-once)
```

In HTML and dual output, both links target the corresponding HTML page.
Within a Markdown guide, use the fragment you would use on GitHub for a
repeated heading. The renderer maps it to the assigned anchor and still
honors bookmarks to the previously generated HTML.

## Browse the standard library or render one guide

```sh
qlidoc --stdlib --output-format=both --output=stdlib-api
qlidoc docs/coin.md --output=coin-guide
```

Open `stdlib-api/index.html` for the library linked into the bundle or
`coin-guide/index.html` for the rendered standalone guide. Search in the
API reference also works when you open the generated HTML from disk.
