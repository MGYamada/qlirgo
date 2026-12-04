# qlinties qrate

This local qrate contains one short Qleisli management sample, `src/smoke.qli`, and zero QLT test files. The sample exports the unitary `identity` function, which returns its input unchanged. Its Rust engine, CLI, checker adapter and Rust tests also belong to this qrate and are included in its input identity and build snapshot. Developer Cargo configuration remains outside the qrate; qlirgo does not compile the Rust implementation. The engine can diagnose external Qleisli projects. Empty Qleisli-source checks remain supported and are explicitly reported as not run.

qlinties is part of the standard Rust bundle alongside qlifmt and qlidoc. Snapshot, diagnostic, identity and syntax utilities come from the neutral Rust modules in `tool-support/`. qlifmt formats Qleisli sources; qlidoc generates Markdown from syntax and doc comments. QLT execution remains unavailable. Qlirgo never substitutes Cargo tests or Rustdoc for Qleisli tools. Build records, lint results, formatting, and generated documentation are metadata, not mathematical evidence.

`qlinties --list-rules --format=json` returns rule catalog version 10. The
catalog is available outside a qrate and without a native checker. The default
warnings are `unused_import`, `redundant_repeat_one`, and `double_inverse`.
Use an explicit `--lint-config` to enable other rules, including
`nested_bit_repetition` for repeated operands in nested Bit operations,
`static_nat_zero_comparison` for static comparisons with a fixed result, and
`unchanged_static_fold_carry` for a static fold whose body returns its carry.
Lint diagnostics join to catalog entries by diagnostic ID. See
[lint settings and rules](../../../docs/specification.md#lint-settings-and-rules).

Run `qlinties --explain redundant_repeat_one` to see what triggers the rule, why it is advisory, and how to address the warning. Add `--format=json` for the same explanation and the tool identity. Explanations work outside a qrate and without a native checker.

Rust development uses the independent `rust/qlinties/` Cargo workspace with its
own manifest, lockfile and Rust toolchain declaration. Transfer that directory
together with this qrate and the neutral `tool-support/` sources; see [independent development](../../../docs/qrate-development.md)
for extraction, dependency capture and verification without the original checkout.
