# Independent Rust development for standard qrates

Each `rust/<tool>/` directory is its own Cargo workspace, with a literal package
manifest, lockfile and Rust 1.99.1 toolchain declaration. Its engine, CLI, tests and
Qleisli sample live in `qrates/<tool>/`. Run these commands from that development
directory, including after extraction:

```sh
cargo fetch --locked
cargo build --frozen --lib --bins
cargo test --frozen --all-targets
cargo test --frozen --doc
cargo clippy --frozen --all-targets -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc --frozen --no-deps
```

Each standalone library assembles its own engine from `qrates/<tool>/` and the
shared Rust modules in `tool-support/`. Its lockfile contains one local package
and the registry dependencies it uses. The other two tools can be absent during
extraction, compilation, testing and execution. qlilint owns the ordinary
checker adapter. Qlifmt and qlidoc use Qleisli syntax parsing. The public bundle
embeds the same neutral modules once and wires each canonical entry point.

## Preparing an extraction

Python 3.11 or newer is required only for developer verification. First prepare
the chosen component's locked registry dependencies with `cargo fetch --locked
--manifest-path rust/<tool>/Cargo.toml`. The extraction command itself uses
offline, locked vendoring:

```sh
python3 scripts/qrate_project.py --component qlifmt --destination /tmp/qlifmt-project
```

The destination must not exist. It receives the component's `qrates/` and `rust/`
trees, the neutral `tool-support/` sources, all locked registry sources
and checksums in `vendor/`, license notices, the boundary policy, these
instructions, and the standalone verification scripts. There is no root qlirgo
Cargo manifest. Before capture, the extractor restores metadata that Cargo vendor omits from the locked Qleisli package
and indexes the restored bytes. This includes .gitignore and .gitattributes,
and on Cargo 1.85 also the root .github tree, .cargo_vcs_info.json and Cargo.toml.orig. Other omissions, changed bytes, or
changed executable modes fail comparison. Relative source/dependency relationships are preserved. This
does not create a repository or publish anything.

`project-record.json` records a versioned, sorted inventory of file content
digests, sizes, executable modes, directories, and optional configuration
presence. Its framed SHA-256 identity excludes its own record, checkout paths,
timestamps, caches, Git state and build outputs. Qrate inputs and this complete
Rust project are separate artifacts. No qlirgo result schema is extended.

The 0.3.4 source rehearsal builds a matching native checker from the pinned
Qleisli sources. For published pairs on Linux x86_64 and both Intel and
ARM64 macOS, CI selects the native
checker from the Qleisli release matching the `qleisli-tooling` pin
`=0.3.4`. The `release-kernel` action checks the SHA-256 of both the
downloaded archive or package and the extracted checker. It also verifies
the code signature on macOS. The historical `beta-kernel` action handles
Qleisli 0.3.0 and 0.3.1, including their Intel Mac source builds.

Extraction admits each engine’s own local Cargo package and its locked
crates.io dependencies. Git dependencies and custom Cargo configuration fail until
their capture contract is implemented. Supplied helpers/generated sources in
the component's development or qrate trees enter the inventory. Project links,
special files, escaped local references, and inherited dependencies are rejected.

## Verifying without the original checkout

Supply a resolved Rust installation directory (the result of `rustc --print
sysroot`, not a rustup shim directory), with Cargo, Clippy, Rustfmt and Rustdoc,
and an installed four-executable qlirgo bundle. Also supply an explicitly selected,
already built native checker compatible with the actual captured Qleisli dependency.
Provision it outside the original checkout before denying access to that checkout.
These inputs must not require the original checkout. Then run the copied verifier:

```sh
python3 /tmp/qlifmt-project/scripts/verify_qrate.py \
  --project /tmp/qlifmt-project \
  --toolchain /absolute/resolved/rust-toolchain \
  --bundle-bin /absolute/installed/bundle/bin \
  --qleisli-kernel /absolute/matching/qleisli-kernel \
  --output /tmp/qlifmt-verification
```

The output directory must not exist and must be outside the captured project.
Verification uses fresh Cargo/Rustup homes, a fresh target directory, an explicit
environment and frozen vendored dependencies. It rejects ancestor Cargo
configuration, custom compiler wrappers/configuration, and metadata paths outside
the extracted closure. It builds the library/CLI, runs engine and snapshot tests,
doctests, Clippy and Rustdoc, compares direct and embedded CLI behavior, and uses
the supplied qlirgo to validate original/relocated qrate input and source IDs.

The selected checker is strictly resolved to one regular executable. Its exact
file bytes/executable flag and canonical path are captured in the native inventory
and admitted environment as QLEISLI_KERNEL, then rechecked at completion. Its parent
source/target directory is not admitted. This is a build-input observation, not
binary/source authentication; actual checks establish protocol compatibility.
The verifier neither builds/downloads a checker nor falls back to another one.

Nonempty direct/embedded CLI comparison fixtures include real schema-2/edition-2026
manifests. The unchanged identity and new one-qubit bare-H controls must pass actual
qlilint source checking; syntax and absent-name faults must reach their compiler
diagnostics. The historical fixture label `type` remains an absent-name fault, not
a claimed type-mismatch test. Empty fixtures keep their deliberate no-manifest
control. Formatter and documentation comparisons select an absent checker and require their nonempty syntax-only operations to succeed.

On macOS the Cargo commands run in a dedicated Seatbelt sandbox that permits
reads from captured inputs and writes only to fresh build/test state. On Linux,
`strace` is required to audit successful file-content opens and executable launches against
the admitted paths. For `open`, `openat` and `openat2`, the audit reads flags
after the complete quoted path and checks the resolved return descriptor.
Directory-only descriptors permit traversal. Every subsequent file-content
open is checked separately. Both `execve` and `execveat` are traced,
including descriptor-based launches. Failed probes supply no bytes. The
audit joins split observations by process and syscall and rejects incomplete
calls or successful calls without a usable path.
Observed unrecorded file-content opens and launches in the guarded Linux Cargo
stages fail verification. Metadata and existence queries, symlink-target
lookups, and directory enumeration are outside that audit. The guard covers
Cargo stages only, and the extraction record makes no claim of whole-process
filesystem isolation.

The verifier reads Linux trace bytes through a retained anonymous file. It
exports `build-access-*.log` beside the `work` directory after auditing those
bytes. Build output paths do not select the bytes audited by the verifier.
Protection against arbitrary same-user process access requires host isolation.

Native build records bind the actual Rust installation, compiler/helper binaries,
native SDK/header/library inventories, selected commands, admitted environment,
each stage's dependency build outputs and Rust dep-info, and separate executable
digests. Linux records also capture Cargo's system CA and Git configuration inputs,
the transparent-hugepage setting, online CPU list and applicable cgroup CPU limits.
They capture the uutils English locale file used by mkfifo when present. Fresh homes and
explicit Git configuration variables isolate user configuration; Cargo's linked
Git library can still inspect the captured system file. They are developer
observations, not publisher authentication,
mathematical evidence or promises of reproducible binary bytes. Supported native
verification hosts are Linux x86_64 with system GCC and macOS with Command Line
Tools; custom native toolchains and cross builds require separate capture rules.
The copied declaration selects Rust 1.99.1. Use an explicit Rust 1.85.0
installation to exercise the compatibility floor without changing the
captured project identity.

For development in the original checkout, `python3 scripts/qrate_project.py`
audits component dependency direction and checks that root CLI/test adapters
remain wiring only. Release validation compares literal standard-qrate and Rust
versions to root Cargo `[package].version`. The root version selects the
release under qualification. Qlirgo commands run independently of these
developer scripts and Cargo.

## Routine CI

Normal CI retains the lightweight project-identity, manifest, dependency and
adapter checks, as well as the bundle source/package tests. Developers can run
independent extraction locally using the scripts above.
