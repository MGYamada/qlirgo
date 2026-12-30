# Review a checked graph

This workflow is available from 0.3.5. From a
managed qrate, use the same native checker as `qlirgo check --trial`.
Keep the lint policy from [Configure linting](linting.md), or omit
`--lint-config` for the catalog defaults.

```sh
qlirgo lint --review --lint-config=lint.json
qlirgo lint --review --lint-config=lint.json --format=json > review.json
qlirgo lint --review --lint-config=lint.json --deny-warnings --format=json
```

Review checks the root and all local dependencies, including each shared
dependency once. It ignores existing locks. Only an explicit `--apply`
request can replace a source. A compiler error stops the review. Check `result.qleisli_check`
before interpreting the findings. A successful check can still have
denied lints. The third invocation also exits with status 1 for warnings.

Use `qlirgo lint --review --root-only --deny-warnings` to gate just the
root. The checker still verifies dependencies. The report shows the number
of dependency findings left out in `result.review.omitted_dependency_findings`.
Use the same scope for baseline comparisons, previews and applications.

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

Each previous occurrence can match at most once. Layout changes preserve
a match when the declaration's tokens and the occurrence's position in that
sequence stay the same. Moving an expression into the opposite branch can
make a single candidate ambiguous. When several identical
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

## Preview a repair

For example, enable `double_negation` at `warn` in `lint.json`. The
expression `not not b` in `fn sample(b: Bit) -> Bit { not not b }` can be
replaced by `b`. The preview shows each proposed replacement alongside
its finding. Store it outside the qrate's declared input directories.

```sh
qlirgo lint --review --preview --lint-config=lint.json
qlirgo lint --review --preview --lint-config=lint.json --format=json > ../repairs.json
```

Inspect `result.review.repair_plan.proposals` in the saved file. A
`machine_applicable` entry contains the original spelling and an edit
with a path, digest of the entire file, byte range and replacement. A
`review_only` entry explains why a human decision is needed.

The other supported case removes a single unused private import. The
edit leaves any surrounding whitespace intact. A module doc line (`//!`)
or a header separated by a blank line stays in place. A comment directly
above or on the import requires review. Grouped imports, comments
inside a proposed replacement, public reexports, conflicting advice,
quantum operations and dependency files stay under manual review.

## Apply a selected finding

Copy the full `sha256:` finding ID from the preview. Read it into the
shell variable `finding_id` and request that one edit.

```sh
read -r finding_id
qlirgo lint --review --lint-config=lint.json --apply=../repairs.json --finding="$finding_id"
```

For several edits, repeat `--finding` with distinct IDs in one file.
All ranges use the original offsets. If the input, policy, tools or
preview changed, generate a fresh preview. A stale or overlapping batch
cannot be partially applied. A failed check or a new lint in the trial
also stops installation. An edit may resolve another finding on the
same code. Unchanged denials can remain while you work through multiple
files. In that case the command exits 1 and `result.repair.status` is
`applied`. Preview again before selecting the next file.

Review the file in version control. The JSON result includes
`result.repair` and the fresh checker and lint results. On Unix,
replacement requires a writable ordinary file owned by the effective
user, one hard link, an exclusive source directory lock and atomic
rename from the qrate root. The owning group and ordinary permission bits
are preserved. If restoring the group fails, the original stays in place.
Replacement creates a new file with the directory's ACL inheritance.
File-specific extended attributes and ACLs are discarded. An explicit
`lint_postcheck` error means the file was already replaced when final
verification failed.

## Compare the review workflow

The [pinned Clippy comparison](https://github.com/MGYamada/qlirgo/blob/main/docs/qlilint-clippy-compatibility.md#review-workflows-in-035)
records the commands, exit codes and manual lookups for the same classical
return pattern. Try the explanation, diagnose an allowance and review a
second occurrence. An attempted allowance under `forbid` fails on both
sides. The comparison uses test inputs and can run offline once the two
toolchains and checker are available.
