# qlilint compatibility with Clippy

The comparison target for qlirgo 0.2.1 through 0.2.3 is Clippy 0.1.100 from Rust 1.100.1, commit `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`. Those releases link Qleisli 0.3.0. Rust 1.100.1 is used by the developer comparison.

The current qlirgo implementation supports Rust 1.85 and pins
`qleisli-tooling` to `=0.3.2`, with its matching native checker and bundled std.

## Lint inventory and status

The [pinned inventory](qlilint-clippy-baseline.json) contains all 832 active Clippy lint IDs, their default levels, the ten groups reported by the driver, 98 configuration keys, and the upstream rename and removal lists. The capture compares the actual driver's `-W help` output with the complete lint registration table in the pinned Rust source. It records source and executable SHA-256 values and the raw help outputs for review. See the [Rust release](https://github.com/rust-lang/rust/releases/tag/1.100.1) and the [pinned Clippy registration table](https://raw.githubusercontent.com/rust-lang/rust/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/src/tools/clippy/clippy_lints/src/declared_lints.rs).

The candidate emits a machine-readable assessment with one row per pinned ID.
Each row carries the Clippy level and groups, status, reason, local rule when
available, and named test evidence. An unassessed entry needs an applicability
review and is outstanding. A partial entry needs coverage of the remaining scope.
An implemented entry has a supported Qleisli counterpart with positive and
negative controls compared at the same explicit lint level. The report also
carries the original Clippy default. All eight rules added to `qlinties` in
0.2.3 remain opt-in in `qlilint`.

| Clippy ID | qlilint status | Qleisli behavior or remaining work |
| --- | --- | --- |
| `absolute_paths` | Partial | Opt-in checks cover runtime, basis, and static natural calls with a matching import and no shadowing at the call site. Other reference positions, calls without imports, and path-length settings remain open. |
| `needless_bool` | Partial | Opposite literal Bit branches are covered by checked controls. Other Rust branch shapes need paired observations. |
| `eq_op` | Partial | Paired controls cover matching name operands to Bit `and` and `xor`. Literal Bits and basis expressions are covered by local controls. Compound operands remain open. |
| `if_same_then_else` | Partial | Paired controls cover simple results in statement-free branches. Branch bodies with statements or compound results remain open. |
| `redundant_locals` | Partial | Paired controls cover an immutable local rebound to itself. Tuple patterns and Rust-specific binding modes are outside the checked scope. |
| `let_underscore_untyped` | Partial | Paired controls cover ignoring a classical literal. Qleisli distinguishes the ignored classical outcome of a measurement from the explicit consumption of its quantum input, and rejects wildcards on owners during ordinary checking. |
| `let_unit_value` | Partial | Paired controls cover a named Unit returned from a classical call and a call that consumes its input. Qleisli identifies the explicit `discard` transition and distinguishes it from binding its classical Unit result. |
| `unit_arg` | Partial | Paired controls cover directly passing Unit from a classical call and from a call that consumes its input. Qleisli identifies the classical argument and the explicit `discard` transition. Other Unit-producing expressions remain open. |
| `self_assignment` | Nonapplicable | Qleisli 0.3.0 retains assignment syntax for an ordinary compiler rejection. |
| `if_not_else` | Implemented | The paired fixture checks a leading Bit negation and a positive-condition control with explicit branches. |
| `let_and_return` | Implemented | The paired fixture checks a final simple binding and a tail that uses the binding in a further expression. |
| `multiple_crate_versions` | Nonapplicable | qlirgo has no qrate dependency version resolver or parallel resolution of qrate versions. |
| `await_holding_lock`, `await_holding_refcell_ref`, `await_holding_invalid_type` | Nonapplicable | Qleisli 0.3.0 has no async suspension or those Rust guard/value types. |

The full report records the other Cargo-group decisions and the checked
Rust-specific unsafe constructs individually. The pinned inventory retains
every remaining ID for later applicability review.

The historical `clippy::double_neg` was renamed to the built-in Rust lint
`double_negations`. The report records this mapping separately from the active
Clippy IDs. The `double_negation` rule covers nested `not` on Bits.

## Feature status

| Clippy capability | Linter behavior recorded for 0.2.3 |
| --- | --- |
| Standalone driver and project invocation | qlilint runs against an explicit source root. `qlirgo lint` selects the owning qrate or a standalone root and passes its frozen inputs to qlilint. Cargo crate, target, feature, and dependency selection remain specific to Rust. |
| Rule catalog, ID lookup, default levels, and groups | `--list-rules` exposes the independently versioned catalog. An explicit lint policy can set the level for any listed rule or group. |
| Per-rule explanation and correction guidance | `--explain ID` gives a local diagnostic explanation in human or JSON output. The command uses the catalog and the same advisory correction as the lint. |
| CLI levels and CI escalation | Explicit policy settings support allow, warn, deny, and forbid for rules and groups. A pinned driver control checks rejection of a nested allowance under a direct prohibition. Rust attribute ordering and legacy group overrides need separate comparison. |
| Scoped allowances, expectations, and lint reasons | Exact source-relative modules and functions may override the global policy with a stated reason. Expectations need a public contract for fulfillment, unmatched selectors, and the diagnostic returned by both entry points. |
| Project configuration and rule-specific limits | Explicit JSON policies are captured and bound to the lint result. Rule-specific limits and automatic discovery remain open. |
| Diagnostics and machine-readable output | Implemented for existing lint IDs, severity, source ranges, text suggestions, and checker and tool binding. Per-suggestion applicability and structured edits remain open. |
| Automatic suggestions, preview, and application | Text suggestions are available. Editable ranges, applicability, and automated application require the applicable upstream protocol and a separately specified public contract. |
| Rust driver integration, Cargo forwarding, and Rust-specific policy | Cargo builds qlirgo outside qlirgo operations. Assess equivalent qrate-facing controls where a Qleisli use case exists. |

## Reproduce the comparison

Use one developer-provided Rust 1.100.1 installation with `rustc`, `clippy-driver`, and `cargo-clippy` in the same bin directory. Obtain `clippy_lints/src/declared_lints.rs`, `clippy_lints/src/deprecated_lints.rs`, and `clippy_config/src/conf.rs` from the pinned Rust commit under `src/tools/clippy/`. Place them in one input directory with their original filenames. The script verifies the exact compiler revision, compares the normalized inventory with the checked-in record, and writes raw evidence separately.

```sh
python3 -B scripts/qlilint_clippy_baseline.py \
  --bin-dir /absolute/rust-1.100.1/bin \
  --source-dir /absolute/pinned-clippy-sources \
  --evidence /absolute/clippy-evidence.json
```

Use the same prepared Clippy installation for the paired controls. The full
report includes tool digests, the selected checker digest, the paired results,
and all 832 statuses. Pass `--rust-sysroot` when the matching standard library
was installed separately from the driver.

```sh
QLEISLI_KERNEL=/absolute/verified/qleisli-kernel \
  python3 -B scripts/verify_clippy_compatibility.py \
  --clippy-bin-dir /absolute/rust-1.100.1/bin \
  --source-dir /absolute/pinned-clippy-sources \
  --candidate-bin-dir /absolute/candidate/bin \
  --output /absolute/clippy-compatibility.json
```

Prepare all four executables from qlirgo `v0.2.2` at commit
`6650c00a2e65b5dca88b44e7e27ffb8b665b81ae` and all four from the candidate,
each in its own bin directory. The baseline uses `qlinties` with Qleisli
0.3.0. If the candidate uses a different checker, pass the historical checker
as `--baseline-kernel` and the candidate checker as `QLEISLI_KERNEL`. The
comparison validates both executable identities and envelope names before
comparing the standalone linter and `qlirgo lint` on empty, clean, advisory,
denied-advisory, syntax-error, and unresolved-name inputs.

```sh
QLEISLI_KERNEL=/absolute/verified/qleisli-kernel \
  python3 -B scripts/compare_qlilint.py \
  --baseline-version 0.2.2 --baseline-bin-dir /absolute/qlirgo-0.2.2/bin \
  --candidate-bin-dir /absolute/candidate/bin \
  --output /absolute/lint-comparison.json
```

The comparison, catalog, and lint results are development records. Qleisli retains authority over ordinary acceptance and mathematical evidence.
