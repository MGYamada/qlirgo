# qlirgo

**Qleisli and its tools (qlirgo, qlinties, qlifmt, qlidoc, qleisliup, and qleisliup-init) are independent projects and are not affiliated with, endorsed by, or sponsored by the Rust Project or the Rust Foundation.**

**Rust and Cargo are trademarks of the Rust Foundation.**

Qlirgo manages local [Qleisli](https://github.com/MGYamada/Qleisli) packages
(qrates). The bundle includes qlinties for linting, qlifmt for formatting, and
qlidoc for generating Markdown documentation.

## Installation

The [0.2.5 binary bundle](https://github.com/MGYamada/qlirgo/releases/tag/v0.2.5)
has a Cargo-free installer for Linux x86_64 and macOS x86_64/ARM64.

```sh
curl --proto '=https' --tlsv1.2 -fsSL https://github.com/MGYamada/qlirgo/releases/download/v0.2.5/install.sh -o install.sh
sh install.sh --version 0.2.5 --prefix "$HOME/.local/qlirgo-0.2.5"
export PATH="$HOME/.local/qlirgo-0.2.5/bin:$PATH"
```

To update, download `install.sh` from the target release and pass the existing
installation prefix.

Checking, building, and linting nonempty sources require an explicit
`QLEISLI_KERNEL` path. Linux x86_64 and Apple Silicon users can download a
matching checker. Intel Mac users can build it from the published crate.
[Qleisli 0.3.0 downloads](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.0) ·
[Intel Mac checker setup](docs/toolchains.md#native-checker-on-intel-macos)
For installation with Cargo, see [crates.io](https://crates.io/crates/qlirgo/0.2.5)
and the [crate README](README.crates.md).

## Enable an opt-in lint

Set the checker path to your installed Qleisli 0.3.0 checker. This example
creates a scratch qrate and enables `double_negation` for one run.

```sh
export QLEISLI_KERNEL=/absolute/path/to/matching/qleisli-kernel
qlinties --list-rules
qlinties --explain double_negation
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

- [CLI and manifest specification](docs/specification.md)
- [Architecture](docs/architecture.md) and [qrate boundaries](QRATEBOUNDARY.md)
- [Independent development](docs/qrate-development.md) and [release checks](docs/releasing.md)
- [Migration from qargo](docs/naming-migration.md) and [changelog](CHANGELOG.md)

## License

Copyright 2026 Qleisli Project Contributors. First-party code and documentation
use [Apache-2.0](LICENSE). See [NOTICE](NOTICE) for attribution.
