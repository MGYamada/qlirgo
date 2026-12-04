# Configure linting

Run `qlirgo lint` to perform ordinary Qleisli checking and report advisory
lints. Select a matching `QLEISLI_KERNEL` first. To inspect the catalog without
selecting a source directory, use `qlinties --list-rules`. Inspect the behavior
of a rule with `qlinties --explain double_negation`.

To try an opt-in lint, add `src/bits.qli` to the
[quickstart qrate](quickstart.md).

<!-- qlirgo-example {"id":"manual-opt-in-lint-source","edition":"2026","expect":"check","files":["bits.qli"]} -->

```qli
fn negate_twice(b: Bit) -> Bit { not not b }
```

Save this policy as `lint.json` at the qrate root.

```json
{
  "version": 1,
  "settings": [
    {"kind": "rule", "id": "double_negation", "level": "warn"}
  ]
}
```

```sh
qlirgo lint --lint-config=lint.json
qlirgo lint --lint-config=lint.json --deny-warnings
```

The first command reports a warning at `src/bits.qli`. The second command
retains the warning severity and exits 1. Use the `deny` level to fail on a
particular rule without enabling `--deny-warnings`.

A policy can set levels for groups and individual rules. For a scoped
exception, name the source-relative module such as `bits.qli`, optionally add
the exact function name, and supply a reason. Run with
`--report-unmatched-scopes` while editing policies. Use
`--deny-unmatched-scopes` in CI to catch stale selectors. Both options
require an explicit policy file. The
[lint specification](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md#lint-settings-and-rules)
defines scope precedence and the policy schema.

## Catalog 11

The catalog includes 54 rules. The 16 additions default to `allow`, so
you can enable them gradually in an existing policy. Settings for the
`complexity` or `idiom` groups also apply to the new rules in those groups.
Use `qlinties --explain static_repeated_addend` to inspect the rule for `n + n`.
Try a policy that enables static binding and Bit algebra diagnostics.

```json
{
  "version": 1,
  "settings": [
    {"kind": "rule", "id": "unused_static_parameter", "level": "warn"},
    {"kind": "rule", "id": "unused_static_local", "level": "warn"},
    {"kind": "rule", "id": "bit_factor_common_operand", "level": "warn"}
  ]
}
```

Use `qlirgo lint --lint-config=lint.json` with the saved policy, or
`qlinties --list-rules --format=json` to inspect the entire catalog.
The additional rules cover Bit simplifications, static branches and folds,
checked natural arithmetic, record projection, and unused static bindings.
