# Installation

## Install the binary bundle

Prebuilt bundles are available for Linux x86_64 and macOS x86_64 and ARM64.
Download the installer from the latest formal release and use a dedicated
prefix.

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://github.com/MGYamada/qlirgo/releases/latest/download/install.sh \
  -o install.sh
sh install.sh --prefix "$HOME/.local/qlirgo"
export PATH="$HOME/.local/qlirgo/bin:$PATH"
qlirgo --version
```

For a pinned installation, select a tag on the
[releases page](https://github.com/MGYamada/qlirgo/releases), download its
`install.sh`, and pass the version without the leading `v` to
`sh install.sh --version VERSION`. For an update, use the target release's
installer and the existing prefix. Choose a fresh prefix when an older
installation already owns any of the four executable names.

## Install the alpha prerelease

The `new`, `init`, and `metadata` commands require qlirgo 0.3.0-alpha or
later. Install the published alpha in its own prefix to follow the generated
quickstart.

```sh
curl --proto '=https' --tlsv1.2 -fsSL \
  https://github.com/MGYamada/qlirgo/releases/download/v0.3.0-alpha/install.sh \
  -o install-alpha.sh
sh install-alpha.sh --version 0.3.0-alpha --prefix "$HOME/.local/qlirgo-0.3.0-alpha"
export PATH="$HOME/.local/qlirgo-0.3.0-alpha/bin:$PATH"
qlirgo --version
```

## Install with Cargo

Use Rust 1.85 or newer. On macOS, install the Xcode Command Line Tools for
Clang and libclang. Choose a prefix for the Cargo installation.

```sh
cargo install qlirgo --locked --bins --root "$HOME/.local/qlirgo-cargo"
export PATH="$HOME/.local/qlirgo-cargo/bin:$PATH"
qlirgo --version
```

To pin a crate release, add `--version '=VERSION'` with the chosen version from
[crates.io](https://crates.io/crates/qlirgo).

## Select the native checker

`qlirgo --version` reports the linked Qleisli version. Install the native
checker for that exact Qleisli release. The standard bundle currently links
Qleisli 0.3.0. Download its checker for Linux x86_64 or Apple Silicon from the
[Qleisli 0.3.0 release](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.0).
Intel Mac users can follow the
[source build instructions](https://github.com/MGYamada/qlirgo/blob/main/docs/toolchains.md#native-checker-on-intel-macos).
Keep the files from the checker distribution together and set
`QLEISLI_KERNEL` to the executable's absolute path.

```sh
export QLEISLI_KERNEL=/absolute/path/to/bin/qleisli-kernel
```

With qlirgo 0.3.0-beta or later, run `qlirgo doctor` to verify the native
checker and the other executables selected for the bundle.

Checking, building, and linting nonempty qrate sources and running executable
documentation examples require the checker. Formatting and documentation
generation use the linked syntax parser and can run before checker setup.
