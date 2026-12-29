# Published pair rehearsal for 0.3.4

Use this operator workflow after both releases and both registry packages
are public. Keep 0.3.3 as the default during review. The
[release checklist](../../docs/releasing.md) and
[installed command contract](../../docs/offline-pair-qualification.md)
apply to every host. The verified public replay precedes both pair routes.
The workflow does not issue a qualification, approve publication, change
Latest or deliver end-user records.

If curl stops with receive error 56 while reading anonymous public data,
retry that read once with the same settings and selection. The Qleisli
download step writes its files only after validation, so an interruption
there restarts the read and verification of the selected inputs. A second
interruption, an HTTP error, an invalid signature or a digest mismatch
stops the job. This retry never runs an installer or repeats a trial.

## Inputs

The controller verifies the signed tag object in the plan and reads
`LICENSE`, `NOTICE` and `install.sh` from that commit. Differences in
the controller's own copies do not affect archive verification. The
[v0.3.5 workflow](v035.md) shares the archive verifier and enforces its
own signed inputs. A historical replay still requires an applicable
approval, retained artifacts and the reviewed default release.

Select the protected main controller separately from both signed release
commits. The [workflow](../workflows/v034-pair.yml) checks out a pinned
Qleisli controller and the qlirgo workflow revision. The owner dispatches
the original run. Give each dispatch only a base64 public JSON plan and
the SHA-256 of its decoded bytes. Never submit credentials, private keys,
local paths or unreleased packages. The plan holds the public verifier
key without its comment, its SSH signatures and the actual reviewed records.

- Bind the published 0.3.4 Qleisli acquisition to the recorded requirements,
  installer inventory, independently selected release key and signed tag
  object. Use the three approved native platforms. Verify and download the
  qlirgo tag, immutable GitHub assets and both registry archive identities.
- Supply the original successful **Verify published release** run, attempt,
  controller, host, artifact ID, ZIP size and SHA-256. Check both retained
  members independently, including the tar digest from the registry build
  receipt. Verify the compiler, target and tagged qlirgo commit. Retain
  the original Cargo tracking bytes. Keep the target-specific prebuilt
  bundle, LICENSE and NOTICE separate from the registry installation.
- Use one route per dispatch. Sign separate inputs for `crates_io` and
  `prebuilt`. The Linux checker uses GNU libc on both routes. Only the
  prebuilt Linux companion uses musl.
- The [plan reader](paired_inputs.py) enforces the pinned approval, actor,
  controller, target and phase. Run the [archive boundary tests](test_paired_archives.py)
  before the [native checks](paired_run.py). The job token is read-only.
  Pass it to the artifact step only, outside the package tests. Public
  release downloads use no credentials.

## Sequence

1. Run `pair_initial` once per route. Each host has a fresh online run
   and a second independent run isolated before installation. Use the
   public replay and a schema-2 trial snapshot. Check the exact doctor,
   check and receipt bytes as specified in [pair trials](../../docs/pair-trials.md).
2. After separate issuance, run `pair_replay` with the issued record and
   replay-specific authorization on new hosts. Review all six results.
3. After separate activation approval, run `installed` with a fresh
   schema-1 snapshot per target and route. Require candidate, public and
   pair IDs. Keep the signed system UTC decision and the approved clock
   rule. The [installer example](../../examples/provision_verified_pair.rs)
   builds against the exact tag and calls the provisioning API once for
   each successful installation. It is excluded from the public crate.
4. Require successful normal `doctor`, scaffolding and nonempty `check`
   outside the checkout. Review the syntax-only operations, standalone
   lint, expected command refusals, negative controls, textbook QFT and
   actual native decisions separately. Check platform linkage and compare
   every installed identity, including the upstream checker. The macOS
   network profile covers the installer client and test processes. It does
   not constrain privileged system installer services.
5. Retain each original observation archive with its plan. Reject a missing
   host, changed asset or unreviewed rerun. Check the previous installation,
   upgrade, default and explicit version selections under the independent
   release verification workflow. Review compatibility and promotion
   separately. No qrate or user project can select the installer authority.
