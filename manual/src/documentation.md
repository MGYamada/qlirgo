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

For a deterministic example, use `"bits":"0"` in place of
`probabilities`. Try that change without changing `flip` and rerun
`qlirgo doc --test docs/coin.md`. The command exits 1 and shows the
mismatch. Restore the probability distribution before moving on. Use
`--format=json` to inspect the observed distribution and the separate
verification, execution and comparison statuses.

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
