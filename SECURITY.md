# Security policy

## Supported versions

Security fixes are made on `main` and published as a new version. Only the
latest released version is supported. Earlier versions are not patched, and a
published release is never replaced.

## Reporting a vulnerability

Report privately through GitHub. Open the repository's security page and choose
**Report a vulnerability**, or go directly to the
[private report form](https://github.com/MGYamada/qlirgo/security/advisories/new).
Do not open a public issue or pull request for an undisclosed vulnerability.

A useful report states:

- the qlirgo version (`qlirgo --version`), how it was installed (from
  crates.io or with the release installer), and the host platform;
- what the attacker controls, for example a qrate's sources or manifest, a
  lockfile, a release asset, the network, or another account on the same
  machine;
- what the attacker gains;
- the steps or files that reproduce it.

qlirgo is maintained by one person. No response time is promised.

## Scope

There is no separate threat model. A report is in scope when qlirgo, its
bundled `qlilint`, `qlifmt` and `qlidoc`, or its release assets do something
that their written contracts forbid. The contracts are in the
[specification](docs/specification.md), the
[architecture principles](docs/architecture.md), the
[qrate boundaries](QRATEBOUNDARY.md), the
[ecosystem policy](docs/ecosystem-policy.md) and the
[release checklist](docs/releasing.md). Some examples:

- a qlirgo operation that runs host code supplied by a qrate or its
  dependencies, which the ecosystem policy excludes;
- a result reported as checked that the linked Qleisli checker did not accept;
- the installer installing an archive that the release's `SHA256SUMS` does
  not list.

Acceptance belongs to the linked Qleisli checker. A way to make that checker
accept what it should reject is a Qleisli vulnerability: report it through
[Qleisli's private report form](https://github.com/MGYamada/Qleisli/security/advisories/new),
and here as well when qlirgo is how it is reached.

A vulnerability in a dependency belongs with that dependency's maintainers.
Report it here as well when it affects qlirgo as built from its lockfiles.
