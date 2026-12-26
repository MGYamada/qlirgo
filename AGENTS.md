# qlirgo working guidelines

## Keep this file small

Keep `AGENTS.md` and `CLAUDE.md` byte-for-byte identical and within
**100 lines / 6,000 UTF-8 bytes** each. Update both together. Only the user
can explicitly raise these limits. Keep working rules and links here,
specifications in docs, decisions in Issues, and fixture results in Git.
Keep release and publication history in the [changelog](CHANGELOG.md).

## Start from the specification and architecture

Read the [specification](docs/specification.md) before public behavior changes.
Follow the five [architecture principles](docs/architecture.md) (Exact,
Immutable, Bound, Explicit, Independent). Separate typed requests, immutable
captured subjects, validated results, and explicit effects. Bind results to
actual input and tool identities.
Apply publisher authentication as distribution policy. Treat lint results and
build records solely as metadata.

Use English for specifications, public docs, diagnostics, and code comments.
User conversation may follow the user's language. Use lowercase `qlirgo`
except at sentence start. Preserve `Qlirgo.toml` and `Qlirgo.lock` spelling.

## Preserve Qleisli checking and explicit contracts

Pin `qleisli-tooling` to `=0.3.5` under the `qleisli` alias. Follow the
[linked migration contract](docs/linked-qleisli-030.md) for captured
configuration, the actual bundled `std` pairing, and explicit matching native
acceptance. Preserve ordinary independent checking and skip native checking for
valid empty sources. Formatting and documentation generation use syntax parsing
only. Type, ownership, and contract verification require the ordinary checker.

Keep schema versions independent of product versions. Use `schema-version = 2`
and explicit `[qrate]` `edition = "2026"` in every valid `Qlirgo.toml`, example,
and fixture. Reject missing or unsupported editions. Parent result schemas
remain at 2 and child schemas at 1. Keep Rust `edition = "2024"` explicit and
independent. Rust 1.85 is the MSRV. Forbid unsafe code.

## Keep qrate environments independent

Follow [qrate boundaries](QRATEBOUNDARY.md) and
[qrate development](docs/qrate-development.md). Each qrate, internal or external,
owns its environment, including any Rust development environment.
`qlilint`, `qlifmt`, and `qlidoc` are ordinary qrates bundled for convenience.
Only `std` has the reserved bundled identity, with versions aligned to Qleisli
and ordinary independent checking of its bodies.

- Keep each tool's engine, CLI, Rust tests, and minimal `src/smoke.qli` in its
  qrate. Keep `.qlt` files out of these qrates. Test engines with source strings
  and temporary directories, including empty qrate roots.
- Keep neutral sources in `tool-support/` and lint policy and the checker
  adapter in `qlilint`. Root adapters only wire canonical tool entry points.
  Keep dependencies acyclic from qlirgo to tools and tools to neutral support.
- Keep separate `rust/<tool>/` Cargo workspaces with their own lockfiles
  and toolchain declarations. Each engine must build, test, and run with
  just its qrate, workspace, neutral sources, and locked dependency closure.
  Bind the full Rust project inventory and actual build environment separately
  from Qleisli source and qrate input identities. Full extraction verification
  is optional and on demand. CI keeps boundary audits and source/package checks.

Cargo builds, packages, and installs the Rust implementation. Qlirgo manages
Qleisli qrates. Never invoke Cargo from a qlirgo command or substitute Rust
tests or Rustdoc for `qlirgo test` or `qlirgo doc`.

## Follow the tooling and ecosystem contracts

Follow the [ecosystem policy](docs/ecosystem-policy.md). Start with the curated
stdlib. Future extensions require trusted sources, authenticated namespaces,
and fixed identities. Defer public registry and automatic semver resolution.
Exclude arbitrary qrate build hooks, native procedural macros, dependency
install scripts, and global feature unification from qlirgo operations.

Follow the [adoption plan](docs/adoption-plan.md) for local diagnostic
explanations, compatibility comparisons, explicit documentation-example checks,
then scoped review records. Toolchain selection, structured repairs, and QLT
execution require upstream protocols and separately specified public contracts.

Follow [qleisliup compatibility](docs/toolchains.md), starting with offline
proxy and bundle checks. Acceptance stays with the linked checker. Keep qlirgo
independent of manager state, human output, and library APIs. Capture a
repository toolchain pin for acceptance only under a specified qlirgo contract.

## Qualify releases and keep published artifacts immutable

Follow the [release checklist](docs/releasing.md). Root Cargo
`[package].version` governs release orchestration. Validate full literal Rust
product versions and literal three-part bundled qrate base versions against
it. Tool transport requires the full matching product version.

Before upstream publication, qualify pinned candidates with an isolated local
link. Once Qleisli is published, verify registry locks, clean installation, and
matching native checkers on supported hosts before publishing qlirgo. Ship all
four executables in the public `qlirgo` package using canonical qrate modules.
Keep engine crates development-only. Verify GitHub source archives separately
from `.crate` contents and installation. Validate native archive inventory,
platform linkage, and Cargo-free installation with `install.sh` and `SHA256SUMS`
on Linux x86_64 and macOS x86_64/ARM64. Qualify Linux ARM64 before adding it.
Obtain separate publication authorization, including for GitHub binary assets.
Preserve published artifacts and records, including beta and 0.2.1.
