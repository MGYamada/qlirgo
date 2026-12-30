# Rehearsing the v0.3.6 pair before signing

This is the pre-freeze experiment for [#407](https://github.com/MGYamada/qlirgo/issues/407)
and [Qleisli #1494](https://github.com/MGYamada/Qleisli/issues/1494).
The [controller review](https://github.com/MGYamada/Qleisli/blob/018b7c8eedd43e6ae072703d771383599d7f1a18/release/v0.3.6-pair-review.md)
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

## Recovery across every job

[The interruption rehearsal](rehearse_pair036.py) starts 30 independent
scenarios. Each omits one of the phase, route, target and mode combinations.
The original signed observations cover every other job in that plan.
The controller checks the earlier decision, actual receipt bytes through
its verifier, original job identities, the interruption and the new owner
decision. A changed approval during backoff closes the acquisition.
An unstarted job can be selected again. An interrupted acquisition also
reserves its old job number and runner. A product failure cannot be
reclassified as an acquisition failure.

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

## Reproduce

Select the matching upstream checkout at
`018b7c8eedd43e6ae072703d771383599d7f1a18`. From the qlirgo root, use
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
