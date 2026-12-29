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
cargo install qlirgo --version '=0.3.5' --locked --bins --root "$HOME/.local/qlirgo-0.3.5"
export PATH="$HOME/.local/qlirgo-0.3.5/bin:$PATH"
qlirgo --version
```

This command installs `qlirgo`, `qlilint`, `qlifmt`, and `qlidoc`.

### Pair with Qleisli before checking

This crate links [qleisli-tooling 0.3.5](https://crates.io/crates/qleisli-tooling/0.3.5).
Native checking with `qlirgo doctor` and `qlirgo check` requires [Qleisli 0.3.5](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.5)
and authenticated registry records for your installation. Cargo installs the
four tools. It cannot create these records. Follow the
[registry pairing procedure](https://github.com/MGYamada/qlirgo/blob/v0.3.5/docs/offline-pair-qualification.md#ordinary-cargo-installation)
before running `doctor` or `check`. Both commands select the verified checker
automatically. If you see `pair_qualification`, check the installation with
the distributor. A checker override cannot repair missing or expired records.

The tracked Cargo installation currently limits qualified native operations
to `qlirgo doctor` and `qlirgo check`. Qlirgo 0.3.5 also binds
[offline graph locks](https://github.com/MGYamada/qlirgo/blob/v0.3.5/docs/qrate-graph-contract.md)
to this selected pair. It refuses native `qlirgo lint`, `qlirgo build`
and `qlirgo doc --test`. Syntax-only linting of a graph root is available. Standalone `qlilint` checks nonempty sources with
the matching native checker you select through `QLEISLI_KERNEL`. It operates
outside installed-pair qualification and does not verify the registry
records or authenticate that executable. Select a trusted checker yourself.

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
qlirgo fmt --check
qlirgo doc
qlilint --explain unused_import
```

Formatting and documentation generation use syntax parsing. Native
`qlirgo build`, `qlirgo lint` and `qlirgo doc --test` are disabled in the
tracked Cargo installation. Use the standalone bundle and its matching
checker for these operations. QLT execution remains unavailable.

## Documentation

The default `target/qlirgo/` and `target/qlidoc/` directories contain regenerable artifacts. You can remove those two directories manually when no commands are writing to them.

- [qlirgo User Manual](https://mgyamada.github.io/qlirgo/)
- [CLI and manifest specification](https://github.com/MGYamada/qlirgo/blob/v0.3.5/docs/specification.md)
- [Binary bundles and Cargo-free installer](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.5)
- [Rust API documentation](https://docs.rs/qlirgo/0.3.5) and [source repository](https://github.com/MGYamada/qlirgo)

## License

Copyright 2026 Qleisli Project Contributors. First-party code and documentation
use Apache-2.0. See the packaged `LICENSE` and `NOTICE`. Third-party material
retains its own licenses and notices.
