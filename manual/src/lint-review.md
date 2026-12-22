# Review a checked graph

This workflow is available in development builds after 0.3.4. From a
managed qrate, use the same native checker as `qlirgo check --trial`.
Keep the lint policy from [Configure linting](linting.md), or omit
`--lint-config` for the catalog defaults.

```sh
qlirgo lint --review --lint-config=lint.json
qlirgo lint --review --lint-config=lint.json --format=json > review.json
qlirgo lint --review --lint-config=lint.json --deny-warnings --format=json
```

Review checks the root and all local dependencies, including each shared
dependency once. It ignores existing locks and writes neither locks nor
sources. A compiler error stops the review. Check `result.qleisli_check`
before interpreting the findings. A successful check can still have
denied lints. The third invocation also exits with status 1 for warnings.

## Follow an import

Suppose the root imports `@kit::lib::flip` but calls it by its qualified
name. Enable the rule `absolute_paths` at `warn` to see the call together
with `unused_import`. Locate the call by its qrate, file and byte range.
Follow the import to the package selected by the alias `kit`. If that
package has `pub use @core::lib::flip;`, the next site shows the reexport
and the last site points to the declaration of `flip` in `core`. Check
that this is the intended declaration before using the short name.
Keeping the import and changing the call resolves both findings.

## Understand a quantum advisory

Try the `x_before_x_measurement` rule from
[Configure linting](linting.md). For a checked call using an imported
`x`, the related sites show whether it came from the bundled gate
module. A local function that happens to be named `x` does not establish
that identity. Read the rationale and corrected example offline. Decide
whether the circuit is intentionally demonstrating a basis change
before editing it.

## Diagnose a suppression

A finding shows which rule or group selected its level. A narrower
module or function setting includes its reason. A broader `forbid`
cannot be relaxed. Global policy applies to every reachable qrate.
Root module and function selectors only match files under the root
source directory. To investigate a missing warning, look for its
explicit allowance in `result.review.suppressed`, then check the
catalog default with `qlilint --explain ID`.

For CI, use `result.review.findings` in the same order as `diagnostics`.
The finding ID, half-open UTF-8 byte ranges and next action also appear
in the terminal. Review paths are relative to the owning qrate.
Diagnostic paths are relative to the selected root. For a bundled
declaration, `std://gate.qli` names a source in the linked standard
library. No network lookup is needed.
