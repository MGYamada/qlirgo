# Release checklist

## Preparing the v0.3.6 candidate

### Registry support crate for 0.3.6

The bundle and each development engine pin [qleisli-tooling 0.3.6](https://crates.io/crates/qleisli-tooling/0.3.6)
under the `qleisli` alias. The published library contains 311 files in
1,181,067 bytes. Its SHA-256 is
`fd9ae7e0d26793eab9610dc32aab076a0d1043ac08ac03879e547a5e408a0bf4`.
Compare the [index](https://index.crates.io/ql/ei/qleisli-tooling), the
[download](https://static.crates.io/crates/qleisli-tooling/qleisli-tooling-0.3.6.crate)
and the [packaging inputs](https://github.com/MGYamada/Qleisli/tree/7b8cbc37c04b86e091ea411fb245b13b49c8184e/packaging/qleisli-tooling)
at the signed [Qleisli v0.3.6 release](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.6).
Verify every extracted file, including both manifests and the lockfile.
The library has no CLI target. Keep the three engine crates private.

Check all four locks with `cargo metadata --frozen --format-version=1` and
`scripts/qleisli_dependency.py`. Each workspace must resolve the same
registry archive without a local override. Preserve rustix 1.1.6 and
libc 0.2.191. Audit the four manifests independently. On each host,
the [checker action](../.github/actions/release-kernel/prepare.py)
verifies the pinned download and the extracted checker. On macOS verify
the code signature before execution.

Replay the [two examples and Fourier theorem](#replaying-the-stdlib-verification-record)
with the same clean Qleisli commit for runtime and proof,
`7b8cbc37c04b86e091ea411fb245b13b49c8184e`. Use the Apple Silicon CLI and
checker from that signed package. Build qlirgo with the registry locks,
Cargo 1.99.1, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_DEV_STRIP=none`
and `CARGO_INCREMENTAL=0`. Preserve this executable for the replay.
Pass `--qleisli-version 0.3.6` and all three binary digests, including
`--qlirgo-sha256`. Compare the outputs, theorem, premises, axioms and
standard library identities with the [source rehearsal](v036/stdlib-record.json),
then repeat with `--check` against the embedded record.

### Qualify the 0.3.6 registry build

Keep the release commit fixed from [qualification](#formal-release-and-dependency-pairing)
through publication. Compare the GitHub source archive separately with
the selected Git tree. Check the normalized package and perform a clean
Cargo installation of all four executables outside the checkout.
Run local graph, stale lock, nested dependency and checker tests.
Verify every native archive, platform linkage, installer, repeated
installation and checksum on both Mac architectures and Linux x86_64.
Run the following from the clean candidate and compare the resulting
archive byte for byte with the package checked at that same commit.

```sh
cargo +1.99.1 publish --dry-run --locked -p qlirgo --registry crates-io
```

Follow the [signed tag and release order](#tag-and-release-order).
Obtain separate authorization for the tag, registry publication and
GitHub publication. Keep both GitHub Latest selections at v0.3.5
through public verification. Do not promote or activate ordinary use
on the strength of a rehearsal.

After publication run **Verify published release** with `version=0.3.6`,
`previous_version=0.3.5` and `before_promotion` enabled. Bind the approved
commit, the two registry digests and the digest of `SHA256SUMS`.
Check the pinned and default paths and upgrade from 0.3.5. Retain
both Cargo tracking files. Require new [pair trials](pair-trials.md)
on the registry and prebuilt routes on all three hosts, with separate
authorizations for each phase. Keep the 24-hour limit. The 0.3.5
workflow and the offline recovery experiments confer no authority on
a new release. Repeat the default checks after separate promotion.

The [published package](https://crates.io/crates/qlirgo/0.3.6) has SHA-256
`ee74092a6574909baf45fe60044642983095ea46f5f5d1abed13e8c08af7c3e2`.
Compare the retained [installation checks](https://github.com/MGYamada/qlirgo/actions/runs/53281074500)
and [signed source](https://github.com/MGYamada/qlirgo/tree/20695332aa5516852f56332d4c82b4bdf27ba496).
Follow the [public pair procedure](../.github/paired/v036.md) to verify
both routes against the original Qleisli public replay on each host.

### Reproduce the pre-publication checks

Review the [pre-signing rehearsal](../.github/paired/rehearsal-v036.md)
before freezing either product. Compare both routes and all three host
families. The v0.3.6 lifetime is 24 hours in each phase. Verify package,
build and installed identities separately and retain the original receipts.
The preflight uses test keys. The v0.3.5 public procedure below remains
specific to its original version.

Use the [three-host source comparison](../.github/paired/rehearsal-v036.md#rehearse-the-unpublished-pair-on-native-hosts)
to inspect both product and controller pins and the selected helper before
requesting a signature. Verify the actual package, executable and archive
digests for the selected target. A successful fixture installation gives
no authority to carry forward a production receipt.

### Check the frozen v0.3.6 source pair

Preserve the [reviewed base](https://github.com/MGYamada/qlirgo/commit/72b65c89a7c2a6498e3ec15e3b2e3f53db0a403b),
the bootstrap commit `8b7f00b95f7a28f4014f4f0b926916ff91b32de3`
and the [replayed companion](https://github.com/MGYamada/qlirgo/commit/24a5bb4a993f624caa12bbc411c093fb88d66ccc)
on `codex/v036-source-pair-r3`. Leave the branch unmerged.
Earlier selections predate the diagnostic fix or January Actions updates.
Keep the [original plan](v036/stdlib-plan.json) and [replay](v036/stdlib-record.json)
separate from the embedded registry evidence.

```sh
source=72b65c89a7c2a6498e3ec15e3b2e3f53db0a403b
companion=24a5bb4a993f624caa12bbc411c093fb88d66ccc
product=78986321746148b473bd9d143102d4e7fcc388dd
python3 -B scripts/stage_v036.py "$source" --verify "$companion" --product "$product" --json
```

The [source workflow](../.github/workflows/v036-source-pair.yml)
uses this companion, the exact released Qleisli commit as `upstream`
and the published library digest as `archive_sha256`.
The workflow checks ancestry, the unchanged Qleisli build and proof inputs,
the four locks and a newly built support package. It runs Rust 1.85.0 and
1.99.1 on Linux x86_64 and Apple Silicon, plus 1.99.1 on Intel macOS.
Review all five jobs, including local Cargo installs and the three native
archives on 1.99.1. Retain the receipts and logs with the source selection.
The checkout, installation directory and archive are temporary. Qualify the [published library](#registry-support-crate-for-036)
independently of the source comparison and simulated handoffs.

### Local link and documentation replay

To repeat this historical rehearsal, use a clean qlirgo checkout at the
reviewed base above, with its original 0.3.5 manifests and locks,
the reviewed Qleisli 0.3.6 source revision, Python 3.11 or newer, Git,
Cargo 1.99.1 and provisioned caches. Use absolute paths for `qroot` and
the new external work directories. All test revisions below are local.
No branch, tag or current index is updated by the staging commands.

1. Stage the source companion from the reviewed qlirgo commit.
   The [stager](../scripts/stage_v036.py) checks the reviewed input tree
   including installer and evidence inputs. It changes exactly 19 files
   and leaves all four packages unpublished. Inspect the diff and locks.

   ```sh
   bootstrap=$(python3 -B scripts/stage_v036.py "$source")
   git diff "$source" "$bootstrap"
   python3 -B scripts/stage_v036.py "$source" --verify "$bootstrap" --json
   ```

2. In a disposable child of the synchronized Qleisli commit `product`,
   add the reported `version`, `commit`, `linter` and `locks` as
   `[support-pair."0.3.6"]` and `[support-pair."0.3.6".locks]` in
   `.github/ci/qleisli-companion.toml`. Keep every prior entry.
   Use Qleisli's `scripts/stage_qlirgo_support.py` to stage, package
   and verify the support crate from that **child**. Run
   `scripts/check_qlirgo_support.py` against the same child and bootstrap
   commit. Review `receipt.json` and retain the matching
   `target/debug/qlirgo` as `bootstrap_bin`. Do not reuse a support
   archive from a different source revision.

3. Verify the two stdlib examples and replay `Qleisli.QftGraph.check_fourier`
   at `product`. Supply all executable digests as `sha256:` followed by 64
   lowercase hex digits. The proof checkout must have the locked dependencies.
   The second child changes only the plan and the verified record.

   ```sh
   replay_std() {
     python3 -B scripts/verify_stdlib_evidence.py --qleisli-version 0.3.6 \
       --qleisli-source "$qroot" --lean-bin "$lean_bin" --qleisli "$cli" \
       --checker "$QLEISLI_KERNEL" --qlirgo "$bootstrap_bin" \
       --qleisli-sha256 "$cli_id" --checker-sha256 "$checker_id" \
       --qlirgo-sha256 "$bootstrap_id" "$@"
   }
   companion=$(replay_std --stage-v036 "$source" "$product")
   test "$(git rev-parse "$companion^")" = "$bootstrap"
   git worktree add --detach "$candidate" "$companion"
   evidence="$candidate/qrates/qlidoc/src/evidence"
   replay_std --plan "$evidence/stdlib-plan.json" --check "$evidence/stdlib-record.json"
   ```

4. Select `companion` instead of `bootstrap` in a new child of `product`.
   Use the same four original locks. Call the resulting Qleisli commit
   `upstream`. Repeat the upstream package and test steps in new directories.
   Retain `crate` and the second test directory `work`. In the clean staged
   qlirgo checkout, build the release binaries with a command-local Cargo
   patch for `$work/support` and frozen locks. On macOS set
   `MACOSX_DEPLOYMENT_TARGET=11.0`. Set `target` to the actual supported host.

   ```sh
   (
     cd "$candidate" || exit 1
     cargo --config "patch.crates-io.qleisli-tooling.path=\"$work/support\"" \
       build --frozen --release --bins --examples --target-dir "$build"
     python3 -B - "$build/release" "$target" "$artifacts" <<'PY'
   import sys
   from pathlib import Path
   sys.path.insert(0, "scripts")
   from distribution import write_archive
   write_archive(Path.cwd(), Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
   PY
   )
   ```

5. Review the archive and its unprefixed SHA-256. From the controller,
   check the original, unpacked and temporarily installed executables.
   The installer sees local fixture responses. The development and
   optimized builds have separate executable identities.

   ```sh
   python3 -B scripts/rehearse_v036.py \
     --source-root "$candidate" --companion "$companion" \
     --qleisli-root "$qroot" --upstream "$upstream" \
     --receipt "$work/receipt.json" --crate "$crate" \
     --target "$target" --bin-dir "$build/release" \
     --archive "$archive" --archive-sha256 "$archive_sha256"
   ```

The local Apple Silicon trial checked 311 support files, all four lockfiles,
and 846 passing tests across four workspaces. Five native tests are separate
from that count. The replayed evidence matched on a second execution.
The macOS archive passed platform and system-library checks, local installation
and repeat installation. This rehearsal grants no registry, signing,
installation or publication authority. Repeat it at the frozen inputs.

## Preparing the v0.3.5 official pair

### Registry support crate for 0.3.5

The bundle and each engine use [qleisli-tooling 0.3.5](https://crates.io/crates/qleisli-tooling/0.3.5)
under the Cargo alias `qleisli`. The archive is 1,172,051 bytes.
Its SHA-256 is `b96021617b157feff84ad1f17b3cd935b0d69916fb13b36a1e2a528d91ffa82e`.
Compare the index, downloaded archive, all 311 extracted files and the
[reviewed package inputs](https://github.com/MGYamada/Qleisli/tree/4312c24f295ab824b2bade6ecd78b0407a4e13ac/packaging/qleisli-tooling).
Check the four independent locks against the actual registry sources.
Preserve rustix 1.1.6 and libc 0.2.191. Audit all four workspaces.
Only the bundle can be published. Keep the engines development-only.

Use [Qleisli v0.3.5](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.5)
at `4312c24f295ab824b2bade6ecd78b0407a4e13ac`. The
[developer checker action](../.github/actions/release-kernel/prepare.py)
pins the package and extracted checker for each host. Require the
corresponding macOS signature before execution. Historical rechecks use
the checker selected by the tagged version.

Replay the [stdlib record](#replaying-the-stdlib-verification-record)
with that clean checkout for both runtime and proof, the signed Apple
Silicon CLI and checker from the same package, and the registry-linked
development build of qlirgo. Use Cargo 1.99.1, `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_PROFILE_DEV_STRIP=none` and `CARGO_INCREMENTAL=0`. Preserve the
exact executable used for replay. Supply `--qleisli-version 0.3.5` and
all three reviewed digests, including `--qlirgo-sha256`. Check the two
example outcomes, theorem, hypotheses, axioms, module and tool identities
before embedding a new record. Repeat with `--check` against the embedded bytes.

### Qualify and publish the 0.3.5 pair

Verify the normalized package, source archive, clean Cargo install and
the three native bundles on their supported hosts. Exercise local graphs,
stale locks and nested consumers. Run the registry dry run from the clean
candidate with Cargo 1.99.1 and compare the resulting archive byte for
byte with the checked package from that same commit.

```sh
cargo +1.99.1 publish --dry-run --locked -p qlirgo --registry crates-io
```

Obtain separate authorization for each publication and follow the
[signed tag and release order](#tag-and-release-order).
Preserve all previous releases and leave v0.3.4 as Latest.

After publication run **Verify published release** with version `0.3.5`,
previous version `0.3.4` and `before_promotion` enabled. Supply the reviewed
commit, both registry archive hashes and the digest of the approved
`SHA256SUMS`. Check explicit and default selection and the upgrade from
0.3.4. Retain the Cargo tracking files and verify both the registry and
prebuilt [pair trials](pair-trials.md) on all three hosts. Follow the
[v0.3.5 public pair procedure](../.github/paired/v035.md) for the fixed
download inventory, signed inputs, dispatch and retained observations. Require
version-specific public records and fresh authorizations for replay and
[activation](offline-pair-qualification.md). The v0.3.4 pair workflow
builds the private installer against the 0.3.4 tag. Both public pair
workflows select the reviewed tag object from their plans, bind it to
the workflow version and compare the installer and bundle legal files
with that signed commit. Historical trials still require the reviewed
default, retained artifacts and valid authorization. For 0.3.5, build
the example already in the selected tag.
Each installer accepts only its own compiled version and matching paths.
After separate promotion, repeat verification with `before_promotion` disabled.

## Rehearse the v0.3.5 source pair

This historical rehearsal used the [original main commit](https://github.com/MGYamada/qlirgo/commit/e89eb6fc0b338d586ff7ebff3f9855c522438a4b)
while normal builds still depended on 0.3.4. Use a full clone containing
that commit. The [generator](../scripts/stage_v035.py) uses a temporary
index. It leaves references, the checkout and the normal index untouched.

```sh
source_commit=e89eb6fc0b338d586ff7ebff3f9855c522438a4b
candidate=$(python3 -B scripts/stage_v035.py "$source_commit")
test "$candidate" = 0f9f6600013854963921794c24ba90d76b533d3d
git diff "$source_commit" "$candidate"
python3 -B scripts/stage_v035.py "$source_commit" --verify "$candidate" --json
```

The dedicated `codex/v035-source-pair` branch retains the reviewed
companion. Keep its commit out of main and release tags. The transition
covers four Cargo manifests and locks, six qrate
manifests, the shared version, contributor guidance, the compatibility
profile and its tests, the two trial utilities, the fixture installer and
the [replayed qlidoc plan and record](#replay-the-unpublished-035-stdlib-record).
All four Rust packages must have `publish = false`. The only local package
in each dependency graph besides the workspace itself must be the verified
support crate. Changed control files require a new transition review.

Verify the emitted commit and four SHA-256 values against the Qleisli
`support-pair."0.3.5"` entry in `.github/ci/qleisli-companion.toml`.
For a separately approved reproduction, the [source pair workflow](../.github/workflows/v035-source-pair.yml)
pins the original parent, companion, upstream commit and support archive.
Use these values only to reproduce that rehearsal.

```sh
qleisli_commit=4312c24f295ab824b2bade6ecd78b0407a4e13ac
support_crate_sha256=b96021617b157feff84ad1f17b3cd935b0d69916fb13b36a1e2a528d91ffa82e
gh workflow run v035-source-pair.yml --ref main \
  -f companion="$candidate" -f upstream="$qleisli_commit" \
  -f archive_sha256="$support_crate_sha256"
```

Verify the regenerated companion, the upstream source and std, the staged
package digest and all four frozen resolutions. Only a fresh Cargo home
outside the checkout receives the local patch. Build the native checker
from that same upstream commit. Retain the run ID, workspace digests,
tool and checker identities, archive inventory and local installation
results for Linux x86_64, macOS Apple Silicon and macOS Intel.
These unsigned trials use temporary prefixes and local installer responses.
They cannot establish publisher identity or qualify a registry download.

After the approved upstream publication, compare the archive with the
registry index and reviewed package. In a separate change on main, update
the four registry pins and checksums, supported release profiles, checker
digests, documentation and release notes. Refresh stdlib evidence from the
qualified release. Repeat package, native installation and upgrade checks
on each supported host. Follow the publication checklist only under
separate authorization.

### Replay the unpublished 0.3.5 stdlib record

The frozen parent contains the 0.3.4 evidence in `qrates/qlidoc/src/evidence/`.
The 0.3.5 manifest has a different digest even when the eight module
sources are identical. The source transition copies the reviewed
[plan](v035/stdlib-plan.json) and
[record](v035/stdlib-record.json) from the committed tree into
the temporary index. It checks both sets of files and the Lean driver.
The installation trial still requires two successful ordinary checks,
two matching executions and a verified Lean replay.

The record uses Qleisli `2a10e96eafbc319d0ba23ff8cf17874febcc2e6c`
for runtime and proof, and its original qlirgo companion
`ac5bfd9e605c20286a8321f5747076788d4bdf22` for ordinary checks.
This fixes the tools before embedding their observations. The subsequent
Qleisli commit selects the new companion. The rehearsal compares the
Cargo, compiler, standard library, arithmetic, kernel and proof inputs
of that commit with the inputs used for replay.

Use a clean checkout of the pinned Qleisli source, its Lake dependencies,
Lean 4.35.0, the Qleisli runner and matching native checker, and a qlirgo
build linked to the checked 0.3.5 support archive. Supply independently
checked executable digests with the `sha256:` prefix. Run from qlirgo main.

```sh
python3 -B scripts/verify_stdlib_evidence.py --qleisli-version 0.3.5 \
  --plan docs/v035/stdlib-plan.json --qleisli-source "$qleisli_root" \
  --qleisli "$cli" --qleisli-sha256 "$cli_digest" \
  --checker "$kernel" --checker-sha256 "$kernel_digest" \
  --qlirgo "$ordinary" --qlirgo-sha256 "$ordinary_digest" \
  --lean-bin "$lean_bin" --check docs/v035/stdlib-record.json
```

To refresh the record, pin the reviewed runtime and proof commits in the
plan and replace `--check` with `--output` and a fresh path. Repeat with
`--check` against the new output. Review the observations, theorem,
premises, axioms and tool identities before replacing the staged record.
Review the output of `git ls-tree -r HEAD --` for `EVIDENCE_INPUTS` in
qlirgo and `git ls-tree HEAD --` for `REPLAY_INPUTS` in Qleisli. Bind
their exact bytes, including final newlines, by SHA-256 in
`stage_v035.py` and `rehearse_v035.py` respectively. Preserve the frozen
rehearsal inputs for 0.3.5.
Changes require a new review and a new candidate. Keep the registry record
separate from the original source trial.

## Preparing the v0.3.4 official pair

### Registry support crate for 0.3.4

Use the [0.3.4 support archive](https://crates.io/crates/qleisli-tooling/0.3.4)
under the alias `qleisli` in all four workspaces. Its SHA-256 is
`2e342f95d23092d91a99e0df5c6c091d0f1d55e41413d12f57134fabccbf6337`.
Compare the exact archive to the registry index and the approved upstream
package. Check the extracted files and the sources and checksums in each
lockfile. The graph reader comes from the linked library. Verify both the relocated graph corpus and the
failure cases for stale locks before packaging.

Keep the [source rehearsal](https://github.com/MGYamada/qlirgo/commit/cf0138d1ef17d2e87bf05dc16f9a92c190f37963)
and its local Cargo patch outside this release. The lockfiles in the source
rehearsal do not authenticate a registry download. Preserve the version
pins for rustix 1.1.6 and libc 0.2.191 and audit all four workspaces under
the [shared policy](../deny.toml).

Use the [developer checker action](../.github/actions/release-kernel/prepare.py)
to verify the archive and checker independently on each host. Pass the exact
Qleisli version in the action's `version` input. CI and native distribution
tests select `0.3.4`. Published-release verification derives the version
from the reviewed tag's support dependency, including for 0.3.2 and 0.3.3.
Keep both SHA-256 pins for each version and host. Check the archive before
extraction and the extracted checker before execution. Reject an unknown
version or host before downloading anything.

For the [stdlib record](#replaying-the-stdlib-verification-record), bind the exact
Qleisli release checkout, signed Apple Silicon CLI and kernel, and an
independently hashed development build of the registry-linked qlirgo. Use
Cargo 1.99.1 with `CARGO_PROFILE_DEV_DEBUG=0`. Run
`scripts/verify_stdlib_evidence.py` with `--qleisli-version 0.3.4` and the
three expected executable digests. Compare the generated record to the
checked-in bytes, including the Lean declaration and proof identity.

### Qualify and publish the 0.3.4 pair

Apply the [route checks](#qualify-the-distribution-routes) to 0.3.4 and
preserve the published 0.3.3 artifacts. Follow the
[trial procedure](pair-trials.md) on all supported hosts and review each
registry installation and each prebuilt bundle independently. Capture the
exact Cargo tracking files and test the offline checks from a clean prefix.
Verify the signed tag against [the pinned key](../scripts/release-signers)
before pushing, then compare the remote tag object with the verified local
object before release. Use the [release order](#tag-and-release-order).

After publication approval, leave Latest on 0.3.3 and run
**Verify published release** with version `0.3.4`, previous version
`0.3.3` and `before_promotion` enabled. Supply the checked commit, both
approved registry archive digests and the SHA-256 of the candidate's
`SHA256SUMS`. Confirm the default installation still selects 0.3.3 and
an explicit 0.3.4 installation selects the reviewed bytes. Check the
upgrade and both [activated routes](offline-pair-qualification.md) on
all three hosts. After separate promotion approval, repeat the verification
with `before_promotion` disabled and require a default 0.3.4 installation.

## Preparing the v0.3.3 official pair

### Registry support crate for 0.3.3

The bundle and the three engines use the [published support library](https://crates.io/crates/qleisli-tooling/0.3.3)
under the alias `qleisli`. The archive is 1,109,140 bytes with SHA-256
`2e4e7b777dff57b04e3bb2193ba8b0275e7047e76ba5ae54e072a5eadd361edb`.
Compare the index checksum, the actual Cargo archive and its extracted files.
Each workspace fixes rustix 1.1.6 and libc 0.2.191. Run the advisory,
license and source audits against all four locks with the shared
[policy](../deny.toml). Keep RUSTSEC-2026-0486 out of the ignore list.

The [developer checker action](../.github/actions/release-kernel/prepare.py)
pins the [public Qleisli assets](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.3)
from [27f99702](https://github.com/MGYamada/Qleisli/commit/27f99702dfaba6e9940f1823e1e86dd0d363db47).
It checks the package and extracted kernel separately on all three hosts
and checks the macOS executable signature. This is a development fixture.
Keep the source rehearsal at
[`d1ab7413`](https://github.com/MGYamada/qlirgo/commit/d1ab741303eaa1f6543c6c62ae9fb942b30958e0)
separate from this registry build. Its temporary link and development
locks are confined to the rehearsal.

For the documentation evidence, select the same upstream checkout for
the runtime and proof, the signed Apple Silicon CLI and checker, and
a Cargo 1.99.1 development build of the registry-linked qlirgo with
`CARGO_PROFILE_DEV_DEBUG=0`. Review the expected executable digests
independently. Run `scripts/verify_stdlib_evidence.py` with
`--qleisli-version 0.3.3`, the paths and all three digests. Use
`--check qrates/qlidoc/src/evidence/stdlib-record.json` to compare the
observed output and the pinned Lean theorem. Rebuilds may have different
executable identities. Preserve the exact selected build for replay.

### Qualify the distribution routes

Follow [the stage procedure](pair-trials.md) and
[Qleisli #858](https://github.com/MGYamada/Qleisli/issues/858).
Keep v0.3.2 records and all published assets intact. Repeat on the final
v0.3.3 bytes with a separately reviewed matching checker profile.

- Before exposure, qualify the final candidate and replay its issued record.
  On native Apple Silicon **and** Intel macOS, verify the signed CLI and
  kernel, Developer ID installer signature, notarization and stapling of
  the versioned package. Keep Gatekeeper enabled without overrides.
- Compare the actual public downloads with the qualified bytes. Repeat
  installation, first-qubit, Bell and wide-phase smokes, online and fresh
  offline first use and replay. Keep receipts for the exact same package.
- Audit the normalized registry package and clean installation using the
  published support library with no checkout or overrides. Qualify actual
  crates.io qlirgo separately from each advertised bundle on every supported
  host. Record linkage, notices, checksums, relocation and installed bytes.
  Verify a missing, wrong-release and same-version modified checker separately.
- From outside the checkout, run `qlirgo doctor`, `qlirgo new first`, then
  `qlirgo check` inside `first`. Repeat offline without Cargo, Lean, Lake,
  Python, checker overrides or ambient search. Confirm the selected tools,
  checker, source and native requests. Require independent approval for
  each publication and for promotion after successful replay.

### Verify public 0.3.3 before promotion

Publish only after separate authorization. Leave Latest on v0.3.2 during
qualification. After publication run **Verify published release** for
`0.3.3`, previous version `0.3.2`, with `before_promotion` selected.
Provide the verified commit, the two approved registry archive digests
and the digest of the exact candidate's `SHA256SUMS`. This read-only mode
requires the previous default, compares its installer and exercises both
the unversioned 0.3.2 installation and explicit 0.3.3 installation. It
also verifies the public registry build and upgrade on all three hosts.

For 0.3.3 and later, the registry build receipt retains Cargo's original
`.crates.toml` and `.crates2.json` text in `cargo_tracking`. Check the
approved handoff digest and validate both files against the native build.
Restore those exact UTF-8 bytes beside `bin/` in a fresh protected prefix.
They identify the tracked layout. Authenticate the installed executables,
approved record pins and upstream package independently. Never invent a
tracking marker for an untracked copy.

Qualify the actual registry handoff and the
[paired prebuilt installation](offline-pair-qualification.md#paired-prebuilt-installation)
independently, including trial replay and ordinary activated commands.
The developer installation checks alone do not qualify these routes.
After separate approval and promotion, repeat the workflow with
`before_promotion` off. Standard verification requires the new formal
release to be Latest and checks its default installer.

## qlirgo 0.3.2 pair qualification

Follow the [offline pair qualification draft](offline-pair-qualification.md)
for independently acquired route records and the installed native probe.
The production selection and acquisition interfaces require separate review.

Use the stdlib [verification record replay](#replaying-the-stdlib-verification-record)
with `--qleisli-version 0.3.2`, `--plan PATH` and `--qlirgo-sha256 sha256:HEX`
for the aligned candidate. Select a reviewed plan that pins the actual
Qleisli runtime and Lean proof inputs. Keep the plan and newly generated
record together when reviewing the candidate qlidoc build. Use the same
candidate CLI, checker and companion builds that the release evidence names.

### Rehearse the 0.3.2 source pair

This section preserves the pre-publication rehearsal at
[89d3b2e](https://github.com/MGYamada/qlirgo/commit/89d3b2ec17fa52ca88e0f013ddbfbd9d291fd91c).
Start at that revision to reproduce it. For current releases use the
[registry procedure](#registry-support-crate-for-032). The command creates an unreferenced local commit for
Qleisli's support checker. It preserves the index, worktree and branch.
The pinned transition covers four Cargo manifests and locks, both qrate
manifests for each engine and the shared version declaration. If any of
these 15 inputs has changed since the reviewed base, review a new transition.

```sh
pin=$(PYTHONPATH=scripts python3 -B -c 'import stage_v032; print(stage_v032.PIN)')
git fetch --no-tags origin "$pin"
source_commit=$(git rev-parse HEAD)
candidate=$(python3 -B scripts/stage_v032.py "$source_commit")
git diff --stat "$source_commit" "$candidate"
```

Use the reviewed Qleisli checkout and full commit, the matching packaged
`qleisli-tooling` crate, the verified native checker for this host and a
new work directory. Use absolute paths and prefetch the locked Cargo inputs.
The checker runs all four workspaces with frozen resolution. Retain its
receipt with the two source commits, package digest and native checker digest.

```sh
python3 -B "$qleisli_root/scripts/check_qlirgo_support.py" \
  --root "$qleisli_root" --commit "$qleisli_commit" \
  --companion-root "$PWD" --companion-commit "$candidate" \
  --crate "$support_crate" --kernel "$kernel" --work "$new_work_dir"
```

The rehearsal keeps `publish = false` and uses a local support package.
Keep this temporary commit out of release branches. The registry build supersedes this source transition. The installed pair and release evidence
still need independent qualification.

### Replay the 0.3.2 qlidoc evidence for Pages review

The source transition alone retains the 0.3.1 stdlib verification record.
For Qleisli #882, use the clean Qleisli checkout at
`c194dfdaf36dbdab44288ec7dcc4bb57a3679150` for both examples and proofs.
Use the pinned Lean toolchain and dependencies, the selected CLI and native
checker, and the ordinary qlirgo executable built from the source transition.
Obtain their three expected `sha256:HEX` values from the reviewed build
records. Use absolute paths. Run from the reviewed qlirgo checkout above.

```sh
replay_stdlib() {
  python3 -B scripts/verify_stdlib_evidence.py --qleisli-version 0.3.2 \
    --qleisli-source "$qleisli_root" --lean-bin "$lean_bin" \
    --qleisli "$cli" --qleisli-sha256 "$cli_digest" \
    --checker "$kernel" --checker-sha256 "$kernel_digest" \
    --qlirgo "$ordinary" --qlirgo-sha256 "$ordinary_digest" "$@"
}
review=$(replay_stdlib --stage-v032 "$source_commit") || exit 1
test "$(git rev-parse "$review^")" = "$candidate" || exit 1
git diff --stat "$candidate" "$review"
```

This command checks the evidence subtree against the pinned companion,
retargets both source fields in the plan, runs the examples and replays the
Lean theorem. It accepts no replacement plan, record or separate proof tree.
Only `stdlib-plan.json` and `stdlib-record.json` change in the second local
commit. Retain the source, parent and child IDs with the review evidence.

Repeat the support check with `--companion-commit "$review"` and a fresh
work directory. Rebuild all four tools, verify the ordinary qlirgo digest
still matches, and set `ordinary` to the rebuilt executable. From an
extraction of `git archive "$review"`, run
`replay_stdlib --check qrates/qlidoc/src/evidence/stdlib-record.json`.
Verify the rendered examples and proof with that build of qlidoc. A changed
tool digest requires a fresh review. Keep the original support audit intact.
Pages selection and deployment each require separate approval.

## qlirgo 0.3.1 preparation

Use Rust 1.99.1 for primary builds and distribution. Keep Rust 1.85.0 in the
independent compatibility lane on Linux and macOS. The separate Lean job
builds a Mathlib 4.35.0 module with Lean 4.35.0 from a fixed Mathlib commit.

Align official Qleisli and qlirgo product versions by default through 0.4.4.
Review and record any exception against the actual paired artifacts. Keep
release approvals separate, keep qleisliup independently versioned, and ship
qlirgo, qlilint, qlifmt, and qlidoc at one exact qlirgo product version.

1. Qualify the selected Qleisli 0.3.1 candidate on an isolated checkout using
   its exact source or candidate crate, a temporary Cargo source override,
   and the corresponding native checker and bundled std. Record the upstream
   revision, locked dependencies, build inputs, and checker digests.
   Run `python3 scripts/qleisli_dependency.py --v031-lean-source=/path/to/qleisli`
   to check the Lean 4.35.0 pins and the exact Mathlib 4.35.0 lock in both
   upstream proof workspaces. Run the upstream kernel audit and proof
   workspace builds against those same sources.
2. After Qleisli publishes, update the exact qlirgo dependency and all four
   registry locks together. Verify the published crate checksum, native
   inventory and checker identities. Re-run ordinary bundle CI on both Rust
   pins and the supported native hosts. Qualify authenticated installation
   through qleisliup 0.1.7 separately when the manager is ready.
3. Verify the [linter upgrade](#linter-upgrade) and the
   [project Pages workflow](../manual/src/documentation.md#publish-project-documentation).
   [Regenerate the qlidoc stdlib verification record](#replaying-the-stdlib-verification-record)
   with the selected Qleisli 0.3.1 pair.
   Run the package and Cargo-free installation checks. Record the verified
   commit and assembled assets before seeking publication authorization.

The 0.3.1 pair uses Qleisli's published registry crate, the Linux and Apple
Silicon checker archives, and an Intel Mac checker rebuilt from the same crate.
Prior tags and published installers remain the reference for their versions.
See [#60](https://github.com/MGYamada/qlirgo/issues/60),
[#61](https://github.com/MGYamada/qlirgo/issues/61),
[#74](https://github.com/MGYamada/qlirgo/issues/74), and
[#81](https://github.com/MGYamada/qlirgo/issues/81).

### Linter upgrade

Starting with 0.3.1, run `qlilint` and use `qlirgo lint --qlilint=PATH`
when selecting the executable explicitly. Update JSON consumers to expect
`qlilint.result` (schema 1) and the tool name `qlilint`. Existing lint policy
files and rule IDs carry over. The Rust engine is development-only, and the
four binaries are installed through the single public `qlirgo` crate.
Audit the executable name and package namespaces before publication.

Use the target release's native installer with the existing prefix. It
checks the exact executable names and versions, switches the complete
bundle, and removes the superseded managed linter link. Verify upgrade from
0.3.0 and repeated installation. Exercise downgrade by passing
`--version 0.3.0` to the 0.3.1 installer. Check the legacy name against the
original 0.3.0 artifacts.

## qlirgo 0.3.0 release train

Promote `0.3.0-alpha`, `0.3.0-beta`, and `0.3.0` in order. Keep the exact
Qleisli `=0.3.0` dependency and its matching native checker throughout the
train. Use the exact product version in the four Rust manifests and locks,
the docs.rs URL and the dated changelog entry. Use `0.3.0` in the six bundled
qrate manifest files. List each approved product version with its Qleisli
pairing in the target installer. If a prerelease needs a corrective release,
use the next positive numbered revision and qualify a fresh candidate.

Alpha qualifies project creation, adoption, metadata and the explicit
prerelease installer. Beta qualifies environment diagnostics, qrate version
editing, CLI/JSON compatibility and the published manual. Stable qualifies
the same workflows with the formal latest installer and upgrades from
`0.2.9` and the qualified beta. Run the published verification workflow once
for each upgrade source.

Include the guide-fragment and module-index compatibility notes from the
0.3.0 changelog in the formal release notes.

For each approved publication, record the exact commit, source and package
verification, native distribution artifacts and checksums. Publish the
verified crate, verify exact-version installation and publish the same commit
as a signed annotated `vVERSION` tag with the five native distribution assets,
in the [tag and release order](#tag-and-release-order). Set the GitHub
prerelease flag and disable latest for alpha and beta. Promote the formal
release only after its complete asset set is available. If publication stops
partway through, resume with the same verified commit and artifacts.

## Tag and release order

GitHub Immutable Releases are enabled for this repository from 2026-12-14.
Once a release is published:

- its assets cannot be modified or deleted;
- its title and notes stay editable;
- its tag name can never be used again, even after the release is deleted.

Releases published earlier, v0.3.2 and before, are not covered. GitHub does
not document whether an asset can be added after publication, so treat the
asset list as final when the release is published.

Create every release in this order:

1. Create a signed tag for the verified release commit, verify it, and push
   it.
2. Create the release as a draft for that tag.
3. Attach the five native distribution assets from the verified candidate's
   release-assets artifact: the three archives, `install.sh` and `SHA256SUMS`.
4. Check the draft. Its tag must name the release commit, and each attached
   asset must be the local file that `SHA256SUMS` lists.
5. Publish the draft with the prerelease and latest flags of its release type.

```sh
git tag -s vVERSION -m "qlirgo vVERSION" RELEASE_COMMIT
git -c gpg.ssh.allowedSignersFile="$PWD/scripts/release-signers" -c gpg.minTrustLevel=fully verify-tag vVERSION
git push origin vVERSION
gh release create vVERSION --draft --verify-tag \
  --title "qlirgo vVERSION" --notes-file NOTES ASSET_DIR/*
git ls-remote origin 'refs/tags/vVERSION^{}'
gh release view vVERSION --json tagName,isDraft,assets
gh release edit vVERSION --draft=false
```

`git ls-remote` prints the commit that the pushed tag names. Do not read it
from the draft: its `targetCommitish` field holds a branch name. Each asset in
the `gh release view` output carries its SHA-256 `digest`. Compare it with
`SHA256SUMS` and with the local file.

For tags from v0.3.3, configure Git for SSH signing with the approved
release key. The published-release verifier checks the annotated tag's
embedded name, direct target and signature against
the preceding signed release's [signer inventory](../scripts/release-signers).
Starting at v0.3.4, `scripts/verify_publication.py` checks each inventory
against the SHA-256 for its version range. It walks the reviewed tag objects
in `SIGNED_RELEASES` using the initial key below. The upgrade-test selection
and the caller's working copy cannot supply a signing key. Git object
replacement is disabled during release selection and archiving.

Review the dispatched verifier independently, including the complete list
of fingerprints in `scripts/test_verify_publication.py`. After publication
record the reviewed tag object in `SIGNED_RELEASES` before the next release.
For a rotation, approve the complete replacement inventory and add its
first version and digest to `SIGNER_INVENTORIES`. Sign the transition tag
with a previously authorized key. Only after that tag has been verified
and recorded can the new key sign a subsequent release. Keep earlier
ranges and tag records for replay and upgrade checks.

The initial key is the
one that verified the official v0.3.3 tag, object
`9a86d0988bed58d4b5228f8326b8eb9b21035385`, and has fingerprint
`SHA256:TV6bemSJekDGwb/TZfM4uh7ZKWwoqh9x6Pxz+rJAwj0`. Review any
rotation independently before first use. The historical exceptions
through v0.3.2 require their exact recorded release commits.

Verify before pushing. The `protect-release-tags` ruleset refuses to update or
delete a `v*` tag, so a pushed tag cannot be signed again or corrected.

`--verify-tag` stops when the tag is not on the remote. Do not let the release
create the tag with `--target`: a tag that GitHub creates for a release is
lightweight and carries no signature.

Never publish first and attach afterward. Correct a mistake found after
publication with a new version. Do not delete the release to repair it: the
assets would be gone and the version's tag name could not be used again.
After publication, run the `Verify published release` workflow as before.

## Formal release and dependency pairing

Qlirgo 0.3.0 targets the exact Qleisli 0.3.0 release. The compiler, native
checker and bundled std are one Qleisli release. The four qlirgo executables
are one separately versioned bundle. Before Qleisli is published, qualify the
pinned pair using Qleisli's checked candidate crate and an isolated Cargo
source override. The candidate override and temporary locks do not qualify
a registry package.

After publication, pin the verified registry crate in the root and three
independent Cargo locks. Check its checksum against the upstream released
crate and verify the native checker on each host. Complete the existing
bundle CI, native distribution, package, dry-run and installation checks
before publishing a formal qlirgo release. Retain the same verified commit for the crate, tag
and all five GitHub release assets. The published 0.2.0-beta uses
`=0.3.0-beta` and remains available under its explicit version.

Root Cargo `[package].version` is the qlirgo release authority. The independent
Rust engines declare the same full product version. The bundled qrates use
the canonical base version. Edition selection, qrate schema and result
protocol versions have their own contracts.

Release qualification uses the exact candidate’s ordinary
Linux/macOS × Rust 1.85.0/1.99.1 CI, crate packaging and clean installation, the
registry dry run, and the three native distribution jobs with asset collection.
For a formal release, check that the `README.md` release link, installer URL,
`--version` argument, example installation prefix, and crates.io link all name
the candidate version. Retain the target-release installer advice and Intel Mac
checker instructions. Check that the candidate installer lists the exact
Qleisli version for the candidate and rejects unknown release versions with
directions to their own installer. Before publishing, run
`python3 scripts/release_version.py --check-changelog .` in the candidate.
The command requires one dated changelog heading for the full Cargo package
version, including any beta suffix. Other versions and an `Unreleased`
section for future work are allowed. Native distribution CI applies this
check on manual runs and release tags, and verifies tag versions against Cargo.toml.

### Keep the current documentation aligned

For each version bump, compare the manual introduction (`manual/src/index.md`)
with the root package version and check all four Cargo manifests against
the pins in `docs/specification.md`, `docs/qlilint-clippy-compatibility.md`,
`docs/adoption-plan.md`, `docs/qrate-development.md` and
`docs/qrate-extraction-plan.md`. Check the
extraction plan and `docs/naming-migration.md` against the current parent,
build-record and child protocols. Keep historical release and baseline
references attached to their original versions. Compare archive names,
the linter executable and install paths with `scripts/distribution.py` and
`install.sh`. Run `python3 -B scripts/test_documented_release.py` in the
repository before staging the candidate.

### Registry support crate for 0.3.2

The four v0.3.2 workspaces pin [qleisli-tooling 0.3.2](https://crates.io/crates/qleisli-tooling/0.3.2)
as `qleisli`. The approved 1,089,621-byte archive has SHA-256
`7a309f2b0107dd2e3ccb41538e50c8f618f4df06389b3963c59db88c0f87ca93`.
CI verifies the locked archive and its extracted contents. For developer tests
it extracts the native checker from the public Qleisli release and checks
the asset and executable independently against reviewed digests. The native
checker ships separately from the support library.

Test the normalized crate with a tracked Cargo installation and authenticated
test records. The developer package suite also tests native operations outside
the tracked installation using a separate prefix. Neither test issues production
records. Before publishing qlirgo, use a fresh Cargo home to review its normalized
package and the actual resolved support archive against the approved checksum.
The pre-publication receipt and the published build both require the
normalized qlirgo package as the sole local root. Every dependency in the
lock and resolved graph must come from crates.io. Both checks reject GMP
and MPFR dependencies, including those locked for other platforms. Each
package in the target's resolved graph must match a locked name and version.

```sh
export CARGO_HOME="$fresh_cargo_home"
cd "$extracted_qlirgo_package"
rustup run 1.99.1 cargo fetch --locked
rustup run 1.99.1 cargo metadata --frozen --format-version=1 > "$metadata"
python3 "$release_tools/qleisli_dependency.py" --metadata "$metadata" \
  --manifest-path Cargo.toml --cargo-home "$CARGO_HOME" \
  --support-sha256 "$approved_support_sha256" > "$support_receipt"
rustup run 1.99.1 cargo build --frozen --release --bins
```

Run **Verify published release** from a reviewed verifier ref after
publication. For 0.3.2 the workflow includes the reviewed release record and
defaults to upgrading from 0.3.1. Any explicit review inputs must agree with
that record. Run the verifier from the updated branch, since the immutable
0.3.2 tag contains the earlier workflow.

```sh
gh workflow run release-verify.yml --ref main -f version=0.3.2 -f previous_version=0.3.1 -f pinned_only=true
```

Use `pinned_only=true` for historical verification after Latest changes.
This checks the tag, reviewed commit, registry inputs, release metadata,
checksums, versioned installer and requested upgrade. It skips Latest and
the default installation path. Leave it off for promotion checks. Before
promotion, `before_promotion=true` requires the previous default. After
promotion, leave both options off to verify the promoted default. The two
flags cannot be enabled together.

For later releases, supply the full source commit (`qlirgo_commit`),
the two approved crates.io archive digests (`qlirgo_sha256` and
`support_sha256`), and the SHA-256 of the verified candidate's
`SHA256SUMS` file (`checksums_sha256`) in lowercase hexadecimal. Take
all four values from the same pre-publication review. Set `previous_version`
for each required upgrade.

Run from the reviewed workflow revision for the release pair, with the
release and upgrade source tags in its Git history. The workflow reads
the tagged manifest without switching the verifier checkout, checks the
commit and package version, and exports the source into a separate
directory. Both native matrices use that same commit. The actions and the
registry verification scripts come from the workflow revision. Only the
historical 0.3.0 and 0.3.1 protocols use verification scripts from the
fixed release commits in `scripts/verify_publication.py`. On each
distribution host the workflow downloads all five public assets and
checks their sizes and digests against GitHub, compares the approved
checksum file with the reconstructed inventory, and compares `install.sh`
with the tagged source, including the previous installer for upgrades.
The native verification jobs use the requested qlirgo version for archive
names, companion tools and install paths. They derive the bundled qrate
version from its three numeric components. They check the independently
selected support version against the tagged manifests, Cargo metadata,
lockfile, approved registry archive, bundled stdlib and tool identities.
Use a verifier revision with the reviewed native checker for that support
version. The local installation rehearsal uses the tagged installer.
The workflow checks the real versioned installer, the default installer
while the release is Latest, and the requested upgrade against the native
archive. A prerelease must stay off Latest. Retain the metadata, checksums
and native checker manifest from each job.

The native Rust 1.85 jobs check the acquired registry packages,
the exact support alias and lock, and the installed four executable identities.
They select the qlirgo crate by the requested product version and read the
linked `qleisli-tooling` version independently from the exact `qleisli`
alias in the tagged root manifest. The registry verifier checks those
two versions against the normalized crate, its lock and the installed tools.
Each target's Actions artifact contains the JSON build record and a tar file
for use in the separate installed-pair rehearsal. Retain the record with the
authorized acquisition inputs. The registry build uses the published crate
and lock without Cargo overrides.

To verify the same registry acquisition and install on a supported native host,
run the workflow command from the trusted verifier checkout. Set
`qlirgo_version` to the release version without the tag's `v` and
`support_version` to the exact linked version without the leading `=`.
For v0.3.2 both values are `0.3.2`.

```sh
python3 scripts/verify_published_registry.py \
  --qlirgo-version "$qlirgo_version" --support-version "$support_version" \
  --target "$native_target" --qlirgo-commit "$approved_qlirgo_commit" \
  --qlirgo-sha256 "$approved_qlirgo_sha256" --support-sha256 "$approved_support_sha256" \
  --retain-archive "$handoff" > "$build_record"
```

Choose a new file for `--retain-archive` in an existing directory. The
verifier checks both original crates and all four executables again before
exposing the tar file. The tar stores executable permissions and the build
record, including workflow provenance on Actions. Its digest and length are
in the outer JSON record's `handoff` field. Omitting the flag produces only
the build record.

Use the tar SHA-256 from the independently verified acquisition record for
the selected host. Before staging the registry tools in a clean installation,
check the retained bytes offline on the acquisition host.

```sh
python3 scripts/registry_handoff.py --archive "$handoff" \
  --qlirgo-version "$qlirgo_version" --support-version "$support_version" \
  --sha256 "$approved_handoff_sha256" --target "$native_target"
```

To investigate reproducibility, pass `--compare-with "$second_handoff"`
and `--compare-sha256 "$second_approved_sha256"` to the same command.
It verifies both archives separately and reports package, compiler,
tracking and executable equality. Neither build receives an installed
qualification from this comparison. See the
[offline recovery rehearsal](../.github/paired/recovery.md) for an example.

With a single archive the command validates the full digest, inventory, file modes, sizes
and individual hashes, and prints the embedded build record. Use the original
`.crate` files and the exact `bin/` contents in the `crates_io` qualification.
The archive serves only as internal evidence for this route. Qualify the same
tools with the exact public Qleisli installer. Retain separate evidence for
the installed checker, authenticated snapshot, revocation checks and clean
offline first use under the [offline pair procedure](offline-pair-qualification.md).
[Qleisli #858](https://github.com/MGYamada/Qleisli/issues/858)
[qlirgo #176](https://github.com/MGYamada/qlirgo/issues/176)
Keep all previously published files intact.
Developers can run optional extraction verification locally. See the
[local verification instructions](qrate-development.md#verifying-without-the-original-checkout).

The pinned Qleisli 0.3.0 Linux loader still uses the generic Linux open flags
on AArch64. Keep Linux ARM64 outside the distribution matrix until the pinned
loader supports that host. Qualify the supported checker with native Linux
ARM64 musl tests on Rust 1.85 and the archive and Cargo-free installer checks
before adding a release asset. See [issue #18](https://github.com/MGYamada/qlirgo/issues/18).

## User manual

The [qlirgo User Manual](https://mgyamada.github.io/qlirgo/) is published
from `manual/` by the [User manual workflow](../.github/workflows/user-manual.yml).
For the initial deployment, select **GitHub Actions** in the repository's
**Settings → Pages → Build and deployment → Source**. The workflow deploys
manual changes on `main`. To deploy again, dispatch **User manual** on `main`.

Use [mdBook 0.5.4](https://github.com/rust-lang/mdBook/releases/tag/v0.5.4)
and mdbook-katex 0.10.0 to build the manual from a release candidate checkout.
The preprocessor renders the math to HTML and MathML during the build.
Keep the KaTeX CSS and WOFF2 files in sync with the embedded renderer.
See [the source and licenses](../manual/src/katex/LICENSE.txt).

In manual prose, write `\\(\ket{0}\\)` for inline math and use
`\\[` and `\\]` on separate lines for display math. Inside a formula
use ordinary TeX, including `\\` between matrix rows. Keep notation in
[the macro file](../manual/theme/macros.txt). These settings apply to
the manual only. The `qlirgo doc` command has its own renderer.

```sh
cargo install --locked --version '=0.10.0' mdbook-katex
mdbook build manual
python3 manual/check_math.py manual/book
```

Open `manual/book/index.html` to review the generated chapters. Before
publishing v0.3.0 and later releases, confirm the workflow builds the manual
reproducibly on the release tag. Confirm that the `main` deployment and
live index verification have passed with the release's manual content.
Include the manual URL in the GitHub release notes.

### Refresh the API reference math assets

The standalone qlidoc qrate owns its browser renderer independently of
the manual. To reproduce the files under `qrates/qlidoc/src/render/katex`,
use the pinned npm archive from the repository root.

```sh
npm pack --ignore-scripts katex@0.19.1
python3 scripts/update_qlidoc_katex.py katex-0.19.1.tgz
```

The script checks the archive digest and embeds only the WOFF2 sources.
For an upgrade, review the browser distribution, font inventory and
licenses. Update the pin, digest, qrate license file and `NOTICE` together.
Run the qlidoc engine tests and the Chromium test in the CI workflow.
Building and using qlidoc needs no npm installation.

## Replaying the stdlib verification record

For candidates with a bundled qlidoc verification record, replay that
record before release qualification. Use a clean detached checkout at the
runtime Qleisli commit in
[`stdlib-plan.json`](../qrates/qlidoc/src/evidence/stdlib-plan.json).
If the plan has a separate `proof.qleisli_commit`, prepare a second clean
checkout at that commit. Install the pinned Lean toolchain and materialize the
Lake dependencies for the proof checkout. The replay checks the theorem module
with its pinned imports. To compare the exact recorded bytes, select the
runner, checker, ordinary qlirgo executable and Lean tools whose hashes appear
in [`stdlib-record.json`](../qrates/qlidoc/src/evidence/stdlib-record.json).
The 0.3.1 example observations use the published Qleisli crate and an ordinary
qlirgo build linked to it. The proof uses the published Qleisli source
with Lean and Mathlib 4.35.0.

For v0.3.1, update the plan to the selected Qleisli commit, Lean 4.35.0
compiler commit, and checked Mathlib 4.35.0 Lake lock. Replay
`Qleisli.QftGraph.check_fourier` through `Docproof.lean` and execute the
stdlib examples with the matching tools. Generate and review a new record
before embedding it. The standalone Mathlib CI check covers toolchain
compatibility. The stdlib record requires its own theorem replay and example
results.

```sh
python3 scripts/verify_stdlib_evidence.py \
  --qleisli-source /path/to/pinned-qleisli \
  --proof-source /path/to/pinned-proof-checkout \
  --qleisli /path/to/qleisli \
  --qleisli-sha256 "sha256:<runner-digest>" \
  --checker /path/to/qleisli-kernel \
  --checker-sha256 "sha256:<checker-digest>" \
  --qlirgo /path/to/qlirgo \
  --lean-bin /path/to/pinned-lean/bin \
  --check qrates/qlidoc/src/evidence/stdlib-record.json
```

Omit `--proof-source` when both parts of the plan use the same checkout.
For a paired release package, supply the checker beside the Qleisli CLI in
the extracted package. The replay checks which checker that CLI actually uses
before running each example. Each replay limits source files to 1 MiB each
and the combined example, bundled standard library, and manifest inputs to
1 MiB in total.
Use `--output` with a new file to generate a record. Inspect changed
identities and observations before replacing the candidate's record. The
runtime verifier generates both formats and checks the successful example and
Lean statuses and their declaration links. Run it against the installed
candidate bundle and review the generated pages in both color schemes and a
narrow viewport.

## Historical beta publication gates

1. Start from the merged beta implementation, review the version, lockfiles,
   release notes and open issues, and record the exact candidate commit. Track
   its workflow runs and artifact checksums in [issue #40](https://github.com/MGYamada/qlirgo/issues/40).
2. Require the official exact registry dependency and registry-resolved root and
   component lockfiles. Bind its actual source and associated native checker.
   Pass formatting, tests/doctests, strict Clippy and Rustdoc for the bundle and
   independent workspaces. Require the ordinary Linux/macOS x Rust 1.85/stable CI
   and three-component extraction matrix for the exact publication candidate.
3. Build-verify cargo package, compare archived bytes/normalized metadata,
   extract outside the checkout and install all four tools into a fresh root.
   Require cargo publish --dry-run --locked. The metadata URL must be the exact
   version page https://docs.rs/qlirgo/0.2.0-beta. Retain both opening bold README
   notices, complete qrate inputs and the independent boundaries.
4. Require all three supported native archive/installer jobs and collection.
   The five manual assets are the Linux x86_64 and two macOS x86_64/ARM64 archives,
   install.sh and SHA256SUMS. Each archive contains only the four executable
   tools, LICENSE and NOTICE. Record the exact candidate and tested hosts.
   The matching native checker is supplied by Qleisli and selected explicitly
   with QLEISLI_KERNEL; it is not silently bundled or downloaded by qlirgo.
5. Recheck ownership and version absence, freeze the candidate and checksums,
   then publish crates.io first. Verify downloaded archive SHA-256, exact-version
   fresh installation, versioned docs.rs page and README notices/metadata.
6. Use that same candidate for tag v0.2.0-beta and a GitHub prerelease. Attach all
   five verified assets before publishing; set prerelease=true and latest=false.
   Run published-release checks on every supported host. Beta installation always
   supplies --version 0.2.0-beta; do not compare/install a different formal latest
   release as if it were this beta. Verify beta is not latest instead.
7. Record publication URLs, commit, checksums, workflow runs, install observations
   and scope. After a partial publication failure, resume only remaining steps
   for the same candidate; do not overwrite/move artifacts or automatically yank.

## User migration and later formal release

Use the pinned installer in `README.md`, Cargo instructions in `README.crates.md`,
and beta examples in `release-notes-0.2.0-beta.md`. Existing
qargo/qlippy scripts, --qlippy and old JSON names must migrate explicitly. Prefer
Qlirgo.toml, retain Qargo.toml fallback and reject nonidentical dual files. During
beta both names remain identical in bundled qrates. Choose a fresh prefix for
old-install collisions. QLT remains unavailable and fmt/doc remain syntax-only.

After Qleisli 0.3.0 stable is published, update the exact dependency and beta-only
compiler materialization in a separate approved candidate. Keep explicit edition
and legacy fallback contracts. Repeat all package, extraction and native gates,
then publish qlirgo 0.2.0 as a formal latest release. Product/protocol/manifest
versions remain independent. Published qargo terminal wrappers stay unchanged.

## Historical 0.1.9 preparation and validation procedure

1. Check the crates.io `qargo` namespace, publisher ownership, and whether the intended version already exists. Never replace an existing version.
2. Update the changelog with the release date and make the README's version and installation instructions match the intended package. Commit the complete candidate, including Cargo configuration and lockfile, all three qrates, documentation, CI, verifiers, license, and notices. Exclude generated `target/` directories and caches.
3. Run formatting, all Rust targets, Rust doctests, Clippy with warnings denied, and Rustdoc with warnings denied. Run `scripts/test_qrate_project.py` and `scripts/qrate_project.py` for identity, release-version and architectural checks. The independent component workspaces can be verified with the [on-demand extraction checks](qrate-development.md). These are developer operations outside qargo commands.
4. Require Linux/macOS × Rust 1.85/stable bundle CI for that candidate. The bundle matrix builds an extracted Git source archive and the standalone `.crate`, installs the four packaged executables, checks package inventory against candidate sources, and runs the runtime verifier. Also require all three supported native binary distribution jobs and the complete asset-collection job. Linux ARM64 remains excluded from the supported release scope because pinned Qleisli 0.2.1 fails ordinary checking (issue #18); do not publish an ARM64 Linux asset. Use that exact verified commit for publication.

After dependency preparation, the source checks include:

```sh
cargo fetch --locked
cargo build --release --frozen --bins
python3 scripts/verify_release.py --source-root=. --bin-dir=target/release
```

The Git archive preserves root Cargo configuration, all three private development manifests, lockfiles and toolchain declarations, the complete qrates, QRATEBOUNDARY.md, the extraction plan, and the ecosystem/toolchain policy documents. The crate also includes the boundary policy and extraction plan. The source verifier checks product versions and actual executable identities, the advisory rule catalog, both path-option forms, exact qrate snapshots, smoke source checking, sibling lint/format/doc discovery, stable repeated builds, canonical formatting, deterministic Markdown, and unavailable QLT. Cargo and Rustdoc PATH traps verify that runtime commands do not start either implementation tool.

On the clean candidate, validate crates.io packaging without skipping its build verification:

```sh
cargo package --list -p qargo
cargo package --locked -p qargo
mkdir -p /path/to/temporary-package
tar -xzf target/package/qargo-0.1.9.crate -C /path/to/temporary-package
cargo install --locked --path /path/to/temporary-package/qargo-0.1.9 --bins --root /path/to/temporary-install
python3 scripts/verify_package.py --source-root=. --crate=target/package/qargo-0.1.9.crate --bin-dir=/path/to/temporary-install/bin
cargo publish --dry-run --locked -p qargo --registry crates-io
```

[Cargo package verification](https://doc.rust-lang.org/cargo/commands/cargo-package.html) builds the extracted package. The package verifier compares the archived source and qrate bytes with the candidate, checks the normalized manifest's registry-only dependencies and four CLI targets, and validates the installed bundle through the runtime verifier. Extract outside the candidate workspace so Cargo cannot discover its development manifests. Installation must work without private workspace members or the original checkout. The dry run must succeed before publication; `--no-verify` does not replace these checks.

## Prepare binary assets without publication

The `Cargo-free binary distribution` workflow builds native Rust 1.99.1 bundles
for Linux x86_64 on Ubuntu 24.04 and macOS x86_64/ARM64 on macOS 15. Linux
installs musl-tools and links statically. macOS sets
`MACOSX_DEPLOYMENT_TARGET=11.0`. The verifier checks executable architecture,
static linking on Linux, deployment metadata and system-only dependencies on
macOS. The CI summary records the exact commit, host and compiler.

The workflow runs for every pull request, pushes to `main` and `v*` tags, and manual dispatches. Feature-branch pushes do not start a duplicate native build. Configure the default branch's required status checks to include `Native distribution verified`, with GitHub Actions as its source, alongside the four bundle OS/toolchain checks. This final job always evaluates both the native build matrix and complete asset collection, and fails if either failed, was cancelled, or was skipped. Register it after its first successful run; the workflow name itself is not the status-check name. The published-release workflow verifies the public URLs and installers after publication. Independent extraction is available as an optional manual developer workflow.

For a native macOS ARM64 candidate, the equivalent local preparation is:

```sh
cargo +1.99.1 fetch --locked
MACOSX_DEPLOYMENT_TARGET=11.0 cargo +1.99.1 build --release --frozen --bins --target=aarch64-apple-darwin
python3 scripts/test_install.py
python3 scripts/distribution.py build --source-root=. --bin-dir=target/aarch64-apple-darwin/release --target=aarch64-apple-darwin --output-dir=target/binary-assets
python3 scripts/distribution.py verify --source-root=. --archive=target/binary-assets/qargo-0.1.9-aarch64-apple-darwin.tar.gz --target=aarch64-apple-darwin
```

Use an empty output directory; archive generation and collection refuse to replace files. The build verifies the candidate's runtime behavior before archiving. The archive verifier repeats runtime checks on extracted binaries and performs a real Cargo-free installation with local responses for the production HTTPS URLs, followed by installed-bundle runtime checks. Source, binary, and crate verification remain independent. No verification calls a publication endpoint.

After all three supported native jobs pass, the collection job validates the complete archive inventories and produces `qargo-0.1.9-release-assets`, containing exactly the three `.tar.gz` files, `install.sh`, and `SHA256SUMS`. This is an Actions artifact, not a public GitHub release. Download this artifact from the exact verified candidate workflow run. To collect already downloaded per-target artifacts locally:

```sh
python3 scripts/distribution.py collect --source-root=. --artifact-dir=/path/to/native-artifacts --output-dir=/path/to/empty-release-assets
```

The collector requires one archive for each supported target and checks license/notice bytes and platform linkage against the candidate. It hashes the three archives and the candidate installer into a sorted `SHA256SUMS` file. Confirm all source/package and native-distribution jobs refer to the same candidate commit before publication; do not rebuild different binaries after verification.

## Publish crates.io when requested

Recheck the package/version and publish the verified candidate:

```sh
cargo publish --locked -p qargo --registry crates-io
```

[Published crate versions cannot be replaced](https://doc.rust-lang.org/cargo/reference/publishing.html). Wait for registry availability and verify a fresh installation:

```sh
cargo install qargo --version=0.1.9 --locked --bins --root /path/to/fresh-install
```

Check all four version commands and run the package/runtime verifiers against that registry installation. All executables must report 0.1.9, and qargo must discover its installed siblings. Record the publication result and candidate commit.

## Publish a GitHub source and binary release when requested

The published-release workflow first uses its own revision's inventory verifier
with the requested tag version. It requires exactly the three supported binary
archives, `install.sh`, and `SHA256SUMS` at the download root, with no extra files,
nested directories, or symlinks. The tagged candidate's archive, checksum,
installer, and runtime verifiers then run as before. Keeping the inventory
verifier separate allows this check to cover older tags that predate it.
Local inventory-only inspection uses:

```sh
python3 scripts/distribution.py verify-published-assets --artifact-dir=/path/to/downloaded-assets --version=0.1.9
```

This inventory check does not replace content/checksum or runtime validation.
The `collect` command continues to accept nested Actions artifact directories.

This step requires authorization for the GitHub release channel. Check the remote `v0.1.9` tag and release before creating either; do not force-push or replace existing release data.

Create and push an annotated `v0.1.9` tag for the verified candidate and create a formal GitHub release titled `qargo v0.1.9`, using the changelog entry as release notes. Attach all five files from that candidate's verified `qargo-0.1.9-release-assets` artifact at creation, then publish with `--verify-tag --latest --prerelease=false --draft=false`. Never expose a formal/latest release with only some supported target assets, or overwrite an existing tag/release/asset. GitHub also supplies source archives. Confirm that the tag and source archive identify the verified candidate and include all three complete qrates without generated outputs. When the same version is also published on crates.io, retain that exact candidate commit for the tag; subsequent documentation updates must not move the tag or replace the package.

After publication, run the `Verify published release` workflow with version `0.1.9`. It re-downloads every release asset, checks its recorded SHA-256 against the tagged candidate, and repeats installer and installed-runtime verification on all three supported native environments using the actual release URLs, including default latest resolution and explicit version selection. Remove the README's unpublished-candidate notice only after both requested publication channels have been verified, and link the published package/release without moving their identities.

Reflect the release on the default branch through a pull request when repository rules require one. Preserve the verified candidate commits in the merge, satisfy all required checks, and update the README to link the published release and package.
