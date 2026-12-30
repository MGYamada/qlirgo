# qlilint qrate

This local qrate contains one short Qleisli management sample, `src/smoke.qli`, and zero QLT test files. The sample exports the unitary `identity` function, which returns its input unchanged. Its Rust engine, CLI, checker adapter and Rust tests also belong to this qrate and are included in its input identity and build snapshot. Developer Cargo configuration remains outside the qrate; qlirgo does not compile the Rust implementation. The engine can diagnose external Qleisli projects. Empty Qleisli-source checks remain supported and are explicitly reported as not run.

qlilint is part of the standard Rust bundle alongside qlifmt and qlidoc. Snapshot, diagnostic, identity and syntax utilities come from the neutral Rust modules in `tool-support/`. qlifmt formats Qleisli sources; qlidoc generates Markdown from syntax and doc comments. QLT execution remains unavailable. Qlirgo never substitutes Cargo tests or Rustdoc for Qleisli tools. Build records, lint results, formatting, and generated documentation are metadata, not mathematical evidence.

When the captured root manifest declares local dependencies, `qlilint src`
parses external paths and applies local syntax rules. Use `--syntax-only`
to select that mode explicitly. The Qleisli step reports
`not_run/syntax_only` on nonempty inputs. Use `qlirgo check --trial` for
full graph checking. Ordinary lint still requires the native checker.

`qlilint --list-rules --format=json` returns rule catalog version 14.
Each rule has a `requires_check` flag. Syntax-only results list the enabled
check-only settings in `skipped_rules`. Use `qlirgo lint --review` to
evaluate these rules on a checked graph. The
catalog is available outside a qrate and without a native checker. The default
warnings are `unused_import`, `redundant_repeat_one`, and `double_inverse`.
Use an explicit `--lint-config` to enable other rules, including
`bit_xor_shared_operand` for two xor pairs with a shared Bit,
`static_factor_common_nat` for checked natural arithmetic, and
`split_join_round_trip` for a structural quantum ownership round trip.
`bit_conditional_select` finds a Bit choice expressed with guarded
conjunctions. `repeated_standard_involution` and `repeated_hadamard`
report each maximal run of identical X, Z or H gates once, with its
count and result. The [gate policy](../../../docs/qlilint-gate-context.json)
enables six more checks for mixed phases, scalar factors, fresh plus
states, flipped readout and gates just before discard.
Use `inverse_standard_phases` for adjacent S/Sdg and T/Tdg calls,
`hadamard_conjugation` for H-X-H and H-Z-H, and
`phase_before_z_measurement` to review a diagonal gate at readout.
The Bit rules `bit_equality_products` and `bit_inequality_products` recognize
complementary truth-table rows in an xor of conjunctions.
The [readout and masks policy](../../../docs/qlilint-readout-and-masks.json)
checks X-basis readout, the scalar phase of a fresh one, contradictory
or repeated masks, and complementary terms in a three-Bit xor.
Only the three Bit rules in this policy run in syntax-only mode.

The [reset and parity policy](../../../docs/qlilint-reset-and-parity.json)
adds four syntax rules for products and parity and eight checked rules
for resets, readout and exact gate identities. For example, run
`qlilint --explain measure_after_reset` to see why the measurement
always returns zero and how to preserve the discard of the input.

Lint diagnostics join to catalog entries by diagnostic ID. See
[lint settings and rules](../../../docs/specification.md#lint-settings-and-rules).

Run `qlilint --explain redundant_repeat_one` to see what triggers the rule, why it is advisory, and how to address the warning. Add `--format=json` for the same explanation and the tool identity. Explanations work outside a qrate and without a native checker.

Rust development uses the independent `rust/qlilint/` Cargo workspace with its
own manifest, lockfile and Rust toolchain declaration. Transfer that directory
together with this qrate and the neutral `tool-support/` sources; see [independent development](../../../docs/qrate-development.md)
for extraction, dependency capture and verification without the original checkout.
