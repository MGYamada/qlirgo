# Offline pair recovery rehearsal

This exercise informs [qlirgo #407](https://github.com/MGYamada/qlirgo/issues/407)
and [Qleisli #1494](https://github.com/MGYamada/Qleisli/issues/1494).
It grants no release authority. The [v0.3.5 procedure](v035.md), its
dispatch checks, retained inputs and signed lifetimes remain in force.

## Reproduce the checks

Use the CI layout with the pinned Qleisli controller in the working
directory and a full qlirgo checkout at `peer/`. After fetching the locked
dependencies with Rust 1.99.1, run these commands.

```sh
python3 -I -B peer/.github/paired/check_tagged_installer.py
python3 -I -B peer/.github/paired/test_recovery.py
python3 -I -B peer/.github/paired/rehearse_recovery.py
```

The installer check authenticates the published v0.3.5 tag, extracts its
source in a temporary directory and appends a test to the verified helper
copy. It uses disposable test keys with the pinned Qleisli acquisition
verifier and the workflow matrix. Rust checks 84 synthetic requests across
the two routes and three target identities, including trial and replay
exclusion, the installed lifetime, expiry and changed inputs. The harness
only calls `authorize`. No native installation or trial takes place.

## Read failures and missing observations

The offline model uses a virtual clock and synthetic responses. The test
budget is three attempts and 30 seconds, ending earlier at authorization
expiry. Only an interrupted approval, release metadata, Latest or artifact
read is considered. The model checks authorization before and after each
attempt, honors Retry-After, and stops on rejected inputs or exhausted
limits. An HTTP failure needs a status to qualify for a retry. No URL,
response payload, header or credential goes into the event list.

| Simulated incident | Additional owner decisions | Read retries | Extra dispatches | Repeated successful measurements | Remaining modes |
| --- | ---: | ---: | ---: | ---: | --- |
| Approval read interrupted once, then succeeds | 0 | 1 | 0 | 0 | None for that read |
| Apple Silicon prebuilt online receipt explicitly accepted, offline missing | 1 follow-up review | 0 | 1 | 0 | `fresh_offline` only |
| After a distinct fresh offline observation | 0 | 0 | 0 | 0 | None |

The coverage exercise assumes the owner has explicitly accepted each
listed receipt with its original run, job and runner. It checks the full
plan identity and rejects duplicates or reuse of a runner. The model's
matrix is never submitted to Actions. Real cross-run evidence verification
and signer-approved limits still need upstream review. A new release must
rehearse the selected helper and the approved recovery policy on fresh
native hosts before relying on either. Never retry a failed product test.

## Two clean Cargo builds

Two local runs of the [published registry verifier](../../docs/releasing.md)
used separate empty Cargo homes on Apple Silicon with Rust 1.85.0 and the
reviewed v0.3.5 package hashes. Both crate archives, the source commit,
compiler and Cargo tracking bytes matched. All four executable SHA-256
values changed. Each binary contained a different temporary build path.
Other bytes also differed, so the path alone does not explain every change.

| Executable | Bytes in each build | Occurrences of the temporary directory name in each |
| --- | ---: | ---: |
| qlirgo | 14,214,352 | 394 |
| qlilint | 7,792,880 | 239 |
| qlifmt | 1,962,816 | 82 |
| qlidoc | 3,417,280 | 91 |

Keep the exact archived build for each installed observation. Package
equality does not transfer a receipt. The rebuild comparison made no
installed qualification decision. Linux and Intel Mac rebuilds remain
separate checks.
