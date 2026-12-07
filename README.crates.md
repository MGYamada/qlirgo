# qlirgo

**Qleisli and its tools (qlirgo, qlilint, qlifmt, qlidoc, qleisliup, and qleisliup-init) are independent projects and are not affiliated with, endorsed by, or sponsored by the Rust Project or the Rust Foundation.**

**Rust and Cargo are trademarks of the Rust Foundation.**

Qlirgo manages local Qleisli packages (qrates). The four executables installed
by this crate share a version.

- `qlirgo` checks qrates and records checked inputs.
- `qlilint` checks Qleisli sources and reports advisory lints.
- `qlifmt` formats Qleisli sources.
- `qlidoc` generates Markdown and searchable HTML from Qleisli sources and can render a standalone `.md` file as HTML.

## Install with Cargo

Rust 1.85 or newer is required. On macOS, install the Xcode Command Line Tools
for Clang and libclang. A versioned installation prefix keeps the tools together
and avoids collisions with older installations.

```sh
cargo install qlirgo --version '=0.3.1' --locked --bins --root "$HOME/.local/qlirgo-0.3.1"
export PATH="$HOME/.local/qlirgo-0.3.1/bin:$PATH"
qlirgo --version
```

This command installs `qlirgo`, `qlilint`, `qlifmt`, and `qlidoc`.

Qlirgo 0.3.1 links Qleisli 0.3.1 exactly. Nonempty `check`, `build`, and `lint`
and executable documentation examples require a matching native checker. Linux x86_64 and Apple Silicon users can
download it. Intel Mac users can build it from the published crate.
[Qleisli 0.3.1 downloads](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.1) ·
[Intel Mac checker setup](https://github.com/MGYamada/qlirgo/blob/v0.3.1/docs/toolchains.md#native-checker-on-intel-macos)

Set `QLEISLI_KERNEL` to the absolute path of the checker.

```sh
export QLEISLI_KERNEL=/absolute/path/to/matching/qleisli-kernel
```

## Try a qrate

Verify the installed bundle with `qlirgo doctor`. Run `qlirgo new hello` to
create a library qrate, then run `qlirgo metadata` inside it to inspect the
manifest. Use `qlirgo set-version 0.2.0 --dry-run` to preview a qrate version
change.

Create a project directory with `src`, `tests`, and `docs` subdirectories. The
last two may be empty. This manifest goes in `Qlirgo.toml` at the project root.

```toml
schema-version = 2

[qrate]
name = "example"
version = "0.1.0"
edition = "2026"

[source]
root = "src"

[tests]
root = "tests"

[docs]
root = "docs"
```

Put the identity operation in `src/identity.qli`.

<!-- qlirgo-example {"id":"identity-quickstart","edition":"2026","expect":"check","files":["identity.qli"]} -->

```qli
pub unitary fn identity(q: Q<Bit>) -> Q<Bit> {
    q
}
```

From the project directory, run the qlirgo commands and look up a lint rule.

```sh
qlirgo check
qlirgo build
qlirgo lint
qlirgo fmt --check
qlirgo doc
qlilint --explain unused_import
```

`build` writes an input snapshot, public module index, and build record under
`target/qlirgo/`. Formatting and documentation generation use syntax parsing.
QLT execution is unavailable. All four executables support `--help` and
`--format=json`.

Select rule and group levels or add module and function exceptions with
`qlirgo lint --lint-config=PATH` or `qlilint src --lint-config=PATH`.

To try an opt-in rule, keep the matching checker selected and run this block
from the example qrate directory.

```sh
qlilint --list-rules
qlilint --explain double_negation
cat >src/bits.qli <<'EOF'
fn negate_twice(b: Bit) -> Bit { not not b }
EOF
cat >lint.json <<'EOF'
{"version":1,"settings":[{"kind":"rule","id":"double_negation","level":"warn"}]}
EOF
qlirgo lint --lint-config lint.json
```

## Documentation

The default `target/qlirgo/` and `target/qlidoc/` directories contain regenerable artifacts. You can remove those two directories manually when no commands are writing to them.

- [qlirgo User Manual](https://mgyamada.github.io/qlirgo/)
- [CLI and manifest specification](https://github.com/MGYamada/qlirgo/blob/v0.3.1/docs/specification.md)
- [Binary bundles and Cargo-free installer](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.1)
- [Rust API documentation](https://docs.rs/qlirgo/0.3.1) and [source repository](https://github.com/MGYamada/qlirgo)

## License

Copyright 2026 Qleisli Project Contributors. First-party code and documentation
use Apache-2.0. See the packaged `LICENSE` and `NOTICE`. Third-party material
retains its own licenses and notices.
