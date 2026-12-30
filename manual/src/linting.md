# Configure linting

For a qrate without dependencies, `qlirgo lint` checks the source with
Qleisli before reporting advisories. Use the same native checker as
`qlirgo check`. The lint catalog and explanations also work outside a project.

In 0.3.5, a root with local dependencies gets
[syntax-only linting](commands.md#local-dependencies). The same policy and
warning controls apply. Rules that need resolved imports or checked gate
identities are skipped. In `qlilint --list-rules` these rules carry
`[requires check]` (`requires_check` in JSON). Syntax-only output lists
configured rules it skipped, including scoped requests. In JSON see
`result.skipped_rules`. Use `qlirgo lint --review` to evaluate those rules
on the checked graph. Use `qlirgo check --trial` separately for the graph.
For a checked review that follows imports across qrates, see
[Review a checked graph](lint-review.md).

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
qlilint --explain nested_bit_repetition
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
qlilint --list-rules
qlilint --explain static_nat_zero_comparison
qlilint --explain unchanged_static_fold_carry
```

These three 0.3.0-alpha additions default to `allow`. Put the desired IDs
in `lint.json` as in the first example.

| Rule | What to look for |
| --- | --- |
| `nested_bit_repetition` | A local Bit repeated in nested `and` or `xor` expressions. |
| `static_nat_zero_comparison` | An `if static` whose condition is fixed by a natural's lower bound, such as `n >= 0`. |
| `unchanged_static_fold_carry` | A positive literal-range static fold that yields its single carry unchanged. |

Beta also recognizes directly applied double inverses and adds 16 opt-in
rules. For example, try `qlilint --explain bit_factor_common_operand`
for Bit expressions or `qlilint --explain unused_static_parameter` for
static bindings. The
[beta rule inventory](https://github.com/MGYamada/qlirgo/blob/v0.3.0-beta/docs/specification.md#catalog-11-additions)
lists the additions. If a policy enables the `complexity` or `idiom`
group, check the catalog of the installed release before using that policy
across versions. Use `qlilint --list-rules --format=json` to read the
installed catalog in a script.

## Try the expanded catalog

The 0.3.0 release added 22 opt-in rules to catalog 12. The current catalog
contains 118 rules. Run `qlilint --list-rules
--format=json` to inspect the installed catalog. Try this Bit expression in
`src/masks.qli`.

<!-- qlirgo-example {"id":"manual-catalog-twelve-xor","edition":"2026","expect":"check","files":["masks.qli"]} -->

```qli
fn parity(a: Bit, b: Bit, c: Bit) -> Bit {
    (a xor b) xor (c xor a)
}
```

Enable the rule by adding this item to the policy's `settings` array.

```json
{"kind": "rule", "id": "bit_xor_shared_operand", "level": "warn"}
```

```sh
qlirgo lint --lint-config=lint.json
qlilint --explain bit_xor_shared_operand
```

The warning points to the outer xor. The two occurrences of `a` cancel
and the result is `b xor c`. For other starting points, try
`static_factor_common_nat` for static arithmetic, `unused_classical_local`
for bindings, or `split_join_round_trip` for quantum ownership structure.
Enable `bit_conditional_select` to find guarded Bit choices that can be
written as `if` expressions. Enable `repeated_standard_involution` to find
runs of the same standard X or Z gate on one owner. A run produces one
finding with the number of calls and the resulting operation.
The [full list](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md#catalog-12-additions)
describes each rule's scope and which arithmetic checks or effects a
rewrite needs to preserve.

## Check the readout basis

This function applies T just before a Z measurement. The relative phase
changes, but the probabilities in this basis stay the same.

<!-- qlirgo-example {"id":"manual-phase-before-readout","edition":"2026","expect":"check","files":["readout.qli"]} -->

```qli
observe fn read(q: Q<Bit>) -> Bit {
    measure_z(t(q))
}
```

Save the following policy as `readout.json`.

```json
{
  "version": 1,
  "settings": [
    {"kind": "rule", "id": "phase_before_z_measurement", "level": "warn"}
  ]
}
```

Run `qlirgo lint --lint-config readout.json` in the qrate. If you intended
to measure Z directly, review whether the T gate is needed. If you intended
to observe interference, review the choice of basis. For example,
`measure_z(h(t(q)))` changes basis before readout and falls outside this rule.
The linter leaves that choice to you.

## Review a sequence of gates

In this example, the three Hadamards reduce to a single Hadamard. The two
T gates around X contribute a scalar phase that matters if the operation
is later controlled.

<!-- qlirgo-example {"id":"manual-gate-context","edition":"2026","expect":"check","files":["sequence.qli"]} -->

```qli
unitary fn sequence(q: Q<Bit>) -> Q<Bit> {
    t(x(t(h(h(h(q))))))
}
```

Save these settings as `gates.json`.

```json
{
  "version": 1,
  "settings": [
    {"kind": "rule", "id": "repeated_hadamard", "level": "warn"},
    {"kind": "rule", "id": "phase_sandwich", "level": "warn"}
  ]
}
```

```sh
qlirgo lint --lint-config=gates.json
qlilint --explain phase_sandwich
```

Expect one finding for the whole Hadamard run and one for the surrounding
phase gates. The expression is equivalent to `global_phase_eighth(x(h(q)))`.
Dropping the scalar changes the operation. Review the result in its circuit
before editing the source.

The [gate policy](https://github.com/MGYamada/qlirgo/blob/main/docs/qlilint-gate-context.json)
also checks mixed phase gates, conjugation by X, fresh plus states,
readout flips and gates immediately before discard. All six are opt-in.

## Check which basis you measure

Read the gates from the input outwards. In `measure_z(h(x(q)))`,
Hadamard changes the measurement basis to X. The initial X leaves the
readout unchanged. In `measure_z(h(z(q)))` the initial Z flips the label.
If that flip is intentional, `not measure_z(h(q))` makes it explicit.
Both versions measure the input once.

Save the [readout and masks policy](https://github.com/MGYamada/qlirgo/blob/main/docs/qlilint-readout-and-masks.json)
as `masks.json` and run these commands in the qrate.

```sh
qlirgo lint --lint-config=masks.json
qlilint --explain phase_on_fresh_one
qlilint --explain bit_conflicting_products
```

The policy also points out the scalar in `t(x(init0()))`. Keep that
phase when reviewing a coherent operation. For classical Bits it catches
contradictory masks such as `(a and b) and (not a and c)`, repeated
pairs, and parity expressions such as `a xor (b xor not a)` that reduce
to `not b`. Only these classical patterns run in syntax-only mode.

## Check what survives a reset

In this example the measurement always returns zero. The reset discards
the original wire before preparing a new one. The second function also
returns zero because the only input that satisfies `a and b` has even
parity.

<!-- qlirgo-example {"id":"manual-reset-and-parity","edition":"2026","expect":"check","files":["checks.qli"]} -->

```qli
observe fn read(q: Q<Bit>) -> Bit {
    measure_z(std::state::reset(q))
}

fn masked(a: Bit, b: Bit) -> Bit {
    (a and b) and (a xor b)
}
```

Save the [reset and parity policy](https://github.com/MGYamada/qlirgo/blob/main/docs/qlilint-reset-and-parity.json)
as `checks.json` in the qrate. Run a checked review to see both findings.

```sh
qlirgo lint --review --lint-config=checks.json
qlilint --explain measure_after_reset
qlilint --explain bit_masked_parity
```

If you meant to read the incoming state, measure it directly. If you
meant to return a fixed zero, `discard(q); 0` still consumes the input.
In syntax-only mode the mask can be checked immediately. The reset
rule waits for confirmation that the call resolves to `std::state::reset`.
