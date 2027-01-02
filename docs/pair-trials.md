# Rehearsing a release pair

[qlirgo #81](https://github.com/MGYamada/qlirgo/issues/81) and
[#176](https://github.com/MGYamada/qlirgo/issues/176) require separate tests
and issued records for each stage. The development API
[`qualification::trial`](../src/qlirgo/qualification/trial.rs) rehearses this
order with the exact linked product. A run with a 0.3.5 checker cannot
qualify v0.3.6. Use the [0.3.3 through 0.3.6 declaration](offline-pair-qualification.md#compatibility-declarations-for-033)
for the version-2 matrix wire and the exact upstream GMP inventory.
Ordinary [installed commands](offline-pair-qualification.md) accept only
the original schema-1 records. They refuse a test snapshot, even on the
candidate route. No qrate, flag or environment variable selects a trial.
Use the [verifier command](qualification-trial-command.md) on the exact
unprovisioned image to produce evidence for the offline review below.

## Inputs approved before acquisition

The independent acquisition verifier authenticates a stage-specific test
snapshot, a required revocation list and the acquisition policy. Preserve
their exact bytes and separately trusted SHA-256 pins. Use the same
`Acquisition`, `PairRecords`, archive inventory and installation layout as
in the [offline procedure](offline-pair-qualification.md). In a test snapshot
set `schema` to 2 and supply `test_scope` with these fields.

| Field | Meaning |
| --- | --- |
| `stage` | `candidate`, `public` or `pair`, independent of the acquisition route. |
| `trust_root_id`, `time_source_id` | Digests of the approved verification policy and time source. The verifier must actually enforce them. |
| `upstream_build_id` | Reviewed Qleisli build inputs including source, dependency audit, toolchain and target ABI. |
| `companion_build_id` | Exact source, lock, build procedure and installed output record for this route. |
| `max_offline_seconds` | Nonzero lifetime matching the independently approved acquisition policy. Both validity windows must also hold. |
| `previous_replay_id` | Digest of the preceding stage's authenticated replay receipt. Omit it for the initial candidate. |

Each build ID names an immutable review record. Include route-specific
acquisition evidence with the review, including the public URL and verified
download digest when applicable. The verifier checks those records and
the actual environment. The library compares pins, archives and installed
files. A digest computed from an untrusted download grants no authority.

| Stage | Companion route | Prerequisites in the test snapshot |
| --- | --- | --- |
| Candidate | `candidate`, pinned companion source and lock | No issued IDs. No public URL required. |
| Public distribution | `candidate`, same pinned companion against the public Qleisli download | Candidate ID and successful candidate replay. |
| Actual pair | `crates_io` or separately `prebuilt` | Candidate and public IDs and successful public replay for that candidate. |

Supply the prior receipt bytes as `Trial.previous_replay`. The public stage
checks continuity of both inventories. The pair stage keeps the exact
upstream build, host/ABI, package, CLI, kernel, runtime and std. It binds the
actual companion payload, support crate, compatibility declaration and four
installed tools in a new input. The input never contains the ID being
produced, including during replay. A registry result cannot cover a bundle.

## One stage on one native host

1. Independently verify the expected inputs, clock, route and target. Acquire
   all three exact archives and call `trial::acquire` with `Pass::Online`.
   After installing, call `AcquiredTrial::run` with a fresh approved time,
   installed paths and a nonempty qrate manifest. Retain the returned
   `doctor` and `check` result bytes and receipt. The verifier uses the
   same installed image and actual native checker for both operations.
2. Repeat acquisition in a separate clean environment with
   `Pass::FreshOffline`. Disconnect before installation and first use.
   The archive paths are no longer needed by `run`. Use the identical test
   input, first qrate and authenticated revocation list. Require positive
   native decisions. Refuse an empty qrate even though normal checking skips
   it. Never download, rebuild or fall back during first use.
3. Authenticate both receipts against the actual runs and their result bytes.
   For each pass, call `Evidence::review` on the retained receipt, doctor
   and check bytes. Supply the independently authenticated receipt digest,
   trial, acquisition with the observed verification time, and pair records.
   The reviewer checks stage, environment, clock, revocations, installed
   inventory, checker, source identity and positive native decisions. It
   refuses a changed result even when the receipt itself is intact.
   Supply the two reviewed pins to `draft_record`. Review the stage summary
   together with platform and acquisition evidence. The responsible issuer
   can now authenticate the exact summary. Its digest identifies the issued
   qualification for this exercise.
4. Reacquire in a third clean environment with `Pass::Replay` and the
   independently authenticated issued summary. Repeat offline first use.
   Keep the original test input and the same or a newer authenticated
   revocation list. Reject a time rollback, a revoked record or component,
   altered bytes, mixed lineage or a different qrate. Retain the successful
   replay receipt and both command results as separate outputs. Run
   `Evidence::review` with the replay inputs before using the receipt in
   a later stage.
   A failed replay blocks the applicable exposure or promotion.

The operator attests distinct environment IDs, network isolation, approved
time, trust and build records and the actual installation procedure. The
library cannot establish those external facts. Revocation coverage stops at
the authenticated list's issuance time. A draft, replay or passing CI job
cannot authorize publication, promotion, official pinning or a new profile.

## Review retained results offline

Use the development example from the matching checkout. The example is
outside the installed CLI and the Cargo package. It reads results without
running tools, acquiring archives or contacting a service.

```sh
cargo build --frozen --example review_pair_trial
target/debug/examples/review_pair_trial "$directory" "$trusted_review_sha256"
```

Supply the exact `sha256:` digest of `review.json` from a separately
authenticated review decision. A checksum obtained from the directory
itself establishes no trust. The reviewer must independently confirm
the stage, route, host attestations, acquisition pins, actual times and
receipt identities from the three environments. A successful comparison
cannot establish those external facts or grant release authority.

Use a private, stable directory. Every input is a regular file of at most
1 MiB. Keep the original bytes of `snapshot.json`, `revocations.json`
and `compatibility.json`. Include `previous-replay.json` for the public
and pair stages. The earlier replay is pinned by the test scope. Keep
the doctor's and checker's result payloads returned by `AcquiredTrial::run`
without wrapping them in CLI envelopes or changing whitespace.

The control file is a JSON object with these fields.

| Field | Value |
| --- | --- |
| `schema`, `product_version` | Integer 1 and the exact linked product version. |
| `stage`, `route` | The stage and companion route from the approved trial. |
| `target`, `companion_target`, `os_abi` | The reviewed upstream and companion targets and the OS/ABI identifier. |
| `snapshot_sha256`, `revocations_sha256`, `max_offline_seconds` | The acquisition verifier's two authenticated pins and offline lifetime. |
| `review` | One of the two review requests below. |

Each observation has only `environment_id`, `acquired_at`, `verified_at`
and `receipt_sha256`. Use Unix seconds for the times and lowercase
`sha256:` identifiers for the environment and the original receipt.
For each pass prefix, supply `PREFIX-receipt.json`, `PREFIX-doctor.json`
and `PREFIX-check.json`.

- For a draft, use `kind` equal to `draft`, observations `online` and
  `fresh_offline`, and the proposed `issued_at` time. The file prefixes
  are `online` and `fresh-offline`. Both passes use the same acquisition
  policy and revocations. The proposed time must follow both checks and
  be within the two validity windows. Standard output contains the exact
  draft bytes for independent review.
- For replay, use `kind` equal to `replay`, the observation `replay`, and
  `issued_sha256` from the independent issuer. Include the exact
  `issued.json` and the third pass files with prefix `replay`.
  Standard output contains the original replay receipt after verification.

Preserve standard output byte for byte on success. On failure discard any
output and keep the stage unqualified. The example never signs, installs,
publishes or promotes a record.

## Repeatable development checks

```sh
cargo build --frozen --bins
cargo test --frozen --lib qualification::
cargo test --frozen --example review_pair_trial
cargo test --frozen --lib doctor_and_nonempty_qrate_use_the_qualified_checker -- --ignored
```

To exercise the actual CLI and offline reviewer together, set
`QLEISLI_KERNEL` for the test harness and run the following in a source
checkout on a supported host. Use a protected home directory. The harness
clears the checker override before every trial.

```sh
cargo build --frozen --bins --example review_pair_trial
python3 -B scripts/rehearse_qualification_trial.py --bin-dir=target/debug \
    --target="$(rustc -vV | sed -n 's/^host: //p')" --route=candidate
```

Distribution CI uses `--route=prebuilt` on each native release target
to include the pair stage. To test a separate tracked Cargo installation
before provisioning, pass `--route=crates_io --registry-bin="$prefix/bin"`
with `--bin-dir` still pointing to the source build and reviewer. The
harness checks that ordinary commands still reject the unprovisioned
installation after the trial. The script compares the reviewed replay
receipt byte for byte. Archive, identity and issuer fixtures are synthetic.
This test cannot establish offline isolation or approve distribution.

Use a matching native checker for the harness. Distribution CI runs
`doctor_and_nonempty_qrate_use_the_prebuilt_pair` on each native bundle
target. The two tests exercise candidate, public and pair passes with real
ordinary decisions and synthetic archives, issuer and environment records.
They reuse a temporary installation. They provide no evidence of network
isolation, production signatures or separate clean hosts.
