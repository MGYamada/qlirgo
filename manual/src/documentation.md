# Generate and test documentation

## Generate a qrate reference

Use `///` comments to document public declarations and `//!` for module
documentation. Place Markdown guides in the `[docs].root` directory to
include them in the HTML reference.

```sh
qlirgo doc --output-format=both
```

Open the reported directory's `index.html`. It links to module pages,
guides, and the searchable declaration index. Markdown output includes
`index.md`. Use `--document-private-items` to include private declarations.
In HTML or dual output, use `--include-source` to add complete source
listings or `--include-proofs` to index written Lean declaration headers
from the separate `proofs/` directory. Check your source before publishing
syntax-only documentation.

Use the same standalone tool to browse the linked standard library.

```sh
qlidoc --stdlib --output-format=both --output=stdlib-api
```

Open `stdlib-api/index.html`. For a standalone Markdown guide, run
`qlidoc README.md` and open the HTML path reported by the command.

## Run examples in Markdown

To execute an example, place a one-line `qlirgo-example` annotation and a
fenced QLI block in a Markdown guide. For example, save this as
`docs/Examples.md` in the quickstart qrate.

````markdown
<!-- qlirgo-example {"id":"measure-zero","edition":"2026","expect":"run","files":["example.qli"],"entry":"example::emit_bit","bits":"0"} -->
```qli
pub observe fn emit_bit() -> Bit { measure_z(init0()) }
```
````

With the native checker selected, run either of these commands.

```sh
qlirgo doc --test
qlirgo doc --test docs/Examples.md
```

The managed form supplies the qrate's captured local modules to the example.
The single-file form uses the modules declared in that document and bundled
std. The named entry must be a public function in one of the example files,
take no parameters, and return a closed classical result. Use `bits` to
expect a deterministic outcome or `probabilities` to give an expected
distribution. A mismatch fails the command. Add `--format=json` to inspect the
observed outcome and the verification, execution, and comparison statuses.
