# Offline qualification of an installed pair

The qualification code verifies an installed Qleisli and qlirgo pair
against route-specific records. `qlirgo::qualification::run_qualified` lets the
acquisition verifier run the regular `doctor` and `check` commands with its
authenticated records and selected installation. The ordinary Cargo install
and explicitly bound builds use this same verification path. Production
authentication and rollout remain under review.

Use the separate [release trials](pair-trials.md) to exercise qualification
before a stage record exists. Ordinary installed commands reject those inputs.
Only the explicit [trial command](qualification-trial-command.md) accepts
them in a verifier-controlled rehearsal before provisioning.
It checks the acquired revocation list for the snapshot, compatibility
declaration, std, assets and installed file digests as well as qualification IDs.

The acquisition verifier supplies two independently authenticated SHA-256
pins, one for the qualification snapshot and one for the required revocation
record. It also supplies the reviewed route, upstream and companion targets,
OS and ABI baseline, acquisition time, maximum offline lifetime, and a time
from the approved verification source. Store these inputs outside the qrate. A hash computed
locally from untrusted record bytes confers no authority.

The record draft uses JSON schema 1 and SHA-256 identities spelled
`sha256:` followed by 64 lowercase hexadecimal digits. Both records name the
same route, Qleisli package target (`target`) and qlirgo build target
(`companion_target`). The Linux x86_64 prebuilt bundle pairs musl qlirgo tools
with the GNU Qleisli package. A Linux x86_64 registry build may use the GNU
companion target when qualified. On macOS, both targets must name the same
architecture. Offline verification compares the running qlirgo target with
the companion target before checking installed files. The snapshot names the
OS and ABI baseline, aligned product version, edition, qrate schema, linked profile,
standard library content identity and reviewed compatibility record. The
compatibility record covers the native protocol and scalar and matrix formats for the
exact pair. The qualification snapshot also binds the upstream installer,
companion payload and support crate by hash and length. It records the
installed CLI, kernel and four companion executables, and the installed GMP
when supplied as a shared library. Check all three acquired archive files
against the snapshot before installation. Offline checks use the installed
files and retained records.

Keep the compatibility declaration with the two authenticated records. The
snapshot's `compatibility_id` pins its exact bytes. Both acquisition and offline
verification check this binding before accepting the package or invoking the
checker. The declaration has format `qlirgo.pair-compatibility`.
It names `qleisli_version`, `qlirgo_version`, `edition`, `qrate_schema`, `profile`,
`std_content_id` and `support_crate_sha256`, which must match the snapshot.
`native.request` is `QLR1` and `native.response` is `qleisli.native-result 4`
for ordinary verification. `rinfty.format` is `rinfty-sparse-v1`.
For 0.3.2 through 0.3.6, `rinfty.read` lists `word_u64` and `wide_gmp` in that order and
`rinfty.write` is `wide_gmp`. The 0.3.1 rehearsal reads and writes `word_u64`.
All declare `max_wire_bytes` of 262144, `max_terms` of 4096 and
`max_exponent` of 1000000 in `rinfty`.
Each declaration describes a reviewed profile. The separate wide fixture and
package tests establish the behavior of the exact runtime on each host.

### Compatibility declarations for 0.3.3

The 0.3.4, 0.3.5 and 0.3.6 pairs keep this runtime contract. Both product versions, the
bundled std identity, the support archive and the installed executables
must match the selected release. Each version needs independent records.

The [finite matrix cutover](https://github.com/MGYamada/Qleisli/issues/458)
requires declaration schema 2 and a `runtime` object. The independently
versioned acquisition snapshot keeps its own schema. The historical 0.3.1
and 0.3.2 declarations require schema 1 and omit `runtime`. Version matching
also checks the linked product, so a 0.3.2 executable cannot qualify 0.3.3.

```json
{
  "finite_matrix": {
    "format": "qleisli.finite-matrix",
    "domain": "rinfty-dyadic",
    "read": [2],
    "write": 2,
    "max_dimension": 256
  },
  "gmp": "static",
  "tooling_requires_gmp": false
}
```

Matrix readers reject version 1, including a declaration offering both
versions. The scalar wire has a separate range. Use `static` with no
`upstream_gmp` inventory entry, or `bundled` with an exact library identity
for `libgmp.so.10` on Linux or `libgmp.10.dylib` on either Mac architecture.
The support crate must be GMP-free. The declaration binds these choices to
the authenticated snapshot. Each host also needs the actual linkage audit,
wide phase test and negative matrix fixtures on the final bytes. Repeat
first use for the candidate, public download and each advertised companion
route. A passing declaration check cannot issue a qualification.

A candidate snapshot names its candidate qualification. The distinct
`crates_io` and `prebuilt` snapshots each name their candidate, public and exact
pair qualifications. The verifier checks both validity windows, the maximum
offline lifetime and the acquired revocation list before inspecting local files.
It refuses a revoked candidate, public qualification or pair. Report the
revocation record's issuance time with the observation. Later revocations
require a new authenticated acquisition.

The caller supplies the upstream installation prefix and the companion binary
directory selected by the route. The verifier checks the running qlirgo image,
its linked std, both upstream executables under `bin`, and each companion
executable. It checks a declared shared GMP under `lib`. It keeps the checker in
the verified installation layout, where release-relative library paths resolve
as qualified. It refuses loader overrides and changed files. These checks assume
that the installer and operator control writes to the installation during use.
The signed installer inventory and runtime library closure need independent
qualification.

The qualified commands use the retained paths directly. `doctor` checks the
versions reported by the three companion tools and runs the native probe.
`check` uses ordinary qrate capture, diagnostics and decision reporting.
Successful results include a `qualification` object with the verified component
paths and digests, the actual checker and native request count, the three
record digests, the declared R∞ write profile, both targets, and the
verification and revocation snapshot times. A valid empty qrate has a null
native request count and invokes no native verifier. If any required component
or record fails qualification, the command reports the failure and advises
reacquisition through the same route.

The native rehearsals use the built companion binaries, a genuine Lean checker
and synthetic qualification records in a temporary installation. The ordinary
CI matrix rehearses the candidate route. Binary distribution CI rehearses the
prebuilt route for each build target. To rehearse an extracted development
package, set `QLIRGO_QUALIFICATION_TEST_PAIRED_PREFIX` to its installation
prefix containing both upstream executables in `bin`. Set
`QLIRGO_QUALIFICATION_TEST_WRONG_CHECKER` to a checker from another version
to use an actual previous-version binary in the substitution case. These
test inputs are read by the ignored native tests. They exercise the ordinary
commands in a fresh temporary installation with the developer's checker
selection removed. Run the test executable with networking disabled when
recording an offline rehearsal.

## Ordinary Cargo installation

The 0.3.2 rehearsal uses an ordinary tracked Cargo installation of all four
executables. The installer pairs that installation with the native Qleisli
package. Cargo builds the tools without a special environment variable.
The package alone supplies neither a native checker nor the authority to
trust one.

After the installation has been paired, run these commands outside any
existing project.

```sh
qlirgo doctor
qlirgo new first
cd first
qlirgo check
```

Both commands that verify code report the actual checker and the
`crates_io` qualification. No compiler, package manager, network access,
checker path or build-time binding is required for first use.

### Installer responsibilities

1. Install the exact matched releases, retaining the three reviewed archives.
   Use a protected native installation prefix, including its ancestors.
   Independently authenticate the expected snapshot and revocation digests,
   the registry route, the policy and the installation paths.
2. On the native host, call `qlirgo::qualification::provision_registry_pair`
   with the approved acquisition, records, archive paths and installed
   directories. This interface requires approval of the system UTC clock.
   It checks the three archives and installed components and publishes the
   four records together at `<prefix>/share/qlirgo/crates-io`. Existing
   records are never replaced. Refresh through a newly qualified installation.
3. Run the commands above with the installed executable. Repeat in an
   independent offline environment. Keep the actual receipt and the
   distribution-specific approval separate from the rehearsal.

The CLI resolves the physical executable in `<prefix>/bin`. This covers
both Cargo's default prefix and a custom `--root`. The presence of Cargo's
`.crates2.json` or `.crates.toml` selects the tracked layout for 0.3.2.
Their contents supply no trusted identity or paths. An existing
`share/qlirgo` directory also requires records, including in the 0.3.1
source rehearsal. The installation owner must retain the tracking files
and protect the entire prefix against unauthorized writes. Untracked copies
without this layout are outside the registry route.

The CLI requires the handoff to select that exact physical bin directory.
It ignores the caller's Cargo settings, project files, checker overrides
and PATH for this selection. A missing directory, a redirected record,
a different route or an invalid component stops verification. Reacquire the
matched pair through the installer. Setting an environment variable cannot
repair an incomplete installation.

The 0.3.2 linked library can consult `QLEISLI_KERNEL` when explaining an
already rejected contract. With that override set, qualified CLI commands
re-enter the same qlirgo image with the variable removed before verifying
the installation. This also prevents an unqualified diagnostic subprocess.
The in-process qualification APIs reject a nonempty override. Call them in
a process started without it. A missing optional explanation cannot turn a
checker rejection into acceptance.

## Paired prebuilt installation

The four ordinary release binaries support a separate installer-managed
layout from 0.3.3. Use a fresh protected prefix for each acquisition. Place
the six verified members of the exact public target archive under
`<prefix>/lib/qlirgo/paired/`, preserving `LICENSE`, `NOTICE` and `bin/`.
On Linux the companion target is x86_64 musl and the upstream package is
x86_64 GNU. Keep the two Apple architectures separate. Authenticate and
verify the archive and the installed files before running any of the tools.

The physical suffix `lib/qlirgo/paired/bin` selects the prebuilt route
without consulting the current directory, project, PATH, environment,
Cargo markers or record contents. This selection survives deletion of
the entire record directory. An explicit build-time binding still takes
precedence. The standalone `install.sh` layout under `releases/` retains
the developer workflow. A standalone installation does not activate a pair.

After the [trial and replay](pair-trials.md), the independent installer
authenticates the installed-stage policy, both pins, acquisition time,
host, route, clock and three archives. Supply those archives, ordinary
schema-1 records and physical paths to
`qlirgo::qualification::provision_prebuilt_pair` on the native companion
target. Keep the protected hierarchy under exclusive installer control.
The function verifies the records, archives and installed inventory and
publishes the four files together at
`<prefix>/lib/qlirgo/paired/share/qlirgo/prebuilt`. It refuses replacement.
The record for a different physical bin directory cannot activate this
installation. Moving it requires a newly authenticated installation.

Run `qlirgo doctor`, `qlirgo new first`, then `qlirgo check` in `first`
from the paired bin directory on PATH. Require the `prebuilt` qualification
and the selected native checker for both verifying commands. Missing,
untrusted, stale, revoked or mixed records leave checking unavailable.
The installer must supply the external authorization. A trial, a directory
name, or a passing developer check alone grants none.

## Installed CLI rehearsal

On Unix an explicit build-time binding takes precedence over automatic
registry selection. An installer can select such a binding by setting
`QLIRGO_INSTALLED_PAIR` to `<route>:<absolute directory>` for Cargo. The
accepted route names are `candidate`, `crates_io` and `prebuilt`. Each build
is specific to a route and a location for the protected acquisition state.
Verify the actual resulting binary digest for that route. All registry builds
must use the matching crate and locks. Prebuilt bundles need a consistent
administrator-managed location across the supported installations.

With a bound build, users run `qlirgo doctor`, `qlirgo new first`, then
`qlirgo check` inside `first`. No kernel option, Cargo, Lean, Python or
network service is needed by these commands. Changing the binding in the
runtime environment has no effect. Missing or invalid records stop native
verification even when `QLEISLI_KERNEL` or a checker on PATH is available.
Without a build-time binding, the CLI checks for the paired prebuilt layout
and then the Cargo layout above before using source behavior. An empty or malformed binding fails closed.

The acquisition verifier must authenticate the expected pins independently,
call `verify_acquired_assets` with the three archives, check the installation,
and provision these four files outside project control before first use.

- `acquisition.json` is the trusted handoff from that verifier. Its exact
  schema 1 fields are `schema`, `route`, `target`, `companion_target`,
  `os_abi`, `snapshot_sha256`, `revocations_sha256`, `acquired_at`,
  `max_offline_seconds`, `clock`, `upstream_prefix` and `companion_bin`.
  Both paths are absolute. The last two directories contain the upstream
  installation and the four companion commands, respectively.
- `snapshot.json`, `revocations.json` and `compatibility.json` retain the exact
  record bytes. The verifier checks the first two against the handoff and
  the last one against the snapshot on each use.

The directory hierarchy and files must be owned by root or the effective
user, without group or other write permission. Use physical paths without
symlinks. Each file must be regular, nonempty and at most 1 MiB. The installer
and operator must also restrict ACLs and writes by the same account. The
CLI relies on this protected channel. It cannot authenticate a handoff
written by an untrusted issuer or detect a substituted trusted directory
controlled by that account.

Times use Unix seconds. For a rehearsal whose operator explicitly selects
`system_utc`, qlirgo samples the system clock at verification. It rejects a
stored verification time or unknown clock. This assumes a trustworthy system
clock and provides no independent rollback protection. Production issuers,
trusted time, maximum lifetime and provisioning policy are still open.

All installed modes support native decisions for `doctor` and `check`,
including graph trials. The [local lock operation](qrate-graph-contract.md)
also verifies the pair and records the selected image and route. It
performs no body check and records no native decision.
They reject `build`, native `lint` and `doc --test` until those operations
can use the same verified pair. Scaffolding and syntax-only operations,
including [root linting on graphs](specification.md#local-dependency-graphs),
require no native decisions. The standalone tools have separate command interfaces.

Run `cargo test --frozen --lib cargo_install_uses_registry_records_without_a_build_binding -- --ignored`
to test a Cargo installation from the checkout, including provisioning,
a second prefix with identical tools and a redirected acquisition directory.
Run `cargo test --frozen --lib installed_cli_uses_only_the_acquired_pair -- --ignored`
with the matching test kernel available to the harness to exercise an actual
bound executable. This creates a temporary protected directory under the
operator's home, builds a separate set of commands, then removes the developer
environment from first use. Synthetic records exercise the registry route.
The test cannot qualify a published package.
