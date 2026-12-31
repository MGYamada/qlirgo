# Rehearsing the v0.3.6 pair before signing

This is the pre-freeze experiment for [#407](https://github.com/MGYamada/qlirgo/issues/407)
and [Qleisli #1494](https://github.com/MGYamada/Qleisli/issues/1494).
The [controller review](https://github.com/MGYamada/Qleisli/blob/513750e52ac9cf6c001dcdb020aa34dddc4ce5d0/release/v0.3.6-pair-review.md)
defines the plans and the proposed authority for resuming work. This rehearsal
uses test keys and no production dispatch. The draft controller has no live
workflow, installer invocation or publication permission.

## What was checked

The selected **24 hours** applies to all three phases only for v0.3.6.
Use the earliest expiry and exclude the end instant. Neither retry nor
replay restarts the clock. The old signed windows are unchanged.
[The historical regression](check_tagged_installer.py) reads the one-hour
check from the [original controller](https://github.com/MGYamada/qlirgo/commit/fbca38ebc2b1ca7c4c2fb3c987f609b5c165d606)
and compares 84 requests with the actual v0.3.5 tagged authorization
function. The old check would refuse the installed one-day record.

For v0.3.6 the [rehearsal](test_pair036.py) covers initial, replay and
installed verification on both crates.io and prebuilt routes. Across Apple
Silicon, Intel Mac and Linux this gives six plans and 30 job selections.
The [installer check](check_installer036.py) takes signed fixtures from
the same controller, verifies their boundaries and compiles the selected
Rust helper from the exact Git archive with a test harness. In 306 cases
only the 12 valid installed requests passed, at acquisition and the last
valid second for six route/host combinations. The installed helper
refuses trial inputs. These counts describe test vectors, not installations.

| Recovery scenario | Extra reviews | Extra dispatches | Read retries | New measurements | Repeated online | Missing at end |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| One interrupted approval read within its grant | 0 | 0 | 1 | 0 | 0 | 0 |
| Explicit combination with five original results | 1 | 1 | 0 | 1 | 0 | 0 |

The two rows separate the causes in a single synthetic run. The initial
receipt set lacked Apple Silicon prebuilt `fresh_offline`. The test
refused a new `online` job and a final report without the offline result.
It accepted the union only after a fresh observation in the selected run.
Reusing a runner, job, result or different executable fails.

### Binding a measurement to its acquisition

Five negative fixtures originally passed final coverage. They presented
fresh-looking signed results for an unstarted job, an unfinished read,
a failed read, a different runner and a measurement that began too early.
The [controller](pair036.py) now records the verified handoff for each
target and mode. Final coverage checks the dispatch, decision, plan, runner
and earliest possible measurement time. The retained event identifies the
handoff and omits response bodies and URLs. Earlier successes still need
their original receipts and the explicit follow-up decision.

The rehearsal stores these bindings in the same process. A production
matrix would need independently authenticated records from the actual
workers. A locally generated event cannot authorize a job on another host.
The proposed read limits and combinations across runs remain on hold.

## Recovery across every job

[The interruption rehearsal](rehearse_pair036.py) starts 30 independent
scenarios. Each omits one of the phase, route, target and mode combinations.
The original signed observations cover every other job in that plan.
The controller checks the earlier decision, actual receipt bytes through
its verifier, original job identities, the interruption and the new owner
decision. A changed approval during backoff closes the acquisition.
An unstarted job can be selected again. An interrupted acquisition also
reserves its old job number and runner. Pass the verified scope to
the upstream coverage check on each inspection. It checks the original
history digest and derives the reservations again at final coverage.
A product failure cannot be reclassified as an acquisition failure.

| Missing mode | Scenarios | Successful observations retained | New observations | Repeated successes |
| --- | ---: | ---: | ---: | ---: |
| `online` | 12 | 60 | 12 | 0 |
| `fresh_offline` | 12 | 60 | 12 | 0 |
| `replay` | 6 | 12 | 6 | 0 |

Each scenario needs one explicit combination decision and one new
dispatch. These are simulated owner actions. Inside each new job, one
of four anonymous reads fails once with a simulated curl exit 56.
The 150 attempts include 30 retries (8 approval, 8 release, 7 Latest,
7 artifact), with zero further decisions or dispatches. The other
three resources in each job are read once. The counts describe repeated
experiments on independent fixtures. They do not measure site reliability.

After the read the controller seals at fixture second 141. The owner grant
ends at 147, well before the signed data expires. The freshly authenticated
handoff carries that shorter deadline into Rust. For each recovered job
the installer comparison tests 17 requests, including seconds 146 and 147.
The combined harness checks 816 requests (306 ordinary and 510 after
recovery). Exactly 36 pass, all installed inputs. Passing the authorization
function supplies no installation or product qualification.

Each host retains `installer.json`, `recovery.json` and `builds.json` for
14 days in `pair-preflight-036-<runner>-<commit>-<attempt>`. Compare the
recovery file's SHA-256 with the installer report and check that both
build settings refer to that exact source, installer and lock. The files
contain synthetic observation and request identities plus diagnostics.
They contain no signed URLs, private keys, downloads or executables.

## Operating bounds under review

- Only anonymous, pinned approval, release metadata, Latest and artifact
  GETs can retry before installation. The proposal permits up to three
  attempts in 30 seconds per approved resource per job. The smaller
  remaining owner window always wins. A permanent HTTP response, bad
  signature, changed bytes, revocation or clock failure stops the job.
  Curl exit 22 needs an explicit transient HTTP status. Honor an applicable
  `Retry-After` if the remaining budget permits it.
- [The controller](pair036.py) recomputes the missing set for the matrix
  and for each job. It rechecks approval, protected revisions, signatures,
  package identities and originals on each attempt. The surrounding
  trusted workflow must supply an independently verified owner run ID,
  provide fresh dispatch and job history through `Authority.refresh`
  and verify each native receipt through `verify_original`. Use one
  controller for a job's lifetime. Its in-memory ledger rejects restarting
  an acquisition even after failure. The enclosing workflow must also
  enforce uniqueness across processes. The test substitutes synthetic
  observations.
- The audit keeps the phase and role in the plan, decision and run
  identities, attempt number, endpoint category, elapsed milliseconds,
  curl exit and HTTP status when known. No response body, bearer material
  or signed URL belongs in it. A sealed acquisition cannot reopen.
  No signing, installation, test, promotion or publication retries follow.
  The offline measurement starts only after sealing.

## Package and executable comparison

On Apple Silicon, Rust 1.99.1, release profile with `strip=none`,
the [selected source](https://github.com/MGYamada/qlirgo/commit/992e642f4deeae57c906b2ac8626cce0f5a434cf)
was staged at 0.3.6 with the published 0.3.5 support crate. Each comparison
unpacked and built two clean packaged trees with frozen locks. All eight
packages had SHA-256
`fd6bb2153a7a25b507ded095eb537bf81e9ac0c519e972e15ef745b42ecf938b`.
Each isolated cache was seeded with only the checked crate archives and
public index data. No credentials or unpacked sources were copied.

| Cargo cache | Build root remapped by rustc | Equal executables | Temporary root occurrences in qlidoc / qlifmt / qlilint / qlirgo |
| --- | --- | ---: | --- |
| Shared | No | 4/4 | 0 / 0 / 0 / 0 |
| Shared | Yes | 4/4 | 0 / 0 / 0 / 0 |
| Isolated | No | 0/4 | 60 / 51 / 159 / 222 |
| Isolated | Yes | 4/4 | 0 / 0 / 0 / 0 |

Simply substituting equal-length prefixes in the finished binaries left
all four pairs different. Remapping both build roots to `/build` during
compilation made the pairs identical on this host. This isolates a
contributor to the drift. It does not explain all historical Linux size
changes or establish cross-platform reproducibility. A changed binary
needs new installed qualification, even if the package is identical.

### Hosted comparison before path remapping

All three jobs for PR #410 tested merge commit
`581fceb68899efc146bd6ac800096c26c164b89d` with the normal strip
setting and isolated caches. All six package archives had SHA-256
`16dbdb68f2e4d62585c7eabac1be2568a2d4ac61880f06414d6377c7f8e2fcec`.
These jobs used the version-staged helper and the published 0.3.5 support
crate. Each accepted the same 12 of 306 provisioning inputs.

| Host | Equal binaries | Root occurrences in qlidoc / qlifmt / qlilint / qlirgo | Second size minus first in bytes, same order |
| --- | ---: | --- | --- |
| [Apple Silicon](https://github.com/MGYamada/qlirgo/actions/runs/52684640598/job/163046727309) | 0/4 | 60 / 51 / 159 / 222 | 0 / 0 / 0 / 0 |
| [Intel Mac](https://github.com/MGYamada/qlirgo/actions/runs/52684640598/job/163046727415) | 0/4 | 59 / 51 / 159 / 222 | 0 / 0 / 0 / 0 |
| [Ubuntu x86-64 GNU](https://github.com/MGYamada/qlirgo/actions/runs/52684640598/job/163046726949) | 0/4 | 47 / 40 / 128 / 174 | +152 / −56 / +384 / +496 |

The Linux run reproduced size drift with different, equal-length
temporary paths. Substitution after linking failed for every executable
on every host. The GNU diagnostic does not qualify a musl release.
The paired comparison now repeats the builds with Rust path remapping
and checks that the selected source, package, locks, compiler, Cargo,
strip setting and cache policy stayed the same between experiments.
The job records byte differences even when the comparison itself succeeds.

### Both settings on three hosts

[PR #411, attempt one](https://github.com/MGYamada/qlirgo/actions/runs/52730757666)
tested merge `6bf3becef408374e775509eed0c726df90dbda73` with Rust 1.99.1,
the manifest strip setting and separate Cargo caches. Each host built the
version-staged package twice per setting with published 0.3.5 support.
All twelve packages had SHA-256
`ea085cc28d3b8d16450fe132956ccc58b2feee439162f0dc8c701da693648f72`.
Compare executable bytes within each host and setting. Size changes
below are second minus first in bytes for qlidoc, qlifmt, qlilint and
qlirgo, in that order.

| Host | Original paths | Original size changes | Remapped to `/build` | Artifact ID |
| --- | ---: | --- | ---: | ---: |
| [Apple Silicon](https://github.com/MGYamada/qlirgo/actions/runs/52730757666/job/163199409533) | 0/4 | 0 / 0 / 0 / 0 | 4/4 | 18231854121 |
| [Intel Mac](https://github.com/MGYamada/qlirgo/actions/runs/52730757666/job/163199409494) | 0/4 | 0 / 0 / 0 / 0 | 4/4 | 18234862461 |
| [Ubuntu x86-64 GNU](https://github.com/MGYamada/qlirgo/actions/runs/52730757666/job/163199409661) | 0/4 | +336 / +296 / −912 / −616 | 4/4 | 18231953465 |

All three artifact digests matched the downloaded archives. Each host
reported 36 authorizations across 816 synthetic inputs and the 30
interruption scenarios above. This run preceded the move of final job
and runner reservation checks into the upstream verifier.

The [unpublished source rehearsal](../../docs/releasing.md#preparing-the-v036-candidate)
uses a local Cargo path override. On Apple Silicon with both versions
at 0.3.6, moving the support path between two fresh builds changed
Cargo's `-C metadata` values for the support library and its consumers.
All four tools differed even when rustc removed the temporary paths.
Holding only the verified support directory fixed gave 0/4 matches
with original paths and 4/4 with remapping. The corresponding native
archives matched only in the latter pair. Keep this control separate
from the registry comparison. Neither experiment grants installed
qualification or changes the release build flags.

## Rehearse the unpublished pair on native hosts

The [source job](../workflows/ci.yml) tests matching 0.3.6 inputs in
parallel with the registry control. It stages the 19-file companion edit,
reconstructs the upstream support tree from the reviewed Git base and
verifies all 311 files in the Cargo package. The companion stays
unpublished. Both lockfiles supply the public dependency cache. Every
build has a new working tree, Cargo home and target directory.

[The source comparison](check_candidate036.py) puts verified support
inside each workspace. Cargo can then identify it relative to the workspace
without sharing a directory across builds. Check the exact resolved manifest
and frozen lock, compare the compiler metadata for both libraries and all
four tools, and compare two clean builds under each path setting. The
remapped pair uses `--remap-path-prefix=<fresh root>=/build`. Original bytes
determine equality. Differences after replacing path strings are diagnostic.
Release build flags stay unchanged.

On each Mac build for the native architecture with a deployment target of
11.0. On Linux run the provisioning tests for both GNU and musl and package
the static musl executables. Verify the platform, archive inventory and
exact bytes and version reports of each unpacked and temporarily installed
tool. Repeat the actual `install.sh` invocation with local fixture responses.
No installed receipt can transfer across different executable bytes.

The artifact `pair-source-036-<runner>-<commit>-<attempt>` retains four
JSON files for 14 days. Check the artifact digest before opening it.

| Record | Review |
| --- | --- |
| `plans.json` | Six synthetic plans with selected product and controller commits, four phase links and 30 required observations. The signed host inputs use disposable fixtures. |
| `installer.json` | The selected helper and linked package, tested targets, request digest, authorization counts and recovery digest. |
| `recovery.json` | Each simulated interruption, attempted reads, verified acquisition and final coverage. |
| `source.json` | Three record digests, actual support package, compiler and build metadata, executable and archive identities and temporary installation checks. |

Use the original, clean 0.3.5 development checkout as `peer` and the
upstream controller below as `upstream`. Include at least four commits of
upstream history. Prepare the native Rust 1.99.1 toolchain and the
distribution target as in the workflow. Use fresh external paths.

```sh
source=$(git -C "$peer" rev-parse HEAD)
cargo fetch --locked --manifest-path "$peer/Cargo.toml"
cargo fetch --locked --manifest-path "$upstream/Cargo.toml"
candidate=$(python3 -B "$peer/scripts/stage_v036.py" "$source" --root "$peer")
git -C "$peer" worktree add --detach "$work" "$candidate"
MACOSX_DEPLOYMENT_TARGET=11.0 CARGO_NET_OFFLINE=true \
  python3 -I -B "$work/.github/paired/check_candidate036.py" \
  "$upstream" "$source" "$target" "$reports"
```

The support projection lacks the final proof and release records. Repeat
the [complete local source procedure](../../docs/releasing.md#local-link-and-documentation-replay)
and later qualify the signed products and published packages separately.

## Reproduce

Select the matching upstream checkout at
`513750e52ac9cf6c001dcdb020aa34dddc4ce5d0`. From the qlirgo root, use
Rust 1.99.1 and a populated Cargo cache. The local comparison above used
`CARGO_PROFILE_RELEASE_STRIP=none` and `commit=992e642f4deeae57c906b2ac8626cce0f5a434cf`.
CI compares the actual tested revision with the normal strip setting.

```sh
commit=$(git rev-parse HEAD)
cargo fetch --locked
python3 -I -B .github/paired/test_pair036.py ../Qleisli
reports=$(mktemp -d)
python3 -I -B .github/paired/check_installer036.py ../Qleisli "$commit" \
  --with-recovery "$reports/recovery.json" --output "$reports/installer.json"
python3 -I -B .github/paired/compare_builds036.py "$commit" \
  --also-remap --output "$reports/builds.json"
```

Repeat the comparisons with `--shared-cache` for the diagnostic control.
Use `--also-remap` to run both path settings on the same host.
The three-host PR jobs run synthetic fixtures without release permissions.
Once the matching reviewed registry pin and signed tag exist, rerun both
candidate tools with `--tag-object` and the exact tag object ID. In that
mode they require the selected tagged commit, installer digest and matching
support version and refuse restamping. Product approvals, real public reads,
actual installations and installed qualification still require the separate
owner-reviewed release procedure.
