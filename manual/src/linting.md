# Configure linting

`qlirgo lint` checks the qrate with Qleisli, then reports advisories.
Use the same native checker as `qlirgo check`. The lint catalog and
explanations also work on their own, without a project.

## Enable one advisory

In `bit-lab`, add `src/bits.qli` with this function. Predict what happens
when the same Bit appears twice in an xor.

<!-- qlirgo-example {"id":"manual-opt-in-lint-source","edition":"2026","expect":"check","files":["bits.qli"]} -->

```qli
fn repeated(a: Bit, b: Bit) -> Bit {
    a xor (b xor a)
}
```

```sh
qlinties --explain nested_bit_repetition
qlirgo lint
```

The explanation describes the correction. Builds after 0.3.0-beta also
show a source example. The rule stays quiet at its default level,
`allow`. Save this policy as `lint.json` at the qrate root.

```json
{
  "version": 1,
  "settings": [
    {"kind": "rule", "id": "nested_bit_repetition", "level": "warn"}
  ]
}
```

```sh
qlirgo lint --lint-config=lint.json
qlirgo lint --lint-config=lint.json --deny-warnings
```

Both commands point to the expression in `src/bits.qli`. The first
succeeds with a warning. Builds after 0.3.0-beta include the warning count
in the summary. The second keeps the warning severity and exits 1. Beta
also explains which policy caused the failure in human output. To fail on a
single rule without promoting every warning, set that rule's level to `deny`.

## Keep a deliberate example

If you want to keep `repeated` as a teaching example, replace `lint.json`
with this policy. The module selector is relative to the source root,
so use `bits.qli` here.

```json
{
  "version": 1,
  "settings": [
    {"kind": "rule", "id": "nested_bit_repetition", "level": "warn"}
  ],
  "scopes": [
    {
      "module": "bits.qli",
      "function": "repeated",
      "reason": "Keep the repeated operand for this example.",
      "settings": [
        {"kind": "rule", "id": "nested_bit_repetition", "level": "allow"}
      ]
    }
  ]
}
```

```sh
qlirgo lint --lint-config=lint.json --deny-unmatched-scopes
```

The matching scope quiets that finding. Renaming the function without
updating the policy makes the strict command fail. Use
`--report-unmatched-scopes` to inspect stale selectors while editing.
A rule setting takes precedence over a group setting in the same scope.
See the [lint policy reference](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md#lint-settings-and-rules)
for groups, `forbid`, and scope precedence.

<a id="catalog-11"></a>

## Explore the 0.3.0 catalog

```sh
qlinties --list-rules
qlinties --explain static_nat_zero_comparison
qlinties --explain unchanged_static_fold_carry
```

These three 0.3.0-alpha additions default to `allow`. Put the desired IDs
in `lint.json` as in the first example.

| Rule | What to look for |
| --- | --- |
| `nested_bit_repetition` | A local Bit repeated in nested `and` or `xor` expressions. |
| `static_nat_zero_comparison` | An `if static` whose condition is fixed by a natural's lower bound, such as `n >= 0`. |
| `unchanged_static_fold_carry` | A positive literal-range static fold that yields its single carry unchanged. |

Beta also recognizes directly applied double inverses and adds 16 opt-in
rules. For example, try `qlinties --explain bit_factor_common_operand`
for Bit expressions or `qlinties --explain unused_static_parameter` for
static bindings. The
[beta rule inventory](https://github.com/MGYamada/qlirgo/blob/v0.3.0-beta/docs/specification.md#catalog-11-additions)
lists the additions. If a policy enables the `complexity` or `idiom`
group, check the catalog of the installed release before using that policy
across versions. Use `qlinties --list-rules --format=json` to read the
installed catalog in a script.
