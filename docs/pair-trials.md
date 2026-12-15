# Rehearsing a release pair

[qlirgo #81](https://github.com/MGYamada/qlirgo/issues/81) and
[#176](https://github.com/MGYamada/qlirgo/issues/176) require separate tests
and issued records for each stage. The development API
[`qualification::trial`](../src/qlirgo/qualification/trial.rs) rehearses this
order with the exact linked product. A run with a 0.3.2 checker cannot
qualify v0.3.3. Use the [0.3.3 declaration](offline-pair-qualification.md#compatibility-declarations-for-033)
for the version-2 matrix wire and the exact upstream GMP inventory.
The [installed CLI](offline-pair-qualification.md) continues to accept only
its original schema-1 records. It refuses a test snapshot, even on the
candidate route. No qrate, flag or environment variable selects a trial.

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

## Repeatable development checks

```sh
cargo build --frozen --bins
cargo test --frozen --lib qualification::
cargo test --frozen --lib doctor_and_nonempty_qrate_use_the_qualified_checker -- --ignored
```

Use a matching native checker for the harness. Distribution CI runs
`doctor_and_nonempty_qrate_use_the_prebuilt_pair` on each native bundle
target. The two tests exercise candidate, public and pair passes with real
ordinary decisions and synthetic archives, issuer and environment records.
They reuse a temporary installation. They provide no evidence of network
isolation, production signatures or separate clean hosts.
