# Offline qualification of an installed pair

The v0.3.2 qualification code verifies an installed Qleisli and qlirgo pair
against route-specific records. `qlirgo::qualification::run_qualified` lets the
acquisition verifier run the regular `doctor` and `check` commands with its
authenticated records and selected installation. The standard executable
still needs the production acquisition and selection interface.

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
compatibility record covers the native protocol and R∞ wire range for the
exact pair. The qualification snapshot also binds the upstream installer,
companion payload and support crate by hash and length. It records the
installed CLI, kernel and four companion executables, and the installed GMP
when supplied as a shared library. Check all three acquired archive files
against the snapshot before installation. Offline checks use the installed
files and retained records.

Keep the compatibility declaration with the two authenticated records. The
snapshot's `compatibility_id` pins its exact bytes. Both acquisition and offline
verification check this binding before accepting the package or invoking the
checker. The declaration has format `qlirgo.pair-compatibility` and schema `1`.
It names `qleisli_version`, `qlirgo_version`, `edition`, `qrate_schema`, `profile`,
`std_content_id` and `support_crate_sha256`, which must match the snapshot.
`native.request` is `QLR1` and `native.response` is `qleisli.native-result 4`
for ordinary verification. `rinfty.format` is `rinfty-sparse-v1`.
For 0.3.2, `rinfty.read` lists `word_u64` and `wide_gmp` in that order and
`rinfty.write` is `wide_gmp`. The 0.3.1 rehearsal reads and writes `word_u64`.
Both declare `max_wire_bytes` of 262144, `max_terms` of 4096 and
`max_exponent` of 1000000 in `rinfty`.
Each declaration describes a reviewed profile. The separate wide fixture and
package tests establish the behavior of the exact runtime on each host.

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

Production signing roots, acquisition
authentication, time and revocation policy, and the final route selection
interface still require review before the official executable can enable
these commands.
