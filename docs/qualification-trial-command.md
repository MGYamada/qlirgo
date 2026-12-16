# Collecting trial evidence from the release image

On Unix, the independent verifier runs the exact qlirgo under review in
a controlled, unprovisioned installation. A helper executable has a
different identity and cannot stand in for qlirgo. Use this exact order.

```sh
"$bin/qlirgo" qualification-trial "$directory" "$trusted_trial_sha256" --format=json
```

This is an explicit verifier operation. Never run it on a request from a
project or a downloaded record. Independently verify the publisher, reviewed
builds, host and ABI, clock, stage, archives, installation paths and intended
first qrate under the [trial procedure](pair-trials.md). Authenticate
`trusted_trial_sha256` separately as `sha256:` and 64 lowercase hex digits
over the exact bytes of `trial.json`, including any final newline.
A self-computed pin does not authorize the inputs or prove isolation.
The command cannot provision an installation or issue a qualification.

## Inputs for one pass

Use an absolute, protected directory separate from the qrate and the
ordinary handoff. Each directory component and each JSON file must be
owned by the verifier or root and closed to group and other writes.
Use regular files without symlinks. Each JSON input is limited to 1 MiB.
Keep the directories, installed files and clock under verifier control
throughout the operation. Remove checker and loader overrides.

Supply `snapshot.json` (test schema 2), `revocations.json` and
`compatibility.json`. Retain the original `upstream.archive`,
`companion.archive` and `support.crate` in this directory for a local
inventory check, even for the offline pass. Include `previous-replay.json`
for the public and pair stages. For a replay include `issued.json` from
the independent issuer. The command never fetches or installs files.

Use a closed JSON object for `trial.json`. All fields below are required.

| Field | Value |
| --- | --- |
| `schema`, `product_version` | Integer 1 and the exact running product version. |
| `stage`, `route` | `candidate` or `public` with route `candidate`, or `pair` with `crates_io` or `prebuilt`. |
| `target`, `companion_target`, `os_abi` | Reviewed upstream target, executable target and native baseline. |
| `snapshot_sha256`, `revocations_sha256` | Independently authenticated pins for this acquisition. |
| `clock`, `acquired_at`, `max_offline_seconds` | `system_utc`, actual acquisition time in Unix seconds and approved nonzero lifetime in seconds. |
| `upstream_prefix`, `companion_bin`, `manifest` | Absolute canonical paths to the upstream installation, the directory of the running qlirgo and the explicit first qrate's `Qlirgo.toml`. |
| `environment_id` | Digest identifying a separate, attested environment for this pass. |
| `pass` | `{"kind":"online"}`, `{"kind":"fresh_offline"}` or `{"kind":"replay","issued_sha256":"…"}` with the independently authenticated issue pin. |

An installer-bound build keeps its compiled route and requires the
protected handoff directory to be present without ordinary records.
An automatically selected registry installation must retain its Cargo
tracking file and physical bin directory. The
[paired prebuilt layout](offline-pair-qualification.md#paired-prebuilt-installation)
requires an unprovisioned physical bin directory and the prebuilt route.
Outside these layouts an unbound build accepts only candidate and prebuilt trials. Do not run
trials after activation. Ordinary `doctor` and `check` cannot read a
trial in place of a qualification.

## Retaining results

Use a clean host per pass. For fresh offline use, disconnect before
installation and first use. Independently record the host state. The
command takes fresh system times, checks the acquired archives and actual
installation and runs the ordinary native doctor probe and nonempty
qrate check. It cannot attest network isolation or a trusted clock.

On exit 0 the version-2 `qlirgo.result` for `qualification-trial` has
`result.trial_only` true and `result.release_authority` false.
Retain the control and receipt digests (`control_sha256` and
`receipt_sha256`). Decode the three JSON **strings** `result.receipt`,
`result.doctor` and `result.check` once and write each as UTF-8 without
adding a newline. Do not reserialize the inner JSON. Use the matching
`online-`, `fresh-offline-` or `replay-` names and the receipt's
`verified_at` for [independent review](pair-trials.md#review-retained-results-offline).
Authenticate the actual observations separately. Neither a successful
trial nor a draft from the reviewer is an official record.

Malformed arguments exit 2. Failed qualification exits 1. Discard any
output on failure and keep the stage unqualified.
