# qlinties compatibility with Clippy

The comparison target for qlirgo 0.2.1 through 0.2.3 is Clippy 0.1.100 from Rust 1.100.1, commit `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`. The qlirgo implementation still supports Rust 1.85 and uses the published Qleisli `=0.3.0`, including its associated native checker and bundled std. Rust 1.100.1 is used by the developer comparison.

## Lint inventory and status

The [pinned inventory](qlinties-clippy-baseline.json) contains all 832 active Clippy lint IDs, their default levels, the ten groups reported by the driver, 98 configuration keys, and the upstream rename and removal lists. The capture compares the actual driver's `-W help` output with the complete lint registration table in the pinned Rust source. It records source and executable SHA-256 values and the raw help outputs for review. See the [Rust release](https://github.com/rust-lang/rust/releases/tag/1.100.1) and the [pinned Clippy registration table](https://raw.githubusercontent.com/rust-lang/rust/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/src/tools/clippy/clippy_lints/src/declared_lints.rs).

Each active ID in the pinned inventory starts as **unassessed**. Use this table to record the current assessment of individual IDs. A rule counts as matched after a Qleisli counterpart has a positive and a negative test, with the same lint scope and behavior. Nonapplicable rules require a reason. An applicable rule with insufficient checked information remains open.

| Clippy ID | qlinties status | Qleisli behavior or remaining work |
| --- | --- | --- |
| `absolute_paths` | Partial | Opt-in checks cover calls with a matching resolved import and no possible local shadowing. Calls without a matching import and other qualified reference positions remain open. |
| `double_neg` | Qleisli counterpart | `double_negation` checks nested `not` in runtime and basis Bit expressions. Rust numeric negation has no matching Qleisli operator. |
| `needless_bool` | Qleisli counterpart | `needless_bool` checks opposite literal Bit branches in runtime conditionals when both branches have no statements. |
| `multiple_crate_versions` | Nonapplicable | qlirgo has no qrate dependency version resolver or parallel resolution of qrate versions. |

## Feature status

| Clippy capability | qlinties status in the 0.2.2 candidate |
| --- | --- |
| Standalone driver and project invocation | qlinties runs against an explicit source root. `qlirgo lint` selects the owning qrate or a standalone root and passes its frozen inputs to qlinties. Cargo crate, target, feature, and dependency selection remain specific to Rust. |
| Rule catalog, ID lookup, default levels, and groups | `--list-rules` exposes the independently versioned catalog. An explicit lint policy can set the level for any listed rule or group. |
| Per-rule explanation and correction guidance | `--explain ID` gives a local diagnostic explanation in human or JSON output. The command uses the catalog and the same advisory correction as the lint. |
| CLI levels and CI escalation | Explicit policy settings support allow, warn and deny for rules and groups. `--deny-warnings` escalates remaining warnings. Clippy-specific forbid and expectation semantics remain open. |
| Scoped allowances, expectations, and lint reasons | Exact source-relative modules and functions may override the global policy with a stated reason. Expectations and other lexical scopes remain open. |
| Project configuration and rule-specific limits | Explicit JSON policies are captured and bound to the lint result. Rule-specific limits and automatic discovery remain open. |
| Diagnostics and machine-readable output | Implemented for existing lint IDs, severity, source ranges, text suggestions, and checker and tool binding. Per-suggestion applicability and structured edits remain open. |
| Automatic suggestions, preview, and application | Text suggestions are available. Editable ranges, applicability, and automated application require the applicable upstream protocol and a separately specified public contract. |
| Rust driver integration, Cargo forwarding, and Rust-specific policy | Cargo builds qlirgo outside qlirgo operations. Assess equivalent qrate-facing controls where a Qleisli use case exists. |

## Reproduce the comparison

Use one developer-provided Rust 1.100.1 installation with `rustc`, `clippy-driver`, and `cargo-clippy` in the same bin directory. Obtain `clippy_lints/src/declared_lints.rs`, `clippy_lints/src/deprecated_lints.rs`, and `clippy_config/src/conf.rs` from the pinned Rust commit under `src/tools/clippy/`. Place them in one input directory with their original filenames. The script verifies the exact compiler revision, compares the normalized inventory with the checked-in record, and writes raw evidence separately.

```sh
python3 -B scripts/qlinties_clippy_baseline.py \
  --bin-dir /absolute/rust-1.100.1/bin \
  --source-dir /absolute/pinned-clippy-sources \
  --evidence /absolute/clippy-evidence.json
```

Prepare all four executables from qlirgo `v0.2.1` at commit `135badb4894ff4f22ff5ad12b4a61212b788bc6f` and all four from the candidate, each in its own already built or installed bin directory. Both bundles use the same explicit Qleisli 0.3.0 checker. The comparison covers `qlinties` and `qlirgo lint` on empty, clean, advisory, denied-advisory, syntax-error, and unresolved-name inputs. It validates each executable identity before comparing exits, schemas, diagnostic IDs and spans, checker steps, and captured input identities.

```sh
QLEISLI_KERNEL=/absolute/verified/qleisli-kernel \
  python3 -B scripts/compare_qlinties.py \
  --baseline-version 0.2.1 --baseline-bin-dir /absolute/qlirgo-0.2.1/bin \
  --candidate-bin-dir /absolute/candidate/bin \
  --output /absolute/lint-comparison.json
```

The comparison, catalog, and lint results are development records. Qleisli retains authority over ordinary acceptance and mathematical evidence.
