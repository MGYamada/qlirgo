# qlirgo and the standard Qleisli tools: specification

Status for qlirgo 0.3.5. The linked frontend is `qleisli-tooling` pinned to `=0.3.5`. The manifest schema and the parent `qlirgo.result` and `qlirgo.build-record` schemas are version 2. Child result schemas are version 1. The [release checklist](releasing.md) tracks the checks required for each candidate.

The qargo-to-qlirgo transition is specified in [naming migration](naming-migration.md).
The formal qlirgo 0.2.0 candidate uses the exact Qleisli 0.3.0 dependency. It passes the selected manifest names and bytes to the linked compiler. The published qlirgo 0.2.0-beta uses Qleisli 0.3.0-beta and staged its derived legacy manifest only for that compiler.
From v0.3.1, the standard bundle uses [qlilint](releasing.md#linter-upgrade)
as its linter. Published releases through 0.3.0 used `qlinties`.

The [0.3.5 registry build](releasing.md#registry-support-crate-for-035)
uses `qleisli-tooling = "=0.3.5"` under the Cargo alias `qleisli`.
For 0.3.2 through 0.3.5 the installer requires all four commands to report the
selected version for both qlirgo and Qleisli and the `finite-v0` profile. A version mismatch
or a retired linter name leaves the current installation in place.

On Unix, [ordinary Cargo installations](offline-pair-qualification.md#ordinary-cargo-installation)
select the acquired registry pair from the physical installation prefix.
An installer placing the reviewed four-tool bundle in the protected
[prebuilt layout](offline-pair-qualification.md#paired-prebuilt-installation)
selects only that route, even before the records exist. An
[explicit installer binding](offline-pair-qualification.md#installed-cli-rehearsal)
takes precedence. These routes run `doctor` and `check` without manual checker
selection. Success adds
`result.qualification` to schema 2. Invalid acquisition state exits 1 with
`pair_qualification`, without developer fallback. On those routes, other native
operations (`build`, checked `lint`, `doc --test`) fail until qualified. The ordinary
source and published 0.3.1 contracts remain unchanged.

The Unix [`qualification-trial` command](qualification-trial-command.md)
lets an independent release verifier collect test evidence from the actual
qlirgo executable before provisioning. It requires an explicit control
directory, an independently authenticated digest and JSON output. Its
result has no release authority. Ordinary `doctor` and `check` reject
test snapshots and never dispatch this operation.

## Historical published qargo 0.1.9 distribution contract

The following distribution description records the old names and immutable
published behavior. It does not describe a published qlirgo package.

Published 0.1.9 release platforms are Linux x86_64 and macOS x86_64/ARM64, validated with Rust 1.85 and stable. Windows and Android are outside the 0.1.x support contract. Linux ARM64 is deferred because the pinned Qleisli 0.2.1 loader fails during ordinary checking (issue #18), including source/crates.io installations. Starting with 0.1.1, distribution includes the complete GitHub source archive or tagged checkout and the qargo crates.io package, which must install all four executables. Starting with 0.1.5, GitHub releases also provide binary bundles for the three supported targets and a Cargo-free installer. A crates.io package must build independently from its packaged sources and registry dependencies. Repository development uses Cargo manifests/lockfile outside the qrate snapshot. The published qargo package compiles the canonical qrate engine sources as internal modules, with no dependency on the three private development packages. Packaging and installation are verified independently of Git source archives and binary bundles.

CLI commands and exit codes retain their existing contracts. This development migration explicitly versions the incompatible parent result/build-record change independently of product and manifest versions; it does not claim old/new JSON compatibility. All four tools must still come from the same product release. Manifest schema 2 requires an explicit `[qrate].edition = "2026"`; schema 1 remains rejected. Diagnostic prose and internal Rust APIs are not stable interfaces.

## Published binary distribution and installation

This section describes the current qlirgo distribution. For the earlier qargo
packages, see the [historical contract](#historical-published-qargo-019-distribution-contract).
The [release checklist](releasing.md) covers package, installer and native
validation gates.

Published-release verification requires exactly the supported target archives,
`install.sh`, and `SHA256SUMS` as top-level regular files. Missing, extra, linked,
or nested assets fail before checksum and runtime validation. The inventory is
derived from the requested release version and supported target list. Collection
of nested GitHub Actions artifacts is a separate operation and remains supported.

Binary targets are `x86_64-unknown-linux-musl`, `x86_64-apple-darwin`, and `aarch64-apple-darwin`. Linux ARM64 is unsupported until issue #18 is resolved through an approved checker compatibility decision. Linux executables link statically, without a dynamic loader or library dependency. macOS executables have deployment target 11.0 and depend only on system libraries. Native CI executes Linux x86_64 on Ubuntu 24.04, Intel and ARM64 macOS on macOS 15; deployment metadata alone is not an execution test on macOS 11.0. Record the actual tested OS and compiler in each candidate's CI summary.

Each `qlirgo-<version>-<target>.tar.gz` contains exactly six regular files
under a matching directory. The four executables are `bin/qlirgo`,
`bin/qlilint`, `bin/qlifmt` and `bin/qlidoc` (mode 0755). The two notices
are `LICENSE` and `NOTICE` (mode 0644). Releases through 0.3.0 retain
`bin/qlinties` as their linter. Archives contain no links, directory entries,
generated outputs or source qrate snapshots. Source releases and the crate
preserve the canonical qrate sources separately. The archive builder
normalizes ownership and timestamps. Each release includes the same
candidate's `install.sh` and `SHA256SUMS`, listing SHA-256 values for all
three archives and the installer.

`sh install.sh [--version MAJOR.MINOR.PATCH[-alpha[.N]|-beta[.N]]] [--prefix PATH]` installs all four tools. Both options accept equality or space-separated syntax and may occur only once; `--help` displays usage. Versions use canonical nonnegative decimal components. Prereleases require an explicit version and any revision N must be a positive decimal integer. The default version is GitHub's latest formal release, resolved once to a validated `vMAJOR.MINOR.PATCH` tag; every subsequent request uses that fixed tag. The default prefix is `$HOME/.local`, or an explicitly supplied absolute path. OS/CPU selection is automatic, including native ARM64 selection under macOS Rosetta. The installer reports that Linux ARM64 is unsupported before network or installation changes. Unsupported targets and unavailable assets fail without a source-build fallback.

The installer requires a POSIX shell, curl, tar, SHA-256 tooling (`sha256sum` or `shasum`), and standard Unix utilities; it requires neither Rust/Cargo nor Python/jq. It uses HTTPS, verifies the selected archive's unique checksum entry, validates the exact path inventory and regular-file types before extraction, and runs all four `--version` commands before installation. A checksum binds downloaded bytes to the manifest from the same GitHub release; it is not an independent publisher signature or mathematical evidence.

Under the prefix, `lib/qlirgo/releases/qlirgo-<version>-<target>/` holds an immutable installed bundle and its `.archive-sha256` marker. `lib/qlirgo/current` selects one complete bundle; the four `bin/` links point through it. An installation lock rejects concurrent writers; failed or interrupted preparation preserves the current bundle. A failed first installation removes newly created command links. Updating atomically replaces the common current link after validation, keeping older bundles available for explicit version selection. Reinstallation checks existing bytes and modes rather than replacing a conflicting release. Unmanaged command paths, unmanaged current links, and symlinked managed directories are rejected. The installer does not run sudo, edit shell configuration, or invoke Cargo, Rustdoc, qrate build hooks, or dependency scripts. It prints the bin directory to add to PATH when needed. Installer status uses human text and exit 0/1, independently of the qlirgo result protocols.

## Boundaries

The adopted [qrate boundary policy](../QRATEBOUNDARY.md) treats every internal or
external qrate as an independent environment. qlilint, qlifmt, and qlidoc are three
ordinary qrates; their versions align with qlirgo for bundle convenience, without
privileged semantics. Only std has the reserved bundled distribution identity,
versioned alongside Qleisli; its bodies retain ordinary independent checking.
Qlirgo/Cargo manifest ownership remains separate.
The [Rust environment extraction contract](qrate-extraction-plan.md) and
[development instructions](qrate-development.md) define independent Cargo
workspaces and developer-side extraction checks. This adds no qlirgo command or
public schema field.

The [first principles and architecture](architecture.md) define qlirgo as **Exact,
Immutable, Bound, Explicit, Independent**. Requests identify one input scope;
captured bytes and identities remain immutable; results bind to those inputs and
the actual processing tool; source changes and artifact publication follow
validation. These internal boundaries preserve the public contracts below.

Qlirgo captures its orchestrator identity before selected-tool execution and
revalidates it before accepting the response and applying effects. Identity
rejection prevents parent-side formatting writes and documentation publication.
Ordinary check/build likewise retain the captured running-image identity through
checking. Check revalidates before accepting its result; build revalidates before
publication, using that same identity for the build record and output path.

The [ecosystem policy](ecosystem-policy.md) adopts a curated stdlib center with future extensions bound to trusted sources, authenticated namespaces, and fixed identities. Public registry and automatic semver resolution are deferred. Qlirgo will not introduce arbitrary qrate build hooks, native procedural macros, dependency-install scripts, or global feature unification. These are design constraints on future qlirgo operations, independent of Cargo's Rust implementation build machinery.

Qlirgo starts from one local Qleisli qrate. The check and lock operations also capture its local dependencies. Cargo builds, packages, and installs the Rust executables outside qlirgo operations; no qlirgo command invokes it. crates.io distribution does not add a qlirgo registry or Cargo-backed qrate operations. Qlirgo has no Rust target, version solver, registry, downloads, publishing or shell hooks. Zero .qli or .qlt files are supported. Each standard qrate includes src/smoke.qli, a minimal unitary identity operation used to exercise qrate management, and no .qlt files. Each complete Rust engine, CLI, and Rust test sources belong to its qrate and are captured as raw inputs. Each engine builds from its own qrate and Rust workspace plus the neutral modules in `tool-support/`. These modules belong to each Rust project snapshot. A tool has no build or runtime dependency on either peer. Developer Cargo configuration lives outside the qrates in the repository root and rust/<tool>/Cargo.toml. Capturing .rs files does not authorize qlirgo to compile or run them.

Before TOML decoding, manifest inputs use the Qleisli nesting limit of 64. A syntax or field decoding error identifies the captured manifest and its original TOML location. Dependency advice applies to errors in the dependency entries. A path in a dependency diagnostic is relative to the starting qrate.

A qrate comprises its selected Qlirgo.toml or legacy Qargo.toml, a source root, a QLT test root, a documentation root, and deterministic local identity/build metadata. All three roots must exist as directories, may be empty, are UTF-8 qrate-relative paths, and must not escape the qrate, traverse symlinks, overlap each other, or include the reserved target directory. Directory identity and ancestors are checked using the actual filesystem semantics: differently spelled aliases cannot select the same directory, overlap another declared root, or include generated target output. Distinct case-sensitive directories are not rejected merely because their names differ only in case. Unsupported schema versions and unknown fields are rejected.

The semantic subject of a qrate is its local Qleisli modules, public declarations, and contracts checked by the selected Qleisli implementation. Its raw input identity is a provenance envelope and can also contain host-language sources, tests, and documentation. Including Rust in that envelope does not extend Qleisli checking to Rust or make the host engine part of a proved Qleisli interface. The standard tool qrates are management examples whose smoke interfaces do not describe or certify their Rust engines. Schema 2 provides local source management, an explicit language edition, and provenance; it does not promise registry identity, dependency compatibility, or a complete semantic package contract.

Qlirgo 0.3.5 links the Qleisli `=0.3.5` acceptance frontend. For nonempty inputs, check, build and checker-backed lint use its ordinary project report API with one explicitly selected native kernel; missing/incompatible/failing native checking fails without fallback. Qlirgo captures actual std metadata from `bundled_std()`, not a second registry or user selector. `finite-v0` remains the source adapter compatibility label, not native identity or proof. PATH `qleisli` and manager state do not replace this linked frontend. See [source configuration and report fields](linked-qleisli-030.md).

qleisliup may launch a complete qlirgo bundle through its offline proxies. Its repository declaration and selection environment choose the executable bundle before qlirgo starts; qlirgo does not interpret `qleisli-toolchain.toml`, `QLEISLIUP_TOOLCHAIN`, `QLEISLIUP_HOME`, or manager state. Proxy selection does not change the linked checker or parser. Manager declarations outside the declared qrate inputs are not included in the current input identity or build snapshot. The [qleisliup compatibility plan](toolchains.md#qleisliup-compatibility-plan) specifies future development checks and protocol prerequisites without adding a current command, manifest field, or result field.

```toml
schema-version = 2
[qrate]
name = "qlilint"
version = "0.1.9"
edition = "2026"
[source]
root = "src"
[tests]
root = "tests"
[docs]
root = "docs"
```

Names use ASCII letters/digits, hyphens and underscores, beginning with a letter. Versions use nonnegative canonical decimal MAJOR.MINOR.PATCH with an optional
`-PRERELEASE` suffix. The suffix follows the [SemVer 2.0 prerelease identifier
syntax](https://semver.org/spec/v2.0.0.html#spec-item-9): one or more nonempty
ASCII letter/digit/hyphen identifiers separated by dots; purely numeric
identifiers cannot have leading zeroes. For example, `0.2.0-beta`, `0.3.0-alpha`,
`1.0.0-rc.1`, `1.0.0-alpha.0` and `1.0.0-0` are valid. Empty identifiers,
`beta.01`, whitespace, non-ASCII characters, prefixes such as `v`, and `+build`
metadata are rejected. This adds prerelease spelling to schema 2; it does not
introduce version ranges, dependency resolution or a version-ordering API.
The exact string remains qrate metadata: raw manifest bytes, input and
configuration identities, snapshots and build records preserve it without
stripping or substituting the suffix. Prerelease labels are not checking or
trust claims. Qrate versions remain independent of product/protocol versions.

Every valid manifest must explicitly include `edition = "2026"` under `[qrate]`. The edition is a TOML string, and `"2026"` is the only supported Qleisli edition. Omission has no default and is an `invalid_manifest` error; numeric/date/boolean/array values are also invalid. Other strings produce `unsupported_edition`. Qrate operations validate the edition before processing sources or invoking tools, including for empty roots. The captured raw manifest binds the edition to the input identity and build snapshot. The Rust implementation uses its own explicit Cargo edition `"2024"`.

The edition selects the Qleisli constitutional regime independently of the compiler release and source grammar. A toolchain update does not edit the manifest or select a new edition for the qrate.

To migrate a schema-1 manifest, set `schema-version = 2` and add `edition = "2026"` under `[qrate]`. An integer schema version is checked before any schema-specific tables or fields. Unsupported schema versions produce `unsupported_manifest_version` with this migration suggestion; the parent result envelope is version 2 and child envelopes remain version 1. All valid manifest examples and fixtures must include the edition, and future editions must receive explicit support before they can be accepted.

Explicit --manifest-path names an existing file; the containing standard-name pair is still checked. Otherwise search current and ancestor directories for the nearest Qlirgo.toml or Qargo.toml pair. An explicit name for the same filesystem object as a conventional manifest uses the conventional pair and its input labels. A distinct file on a case-sensitive volume remains custom. Identical dual files are accepted and differing bytes produce manifest_conflict. A malformed found manifest is an error, never grounds for continuing upward. See the naming contract for normalized configuration and beta-only materialization.

Managed qrate commands report all missing root tables together and suggest the tables to add. A schema-2 manifest that holds only the edition is standalone source configuration. Managed use also requires the qrate name, version, and all three roots.

<a id="checked-lint-review-unreleased"></a>

### Checked lint review

`qlirgo lint --review [--root-only] [--manifest-path PATH] [--lint-config PATH]
[--baseline PATH] [--deny-warnings|--deny-new-warnings] [--format=json]`
selects one managed qrate. It checks
the complete captured local graph as in `check --trial`, without reading
or updating a lock. It then calls the bundled qlilint engine in process
on those exact bytes. A standalone source root, an external `--qlilint`
or unmatched-scope reporting is incompatible with this operation.
The ordinary `lint` command, its selectable child, and its syntax-only
mode for roots with dependencies are unchanged.

The parent uses command `lint-review` in `qlirgo.result` version 2.
The diagnostic shape stays closed. A compiler failure carries the graph
failure and no lint review. An empty graph needs no native checker.
On successful checking, `result.review` is a separate `qlilint.review`
version 1 record. It identifies the embedded engine, catalog, explicit
policy (or null), and CI warning policy. The enclosing result binds the
actual executable, checked instances, inputs, native checker and std.

Review each reachable qrate once, including the root. With `--root-only`,
keep full resolution and ordinary checking, then restrict findings,
suppressions, gates, baselines and proposals to the root. The review
records `root_only` and the count of active `omitted_dependency_findings`.
Root-only and whole-graph comparisons have different scopes. Global settings
apply throughout. Module and function selectors are relative to the
selected root's source directory and never suppress namesakes in another
qrate. Each entry in `findings` corresponds, in order, to one lint
diagnostic. Entries identify the owning qrate, source digest, primary
range, enclosing declaration when present, effective setting and reason,
related import, public re-export and declaration sites when available,
offline example, rationale and next action. The finding ID binds the
rule, owning qrate, file, file digest and half-open byte range.
Related locations use qrate-relative paths or `std://` for bundled
declarations. The terminal and CI use the same record. Explicit allowances
appear separately in `suppressed`. Disabled catalog defaults stay quiet.
Policy denials and, when requested, warnings exit 1. Neither changes
ordinary compiler results. See the [review guide](../manual/src/lint-review.md).

#### Comparing occurrences

Save the complete JSON result of a checked review and pass its path
explicitly with `--baseline`. Qlilint reads one captured regular file
up to 16 MiB, matching the maximum serialized review size.
Each successful review contains a version-1 `qlilint.baseline` and its
digest. A separate `record_id` binds the outcome, diagnostics and result.
The review's `diagnostic_paths` maps each reported owner and module to
its diagnostic path relative to the selected root. This can differ from
the path relative to its owning qrate when they share a directory prefix.
Verify the ordinary check status, root and module inventory, ordered
finding IDs, diagnostic ranges and checked subject against the report. A malformed
record or unsupported version fails with `invalid_lint_baseline`.
These records are review metadata. Their digests confer no approval.

A comparison requires the same root, reachable qrate names, manifest
bytes and selections, tool image, checker, std, catalog, warning policy
and lint configuration. Compare each owner's selected manifest and every
selected source-root and nested manifest by path and bytes, including the
choice between `Qlirgo.toml` and `Qargo.toml`. Ordinary `.qli` contents
can change, including in a dependency. An incompatible scope
or toolchain, or changed policy, exits 1 with an explicit comparison
status and leaves every finding `uncompared`.

For compatible inputs, retain every finding. Match only within an owner,
module, file, enclosing declaration, rule, matched tokens, diagnostic
message, next action and related declaration chain. Prefer exact IDs,
then positions within an unchanged declaration, then a unique token
position in an otherwise identical declaration token sequence. Ignore
layout and a leading visibility modifier for the last comparison.
Outside declarations the token sequence covers the file. Each match consumes one previous
occurrence. Unmatched findings with no remaining candidate are `new`.
Uncertain matches remain `ambiguous`. The summary counts previous
occurrences left unmatched and gives a lower bound on new occurrences.
`--deny-new-warnings` requires a baseline and fails for new or ambiguous
warnings. All explicit denials still fail.

#### Previewing and applying a repair

Use `qlirgo lint --review --preview [--format=json]` to propose edits.
To apply a saved JSON preview, use `qlirgo lint --review --apply PATH
--finding ID [--finding ID ...]` with the same manifest, policy and
warning setting. Both modes exclude baseline comparison. Preview never
changes the tree. These operations consume the linked checker and the
bundled lint engine under the checked review contract.

The version-1 `qlilint.repairs` plan in `result.review.repair_plan`
binds the root, raw graph inputs and baseline identity. Each selected
finding must have a machine-applicable
[Qleisli source edit](https://github.com/MGYamada/Qleisli/blob/212def04f6ca16d872c678201ef6f6595f7e1b0e/docs/src/reference/diagnostics.md#source-bound-edits).
Use the original UTF-8 bytes and half-open ranges. Reject changed digests,
noncanonical paths, split characters or CRLF, empty ranges, overlap,
duplicates, multiple files and any change to the generated plan.

Only two root repairs are eligible. Remove the exact statement of an
unused standalone private import without comments or conflicting advice.
Replace the entire body expression `not not b` by `b` when `b` is the
single classical Bit parameter and the result is Bit. Static parameters,
requirements, statements, operations with quantum effects, grouped
imports, public reexports and dependency files require manual review.

Application checks the original graph again and regenerates its plan.
It checks the proposed bytes with Qleisli and qlilint before installation.
Reject failed checks and newly introduced or changed advisories. Match
each survivor to a distinct unselected original at its relocated span
with the same message, advice, related declarations and severity. Other
findings can disappear. A surviving denial keeps exit status 1 with
`repair.status = "applied"` and a failed lint status. Under a source
directory lock, verify the actual tool, policy, graph, file identity and
contents immediately before replacing one file atomically. Require an
editable root, regular writable file, effective ownership and one hard
link. Preserve the owning group and ordinary permission bits. Recheck the resulting graph and
report the application and verification outcome. Reporting a failure
after replacement must distinguish it from refusing a write.

### Local dependency graphs

The [local graph contract](qrate-graph-contract.md) specifies schema-2
`[dependencies]`, lock schema 1 and the ordinary graph judgment. Each
direct declaration has a relative `path`. It can specify an exact
`version` and a `package` when the local alias differs from the logical
name. The declaring qrate selects that path. A parent cannot override it.
`std` is reserved. Development dependency tables, registries, feature
selection, hooks and semver ranges are unsupported.

`qlirgo lock` records an initial graph. `qlirgo lock --update` explicitly
replaces the binding. Both inspect the resolved inputs independently of
type checking. `qlirgo check` and `qlirgo check --locked` compare the
root lock before checking a dependency graph. `qlirgo check --trial`
uses the captured local edits without changing the lock. These commands
accept `--manifest-path` and `--format=json`. A single qrate without
dependencies or a lock retains the original checking path.
The linked toolchain continues to select the canonical std.

Qlirgo 0.3.5 supports `fmt`, `lint` and `doc` on the
selected root alone. They validate and capture its normal declared inputs,
preserve the existing local identities and neither resolve dependencies
nor consult or update a lock. Syntax tools accept `@alias::module::item`
in imports, grouped imports, public reexports, calls and type references.
Formatting keeps the written marker and comments. Documentation retains
external names without resolving them against local declarations.

For lint, a nonempty `[dependencies]` table in the owning manifest or
effective source-root configuration selects syntax-only analysis. Standalone
`qlilint` uses the effective root configuration, including inherited bytes,
or an explicit `--syntax-only`. Qlirgo sends that flag on syntax-only
requests, including when a source-root edition manifest shadows the owner.
The linked loader still validates the captured edition configuration.
The linter parses only local modules. It runs lexical and structural rules
without resolved imports, primitive bindings or checked standard-library
identities. Lint policies, scope reporting and denial still apply. A parse
error discards all findings. Selection precedes analysis and an ordinary
checker failure never triggers syntax-only analysis.

Run `qlirgo check` or `qlirgo check --trial` to check the graph. Managed
`build`, `test` and `doc --test` reject local dependencies with
`graph_operation`. [Issue #347](https://github.com/MGYamada/qlirgo/issues/347)
tracks these operations, graph-wide checked linting and the future
`run` and `sample` commands for v0.4.4.

## External qrate version identity

<!-- ANCHOR: external-qrate-release-identity -->

Each external qrate release must bind its version label to one fixed content
identity within the authenticated publisher's qrate namespace.

- **Git-backed releases.** When consumers take a Git tag and its commit, or a
  Git commit directly, as the release identity, the repository must use Git's
  SHA-256 object format. The release
  binding records the repository, the full SHA-256 commit ID, and the qrate's
  path within that commit. A release tag must resolve to the recorded commit.
  Verify the object format with `git rev-parse --show-object-format` and resolve
  the tag to a commit with `git rev-parse --verify '<tag>^{commit}'`.
- **Qlirgo-managed releases.** When qlirgo defines the release outside Git, an
  authenticated release record must bind the version label to the digest of the
  exact distribution snapshot. The release protocol must specify SHA-256 or an
  algorithm of at least equivalent strength. A Git repository using SHA-1 may
  supply the distributed bytes. Its commit ID serves only as source provenance.

Prefer Git-backed releases in SHA-256 repositories for Git-hosted qrates.
The release commit also binds tracked files outside the qrate's declared inputs.
SHA-1 remains discouraged.

<!-- ANCHOR_END: external-qrate-release-identity -->

`qlirgo metadata` reports the manifest version and direct dependency declarations, including the path and any explicit package and version. `qlirgo build` reports a SHA-256
`input_id` covering the manifest and declared roots. Publishing or resolving a
release under the rules above requires a release protocol. See
[the ecosystem policy](ecosystem-policy.md#provenance-before-dependency-convenience)
for the worked Git-backed release.

### Git tag signatures

<!-- ANCHOR: external-qrate-tag-signatures -->

Record an annotated tag with no signature as `unsigned`. When a tag carries a
signature, require successful verification with `git verify-tag` using a
trusted key for the publisher. If the release policy requires tag signing,
accept a successfully verified signature.

<!-- ANCHOR_END: external-qrate-tag-signatures -->

## Commands

- `qlirgo new PATH [--name NAME]` creates a library qrate at a new path with an existing parent. The exact qrate name `std` is reserved for the bundled standard library in new, init and managed manifests. The initial version is `0.1.0` and the edition is explicitly `2026`. The root and declared subdirectories use the process umask. The starter includes a library source, a runnable Markdown example, and a test-root placeholder that survives Git clones. `qlirgo init [PATH] [--name NAME]` adopts an existing directory, defaulting to the current directory. Both commands accept parent components and directory aliases when resolving the external parent of a new qrate or the existing directory to adopt. The default qrate name is the basename of the resulting directory. Declared roots remain descriptor-anchored and cannot be symlinks.
- Init preserves existing files and puts a `.gitkeep` file in each new root. It probes the filesystem before creating roots and installs the manifest last using atomic no-replace rename or, when the flag is unsupported, a no-replace hard link. It rejects existing manifests. For schema-2 edition-only configuration, it explains how to add the qrate name, version and all three roots without rewriting existing TOML. Neither command runs a checker or invokes a version control tool.
- New requires atomic no-replace directory rename on the destination filesystem. If the filesystem lacks it, create the destination with `mkdir` and run `qlirgo init` there.
- `qlirgo metadata [--manifest-path=PATH]` validates and reports the selected manifest without traversing the declared roots or selecting a native checker. Its result has `manifest` (the selected filename), `schema_version`, `qrate` (name, version and edition) and `roots` (source, tests and docs with their declared relative paths).
- The scaffold result has `path` (the supplied directory), `manifest`, `name` and `created` (project-relative paths). A successful init additionally reports `source_root` and `source_count` for regular `.qli` files in that root. The count is null if inspection fails. A count of zero is valid. When a regular `.qli` file is directly beside the new manifest, `unselected_source` names one such file and the human result suggests moving it into `src/`. No files move automatically. Other empty layouts receive the `[source].root` hint. A failed init that already created paths returns those paths with its error diagnostic.
- `qlirgo doctor` checks the selected standard tools and performs ordinary native checking on a fixed library probe. It works outside a qrate. Its result has `tool` and `checks`. Each check has `name`, `status` (`ready`, `missing`, `incompatible` or `failed`), and `tool` (the compatible companion identity or null). A check failure exits 1 and returns its diagnostic and recovery advice alongside the other check results. Companion version mismatches identify the selected path and the reported and expected identities.
- `qlirgo set-version VERSION [--dry-run] [--manifest-path=PATH]` changes only the qrate version literal in the manifest contents. It accepts the manifest version grammar. A preview or unchanged version succeeds without replacing the file. A changed conventional version requires a single conventional manifest. An explicitly selected custom file can be edited alongside an unchanged conventional manifest. Writing requires an exclusive lock on the qrate directory and a writable manifest owned by the effective user with exactly one hard link. The atomic replacement preserves the read, write and execute permission bits. The new file receives the directory's normal ownership and ACL inheritance, and extended attributes and ACLs specific to the old file are discarded. The result has `manifest`, `previous_version`, `version`, `written` and `dry_run`.
- `qlirgo check [--locked|--trial] [--manifest-path=PATH]` freezes the selected inputs and checks all reachable definitions with the ordinary project report API and native checker. Library roots require no main function.
- `qlirgo lock [--update] [--manifest-path=PATH]` binds the selected local graph without a body check. See the [lock schema and workflow](qrate-graph-contract.md).
- qlirgo build [--manifest-path=PATH]: check, then emit the exact declared input snapshot, a public local module/declaration index, and a build record under `target/qlirgo/<input-id>/<record-id>/` (SHA-256 hex components). It does not compile the Rust engine or claim to produce executable quantum code.
- qlirgo lint [source-root] [--manifest-path=PATH] [--qlilint=PATH] [--lint-config=PATH] [--report-unmatched-scopes|--deny-unmatched-scopes] [--deny-warnings]: with an explicit source-root, lint that standalone root; otherwise resolve the qrate's source root. A source-root and --manifest-path are mutually exclusive and their combination is a usage error. Invoke the qlilint executable on a frozen source snapshot. Explicit tool paths are authoritative. Otherwise use the resolved bundle, a verified launch directory, then absolute PATH directories. Never automatically build, install, download, or silently fall back after a selected tool fails.
- qlirgo fmt [source-root] [--manifest-path=PATH] [--qlifmt=PATH] [--style=legacy|standard] [--config=PATH] [--config-option=KEY=VALUE] [--check|--backup]: format a standalone source root when explicitly provided; otherwise format the qrate source root. A source-root and --manifest-path are mutually exclusive and their combination is a usage error. Invoke qlifmt on a frozen copy, validate the candidates, and apply them to the original sources only after confirming that captured source contents are unchanged. --check reports differences without updating the originals.
- `qlirgo doc [--manifest-path=PATH] [--qlidoc=PATH] [--document-private-items] [--output-format=markdown|html|both] [--include-source] [--include-proofs]` generates qrate documentation through qlidoc from frozen inputs. It validates the child response and every generated file before publishing under `target/qlidoc/<input-id>/<tool-id>/<output-leaf>/`. The identity components use SHA-256 hex without the `sha256:` prefix.
- qlirgo test [--manifest-path=PATH]: validate the qrate, then fail explicitly with backend_unavailable because QLT execution is not implemented, including empty packages. The diagnostic points to `qlirgo doc --test` for runnable Markdown examples and `qleisli test <root> --qrate` for a single dependency-free qrate. Do not substitute a host-language test runner.
- `qlilint <source-root> [--syntax-only] [--lint-config=PATH] [--report-unmatched-scopes|--deny-unmatched-scopes] [--deny-warnings]` freezes .qli sources and lints local ASTs. Outside [syntax-only mode](#local-dependency-graphs), the linked Qleisli ordinary check API and selected native kernel must first accept nonempty input. Compiler failures prevent lint evaluation.
- qlilint --list-rules: enumerate rule groups and promotion policies without reading sources or calling Qleisli. Accept --format=json for the rule catalog described below; do not combine with source arguments, --deny-warnings, --help, or --version.
- qlilint --explain ID (also --explain=ID): explain an exact, case-sensitive qlilint rule ID from the catalog. This command does not read source or manifest files and works without the Qleisli native checker. Accept --format=json. Use the command separately from source arguments, --deny-warnings, --list-rules, --help, and --version. A missing, empty, non-UTF-8, or option-shaped ID is a usage error with `invalid_arguments`. An unknown ID returns `unknown_rule` and exit 2.
- qlifmt <file...|source-root|-> [--style=legacy|standard] [--check]: parse captured .qli sources, generate validated formatting candidates, and write them by default. The formatting and configuration options are defined below. The single input `-` selects standard input and emits the candidate to standard output. A single file or buffer also accepts repeated `--line-range=START:END`, `--expect-source-id=ID`, `--check --summary` with a selection, and `--edits` with `--format=json`. To apply a file preview, repeat the selections with `--apply-preview=ID`.
- `qlidoc <file-or-source-root|--stdlib> [--output=PATH] [--document-private-items] [--output-format=markdown|html|both] [--include-source] [--proofs=PATH]` parses documented modules and publishes the requested formats. The default output is `target/qlidoc/<source-id>/<tool-id>/<output-leaf>/` under the current working directory. An explicit `--output` selects a complete output directory. Use it to write outside the selected source root when the default is inside it. Select `--stdlib` to document the standard library embedded in the linked Qleisli build.
- --version on each executable: report engine version, actual executable SHA-256, linked Qleisli version, and finite-v0 profile.

All commands accept --format=json once, anywhere. All four executables support --help and --version. Unknown/repeated options, invalid option combinations and missing arguments are usage errors. Path options accept both equality syntax (--manifest-path=PATH, --qlilint=PATH, --qlifmt=PATH, --qlidoc=PATH, --output=PATH) and space-separated syntax (--manifest-path PATH, etc.). Empty values and repetition across either form are rejected. A space-separated value cannot start with a hyphen; use equality syntax or a ./ prefix for such paths. --format=json retains equality syntax. Handled JSON-mode results emit exactly one UTF-8 object followed by LF on stdout, with no progress/log prose. Human diagnostics use stderr and escape control characters in diagnostic fields, including paths and decoded annotation names. Human result paths, check diffs and changed-file lists also escape control characters. All these fields escape Unicode bidirectional controls (U+061C, U+200E, U+200F, U+202A–U+202E and U+2066–U+2069). Human messages and suggestions preserve horizontal tabs and indent each line after LF by four spaces. Human check diff source lines also preserve horizontal tabs. Path labels always escape tabs. Only the renderer adds terminal colors. Explicit source and patch output retain their own byte contracts. JSON preserves the original field values. Exit codes: 0 success (including warnings), 1 execution/validation/compiler/backend failure, denied warnings, or formatting differences in --check mode, 2 usage. --deny-warnings applies only to linting; --check applies only to formatting; --document-private-items applies only to documentation.

For valid zero-.qli inputs, check/build/lint/fmt/doc report `source_count=0` and `not_run/no_sources` without native selection or invocation. Configuration-aware capture validates found manifests even on empty inputs. Empty-input configuration failures and early capture failures have null result. For qlirgo check/build after input/environment capture, nonempty compiler/loader failures retain the bound `failed/compiler_error` result, `effective_std`, `source_configuration_id` and `native_decisions=null`. Child qlilint retains its source/tool-bound failure fields. Parent lint records its staged source configuration ID. Explicit lint settings also bind configured results to the lint policy. Managed commands retain their owning-qrate manifest validation. Standalone fmt/doc remain syntax-only and gain no source-configuration capture or native checks. No `verified=true` or entry-request claim is invented; nonempty fmt/doc use `not_run/syntax_only`.

The standalone `qlilint --no-inherited-manifests` option limits manifest
discovery to the selected source root and its descendants. `qlirgo lint` uses
this option for its child so the staging directory's ancestors cannot supply
configuration that was absent from the captured source inputs.

## Development verification of documentation examples

Developers explicitly select Markdown files and already built tools with
`python3 scripts/verify_doc_examples.py --root DIR --document PATH --bin-dir DIR --output PATH`.
Repeat `--document` to include handwritten or generated artifacts. Paths are
relative to the selected root. The verifier invokes the selected
`qlidoc --example-lines FILE.md --format=json` for each document. This
read-only command returns `qlidoc.result` version 1 with command
`example-lines`, its tool identity, a `qlidoc.markdown.v1` digest of the
captured file and the ordered one-based annotation lines. The verifier
requires that the selected lines, including `run` annotations delegated
to `doc --test`, match exactly before checking examples. It accepts
ordinary Markdown files and
rejects links and traversal through the selected root. Unmarked Markdown is
outside the check. An annotated example starts with a whole-line
`<!-- qlirgo-example {…} -->` comment and one or more following
`qli` fenced blocks. Each block supplies one file, in the order declared by
the annotation. A block quote may contain an annotation and all of its
blocks. Each line through the closing fence must keep the enclosing quote
markers. The verifier strips those markers and retains source whitespace
and line endings. Annotations inside ordinary fenced code are ignored.

Annotation keys are `id` (a unique lowercase identifier with optional
hyphens), `edition` (explicitly `"2026"`), `expect`, and `files` (a nonempty
list of distinct, portable source-relative `.qli` paths). Each of the
following expectations has its own observation.

| Expectation | Required observation |
| --- | --- |
| `check` | Ordinary `qlirgo check` passes on an isolated schema-2 qrate with all declared files. |
| `reject` | Ordinary checking reports exactly the compiler error named by the additional `diagnostic` key, located in one of the example's files. |
| `syntax` | Standalone `qlifmt` successfully parses the captured files in a disposable staging directory. |
| `illustrative` | The captured fragment is recorded as illustrative, with checking skipped. |

The `invalid_ir` diagnostic is unavailable as an expected rejection because
it can also describe a native checker failure. Unknown annotations, repeated
keys or IDs, wrong outcomes and input changes fail verification. Run ordinary
checking with an explicit matching `QLEISLI_KERNEL`. The report identifies the
selected document bytes, example files, staged manifest where used, expectation,
actual result, used executables, and selected native checker for ordinary
checking. The output path must be new.
The report records `execution = "unavailable"`. Neither ordinary documentation
generation nor the example verifier runs the examples or QLT. Runnable
`"expect":"run"` annotations belong to the explicit executable-example mode.

### Scoped reviews

The example verifier can also validate explicitly supplied `--review PATH`
records against the observations it produced. Each JSON record has version 1,
scope `documentation-example`, an `example_id`, the matching `subject_id`,
criteria `{"id":"documentation-example","version":1}`, a named `reviewer`, an
`identity_basis` with the URL of the actual GitHub pull request review, and a
`decision` of `accepted` or `changes-requested`. Criterion version 1 asks
whether the selected fragment is self-contained at its declared level, its
expectation matches the surrounding documentation, and the recorded subject
identifies the reviewed example and observation. The record applies only to
that exact subject. A changed artifact, input, expectation, or used tool needs
a fresh observation and a newly bound review. Only record reviews that
actually occurred. Validation checks structure and subject binding. Repository
review identity assurance is supplied by the recorded reference, and records
confer no compiler, proof, or implementation-security authority. Reviews are
optional for developer verification and never a condition of qrate commands.

## Executable Markdown examples

Use `qlirgo doc --test README.md` to execute examples from one explicit
Markdown file. Use `qlirgo doc --test [--manifest-path=PATH]` to select
Markdown files under the qrate's `[docs].root`. The file form is standalone
and uses the example's own source modules and bundled std. The managed form
also follows imports, reexports and qualified names from the example modules
into captured `.qli` modules under `[source].root`. It follows those
references transitively and retains the selected modules' original names,
visibility and manifest configuration. The linked syntax distinguishes enum
members from calls, types and operation arguments. The named-entry budgets
count the module that owns a referenced name, excluding unrelated parent
modules and similarly named files. The linked loader resolves and checks
the selected modules.
The two input forms are mutually exclusive. `--test` has no rendering options.

The operation selects an explicit `QLEISLI_KERNEL` only when it has examples
to run. It resolves any symlinks and captures the selected checker in a
private executable file with a path Qleisli can resolve during native acceptance.
The CLI passes this path explicitly and removes the ambient checker override
before linked checking, including optional rejection explanations. Embedded
callers must use the isolated CLI for examples requiring a native checker.
Each runnable example begins with a one-line
`<!-- qlirgo-example {…} -->` annotation with `"expect":"run"`. Other
documentation expectation kinds are handled by the development verifier.
A runnable example declares:

- `id`, a unique lowercase identifier within the document with optional
  hyphens between alphanumeric segments.
- `edition`, explicitly `"2026"`.
- `files`, a nonempty list of distinct canonical `.qli` paths made of
  Qleisli module identifiers. Each path has one following fenced `qli` block.
  The blocks supply the files in the declared order. A Markdown quote or list
  may contain the annotation and its fenced blocks. An example cannot shadow
  a captured local module.
- `entry`, the qualified name of a public function declared in one of the
  example files. The function takes no arguments or static parameters and
  returns a closed classical value. Its selection is independent of
  `main::main`.
- Exactly one expectation. Use `bits` for one deterministic outcome, or
  `probabilities` for an object such as `{"00":0.5,"11":0.5}`.

For example, this standalone Markdown fragment expects bit `0`.

````markdown
<!-- qlirgo-example {"id":"measure-zero","edition":"2026","expect":"run","files":["example.qli"],"entry":"example::emit_bit","bits":"0"} -->
```qli
pub observe fn emit_bit() -> Bit { measure_z(init0()) }
```
````

qlirgo prepares the combined source collection under the linked Qleisli 0.3.5
named-entry profile and obtains native acceptance for the selected function
and its dependencies before simulation. The report observes this acceptance
separately from execution and the comparison. It binds the Markdown, actual
source bytes and configuration used, the bundled library, and the running
tool and captured native checker identities. These are execution observations.
Rendering documentation and invoking the QLT command remain separate operations.

Outcomes list classical bits in the order returned by the simulator. An empty
bit string represents a result with zero bits. Distributions require unique
keys of the same width, strictly positive finite probabilities, total
probability within `1e-9` of 1, and exactly the expected outcomes. Probability
differences up to `1e-9` are accepted. For either expectation, every requested
outcome must be present and match its probability (1 for `bits`). When
extra outcomes total at most `1e-9`, accept them only if the linked bounded
terminal calculation classifies each as exactly zero. If that calculation
is unavailable for these residuals, report `uncertain` and fail the example.
A known nonzero extra branch remains a mismatch. Actual endpoint roundoff up to
2⁻⁴⁰ above 1 is clamped to 1, as in the upstream runner. Zero classification
does not change the recorded observations.

The exact-zero profile requires a closed pure circuit with complete Z readout,
at most six quantum axes, six output bits and 2,048 original Raw operations.
The linked classifier also imposes its gate, work and arithmetic limits.
Classical constants, `not`, `xor` and `and` may combine readouts. A consumed
single bit may be discarded. The comparison replaces each such discard
with a Z measurement whose result is ignored, counting it toward the same
six-axis bound. The projection may express a checked one-bit X contract as
a primitive permutation if the exact matrix, including phase, agrees. Any
controls remain attached. For these operations, the same native checker must first
accept a separate circuit exposing every measurement. An output is exactly
zero only when every readout word producing it is exactly zero. Classical
branches, feedback and reset are outside this profile. Ordinary simulation and its
recorded observations always use the original accepted program.

The implementation accepts up to 64 runnable examples per invocation, up to
256 outcomes and 256 bits per outcome. The Qleisli named-entry bounds are
64 modules including bundled modules, 64 KiB per module, and 1 MiB for the
combined selected source and manifest inputs including bundled sources.
Named-entry preparation allows a depth of 16 and up to 1,024 calls.
Enclosing expressions and calls within bundled library functions count
toward these bounds. Expansion failures use `doc_test_limit` and show the
entry and a sample of its direct calls when available.
Managed examples therefore allow smaller modules and source sets than
`check` or `build`. Limit errors identify the selected module or input
total and the applicable limit. Simulation
uses 16 qubits, 256 ensemble components, 1,048,576 amplitude cells and
1,000,000 execution steps as separate ceilings.

JSON reports use the `qlirgo.result` version 2 envelope, with command
`doc-test` and an independently versioned `doctest_version` of 1 in the
result. Each selected example reports its document and line, entry,
expectation, combined source identity when captured, and the statuses of
verification, execution and comparison. The primary diagnostic location identifies the Markdown annotation. Inner diagnostic coordinates identify the captured file to which they belong when that file and its position can be established. Example coordinates are relative to their fenced file, and captured local modules and their manifests use qrate-relative paths. A completed simulation reports the
observed distribution even when it mismatches. Mismatch messages use the
annotation's expected bits or probabilities and rounded display probabilities,
with the difference and tolerance for out-of-range numeric comparisons.
The JSON result retains the original numbers. Invalid annotations,
compilation and checker failures, simulation failures and mismatches exit
with status 1. An invocation with no runnable examples succeeds and reports
`no_examples` without selecting a checker.

## Result schemas

Each envelope has exactly format, version, command, outcome, diagnostics and result. `qlirgo.result` uses version 2 for all commands, early errors, usage and version responses. `qlilint.result`, `qlifmt.result` and `qlidoc.result` retain version 1. Diagnostic and ToolIdentity shapes remain closed and unchanged. Diagnostics retain id/category/severity/primary/message/suggestion; locations retain path/start/end/line/column with original half-open UTF-8 spans and one-based Unicode scalar coordinates (CRLF counts once). Local paths remain relative and bundled source locations use `std://`. No lossy encoding or private stage path is permitted.

Success has no error diagnostics. Failure has at least one error diagnostic except denied-warning failure, which retains the warning diagnostics. Formatting differences in --check mode produce formatting_required with severity error. Explanatory message and suggestion text are not stable identifiers. Lint results include source_count, source_id, a qleisli_check step, and tool information (engine/version, linked Qleisli version, profile). Compiler rejection retains that input/tool binding with qleisli_check.status=failed; input capture or usage failure may have a null result. Steps have status passed/not_run/unavailable/failed and a reason. For qlilint's ordinary `qleisli_check`, nonempty inputs allow exactly `passed` with `reason=null` or `failed` with `reason="compiler_error"`; empty inputs allow exactly `not_run` with `reason="no_sources"`. Other failure reasons, including null, are rejected by qlirgo transport validation. A denied-warning result still includes the actual analysis result. Qlirgo lint also records its orchestrator identity and execution steps, and includes input_id when a qrate was captured. Build-output failures retain the captured input and source-check outcome.

For a nonempty [syntax-only lint request](#local-dependency-graphs),
`qleisli_check` must be `not_run` with reason `syntax_only`, even for parse
or edition errors. The parent validates the mode against its captured request.
Compiler diagnostics in this mode are limited to `parse`, `project` and
`limit`. They fail the command and leave the parent lint step
`not_run/compiler_error`. Empty sources retain `not_run/no_sources`.

After successful input/environment capture, check/build results retain
`effective_std` and `source_configuration_id` even when checking fails or the
source set is empty. Successful nonempty results include actual `native_decisions`;
empty and compiler-failure results use null. Early capture/configuration/tool
errors may have null result. Parent lint records its staged configuration ID,
not an independently measured child std inventory. The exact new metadata keys/types are in the [linked contract](linked-qleisli-030.md#native-checks-and-result-schemas), with its [digest domains](linked-qleisli-030.md#recorded-environment).

Qlirgo treats child-tool output as untrusted transport: validate the closed envelope and diagnostic/location shapes, format/version/command/outcome, command-specific diagnostic categories, tool/profile compatibility, exact same-release product version, actual selected executable digest, source_count/source_id binding, and exit/outcome consistency. Reject invalid JSON, unknown formats, malformed locations, truncated responses and process failures. Remap locations only against the captured source bytes. Selected tools run in a dedicated process group on supported Unix platforms, with a 30-second execution deadline, a 4 MiB stdout budget, and a 64 KiB stderr budget. Unexpected stderr, oversized output, I/O failures, and deadline expiry abort transport and terminate the process group, including descendants that inherited it. Cleanup remains armed after the direct child exits until response schemas, input/tool identities, diagnostics, and command-specific output invariants have been validated. Any transport rejection during that interval terminates remaining descendants even if they closed their output pipes; an accepted response disarms cleanup before parent-side source updates or artifact publication. Cancellable nonblocking pipe readers keep inherited descriptors from extending capture or cleanup beyond the deadline. Unsupported process-group platforms fail explicitly. Child stderr is handled as tool output, never mixed into JSON stdout. For all three companions an explicit executable path takes precedence, including an explicitly supplied relative path. Automatic lookup searches the resolved qlirgo executable's directory first, then a different launch directory verified to resolve to that image, then absolute PATH directories in order. Empty and relative PATH elements are ignored. A bare invocation name can establish a launch directory only through that absolute PATH search. A selected tool failure ends the operation.

The CLI handles SIGINT and SIGTERM during selected-tool execution and validation by rejecting the operation, terminating the group and cleaning up its private stages. A parent-owned temporary directory supplies the child's TMPDIR so ordinary child snapshots are also reclaimed after a timeout. A second signal, SIGKILL or a crash can prevent cleanup. See [executable identity](executable-identity.md) for recovery. Library entry points preserve the caller's signal policy.

Formatting results contain source_count, original source_id, qleisli_check, tool, formatted_source_id, changed_files, updated_files, check, and diff. Paths are sorted source-relative labels. changed_files identifies differences; updated_files identifies files actually written, and is empty for --check. Candidates must pass syntax, comment preservation, and doc-comment attachment validation. See the opt-in transformations and editor recovery rules below for their additional validation. Qlirgo adds orchestrator and input_id when a qrate was captured; it revalidates candidates on the private copy and source identity before applying changes. The formatter stages files in an owner-only directory under each affected source parent. It retains the directory and file descriptors, verifies the named objects immediately before rename, and uses the held directories for replacement. Cleanup checks the identity of each entry before removal. An application I/O failure retains updated_files so partial progress is explicit.

File formatting adds the exact selected `style` string when `--style` is supplied. Qlirgo passes the same selection to the child and validates that the candidate bytes agree with the requested style before applying changes. A captured file, a non-style command-line setting, or an editor request adds `format_config` with
`settings`, `origins` and `config_id`. The origins map contains one entry per
setting with value `default`, `file` or `command_line`. The file identity is a
framed `qlifmt.configuration.v1` digest of the exact captured bytes under the
label `qlifmt.toml`, or null if no file was used. Managed formatting validates
this metadata and recomputes the expected candidate against the same captured
settings. `qlifmt --print-config` uses command `fmt-config` with `toml`,
`format_config` and `tool`. File previews using `--emit=stdout` also have a
`formatted` field.

The `qlifmt - --format=json` response uses command `fmt-buffer` with the formatting fields, the effective `style`, and `formatted` containing the complete UTF-8 candidate. If formatting fails after capture, `formatted` and `formatted_source_id` are null. For `--check` with differences, the validated candidate and diff remain available with exit 1 and `formatting_required`. The input and candidate identities treat the buffer as one source named `stdin.qli`; this is also the label for diagnostics and changes. `updated_files` is always empty. Input capture failures have a null result.

With one `--line-range`, a bound result adds `line_range` with exactly
`requested` and `expanded`. Each line range is an object with integer
`start` and `end` in the original source. An unavailable expansion is
`null`. With `--edits`, a bound result adds `edits` with at most one object per disjoint expanded region (one region for the entire file).
Each object has exactly `start`, `end`, and `replacement`. The offsets are zero-based
UTF-8 byte offsets with an exclusive end. They never split a Unicode scalar
or a CRLF pair. The replacement is UTF-8 text. The changed slice is trimmed
at its common prefix and suffix where those boundaries allow. Applying it to
the captured bytes reconstructs the candidate identified by
`formatted_source_id`. An empty array means the source already matches
the candidate. An unavailable edit list is `null`. Both options retain the
existing envelope version and the `fmt` or `fmt-buffer` command. Each field
appears only when its corresponding option is supplied.

On failed child execution, qlirgo clears formatter `changed_files` and
`updated_files` to `[]` and `formatted_source_id` to `null`: the parent's candidate
validation did not establish those child claims. It similarly clears a failed
document child's `files` to `[]` and `artifact_path` to `null`. Transport schemas,
path safety, source/tool identities, diagnostics, status and exit validation still
apply to failed responses. These rules do not discard parent-validated formatting
differences in check mode or actual parent-side partial write progress.

Documentation results contain source_count, source_id, qleisli_check, tool, document_private_items, artifact_path, and a sorted files array of {path, sha256}. Qlirgo adds orchestrator and input_id and validates the exact file set, path safety, SHA-256 digests, and rendered content against frozen sources. The artifact_path is relative for default outputs; explicit standalone output may be an absolute path. Neither result contains verified=true.

Both results include `output_format` when explicitly selected. Standalone
`--stdlib` adds `bundled_std` with `version`, `edition`, and the
`manifest_sha256` of the raw embedded manifest. Its source ID binds the exact
embedded modules under their `std/<module>.qli` paths.

`artifact_path` identifies successfully published or identically reused
documentation. Publication conflicts, I/O failures and other rejected publication
attempts leave it `null`, in both qlirgo and standalone qlidoc results. A publication
failure may retain the inventory of independently rendered and validated candidate
files; it does not claim those files exist at the attempted destination.

## Lint settings and rules

Standalone `qlilint` reports the captured manifest name in compiler
diagnostics, including nested and legacy `Qargo.toml` files. Locations are
relative to the source root, with inherited configuration labelled at the
root. Managed linting checks manifest coordinates against the frozen TOML
bytes and maps them back to their actual project paths.

### Selecting and scoping rules

`qlilint` and `qlirgo lint` accept one explicit `--lint-config=PATH` or
`--lint-config PATH`. Relative paths are resolved from the invocation
directory. Parent directory aliases such as `/tmp` are resolved before the
directory is opened. The configuration file itself must be a regular file
and cannot be a symlink. The file must contain a UTF-8 JSON object, with objects for each
setting and scope. The tools capture its bytes
once for the invocation. Neither a qrate manifest nor discovery supplies a lint
configuration. Source-free qlilint commands take no lint arguments.

```json
{
  "version": 1,
  "settings": [
    {"kind": "group", "id": "complexity", "level": "warn"},
    {"kind": "rule", "id": "unused_import", "level": "deny"}
  ],
  "scopes": [
    {
      "module": "gates.qli",
      "function": "example",
      "reason": "Keep the explicit construction in this example.",
      "settings": [{"kind": "rule", "id": "double_inverse", "level": "allow"}]
    }
  ]
}
```

`settings` and `scopes` may be omitted at the top level. A scope names an exact
source-relative `.qli` path. The optional `function` key names one exact
function or meaning declaration. Structs and enums are outside this key's
scope. A selector naming only a type yields `missing_function` when reported.
Use a module setting for findings in a type declaration. The scope's
`reason` must contain non-whitespace text and its settings must be nonempty.
A function scope covers findings contained in that declaration's span. Module
imports are outside function scopes. Unmatched selectors apply nowhere.
Unknown fields, rules, groups, levels and schema versions, duplicate JSON
fields, duplicate targets within a settings list, and duplicate scopes fail
with `invalid_lint_config`, exit 1 and a null result.

For a managed qrate with `[source].root = "src"`, a diagnostic displayed at
`src/lib.qli` uses `"module": "lib.qli"` in the policy. A function-scoped
allowance in that module looks like this.

```json
{
  "version": 1,
  "settings": [{"kind": "rule", "id": "double_negation", "level": "warn"}],
  "scopes": [{
    "module": "lib.qli",
    "function": "negate_twice",
    "reason": "Keep this example of nested negation.",
    "settings": [{"kind": "rule", "id": "double_negation", "level": "allow"}]
  }]
}
```

Run `qlirgo lint --lint-config lint.json --report-unmatched-scopes`, or pass
the same options to `qlilint <source-root>`. The option requires an explicit
policy. After successful checking, successful syntax-only analysis or a
skipped check for an empty source set, the result includes `unmatched_scopes`. Each entry has `module` (the
source-relative selector), `function` (a name or null), and `reason`
(`missing_module` or `missing_function`). Entries are sorted by module
and then function, with module-only scopes first. An empty list means every
selector matched. A declared function matches even when it produces no
findings. Human output displays the unmatched selectors.
Report-only mode leaves the exit status to the checker and lint rules.
Both modes omit the field on compiler failure. The field appears only when
one of the options is selected.

For CI, select the strict mode with the same explicit policy.

```sh
qlirgo lint --lint-config lint.json --deny-unmatched-scopes
```

`--deny-unmatched-scopes` includes the same report and fails with exit 1
and error diagnostic `unmatched_lint_scopes` when the list is nonempty.
For an empty source set, selectors naming missing modules still fail in strict
mode and the Qleisli step remains `not_run/no_sources`. Select only one
unmatched-scope option per invocation. `--deny-warnings` can be combined
with either mode and applies to lint warnings independently.

Each rule begins at its catalog default. Global settings override defaults,
module settings override global settings, and function settings override
module settings. At each scope a rule setting overrides a group setting,
independent of list order. `allow` suppresses a finding, `warn` emits a warning,
and `deny` and `forbid` emit errors with category `lint` and fail the command.
An effective `forbid` at a broader scope retains its level for narrower
selectors. A narrower `deny` or `forbid` preserves the prohibition. A narrower
`allow` or `warn` conflicts with an inherited prohibition and fails policy
validation with `invalid_lint_config`, even when the selector has no match.
Validation compares each rule's effective settings after rule-over-group
precedence and applies to the complete captured policy. The final
`--deny-warnings` check fails on remaining warnings while retaining their
warning severity. Neither setting changes ordinary compiler diagnostics. A
compiler failure prevents lint evaluation.

A bound result for an explicit settings request has one additional field,
`lint_config_id`. It hashes the exact policy file as `lint-policy.json` using
the existing framed file digest with domain `qlirgo.lint-policy.v1`. The
configured result variant is accepted only for an explicit settings request.
The parent stages the immutable policy bytes and validates the child's
configuration ID, diagnostic levels, source and tool identities, and exit
status. A failed parent lint step uses reason `denied_lints` when the
configured levels produced a lint error, `denied_warnings` when
`--deny-warnings` found a remaining warning, or `unmatched_scopes` when
strict scope reporting alone caused failure. The `unmatched_lint_scopes`
diagnostic is included for strict scope failures even when a lint error or
denied warning supplies the step reason. Parent schema 2, child schema 1, diagnostic
objects, existing source IDs and manifest configuration IDs are preserved.
Human output explains the failed parent lint step and standalone warning
denial. Warning severities and exit status retain their existing meaning.
Without settings the previous closed result shape applies.

### Rule inventory

The original three rules default to warning. Suggestions are prose.

- unused_import: flag an ordinary private import only when there is no possible use in declaration bodies, meaning references, static parameters/arguments or capability requirements. Public reexports can be used externally and are never suggested for local unused-import removal. Conservative name matching intentionally retains imports under ambiguous shadowing.
- redundant_repeat_one: literal `power(op, 1)` in applied or static-argument form. Point to the complete operation constructor; the applied input is a separate AST child. Do not evaluate arithmetic or exponent counts.
- redundant_repeat_zero: literal `power(op, 0)` in applied or static-argument form. Point to the complete operation constructor. Arithmetic and exponent counts are outside this rule. Review whether zero is intentional and preserve evaluation of any applied input and the applicable operation checks.
- double_inverse: two adjacent `adjoint` constructors in static arguments or directly applied expressions. Point to the complete outer constructor of each pair, excluding the applied input. Three nested adjoints have two adjacent pairs with distinct spans.
- double_negation: two nested `not` expressions on `Bit`, in runtime or basis expressions. Point to the outer expression.
- needless_bool: a runtime `if` whose two statement-free branches yield opposite literal `Bit` values. Point to the whole conditional.
- absolute_paths: a module-qualified runtime, basis, or static natural call where the checked import resolves to the same declaration and no binder at the call site shadows the short name. Point to the qualified callee. The original declaration path and the exact written import path, including a reexport, qualify.
- eq_op: an `and` or `xor` Bit expression with the same name or literal Bit on both sides, in runtime or basis expressions. Point to the whole binary expression.
- bit_annihilator: a runtime or basis `and` with literal `0` on either side and a nonliteral operand on the other side. Point to the whole operation. The result is fixed and evaluation of the other operand must be preserved, including explicit quantum operations.
- bit_complement: a runtime or basis `and` or `xor` combining a bare local Bit name with the direct negation of that same name in either order. Point to the whole operation and report its fixed Bit result. Calls and other computed operands are outside this rule.
- bit_identity: a runtime or basis `and` with literal `1` or `xor` with literal `0` on either side and a nonliteral operand on the other side. Point to the whole operation. Keep the remaining operand's evaluation and any required parentheses.
- bit_xor_one: a runtime or basis `xor` with literal `1` on either side and a nonliteral operand on the other side. Point to the whole operation and suggest negating the other operand while evaluating it once.
- coherent_same_arms: a `qif` or `qmatch` with at least two arms, all naming the same operation with the same written path. Point to the whole coherent expression. Inline blocks, operation constructors, and different spellings of an operation are outside this rule. Review whether the repetition is intentional and preserve coherent control, input evaluation, and the returned owners.
- empty_static_fold: a `for static` or `qfor static` whose half-open range has equal literal natural bounds within the concrete unsigned 32-bit range. Point to the range. The result is the initial carry, whose evaluation and ownership transitions must be preserved. Symbolic bounds and arithmetic are outside this rule.
- if_known_bit_branch: a runtime `if` tests a local Bit name and a statement-free branch returns that name directly. Point to the returned name and report the Bit established by entering that branch. When both branches return the same simple result, `if_same_then_else` covers the conditional.
- if_not_else: a runtime `if` with a leading `not` on its Bit condition. Point to the conditional and suggest reversing the branches and using the inner condition.
- if_repeated_condition: a runtime `if` repeats the same local Bit name as the enclosing `if`. The inner `if` must be the direct result of one enclosing branch with no statements. Point to the inner condition and report the Bit value established by the enclosing branch. Preserve the selected inner block's statements and bindings.
- if_same_then_else: a runtime `if` whose two statement-free branches explicitly yield the same simple name, literal Bit, or unit value. Point to the conditional. The advisory asks to preserve evaluation of the condition.
- literal_bit_expression: a runtime or basis `not` with a literal Bit operand, or `and` or `xor` with two literal Bit operands. Point to the whole operation and report its literal result.
- literal_if_condition: a runtime `if` whose condition is literal `0` or `1`. Point to the condition and name the selected branch. Any simplification needs to preserve the selected block's statements and bindings.
- literal_match_scrutinee: an ordinary runtime or basis `match` whose selector is an explicit enum variant with the same written type path and variant name as an arm. Point to the selector. Preserve the selected arm's statements and bindings when simplifying.
- literal_static_arithmetic: addition, subtraction, or multiplication of two literal static naturals. Point to the operation and report its result when both operands and the result fit Qleisli's concrete unsigned 32-bit natural range. Compound operands, symbolic operands, overflow, and underflow are outside this rule.
- literal_static_if_condition: an `if static` whose operands are both literal natural numbers. Point to the comparison and name the selected branch for any of the six comparison operators. The rule leaves expressions involving arithmetic or parameters and predicates in `requires` clauses outside its scope.
- let_and_return: a runtime block whose last statement is an ordinary `let` with a simple name pattern and whose result is that name. Point to the returned name. Tuple patterns, mutable bindings, and transformed results are outside this rule.
- match_same_arms: an ordinary runtime or basis `match` with at least two arms, all explicitly returning the same simple name, literal Bit, or Unit. Runtime arms must be statement-free. Point to the whole match and preserve evaluation of the selector, including explicit quantum operations.
- nested_bit_repetition: a runtime or basis `and` or `xor` combining a bare local Bit name with a nested operation of the same kind. The nested operation must have two distinct bare local Bit operands, one matching the outer name. Point to the outer expression. The repeated Bit is redundant in `and` and cancels in `xor`.
- redundant_locals: an ordinary `let` that rebinds a visible runtime local to itself using a simple name pattern and a name initializer. Point to the whole statement.
- redundant_static_arithmetic: a static natural expression with `n + 0`, `0 + n`, `n - 0`, `n * 1`, or `1 * n` where `n` is a nonliteral natural expression. Point to the whole operation. The rule matches these forms directly from the syntax.
- redundant_static_comparison: an `if static` comparing a visible static natural name with itself. Point to the comparison and report its selected branch. Arithmetic, calls, and `requires` predicates are outside this rule.
- static_multiply_zero: a static natural multiplication with literal zero on either side and a nonliteral operand on the other side. Point to the whole operation. The result is zero after successful evaluation of the other operand. Preserve any required evaluation and checks.
- static_nat_zero_comparison: an `if static` comparing a visible static natural name `n` with literal zero in one of the forms `n >= 0`, `0 <= n`, `n < 0`, or `0 > n`. Point to the comparison and name the selected branch. Comparisons whose results depend on `n`, computed operands, and `requires` predicates are outside this rule.
- static_self_subtraction: a static natural subtraction with the same visible static natural name on both sides. Point to the whole operation and report the fixed result. Calls and compound operands are outside this rule.
- let_underscore_untyped: an ordinary `let _ = ...` that ignores a literal Bit or Unit, the result of a supported local classical Unit call, or the result of the bare `measure_z` or `discard` primitive. Point to the whole statement. The diagnostic names the classical result and identifies any explicit consumption of a quantum owner by the primitive. The wildcard itself performs no quantum disposal.
- let_unit_value: an ordinary named `let` whose initializer is a direct call to the bare `discard` primitive or to a local, nongeneric, nullary `classical fn` with explicit return type `Unit`. Point to the whole statement. The diagnostic distinguishes binding a classical Unit value from explicitly consuming a quantum owner. It asks to preserve the quantum transition and its evaluation order.
- single_arm_match: an ordinary runtime or basis `match` with one arm and a selector other than an explicit enum variant. Point to the whole match. Preserve evaluation of the selector, including any explicit quantum operation, and the selected arm's statements and bindings.
- unchanged_static_fold_carry: a `for static` or `qfor static` with an increasing literal range within the unsigned 32-bit natural range, a single named carry, and a statement-free body that explicitly yields that carry. Point to the yielded name. Preserve evaluation of the initial carry and any ownership transitions.
- unit_arg: an ordinary runtime call argument that directly invokes the bare `discard` primitive or a local, nongeneric, nullary `classical fn` with explicit return type `Unit`. Point to the argument expression. Describe the classical Unit passed to the callee, any explicit quantum consumption during evaluation, and the need to preserve argument evaluation order. A literal `()` is outside the rule's scope.
- unused_classical_parameter: an explicitly named `Bit`, `Bits`, or `Unit` parameter without a possible use in the function body. Point to the parameter name. An underscore prefix marks intentional non-use. Wildcards, destructured parameters, nominal types, and quantum owners are outside this rule. Same-spelling references and binders in the body conservatively suppress the lint.

The human rule catalog shows each rule's default level. Catalog 14 has 115
opt-in rules. Enable them individually or by group. For an operation on
equal literal Bits, `literal_bit_expression` takes precedence over `eq_op`
when their effective levels match. At different levels each rule applies
independently. Repeated names remain eligible for `eq_op`.
When both `unused_import` and `absolute_paths` are reported for the same
import, both suggestions recommend using the import's short name in the
reported calls. Their configured levels still apply independently.
When removing a leaf from a grouped import, remove any enclosing groups
left empty and the separating comma if present.

Do not cancel arbitrary gates, use floating-point equivalence, infer clean release, or claim algorithm correctness. Ordinary lint requires compiler acceptance. Syntax-only lint omits rules that require checked identities.

Catalog 14 marks the 35 rules that require checked identities with
`requires_check = true`. After a
successful parse of nonempty syntax-only input, `skipped_rules` lists
the sorted, unique IDs requested above `allow` by any configured rule or
group, including scoped settings. Scope matching is reported separately.
The parent validates the list against its captured policy. The lint status
covers the evaluated rules. Use `qlirgo lint --review` for checked coverage.
Syntax-only diagnostics have a 4032 KiB encoded budget, reserving 64 KiB
of the transport for metadata. An overflow returns a single `limit` error
and discards the incomplete findings.

The ownership-boundary lints use the captured module's declarations and resolved imports together with the lexical binding scope. A candidate bare primitive spelling must be unbound by both local and module names. Unsupported expression forms remain outside these rules. An attempt to ignore a live quantum owner, including `Q<Unit>`, is handled by ordinary compiler checking before any lint runs.

Possible uses include record field types, nominal constructors and exact match labels, all runtime/basis expression children, and both `qmatch` inputs and every arm operation or block. Enum variant and record field labels alone are not imported declaration uses.

Rule policy is exposed by qlilint --list-rules --format=json in a qlilint.result version-1 envelope with command=list-rules. Its result has exactly catalog_version (14), groups, promotion_policies, rules, and tool. Group and promotion-policy entries have exactly id and description. Each rule has exactly id, group, promotion, default_severity, requires_check, description, and rationale. A default of `allow` means no diagnostic is emitted by default. Rules are sorted by diagnostic ID. Catalog versioning is independent of product and result-envelope versions; incompatible catalog changes require a new catalog version. It contains no source binding, qleisli_check, or verification claim. Diagnostic IDs join to catalog IDs.

`qlilint --explain ID --format=json` returns a `qlilint.result` version-1 envelope with command `explain`. On success, the result has exactly `catalog_version`, `explanation`, and `tool`. The explanation has exactly `id`, `description`, `rationale`, `correction`, `example`, and `corrected_example`. The example is QLI source that triggers the rule. The corrected example shows a mechanical rewrite or is null when correction requires judgment. The ID, description, and rationale come from the same catalog entry used by `--list-rules`. The correction is the lint's default advisory suggestion. When reporting interacting findings, a diagnostic can give context-specific advice. Human output shows the same information, omitting a null corrected example. A successful human lint report includes a count when it reports warnings. An unknown ID has a null result and one usage diagnostic. The explanation carries executable identity and catalog metadata, with no source or checker result.

The idiom group covers local conventions, import hygiene, and stdlib idioms; complexity covers unnecessary syntax; resource covers advisory observations where ordinary values meet quantum ownership. A group never establishes Resource Safety. Promotion values are advisory (remains advisory, with no planned acceptance/theorem obligation), checker_candidate (may be retired when ordinary checking enforces the condition), and theorem_candidate (may be retired when a Qleisli theorem obligation covers it). Candidate status is a maintenance policy, not evidence or an acceptance condition. A future promotion must identify the covering checker diagnostic or theorem and its toolchain version in the catalog/release migration documentation before retiring a rule. This catalog has no such promotions yet.

| Rule | Group | Promotion | Reason |
| --- | --- | --- | --- |
| unused_classical_parameter | idiom | advisory | An unused classical parameter can indicate an overlooked input. |
| unused_import | idiom | advisory | Unused imports remain valid; removal is import hygiene. |
| redundant_repeat_one | complexity | advisory | A shorter spelling is optional; count-one repeat remains valid. |
| redundant_repeat_zero | complexity | advisory | Literal zero can indicate an unintended repetition count. |
| double_inverse | complexity | advisory | A shorter spelling is optional; nested inverses remain valid. |
| absolute_paths | idiom | advisory | An existing import can provide a shorter local call. |
| double_negation | complexity | advisory | Nested Bit negation can obscure the inner expression. |
| eq_op | complexity | advisory | Equal Bit operands can indicate a repeated name or value. |
| bit_annihilator | complexity | advisory | A fixed result can obscure evaluation of the other operand. |
| bit_complement | complexity | advisory | Combining a Bit with its complement gives a fixed result. |
| bit_identity | complexity | advisory | The remaining operand supplies the Bit and retains its evaluation. |
| bit_xor_one | complexity | advisory | A negation spells out the operation on the remaining Bit. |
| coherent_same_arms | complexity | advisory | Repeated operation names can indicate an omitted distinction between coherent arms. |
| empty_static_fold | complexity | advisory | An empty range leaves the initial carry as the result. |
| if_known_bit_branch | complexity | advisory | Entering the branch establishes the value of the tested Bit. |
| if_not_else | idiom | advisory | A positive Bit condition can make branch order easier to follow. |
| if_repeated_condition | complexity | advisory | The enclosing branch already determines the repeated Bit condition. |
| if_same_then_else | complexity | advisory | Matching branch results can indicate a repeated branch. |
| literal_bit_expression | complexity | advisory | A Bit literal can express the result directly. |
| literal_if_condition | complexity | advisory | A literal always selects the same runtime branch. |
| literal_match_scrutinee | complexity | advisory | An explicit variant selects its matching arm. |
| literal_static_arithmetic | complexity | advisory | The computed natural literal can express a fixed arithmetic result. |
| literal_static_if_condition | complexity | advisory | A comparison of literals always selects the same static branch. |
| let_and_return | complexity | advisory | The initializer can appear directly as the block result. |
| let_underscore_untyped | resource | advisory | A wildcard can ignore a classical result, while an explicit operation accounts for its quantum input. |
| let_unit_value | resource | advisory | Binding a classical Unit and consuming a quantum owner are separate operations. |
| match_same_arms | complexity | advisory | Equal simple results can indicate redundant arm selection. |
| needless_bool | complexity | advisory | Opposite literal branches can be expressed with the condition. |
| nested_bit_repetition | complexity | advisory | Conjunction can omit a repeated operand and xor can cancel it. |
| redundant_locals | idiom | advisory | A local binding already supplies the same name. |
| redundant_static_arithmetic | complexity | advisory | A natural expression can omit arithmetic with an identity literal. |
| redundant_static_comparison | complexity | advisory | Comparing a static natural name with itself yields a fixed result. |
| static_multiply_zero | complexity | advisory | Multiplication by zero leaves a fixed result after the other operand evaluates. |
| static_nat_zero_comparison | complexity | advisory | Every static natural is at least zero. |
| static_self_subtraction | complexity | advisory | Subtracting a natural from itself yields zero. |
| single_arm_match | complexity | advisory | A single exhaustive arm still requires preserving selector evaluation. |
| unchanged_static_fold_carry | complexity | advisory | Returning the carry each time leaves the initial value as the result. |
| unit_arg | resource | advisory | Evaluating a classical Unit argument can involve an explicit quantum operation. |

Possible future proofs of repetition or inverse identities do not make these style preferences theorem obligations.

#### Catalog 11 additions

The 16 rules below are opt-in advisory rules. The three existing default
warnings keep their levels. Bit algebra rules that repeat or remove a
reference require a visible local Bit name at each relevant occurrence.
Runtime and basis expressions share the same Bit operation tests.

| Rule | Finding |
| --- | --- |
| `bit_factor_common_operand` | An xor of two conjunctions with one common local Bit and two distinct other local Bits. It is equivalent to one conjunction with the xor of the other Bits. |
| `bit_mixed_absorption` | `a and (a xor b)` or `a xor (a and b)` with distinct local Bits, in either operand order. The result is `a and not b`. |
| `bit_nested_complement` | `a and (not a and b)` with distinct local Bits, in either operand order. The result is zero. |
| `bit_xor_negated_operands` | An xor with two directly negated operands. Preserve both inputs and their left-to-right evaluation. |
| `if_bit_xor` | A local Bit condition chooses between a different local Bit and its negation in statement-free runtime branches. |
| `if_fixed_bit_result` | Statement-free runtime branches return the same fixed Bit because they read or negate the local Bit condition. A branch can also return a literal. |
| `immediate_record_projection` | A field is read directly from a record whose written field values are names or Bit or Unit literals. Preserve all evaluated fields and ownership transfers when revising the expression. |
| `nested_literal_static_arithmetic` | An arithmetic tree of literals includes a nested operation and every intermediate step succeeds in checked unsigned 32-bit arithmetic. The rule reports the resulting value once on the outermost eligible tree. |
| `single_iteration_static_fold` | A `for static` or `qfor static` has literal bounds with upper equal to lower plus one. Point to the range. An unchanged carry is reported by its own rule. |
| `static_affine_comparison` | An `if static` compares two sums of the same visible Nat name and literal offsets. The selected branch is conditional on both sums being defined. Preserve overflow checks. |
| `static_if_same_result` | Both statement-free static branches return the same name, Bit literal, or Unit. Preserve evaluation of the predicate and its checks. |
| `static_nat_upper_bound_comparison` | An `if static` compares a visible Nat name with `4294967295` using `n <= max`, `max >= n`, `n > max`, or `max < n`. Other operators can depend on `n`. |
| `static_repeated_addend` | A visible Nat name is added to itself. Multiplication by two retains the checked overflow boundary. |
| `unused_static_fold_index` | The index has no possible use in its fold body. Point to the index name. |
| `unused_static_local` | A `static let` name has no possible use before its scope ends. Point to the declared name. |
| `unused_static_parameter` | A static parameter has no possible use in the declaration's signature, requirements, or body. Point to the parameter name. |

The unused static rules belong to the idiom group. They accept an underscore
prefix as an explicit indication of disuse and conservatively suppress
findings when another binding or reference with the same spelling is visited.
The other new rules belong to the complexity group.

#### Catalog 12 additions

The 22 additions are advisory and default to `allow`. The three default
warnings keep their levels. A policy that enables a whole group also enables
that group's new rules. Every finding refers to the original QLI bytes.

| Rule | Group | Finding |
| --- | --- | --- |
| `bit_complemented_conjunctions` | complexity | Two conjunctions share a bare local Bit and test opposite values of a different bare local Bit. Their xor equals the shared Bit. |
| `bit_duplicate_conjunction` | complexity | Two conjunctions of the same pair of distinct bare local Bits cancel in xor, regardless of operand order. |
| `bit_xor_shared_operand` | complexity | The outer xor combines two xor pairs with a shared bare local Bit. A pair must contain two distinct Bit names. Shared Bits cancel. |
| `finish_unit_round_trip` | resource | An unshadowed `finish(unit(()))` creates and consumes a zero-axis owner. |
| `fresh_bit_immediately_consumed` | resource | An unshadowed `measure_z` or `discard` directly consumes the output of the checked standard definition `std::state::init0`. The qualified path, a resolved import, and the implicit prelude spelling qualify. |
| `if_bit_mask` | complexity | A local Bit selects between a different bare local Bit and literal zero in statement-free runtime branches. The result is a conjunction with the condition or its negation. |
| `if_complemented_condition` | complexity | A statement-free runtime branch ends in an `if` whose condition is the negation of the tested local Bit. Point to the inner condition and name its established value. |
| `let_tuple_and_return` | complexity | The block's last `let` destructures a tuple and the block returns the same binding names in the same shape and order. Point to the returned tuple. |
| `match_variant_identity` | complexity | At least two arms of an exhaustive runtime or basis match immediately return their respective written label variants. A selector written as a variant uses the literal-selector rule. |
| `merge_adjacent_imports` | idiom | Consecutive ungrouped use statements have the same parent path and visibility with only whitespace between them. Point to the complete run. |
| `redundant_unit_statement` | complexity | An expression statement consists solely of a Unit literal. |
| `shadowed_by_literal_binding` | idiom | An ordinary named `let` initialized by a Bit or Unit literal hides a visible runtime binding. An underscore-prefixed name is outside the rule. |
| `single_member_import_group` | idiom | A braced use statement has only one leaf. Point to the use statement. |
| `split_join_round_trip` | resource | Unshadowed `split` directly separates the owners passed to unshadowed `join`. Preserve evaluation order and both owners when simplifying. |
| `static_factor_common_nat` | complexity | A sum adds two multiples of the same visible Nat. Both literal factors exceed one and their sum fits the checked unsigned 32-bit range. |
| `static_offset_cancellation` | complexity | Addition and subtraction of the same nonzero literal offset recover a visible Nat when the intermediate value is defined. Preserve overflow and underflow checks. |
| `static_shifted_comparison` | complexity | An `if static` compares a visible Nat with the same Nat plus or minus a nonzero literal offset. The branch is fixed when the shifted value is defined. |
| `symbolic_empty_static_fold` | complexity | A `for static` or `qfor static` uses the same visible Nat for both bounds. Preserving the initial carry includes evaluating it once. |
| `symbolic_single_iteration_static_fold` | complexity | A static fold uses the bounds `n..n + 1` or `n - 1..n` for a visible Nat. The range has one iteration whenever both bounds are defined. |
| `trivial_static_requirement` | idiom | A `requires` predicate compares two in-range Nat literals and always holds. Point to the comparison. |
| `unchanged_static_tuple_carry` | complexity | A nonempty literal-range static fold reconstructs its tuple carry with the same binding names, order and shape in a statement-free body. This takes precedence over the single-iteration range finding. |
| `unused_classical_local` | idiom | An ordinary named `let` is never read within its lexical scope. Eligible initializers include a Bit or Unit literal, a Bit operation, another eligible local binding, a known classical Unit call, or an unshadowed `measure_z` or `discard` call. Underscore-prefixed names are excluded. Any initializer effects must be preserved. |

Bit patterns apply to runtime and basis expressions wherever the syntax
is shared. A tuple pattern must reconstruct every matched component.
Permuted components and wildcard patterns fall outside the tuple rules.
The resource rules recognize specific checked calls and report advisory metadata.

#### Standard gates, Bit disjunctions, and static comparisons

These six advisory rules default to `allow` in catalog 12. Standard gate
patterns recognize a canonical qualified path, a checked import of that
bundled declaration, or an unshadowed name from the implicit prelude.

| Rule | Group | Finding |
| --- | --- | --- |
| `adjoint_of_standard_involution` | complexity | An applied or static adjoint names the bundled X or Z as its operand. Point to the gate name. Both gates are their own exact adjoints. |
| `if_bit_or` | complexity | A statement-free runtime conditional tests a local Bit and returns either literal one or a different bare local Bit. The result is a disjunction of the other Bit with the condition or its negation. |
| `power_of_standard_involution` | complexity | An applied or static power repeats a named bundled X or Z with a literal natural count greater than one. Report whether the count is even or odd. Preserve input evaluation and ownership when reviewing the operation. |
| `redundant_standard_identity` | complexity | A direct call to the bundled identity passes one quantum input through unchanged. Point to the whole call. |
| `reflexive_static_requirement` | idiom | A `requires` predicate compares the same visible static Nat using `==`, `<=`, or `>=`. Point to the predicate. |
| `scaled_static_comparison` | complexity | An `if static` compares two visible static Nat names each multiplied by the same literal greater than one. The ordering agrees with the unscaled names when both products are defined. Preserve any needed overflow checks. |

#### Bit selection and consecutive gate applications

Both rules default to `allow` in catalog 12 and point to the whole expression.

| Rule | Group | Finding |
| --- | --- | --- |
| `bit_conditional_select` | complexity | In a runtime or basis expression, two conjunctions under xor select between distinct bare local Bits using `s` and `not s` as guards. The guards and both values are distinct bindings. A conditional expresses the same result. When both values are the same Bit, `bit_complemented_conjunctions` applies. |
| `repeated_standard_involution` | complexity | Report each maximal run of two or more directly nested applications of the same bundled X or Z once at the outermost call. An even count gives the identity and an odd count leaves one gate. Preserve the innermost input and its evaluation. User-defined functions and different gates are outside the rule. |

#### Phase gates, readout and two-Bit comparisons

These ten additions to catalog 12 default to `allow`. The
[example policy](qlilint-phase-and-bit.json) enables these ten as warnings
and leaves every other rule at its default. From the repository root, try
`qlilint path/to/source --lint-config docs/qlilint-phase-and-bit.json`.

The gate patterns
require a checked reference to the named bundled function. They recognize
direct qualified names, resolved imports (including re-exports), and the
unshadowed implicit prelude where applicable. The primitive calls must be
unshadowed. The rules do not follow assignments, infer custom gate matrices,
or rewrite source. Suggestions preserve evaluation of the original input.

| Rule | Group | Finding |
| --- | --- | --- |
| `adjoint_of_standard_phase` | complexity | An applied or static adjoint of S, Sdg, T or Tdg has a named inverse. Highlight the operand. |
| `power_of_standard_phase` | complexity | A literal power of one of these four gates with count greater than one reduces to a single named phase gate or identity. Highlight the constructor. For example, T to the third power has no such name and is skipped. |
| `inverse_standard_phases` | complexity | Directly nested S and Sdg, or T and Tdg, cancel in either order. |
| `repeated_standard_phase` | complexity | Report each maximal run of two or more nested calls to the same S, Sdg, T or Tdg once. Combine eighth turns modulo eight and suggest the identity or a sequence of at most two gates. |
| `repeated_hadamard` | complexity | Report each maximal run of two or more nested primitive Hadamard calls once at the outermost call. State the count and result. Even counts give the identity and odd counts leave one Hadamard. |
| `hadamard_conjugation` | complexity | Two primitive Hadamards directly enclose standard X or Z. The result is Z or X respectively. |
| `phase_on_fresh_zero` | resource | Standard Z, S, Sdg, T or Tdg directly wraps standard `init0()`. All fix the fresh zero with coefficient one. |
| `phase_before_z_measurement` | resource | Primitive `measure_z` directly consumes one of these five phase gates. Review whether a basis change is missing. The observation concerns Z probabilities only. |
| `bit_equality_products` | complexity | The xor of two conjunctions tests the all-zero and all-one assignments of the same two distinct local Bits. |
| `bit_inequality_products` | complexity | The xor of two conjunctions tests the two unequal assignments of the same two distinct local Bits. |

The nested calls, readout and product tests highlight the entire expression.
Product tests apply to runtime and basis expressions, accept either operand
order, and require each factor to be a bare local name or its single negation.
The phase calculations use exact eighth turns. Existing X and Z involution
rules retain priority for their original patterns. A group-level policy
that enables `resource` or `complexity` also enables the new members.

#### Single-wire gates in context

The [gate policy](qlilint-gate-context.json) enables six advisory rules as
warnings. Each defaults to `allow` in catalog 12. A group setting also covers
new members. These checks use the same name resolution and direct call
boundaries as the other gate rules and highlight the complete expression.
The input must be evaluated once, preserving its ownership and effects.

Let D be one of the bundled Z, S, Sdg, T and Tdg gates, with diagonal
entries 1 and w. X denotes the bundled bit flip. The scalar w is part of
the operation and can appear as a relative phase under coherent control.

| Rule | Group | Finding |
| --- | --- | --- |
| `mixed_standard_phases` | complexity | Combine a maximal mixed phase run modulo eight, including equal or inverse neighbors within the run. Totals of three and five eighth turns use two gates when that shortens the run. Pure repetitions and alternating inverse runs use their own rules. |
| `phase_sandwich` | complexity | D(X(D(q))) equals X(q) multiplied by w. Both phase gates must be the same. |
| `x_conjugated_phase` | complexity | X(D(X(q))) equals the inverse of D applied to q and multiplied by w. Report the inverse and the scalar. |
| `x_on_fresh_plus` | resource | X fixes the positive eigenstate prepared by primitive H on a fresh standard zero. |
| `x_before_z_measurement` | resource | A primitive Z measurement directly consumes X. The result is the complement of measuring its input in Z. |
| `gate_before_discard` | resource | A primitive discard directly consumes primitive H, X or D. A local unitary on the discarded wire leaves the reduced state of retained wires unchanged. Preserve the discard itself. |

Report each maximal alternating inverse run once, including the remaining
gate for an odd run. For overlapping phase runs, involutions, conjugations
and sandwiches, select the strongest enabled policy level first. At equal
levels, prefer the outermost run, then the longest run at that start.
A run on either side of a three-gate pattern competes only if the two
share a gate. An allowed rule never hides an enabled finding.

Readout and discard observations apply only at the specified consuming call.
A basis change or a user-defined operation in between falls outside the rule.
For example, `measure_z(h(x(q)))` does not trigger `x_before_z_measurement`.

#### X-basis readout, fresh one and Bit masks

The [readout and masks policy](qlilint-readout-and-masks.json) enables
six opt-in advisories. All six default to `allow`, honor group and scope
settings and highlight the complete expression. The three gate rules
require checked standard names and unshadowed primitives, including the
Hadamard and measurement. Only directly nested calls qualify.

| Rule | Group | Finding |
| --- | --- | --- |
| `x_before_x_measurement` | resource | In `measure_z(h(x(q)))`, X preserves the X readout and the conditional state on retained wires. |
| `z_before_x_measurement` | resource | In `measure_z(h(z(q)))`, Z exchanges the X readout labels. Keep one measurement of the input and complement its classical result. |
| `phase_on_fresh_one` | resource | In `D(x(init0()))`, D is Z, S, Sdg, T or Tdg. Report its exact scalar on the one component. Preserve the scalar under coherent control. |
| `bit_conflicting_products` | complexity | In `(a and b) and (not a and c)`, the masks require opposite values of a. Each product uses two distinct local names, each optionally negated once. |
| `bit_repeated_pair` | complexity | Both operands of `and` compute the same conjunction or the same xor of two distinct bare local names, in either order. |
| `bit_xor_nested_complement` | complexity | An xor of a local Bit with a nested xor containing its complement and a different bare Bit equals the negation of that other Bit. The negation may instead occur on the outer Bit. |

The Bit rules accept either operand order at each binary node in runtime
and basis expressions. Calls, literals and computed leaves are excluded.
Syntax-only lint can report these structural patterns. It skips the three
gate rules because they require checked identities. A readout observation
applies to that measurement only. Rewriting a coherent gate sequence
requires preserving its full action, including phase.

#### Reset, readout and parity

Catalog 14 adds the twelve advisory rules in the
[reset and parity policy](qlilint-reset-and-parity.json). All default
to `allow` and highlight the whole expression. The four Bit rules work
on runtime and basis syntax. Each inner pair reads two distinct local
names, each optionally negated once. Operands may appear in either order.
Calls, constants and computed leaves fall outside these rules.

| Rule | Group | Finding |
| --- | --- | --- |
| `bit_masked_parity` | complexity | A product combined by `and` with a parity of the same two names gives zero if the parity excludes the product, or the product itself otherwise. |
| `bit_product_xor_parity` | complexity | Combining the same product and parity by `xor` gives the inclusive disjunction of the product literals or its complement. |
| `bit_opposite_parities` | complexity | Two parities on the same names with an odd number of polarity changes give zero under `and` or one under `xor`. |
| `bit_overlapping_products` | complexity | Two products joined by `and` share one literal with the same polarity. Require three distinct names. |

For example, `(a and b) xor (a xor b)` is `not (not a and not b)`.
Changing the parity to `not a xor b` complements that result. A product
has exactly one satisfying assignment, so evaluating the parity there
determines whether the mask keeps or excludes it.

The other eight rules require checked identities. Match only direct,
unspecialized calls to the indicated bundled definitions or unshadowed
primitives. Here `reset` denotes `std::state::reset`, which discards the
incoming owner and prepares an independent zero. Preserve evaluation
of the input exactly once, including the discard of any incoming owner.

| Rule | Group | Finding |
| --- | --- | --- |
| `reset_on_fresh_zero` | resource | `reset(init0())` replaces a fresh standard zero with another. |
| `repeated_reset` | resource | Report the outermost call of a direct run of two or more resets. One reset still consumes the input. |
| `gate_before_reset` | resource | A primitive H or bundled X, Z, S, Sdg, T or Tdg acts only on the wire that reset discards. |
| `discard_after_reset` | resource | `discard(reset(q))` can discard the original input directly. |
| `measure_after_reset` | resource | `measure_z(reset(q))` always reads zero. To keep that result, discard the original input before returning zero. |
| `scalar_before_observation` | resource | A direct `global_phase_eighth` or its direct adjoint feeds `measure_z`, `discard` or reset. The unconditional scalar cancels in each observed branch. |
| `hadamard_between_paulis` | complexity | Both `x(h(z(q)))` and `z(h(x(q)))` equal `h(q)` with exact phase. The outer gates must differ. |
| `pauli_before_y_measurement` | resource | In `measure_z(h(sdg(P(q))))` or `measure_z(h(s(P(q))))`, bundled X or Z for P complements the label. Retain the same phase gate, Hadamard and measurement. |

The Hadamard and Y readout patterns participate in the gate overlap
policy above. H after Sdg reads Y and H after S reads −Y. Changing the
phase convention also changes the labels. No rule removes a scalar
inside a control, infers a clean owner or supplies an automatic repair.

## Formatting and documentation

The linked beta syntax includes the leading `#![no_implicit_prelude]` module header, transparent `pub use` reexports and root-qualified ordinary references. Formatting preserves their tokens, header and attached comments; the header stays on its own line. Documentation renders the explicit opt-out and original public reexport paths/comments as syntax metadata, without claiming visibility, ownership or mathematical verification. This is minimum linked-syntax compatibility; no new qlilint rule, rule identity or product/schema version is added.

### Standard layout and preview modes

`standard` is the default in v0.2.6. The layout uses four-space indentation
and targets 100 Unicode scalar values per line. Indivisible syntax tokens
and comments can exceed the target. Each record field, enum member and
ordinary or coherent match arm has its own line. Grouped imports that fit
on one line stay compact. Groups containing comments or exceeding the
line width span multiple lines. Both styles put spaces around static
angle comparisons and preserve the nesting of type arguments and the
written order of fields and arms. Use `--style=legacy` for the previous
default, including the static comparison corrections. Layout selection
is independent of the Qleisli edition.

Standard formatting retains one blank line at existing breaks after the
module header and between items, statements and comments. A selected range
keeps blank separator lines at its edges. Blank lines immediately inside braces are removed.
Closure bars and static ranges use `|value|` and `0..n`. Legacy formatting
removes blank lines. For signatures and recognized named calls that exceed
the width target, standard formatting prioritizes breaks between parameters
and arguments. Automatically wrapped parameters and return type
continuations are indented two levels to distinguish them from the function
body. Closure parameters stay together at argument boundaries. An opening
body brace stays with the preceding signature or continuation. A long
`requires` clause starts before its keyword with two levels of continuation
indentation. The first predicate stays with the keyword, and subsequent
predicates start on continuation lines. Individual types, predicates and
arguments that exceed the width target may wrap at inner token boundaries.
Fit decisions count the same token spelling and spaces used in the output,
including spaces around static comparisons and the attached opening brace.
A nested block uses one indentation level for its body, including inside a
tuple or call. Trailing comments stay with their preceding code. After a
block-opening brace or a semicolon, the next statement starts on a new line
even when a block comment follows the delimiter. Other inline block comments
between tokens stay on the same line when they fit. A token wrapped just
after an inline block comment uses the normal line-start indentation.

Standalone `qlifmt` accepts one directory, one or more regular `.qli`
files, or one input `-` for stdin. Explicit file lists accept up to 4096
distinct files, with labels relative to their common parent. Multiple paths
to the same file are rejected. Each source
and candidate has a 1 MiB limit. The combined limit is 16 MiB. Exceeding
the input limit produces `limit` and exceeding the candidate limit
produces `format_candidate_limit`. Layout enforces the limits before each
append, including the intermediate layout for line selections. The formatter parses every file and
validates all candidates before performing writes. Syntax-valid code can
be formatted independently of type or ownership checking.

- `--emit=files` applies validated candidates to filesystem inputs. With
  `--backup`, each changed file receives a sibling backup with `.bk`
  appended to its name. Backups contain the original captured bytes.
  A preexisting backup for any changed file aborts before the first write.
  If source replacement fails after a backup was created, the backup may
  remain and the file is omitted from `updated_files`.
  Replacement requires a single hard link and a writable regular file
  owned by the effective user with owner write permission. The formatter
  checks all changed files before writing and revalidates the source bytes,
  file state and ancestry after executable verification and backup sync,
  immediately before replacing each file. A concurrent write in the final
  check-to-rename interval remains possible. Atomic replacement preserves
  read, write and execute bits, uses normal group and ACL inheritance, and
  discards file-specific ACLs and extended attributes.
- `--emit=stdout` prints the validated bytes for one file or buffer. Stdin
  uses raw stdout by default. The synthetic label `stdin.qli` names the
  buffer in diagnostics and identities. Stdin performs no source discovery.
- `--emit=diff` emits a complete unified patch against the captured source
  bytes. Its lines preserve LF and CRLF and use the unified patch marker for
  a missing final newline. An unchanged candidate emits an empty patch.
  JSON returns the patch in `diff`. Both candidates exit 0 in patch mode.
  Combining with `--check` uses its exit-status rules.
- `--check` reports differences with exit 1 and `formatting_required`. The
  default check diff annotates line endings and marks truncation at 64 KiB.
  Combine `--check` with `--emit=diff` to get the complete patch with check
  exit status. Invalid syntax uses the compiler diagnostic `parse`.
  Invalid settings use `invalid_format_config`.
- `--files-with-diff` (or `-l`) previews changed paths in sorted order.
  Combining it with `--check` keeps the check exit status. Combining it with
  `--emit=diff` is a usage error. `--color=auto`
  colors a human check diff only on a terminal. `always` and `never`
  override it. Unified patches contain no terminal color codes.
  `--verbose` (or `-v`) reports the source count on stderr. `--quiet`
  (or `-q`) suppresses the ordinary success summary.

Preview modes leave all source files untouched. Human diagnostics go to
stderr and raw stdout is empty on formatting failure. Machine output
always uses the JSON envelope when `--format=json` is supplied.

### Formatter configuration

Use `--config=PATH` to select an explicit UTF-8 TOML file up to 64 KiB.
Both configuration files and `--config-option` assignments use the manifest
nesting limit of 64 before TOML decoding. Deeper input produces
`invalid_format_config`.
Without it, `qlifmt` looks for `qlifmt.toml` or `.qlifmt.toml` in the
selected directory, a single file's parent, or the common parent of
explicit inputs. `qlirgo fmt` discovers settings at its selected source
root. Discovery stops at that directory. Managed discovery uses the captured
qrate files and their absences. An explicit config inside a declared root
also uses the captured bytes. External config files are captured separately. Explicit configuration paths resolve parent aliases before the anchored read. The selected file itself must be a regular file without a symlink. Two configuration files there
are an error. Stdin uses an explicit file if requested.

The built-in defaults are applied first, followed by the captured TOML file
and repeated `--config-option=KEY=VALUE` arguments. Values follow TOML
syntax. `--style` is a shortcut for the same setting. Duplicate
command-line keys and unknown or invalid settings are errors. Use
`--print-config=default` for the defaults, `current` for all resolved
settings, and `minimal` for values differing from the defaults.

| Setting | Default and scope |
| --- | --- |
| `style` | `standard`, or `legacy`. |
| `max_width`, `tab_spaces`, `hard_tabs` | `100`, `4`, `false`. Width accepts 20 to 400. Indentation accepts 1 to 16 columns per level. |
| `newline_style` | `preserve` uses the first newline in layout whitespace, or LF if none exists. `lf` and `crlf` select layout line endings. Content inside block comments is always preserved. |
| `use_small_heuristics` | `true`. Set to `false` to disable compact imports and the optional width heuristics in standard style. |
| `fn_call_width`, `fn_params_layout` | `0` and `tall`. Recognized named calls wrap their argument list when it would cross `max_width`. A positive call threshold can also wrap lists at a smaller width. `tall` wraps parameters when the list would cross `max_width`, `vertical` always puts each parameter on a separate line, and `auto` uses ordinary token wrapping for parameters. `compressed` is an alias for `auto`. |
| `struct_lit_width`, `chain_width` | `0` and `0`. Positive thresholds enable compact record literals with simple field values and break long runs of named field accesses. |
| `single_line_if_else_max_width` | `0`. A positive threshold allows a runtime conditional with one expression in each branch on one line when it fits the threshold and line width. |
| `single_line_fn_max_width` | `0`. A positive threshold allows an uncommented single-expression function body to stay on the signature line when the body and line fit their respective widths. |
| `disable_all_formatting` | `false`. When enabled, the formatter still checks syntax and returns the captured bytes. |
| `reorder_imports`, `remove_nested_parens`, `match_block_trailing_comma` | Each defaults to `false`. Enable each transform independently. |
| `print_misformatted_file_names` | `false`. In `qlifmt` and `qlirgo fmt`, list changed paths on human stdout during file writes or checks. |

An optional width accepts zero through `max_width`. The four optional
widths and explicit parameter layout apply to standard style. With token transforms disabled, syntax tokens, comment bytes and order, and
doc-comment attachment are preserved.

### Opt-in token transformations

`reorder_imports` sorts a single private, uncommented
`use std::gate::{...};` group by name. The file must opt out of the
implicit prelude and have no other imports. The names must be distinct
public exports of the linked bundled module, with no collision with local
top-level declarations. Candidate validation compares imported paths and
documentation attachment. Reexports and groups with documentation stay
in their written order.

`remove_nested_parens` removes redundant layers around an uncommented
atomic name or bit literal that is the result of a supported function
body. It preserves one grouping pair and checks the reparsed atom and
documentation. Tuples, unit and compound expressions retain their
parentheses. A rewrite candidate that fails an eligibility or preservation
check can produce `format_transform_skipped`. Already compliant sources
and sources without a rewrite candidate are quiet. Use `--emit=diff` or
`--check` to inspect the changes. Editor line ranges use layout formatting
only.

`match_block_trailing_comma` adds the optional comma after the last explicit
block arm of `match` and `qmatch`. Commas between arms are already required.
The `qif` grammar requires the closing brace directly after the final arm
and retains that form. An intervening comment prevents insertion and yields a
diagnostic. The candidate must reparse with the same attached documentation.

### Editor selections and byte edits

`qlifmt` accepts up to 64 disjoint occurrences of `--line-range=START:END` (also `--line-range START:END`)
for a single .qli file or stdin. A directory with any single-source option
is a usage error before its contents are read. Both endpoints are inclusive,
one-based physical line numbers. LF and CRLF each advance one line. Empty
input has one empty line, and a final newline starts an empty last line.
Reversed, zero, malformed, duplicate and overlapping ranges are usage errors. Input order is immaterial. A range
beyond the captured line count fails with `invalid_line_range` before syntax
parsing.

The formatter parses the complete source. A selection fully within ordinary
body statements isolated on their own physical lines expands to those
statements. Other selections expand to intersecting top-level declarations,
import statements, the module header, their attached documentation and
multiline comments. Units sharing a physical line expand together. Selected lines
containing only layout whitespace may be removed. The formatter preserves
all bytes outside the expanded lines, including mixed line endings on
untouched lines. It validates the complete resulting source for syntax,
token and comment preservation, and documentation attachment.

A successful selection records `selection_file` and `selection.requests` in
ascending source order. Each request has `requested` and `expanded` line
ranges and a structural `reason`. The values are `complete_statement`,
`attached_documentation`, `complete_comment`, `whitespace` and
`complete_syntax_unit`. Intersecting expansions merge, including a later
request that expands backwards. `selection.regions` records each resulting
`lines` range and its `original` and `formatted` half-open UTF-8 byte
ranges with `start` and `end`. All regions use one syntax tree and one layout.
Apply edits from highest original offset to lowest. Select the mapped
regions in the new text for the next check.

`selection_summary` counts `requests`, `regions`, `edits`, `requested_lines`
and `extra_lines` covered by expansion. Extra lines may already match.
`--check --summary` prints these counts for CI. It keeps the check exit
status. `--emit=diff` produces the complete unified patch from the same
candidate and can accompany `--edits --format=json`.

A fully parsed file selection returns `preview_id`. Its domain
`qlifmt.preview.v1` binds the selected path, parent directory identity,
captured source ID, tool identity, raw configuration ID, resolved settings,
origins and sorted ranges. Use `--apply-preview=ID` with the same file,
settings and ranges to recompute the candidate and explicitly write it.
This option is required for writes with multiple ranges. A changed request
returns `stale_preview` and instructions to preview the file again. Config
and source checks run again before replacement. Buffer IDs do not authorize
file writes. A recovered selection cannot issue an apply ID. The formatter
only accepts individual source paths here and never follows qrate references.

`--edits --format=json` previews a single file or buffer and leaves
`updated_files` empty. It can be used with a selected line range or for the
whole file. Combining it with `--check` retains the validated edits on exit 1
when formatting is needed. A file range without either preview flag uses
the existing atomic file replacement and stale-input checks.

With one `--line-range` and `--edits`, a preview can recover when a complete
selected declaration belongs to a syntactically valid prefix and the parse
error belongs to a later item beginning on a separate physical line. The
whole input must lex successfully. The formatter validates the prefix's
candidate for syntax, documentation attachment, and token and comment
preservation, rejoins the untouched suffix, and verifies the complete
candidate's tokens and comments. Source IDs still cover the full original
and candidate bytes. A successful recovery includes a
`format_selection_recovered` warning at the original error location.
If the selection reaches the faulty item or the boundary is ambiguous, the
original parse error is returned. Whole-file formatting, `--check`, and
source writes require the complete source to parse.

`--expect-source-id=ID` (also `--expect-source-id ID`) takes a
`qleisli.source.v1` identity with `sha256:` followed by 64 lowercase
hexadecimal digits. The identity covers the original bytes and the
single source label, which is `stdin.qli` for a buffer and the basename
for an explicit file. A mismatch fails with `source_changed` before
formatting and returns no candidate, byte edits, or file updates. Editors
must compare the current buffer identity with the returned `source_id`
immediately before applying edits. After replay they can verify the
candidate against `formatted_source_id`.

An editor can pipe its current buffer to this command to preview the
declaration containing line 4.

```sh
qlifmt - --style=standard --line-range=4:4 --edits --format=json < buffer.qli
```

These options are available on standalone `qlifmt`. Managed
`qlirgo fmt` formats a source root.

### Documentation generation

qlidoc calls the linked Qleisli `parse_documented_module` and uses the same
syntax inventory for Markdown and HTML. It renders module docs, public
declaration signatures, reexports, and attached doc comments.
`--document-private-items` includes nonpublic declarations. Handwritten Markdown
has its own documentation input role. Users can document syntactically valid
modules with type errors. Empty inputs produce an index, and generating either
format leaves example execution and Qleisli verification unrun. Reexport
chains are resolved once per qualified name for search and cross-links.
The total retained bytes for expanded reexport targets and their signatures
cannot exceed 16 MiB across all modules. Check the limit before allocating
either string. Output paths with a missing component conservatively reserve
ASCII case variants of `target/qlirgo` and `target/qlidoc`. Existing distinct
directories on case-sensitive volumes retain their identities.
Missing, ambiguous and cyclic targets remain unresolved.

### Prepare documentation for GitHub Pages

`qlidoc deploy SITE --target=github-pages --report=PATH --output=PATH`
accepts a site tree and the successful JSON report from an HTML-only
`qlidoc` or `qlirgo doc` run. The recorded file paths and digests must
match all regular site files. The artifact must include `index.html`,
`search.html`, and the renderer's CSS and script, with other files limited
to HTML. Capture rejects symlinks and special entries. Hidden paths are
rejected because GitHub's Pages upload excludes them. Place the report
and output outside the site. Deployment preparation writes the captured
bytes atomically and reuses an identical output. It accepts
`--format=json` and both forms of the path options.

A first argument `deploy` selects deployment preparation. When `deploy`
exists as a local source path and no deployment option (`--target` or
`--report`) is present, it selects the source path. Use `./deploy` to
select that source explicitly.

The documentation index stores item names under shared module paths.
Public names from one grouped import share its normalized documentation.
The example verifier follows bullet and decimal list items with space
indentation and block quotes. An ordinary fenced block ends when its
container ends. Annotated sources must remain inside their containers.

Standalone generation and managed generation, including the parent’s
independent render, limit output while writing pages. HTML-only generation
uses the deployment byte limits below. Markdown and dual output allow
8 MiB per file and 64 MiB total across all selected formats. Exceeding a
budget returns a `limit` diagnostic without publication.

HTML-only generation checks the deployment limits before publication. A
site permits 1 MiB per file, 16 MiB overall, at most 4096 entries below
the root, and at most 64 levels of directories. The deployment report
is a separate ordinary file of at most 1 MiB. Both generation commands
check the serialized success report, including the published path, final
bindings, warnings and trailing newline, before publishing an HTML-only site.
An oversized report produces a `limit` error with no published path or file
inventory.

Success uses the version 1 `qlidoc.result` envelope with command
`deploy`. Its result includes the target, `deployment_status="prepared"`,
artifact path, site identity, regular file count, documentation input
identity, generation report SHA-256, and running tool identity. The
generation report describes output inventory and supplies no authentication
claim. GitHub Actions uploads the prepared directory and deploys it in an
explicit Pages job. See the
[project workflow](../manual/src/documentation.md#publish-project-documentation).

### HTML and Markdown reference

Markdown remains the default for Qleisli source inputs. Select `--output-format=html` or
`--output-format=both` using either equality or space-separated syntax. Each
format writes an index and `modules/<relative-source-path-without-.qli>` pages
with the corresponding `.md` or `.html` extension. HTML also writes
`assets/qlidoc.css`, `assets/qlidoc.js`, and `search.html`. The search
page lists declarations and links to their existing module-page anchors even
with JavaScript disabled. On that page, search matches names, qualified paths,
declaration kinds, signatures, and brief attached comment text. An unquoted
term of four or more characters also matches a declaration name or qualified
path with one insertion, deletion, replacement or adjacent transposition.
Exact short-name and qualified-path matches appear first, with ties in
generated index order. Double quotes search for a literal phrase. Search
results for a reexport with a unique documented target
open the original declaration. The language filter offers languages with
indexed declarations. The search page and its local
assets work from a directly opened file and from a static site below an HTTPS
path prefix. No server-side search, network index request, or external assets
are needed. The header links to search from every page, and the slash key
opens or focuses it outside editing controls and input-method composition.
The appearance settings offer System, Light, and Dark, with storage used
where available. Declaration controls copy the qualified path or a deep link.
On a file URL the copied link is relative to the generated reference root. On a
hosted page it is absolute. A manual text selection is available if copying is
unavailable.

#### Equations in source documentation and guides

HTML prose uses pulldown-cmark's math extension for `$...$` (inline)
and `$$...$$` (display). Between standalone `$$` delimiter lines, keep
TeX lines including blank lines, list-like prefixes and heading markers.
A fenced block whose first info word is `math`
also supplies a display equation. This applies to module previews,
module and declaration comments, documented members and Markdown guides.
Code spans, other code fences and source listings preserve literal text.
Authors can escape dollars with `\$`. Guide fragment assignment keeps
the original Markdown heading rules. Search summaries typeset complete
math spans after indexing the plain text, including the TeX.

When a generated page contains math, the site includes KaTeX and its
WOFF2 fonts in the existing local script and stylesheet. These bytes
count against the output limits and appear in the asset digests.
HTML stores escaped TeX. The browser renders the marked spans to HTML
and MathML with external resources disabled for math. Each equation has
a fresh set of `\ket`, `\bra`, `\braket`, `\proj`, `\adj` and `\Tr`
macros. The browser processes up to eight formulas per task with at most
128 macro expansions per equation. It limits rendering to the first 256
spans, 4096 UTF-16 code units per formula and 65536 per page. Oversized
or unsupported formulas, author macro definitions and commands requiring
trust retain their complete source. Static SVG widths are applied through
the CSS object model under the existing content security policy.
Without JavaScript, or for a formula that fails to render, the
reader sees its source. Generation makes no claim about mathematical
validity and leaves the executable example protocol unchanged.

#### Output paths and source selection

Markdown for ordinary source roots retains the v0.2.6
output bytes for the same sources and visibility. The output leaf is `public`
for public declarations or `all` when private declarations are requested. HTML
adds the suffix `-html` and dual output adds `-both`. Bundled std output prefixes
the leaf with `stdlib-`.

`qlidoc README.md` selects a single Markdown file and generates HTML. Open
`index.html` or the generated page under `guides/`. Managed HTML and dual
output render the captured `.md` files under the manifest's `[docs].root` as
`guides/<relative-path-without-.md>.html`, with links from the index. Links to
other included guides keep queries and fragments and use the corresponding
HTML extension. Relative Markdown links between captured guides and generated
module pages are rewritten in both directions, preserving query and fragment
information. Guide headings use GitHub-style fragments, removing punctuation
such as periods and numbering repeated headings from `-1`. The renderer
reserves each prior formal-release ID for its original heading. It adds a
numeric suffix to a current ID that would claim another heading's prior
fragment. A distinct prior ID is emitted as an alias. Authored Markdown links
to captured guides, including fragment-only links, use the assigned ID of
the authored heading. Direct HTML bookmarks use their reserved prior IDs.
Guide pages show the declared outcome, filenames and entry for runnable
examples, with an indication that rendering did not execute them. Other
Markdown comments are omitted. Markdown inputs can produce a document
with zero Qleisli source files. Their HTML
identity binds the captured relative paths and bytes. Managed Markdown
remains the default and retains the existing inventory and bytes, including
the generic title. When the qrate has guides, qlirgo reports their omission
and suggests `--output-format=html` or `both`.

HTML indexes QLT draft declarations under the selected source root with
reference pages under `tests/`. Managed documentation also indexes QLT under
the manifest's `[tests].root`, including nested files and custom root names.
These pages use `qrate-tests/`, and their declaration paths start with
`[tests] `. Both page trees preserve the file path relative to its own root,
so a matching relative name in both roots yields distinct links. The draft
indicator describes syntax extraction from the Qleisli 0.3.0 design fixtures.
Supported headers are a single-line `#[test]` or `#[test(name in start..=end)]` immediately
followed by `fn name(parameters) { … }`, with decimal range bounds. Ordinary
`///` comments before the attribute supply a brief description. Pages identify
unsupported test headers. No QLT test is executed.

For HTML and dual output, `--include-source` adds complete selected
`.qli` source pages with line anchors under `source/`. QLT listings
use `test-source/` for source-root files and `qrate-test-source/` for
declared test-root files. These pages include the
written source, including private material, and are not part of the search
index. The option is independent of `--document-private-items`. Bundled std
always includes its source listings. For managed documentation,
`--include-proofs` selects the qrate's separate `proofs/` directory. For
standalone documentation, `--proofs=PATH` or `--proofs PATH` selects a
separate proof directory explicitly. Lean reference pages under `proofs/`
include supported written declaration headers and qualified names. Proof
bodies and comments are omitted. No Lean process or proof verification runs.
Both opt-ins are rejected for Markdown-only output. Proof selection does not
apply to bundled std.

HTML results also report `documentation_input_id`, which binds the exact
source, source-root QLT, declared test-root QLT and explicitly selected Lean
inputs by role, and the visibility, full-source and output-format settings.
Managed HTML uses the manifest's qrate name for the index heading and page
titles. Its reference identity binds that exact name as the `qrate_name`
role. The parent passes the captured name to the child as `--qrate-name=NAME`.
The name does not affect Markdown rendering.
The standalone HTML option accepts nonempty display text and escapes it
when writing page titles and navigation. Managed names still follow the
manifest's qrate-name grammar.
The managed child receives frozen test-root QLT in a separate
`--qrate-tests=PATH` staging directory when such files exist.
The standalone default address uses
this identity for HTML and dual output. Managed HTML combines it with the
ordinary qrate input identity for the address. For bundled std, the HTML
identity also binds the embedded verification plan and record bytes. The Qleisli
source count and source identity still describe only the captured `.qli` inputs. The ordinary
qrate input identity still covers the manifest and declared roots. The result
records `include_source` and `include_proofs` for HTML output. Markdown
retains its previous result fields and addresses.

The standard library reference uses the modules from the linked Qleisli 0.3.5
bundle. Prelude reexports link to their declarations, and declarations link to
line anchors in complete bundled source listings under `source/std/`. These
listings are part of `--stdlib` output. HTML syntax colors distinguish
`qif`, `qfor`, and `qmatch` from `if`, contextual `for`, and `match` in
bundled source and in `qli` code fences. The local stylesheet supports light and
dark system settings and keeps long code lines scrollable on narrow displays.
The HTML index previews the first nonempty line of a module comment when
it fits in 4,096 UTF-8 bytes. Longer lines appear only on the module page.
Relative links in HTML index summaries resolve from their module pages,
including reference-style links defined later in the module comment. In both
HTML modes, a relative `.md` link to a generated module is redirected to its
`.html` page. The link retains its query and fragment, so a link such as
`peer.md#decl-identity` can use the generated HTML declaration anchor.
Relative destinations, HTTP and HTTPS URLs, and nonempty `mailto:`
destinations are accepted. Absolute and protocol-relative paths, backslashes,
control characters and other schemes are rejected. Rejected links render
their labels as text and produce a warning naming the source file and
destination. HTML generation reports up to sixteen detailed warnings and a
count of omitted warnings. Long paths and destinations are abbreviated in those
warnings. A relative link from a managed guide to a captured `.qli` file under
the declared source root points to the generated module page, or to its source
listing when `--include-source` is set. A relative `.md` link inside the
documentation root that does not name a generated guide renders as text and
produces a warning. External URLs and unrelated relative destinations retain
their destinations. An invalid executable example annotation produces a warning
with its guide, line and column. The page still renders, and example summaries
in that guide stop at the first invalid annotation or the first example beyond
the extraction limit.

#### Bundled std verification records

For `--stdlib`, each selected format writes `evidence.md` or `evidence.html`.
The index links to the records, and the affected public declarations link to
the corresponding entries. Entries include the exact Qleisli example sources,
expected and observed outcomes, and input and tool identities. Ordinary
checking and execution have separate statuses. The identity example requires
bit `0` with probability 1. The Bell-pair example requires exactly outcomes
`00` and `11`, each with expected probability 0.5. The distribution must
normalize to 1 and match the expected probabilities within an absolute
tolerance of `1e-9`. This comparison uses simulator probabilities.

The `std::transform::qft2` declaration carries an editorial reference to
`Qleisli.QftGraph.check_fourier`. The entry shows the Lean proposition,
parameters, premises, axioms and replay environment. The recorded check replays
the theorem's module with imports from the pinned Qleisli and mathlib
environment. The editorial association carries no machine-checked
correspondence between the theorem and the Qleisli declaration.

Documentation generation reads the embedded records. Example execution and
proof replay are explicit developer operations performed by
`scripts/verify_stdlib_evidence.py`. Records bind the reviewed plan, bundled
stdlib source and manifest, example sources, and proof inputs. A missing
record is shown as `Not verified`. A stale or incompatible record is shown
as `Mismatched record`. Matched records can show failures independently of
the ordinary check or the proof replay. The release verifier requires current,
successful records. This mechanism is scoped to the linked stdlib.

Managed documentation sizes its child stdout budget from the captured source
paths and the requested formats. It validates the complete inventory and
rendered bytes before publication.

Nominal type pages render the original type header followed by member signatures and attached comments in written member order. Enum variants follow their type's visibility; private record fields and their comments require --document-private-items. Public output explicitly notes omitted private fields. Empty types still appear as declarations. These are source excerpts, not a complete constructor interface or a checked privacy/type contract. Function bodies, including ordinary `match` and coherent `qmatch`, remain outside the generated signatures. Formatting preserves nominal type/member documentation attachments and exact arm order as well as tokens and comments; it does not canonicalize labels or field order.

Complete documentation directories are staged and published atomically without replacing existing output. Exact repeated contents are validated and reused. Conflicting contents, symlinks, and unsafe paths fail. Generated files cannot feed back into captured qrate inputs.

Projects inside `target/qlirgo/` or `target/qlidoc/` are read-only.
This includes aliases of the existing directories on case-insensitive
volumes. Standalone `qlidoc deploy` also checks its output destination.
Inspection commands, `fmt --check` and version previews remain available.
Building, publishing nested documentation, scaffolding, writing versions or
formatting sources there fails with `read_only_artifact`. Copy a snapshot
outside these trees before changing it. Standalone formatters also protect
sources there, and standalone documentation requires an output outside the
published trees when launched inside one.

The default `target/qlirgo/` and `target/qlidoc/` directories contain regenerable build and documentation artifacts. Remove those two directories manually when no commands are publishing to them. Keep other content under `target/` and any output supplied explicitly with `--output` according to its own lifecycle. qlirgo has no automatic cleanup or `clean` command.

## Snapshots, identity and artifacts

Each directory capture records a sorted, descriptor-anchored entry inventory
before reading its children and repeats that inventory before acceptance. Entry
names, types, device/inode identities, and file metadata must agree; directory
metadata is also checked across both passes. Additions, removals, and replacements
observed during capture fail, including entries excluded by a source-extension
filter. Descriptor-relative stat supplies the identity, including at mount
points whose directory entries may report a covered inode. The validation pass
does not consume the 4096-entry traversal budget a
second time. These checks detect concurrent changes; they do not provide a
filesystem-wide atomic snapshot or lock out other writers.

During managed documentation generation on Unix, a first SIGINT or
SIGTERM stops the selected tool group and allows private stages to drop.
During `doc --test`, cleanup can wait for the current linked checker call
or simulation to return. An interrupt then stops further examples. A second
signal or forced termination can leave private copies behind. After the
processes have stopped, inspect the command's temporary directory. Remove
only its abandoned stages, restoring owner write access on its private
checker directory if needed.

Selected-tool executable identity uses one captured executable object for hashing and launch across explicit, sibling and PATH selection. Linux/Android use sealed anonymous executable snapshots; macOS uses verified private read-only copies. Host identity uses the running image object on Linux/Android and kernel vnode identity with conservative post-launch change rejection on macOS. Unsupported facilities/platforms fail explicitly. The [executable identity contract](executable-identity.md) specifies platform requirements, capture limits, private-stage validation and host-change handling.

Capture original bytes once, using sorted UTF-8 relative paths; reject symlinks and nonregular input files. Each input-tree traversal scans at most 4096 filesystem entries below its selected root, including directories and files skipped by an extension filter. The selected root itself does not count as an entry. Captured files are limited to 1 MiB each and 16 MiB total per tree, with directory depth at most 64 below the root. Qrate capture enforces a shared limit of 4096 captured files and 16 MiB as it reads the manifests and three roots; an in-memory source snapshot also permits at most 4096 captured files and 16 MiB. Traversal entries and captured files are separate budgets, even though both count limits are 4096. Ignored files contribute to traversal safety but not captured bytes or source identity. Qleisli's own default source budget also remains in force. Identity uses SHA-256 with domain separation and length framing of paths/bytes. Input capture on Unix holds the qrate directory and all validated root ancestors open with close-on-exec descriptors; directory descent, enumeration and ordinary-file reads use those descriptors, `openat` and no-follow checks. Compare device/inode identities at inspection/open boundaries and revalidate retained names before and after reads or enumeration, rejecting replacement rather than following a renamed path. Parent aliases such as `/tmp` remain allowed when selecting an external root. Unsupported platforms fail explicitly. Qrate identity covers raw manifest bytes and all files in the three declared roots. Standalone source identity covers .qli files relative to their source root, independent of qrate location. Hidden directory markers are ordinary qrate inputs, never .qli sources.

Checks, linting and artifacts must consume the captured bytes, not a later read of the user's files. Source IDs exclude absolute paths, timestamps, generated files and tool versions; records bind tool identities and profiles separately. Record the actual host executable digest, embedded Qleisli version, selected steps and outcomes. Metadata and success are not proof. QLT execution remains unavailable. Formatting and documentation success establishes only the documented syntax-based processing, never mathematical evidence.

Retain captured source/qrate directory descriptors until effects finish.
Formatting revalidates the captured source root and its retained ancestors, then
uses that capability for source replacement. For an explicit list of files,
capture the identity of each selected file's directory ancestry below the
common root. Verify that ancestry before any write and again when opening and
revalidating the directory used for each replacement. Build and qrate
documentation publish relative to the captured qrate directory. Replacing a directory with a
byte-identical one cannot redirect effects. Directory/name revalidation remains
best-effort race detection, not a filesystem lock; descriptor-relative writes
remain bound to the retained object even across a later rename. These live
capabilities are not serialized identities and do not affect relocation-stable
source or input digests. Read-only checking and generated artifact contents
continue to use frozen bytes even if the originals subsequently change.

The formatter holds only one staged candidate's descriptors at a time, after
validating all candidates and checking all captured source bytes. Standalone
and managed formatting revalidate the recorded identity of the effecting
executable before the first source replacement. Standalone and managed
documentation revalidate that identity before artifact publication.

`qlirgo.build-record` version 2 binds the actual std/configuration/native fields
described above. The record ID is the SHA-256 of the exact build-record.json
bytes, including the qlirgo executable identity and observed checker paths.
Moving an unpinned checker can select another artifact while the input ID
stays the same. Its path is an observation and gives no assurance of its bytes.
Exact expected-artifact reuse compares them and refuses stale
or mixed environment records. Old version-1 artifacts remain historical bytes;
there is no record-import/rewrite command. The module index retains source
function categories static/meaning/classical/inferred/isometry/unitary/observe,
which grant no effect or inverse/control capability. It also records public
nominal types as `enum` or `struct` and public imports as `reexport`.

Build artifact directories contain the actual selected manifest filename(s) under snapshot/ and declared inputs (including .rs files), all three declared root directories even when empty, module-index.json (public declarations in local modules, sorted), and build-record.json. The record explicitly marks QLT as not_run with reason=backend_unavailable and qlidoc as not_run with reason=not_requested; qlirgo build does not generate documentation. Output uses relative paths, contains no timestamps, and is installed atomically without replacement from a complete sibling staging directory. Build and documentation use the same descriptor-anchored publication kernel in qlilint: ancestor traversal, staging creation/population/cleanup, existing-artifact validation, and no-replace installation use held directory descriptors and reject symlink redirection. Revalidate directory device/inode identities before installation and reuse. Explicit empty directories remain part of the exact artifact inventory. Atomic publication is supported on Linux, Android and Apple platforms; other platforms fail explicitly until a safe implementation is added. A repeated identical build validates and reuses identical artifacts; inconsistent or symlink outputs fail rather than overwriting unrelated data. Distinct host executables keep separate records for the same input ID, allowing engine rebuilds without erasing older provenance. Generated output cannot feed back into inputs. Different toolchains/operating systems have no promised Rust-binary byte equivalence.

## Development and validation

Rust-only development commands (Cargo build/test/doc/Clippy) build and check the engines; they are outside qlirgo operations. Required integration checks include zero-source qrate behavior; existing lint rules and nonmatches; compiler rejection and shadowing/static references; UTF-8/CRLF and multiple modules; relocation/content-change identities and frozen inputs; unavailable QLT; tool absence/failure, incompatible versions, invalid JSON, source binding, and unsafe outputs; and Cargo/Rustdoc PATH traps. Formatting tests cover idempotence, non-writing --check, syntax preservation, long lines, ordinary/doc/nested comments, input races, and partial application failures. Documentation tests cover module/declaration docs and signatures, private filtering, Markdown fences, empty input, parse failures, syntactically valid type-invalid input, deterministic reuse, and output conflicts/symlinks. Engine inputs are generated from Rust strings in temporary directories; each tracked smoke sample also exercises mixed .rs/.qli qrate snapshots and public module indexing. Linux/macOS × Rust 1.85/stable CI validates all targets, the complete Git source archive, the standalone .crate inventory, and installation of all four executables from that package. Private development packages remain unpublished.
