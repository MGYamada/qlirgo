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

## Compare with a saved review

Save the complete checked result from the base revision. Keep it outside
the source tree. In CI, use the same executable and checker for both runs.

```sh
qlirgo lint --review --lint-config=lint.json --format=json > ../before.json
qlirgo lint --review --lint-config=lint.json --baseline=../before.json
qlirgo lint --review --lint-config=lint.json --baseline=../before.json --deny-new-warnings --format=json
```

Suppose `sample` already has a warning for `not not b`. Insert two lines
above it and add a second function with the same expression. The summary
in `result.review.comparison` counts one existing and one new warning.
Read `comparison.status` on each finding to locate the new function. The
existing finding records its previous ID even when the byte offsets move.

Each previous occurrence can match at most once. When several identical
expressions could have inherited a warning, review all `ambiguous` entries.
`minimum_new` gives a lower bound on how many new occurrences they and
the identified new findings represent. The final command fails for
either kind of warning. Existing `deny` and `forbid` levels still fail.

Keep the same manifests, dependency selection, toolchain, policy bytes
and `--deny-warnings` setting. This includes the bytes and selected names
of source-root and nested manifests in every qrate. Changes to `.qli`
files alone remain comparable. A configuration change can yield `incompatible_scope`,
`incompatible_toolchain` or `policy_changed`. The review fails and lists
the current findings as `uncompared`. Inspect the change before recording
a new baseline. A missing, malformed or unsupported record reports
`invalid_lint_baseline`. The file limit is 16 MiB.
