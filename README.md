# qlirgo

**Qleisli and its tools (qlirgo, qlilint, qlifmt, qlidoc, qleisliup, and qleisliup-init) are independent projects and are not affiliated with, endorsed by, or sponsored by the Rust Project or the Rust Foundation.**

**Rust and Cargo are trademarks of the Rust Foundation.**

Qlirgo manages local [Qleisli](https://github.com/MGYamada/Qleisli) packages
(qrates). The bundle includes qlilint for linting, qlifmt for formatting, and
qlidoc for generating Markdown and searchable HTML documentation.

## Installation

For development, install the standalone bundle and select the matching
Qleisli checker as shown below. A tracked Cargo installation or a managed
prebuilt pair needs [authenticated records](docs/offline-pair-qualification.md)
for the exact files before `doctor` or `check` will run. Neither the
download nor a checker override supplies those records.

For the [published 0.3.4 bundle](https://github.com/MGYamada/qlirgo/blob/v0.3.4/README.md#installation),
use its pinned installer and 0.3.4 checker. Use the commands below once
the [releases page](https://github.com/MGYamada/qlirgo/releases) lists the
0.3.5 bundle and its checksums.

The 0.3.5 binary bundle supports Linux x86_64 and macOS x86_64/ARM64. The commands below install it
in a version-specific prefix. The example checks the SHA-256 of the
0.3.5 installer with `shasum`. On Linux you can use `sha256sum -c -`
in place of `shasum -a 256 -c -`.

```sh
curl --proto '=https' --tlsv1.2 -fsSL https://github.com/MGYamada/qlirgo/releases/download/v0.3.5/install.sh -o install.sh &&
printf '%s  %s\n' ff134b45e871a032e8a4868d70adc6bd31e904fc906f60033004553cee62b4ba install.sh | shasum -a 256 -c - &&
sh install.sh --version 0.3.5 --prefix "$HOME/.local/qlirgo-0.3.5" &&
export PATH="$HOME/.local/qlirgo-0.3.5/bin:$PATH"
```

To update, download `install.sh` from the target release and pass the existing
installation prefix.

Version 0.3.1 renamed the standalone linter to `qlilint`. For changes to the
explicit command option and JSON format, see the [upgrade notes](docs/releasing.md#linter-upgrade).

For the standalone bundle, select the matching native checker before
checking, building or linting nonempty sources or running documentation
examples. Follow the [Qleisli 0.3.5 installation instructions](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.5)
and [host setup](docs/toolchains.md#native-checker-on-intel-macos).
On macOS, including Intel, set
`QLEISLI_KERNEL=/Library/Qleisli/0.3.5/bin/qleisli-kernel` and export it.
On Linux, export the absolute path to `bin/qleisli-kernel` in the verified
Qleisli installation.

For Cargo installation, check the [available versions](https://crates.io/crates/qlirgo/versions)
before using the [0.3.5 crate instructions](README.crates.md).

## Start a qrate

With the matching checker selected, create
and check a library qrate.

```sh
qlirgo new hello
cd hello
qlirgo metadata
qlirgo check
qlirgo build
qlirgo doc --output-format=html
qlirgo doc --test
```

Generate an HTML-only reference with
`qlirgo doc --output-format=html --format=json > doc-report.json`. Give
`qlidoc deploy` the reported artifact directory and `--report=doc-report.json`
to prepare a GitHub Pages upload. The manual has the complete
[workflow and configuration](manual/src/documentation.md#publish-project-documentation).

Run `qlirgo init` in an existing directory to adopt its sources. Use
`qlirgo doctor` to diagnose the installed bundle and `qlirgo set-version`
to edit a qrate version.

## Check sibling qrates offline

Qlirgo 0.3.5 supports local dependency graphs. In the
application's `Qlirgo.toml`, add a dependency on a sibling directory.

```toml
[dependencies]
gates = { path = "../gates", version = "1.0.0" }
```

The version is optional and always exact when present. Refer to a public
item in `gates/src/api.qli` with `@gates::api::run`. From the application
directory, create the root lock and check the whole graph.

```sh
qlirgo lock
qlirgo check
```

After editing a dependency, use `qlirgo check --trial` to check the
selected inputs without writing the lock. Review the changes and use
`qlirgo lock --update` to record them. Run `qlirgo check` again to check
all bodies. Edits confined to the application's sources keep its lock valid.

The [local graph contract](docs/qrate-graph-contract.md) covers direct
edges, public re-exports, lock drift, diagnostic locations and tool identity.

In 0.3.5, run `qlirgo fmt --check`, `qlirgo lint`
and `qlirgo doc` in the application even before creating a lock. They process
only the root qrate. The standalone tools also understand `@gates::api::run`.
Lint reports `not_run/syntax_only` for the Qleisli check on a graph root.
Use `qlirgo check --trial` for name resolution, types, ownership and contracts.

Published 0.3.4 supports `metadata`, `lock` and `check` on graphs but lacks
these root tools. Graph builds, tests, executable documentation examples,
`run` and `sample` remain unavailable. Follow
[#347](https://github.com/MGYamada/qlirgo/issues/347) for the v0.4.4 plan.

## Format Qleisli sources

Qlifmt uses the standard layout by default. Use `--style=legacy` to keep
the previous layout while migrating.

```sh
qlirgo fmt --check
qlirgo fmt --backup
qlifmt src/main.qli --emit=diff
qlifmt src/main.qli --print-config=current
```

See the [formatter specification](docs/specification.md#standard-layout-and-preview-modes)
for configuration, editor previews, and opt-in transformations.

## Enable an opt-in lint

Set the checker path to the matching Qleisli checker. This example creates a scratch qrate and enables
`double_negation` for one run.

```sh
export QLEISLI_KERNEL=/absolute/path/to/matching/qleisli-kernel
qlilint --list-rules
qlilint --explain double_negation
(
  cd "$(mktemp -d)" || exit
  mkdir src tests docs
  cat >Qlirgo.toml <<'EOF'
schema-version = 2
[qrate]
name = "lint-example"
version = "0.1.0"
edition = "2026"
[source]
root = "src"
[tests]
root = "tests"
[docs]
root = "docs"
EOF
  cat >src/lib.qli <<'EOF'
fn negate_twice(b: Bit) -> Bit { not not b }
EOF
  cat >lint.json <<'EOF'
{"version":1,"settings":[{"kind":"rule","id":"double_negation","level":"warn"}]}
EOF
  qlirgo lint --lint-config lint.json
)
```

The warning points to `src/lib.qli`. The [lint policy examples](docs/specification.md#lint-settings-and-rules)
show how to scope settings to a module or function.

## Documentation

The default `target/qlirgo/` and `target/qlidoc/` directories contain regenerable artifacts. You can remove those two directories manually when no commands are writing to them.

Follow the [qlirgo User Manual](https://mgyamada.github.io/qlirgo/) for
installation, a first qrate, and command workflows.

Generate both reference formats for the standard library embedded in Qleisli 0.3.5.
Open `stdlib-api/index.html` to browse the library and its highlighted source.

```sh
qlidoc --stdlib --output-format=both --output=stdlib-api
qlidoc README.md
qlirgo doc --output-format=html
qlirgo doc --test
```

- [qlidoc commands and output](qrates/qlidoc/docs/README.md)
- [CLI and manifest specification](docs/specification.md)
- [Architecture](docs/architecture.md) and [qrate boundaries](QRATEBOUNDARY.md)
- [Independent development](docs/qrate-development.md) and [release checks](docs/releasing.md)
- [Migration from qargo](docs/naming-migration.md) and [changelog](CHANGELOG.md)

## License

Copyright 2026 Qleisli Project Contributors. First-party code and documentation
use [Apache-2.0](LICENSE). See [NOTICE](NOTICE) for attribution.
