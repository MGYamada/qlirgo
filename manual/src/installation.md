# Installation

## Choose a version

The product version selects the four qlirgo executables. The 0.3.1 bundle
links Qleisli **0.3.1** and uses its matching native checker. The earlier
bundles below link Qleisli **0.3.0**. A qrate's own version and language
edition are declared in its manifest. From 0.3.1, use `qlilint` and
`qlirgo lint --qlilint=PATH` for explicit tool selection.

| Bundle | What to try |
| --- | --- |
| [0.3.0-alpha](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0-alpha) | Create or adopt a qrate with `new` and `init`, inspect it with `metadata`, and run the formatting, linting and documentation workflows. |
| [0.3.0-beta](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0-beta) | Run the entire workshop, including `doctor` and `set-version`. |
| [0.3.0](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0) | Install the stable bundle or upgrade from 0.2.9 or 0.3.0-beta. |
| [0.3.1](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.1) | Install the stable bundle with `qlilint`, the updated formatter, and project documentation preparation for GitHub Pages. |

## Install the binary bundle

On Linux x86_64 or macOS x86_64/ARM64, use the installer for the version you
want. This example installs 0.3.1 in its own prefix. It requires a POSIX
shell, curl, tar and SHA-256 tooling.

```sh
version=0.3.1
prefix="$HOME/.local/qlirgo-$version"
curl --proto '=https' --tlsv1.2 -fsSL \
  "https://github.com/MGYamada/qlirgo/releases/download/v$version/install.sh" \
  -o install.sh &&
sh install.sh --version "$version" --prefix "$prefix" &&
export PATH="$prefix/bin:$PATH" &&
qlirgo --version
```

Read the version that `qlirgo --version` prints. The command also reports
the linked Qleisli version. Keep the four executables from one installation
together. Add the same `PATH` entry to your shell configuration if you
want to reuse it in a new terminal.

### Install the alpha prerelease

Set `version=0.3.0-alpha` or `version=0.3.0-beta` in the same example. The
version-specific prefix lets you keep multiple versions side by side. Use
`qlirgo --version` after switching prefixes to confirm which release the
shell selected.

## Select the native checker

On Linux x86_64 or Apple Silicon, use the checker archive from the
[Qleisli 0.3.1 release](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.1).
Run the following from the directory where you want to keep the checker.
For Linux x86_64, set `target=x86_64-unknown-linux-gnu` in the first line.
For an earlier qlirgo bundle, select the corresponding Qleisli version.

```sh
target=aarch64-apple-darwin
qleisli_version=0.3.1
bundle="qleisli-kernel-$qleisli_version-$target"
archive="$bundle.tar.gz"
release="https://github.com/MGYamada/Qleisli/releases/download/v$qleisli_version"
curl --proto '=https' --tlsv1.2 -fsSL "$release/$archive" -o "$archive" &&
curl --proto '=https' --tlsv1.2 -fsSL "$release/SHA256SUMS" -o qleisli-SHA256SUMS &&
awk -v archive="$archive" '$2 == archive' qleisli-SHA256SUMS |
  if command -v sha256sum >/dev/null 2>&1; then sha256sum -c -; else shasum -a 256 -c -; fi &&
tar -xzf "$archive" &&
export QLEISLI_KERNEL="$PWD/$bundle/bin/qleisli-kernel"
```

Keep the extracted checker distribution together. On an Intel Mac,
follow the [native checker build instructions](https://github.com/MGYamada/qlirgo/blob/main/docs/toolchains.md#native-checker-on-intel-macos)
and set `QLEISLI_KERNEL` to the absolute path of the built executable.

The linked frontend and the native checker work together for nonempty
`check`, `build` and `lint` inputs and runnable documentation examples.
Formatting and reference generation use the linked syntax parser, so you
can use them before configuring the native checker.

## Diagnose the installation

From 0.3.0-beta onward, run `qlirgo doctor` from any directory.
It checks companion versions and submits a small library probe to the native
checker. On a working installation it prints:

```text
qlirgo doctor: ok
  qlilint: ready
  qlifmt: ready
  qlidoc: ready
  native_checker: ready
```

| Status | What to check |
| --- | --- |
| `missing` for a companion | Put the complete four-executable bundle on `PATH`. |
| `incompatible` for a companion | Run `command -v qlirgo` and check the bundle's executable versions. Use all four from the same product release. |
| `missing` for `native_checker` | Set `QLEISLI_KERNEL` to the installed checker file in this shell. |
| `failed` for the native probe | Read its diagnostic. Check the Qleisli version, host architecture and contents of the extracted checker distribution. |

A failed check gives exit status 1. Use `qlirgo doctor --format=json` to
read the statuses under `result.checks` in a script. With the alpha, run
`qlirgo check` on the [starter library](quickstart.md#verify-the-qrate)
to exercise the native checker.

## Upgrade an existing installation

Use the installer from the **target** release and pass your existing
installer-managed prefix. This switches the four commands together.
Choose a fresh prefix if the existing executables belong to another
installation method.

To upgrade to 0.3.1 from 0.3.0, use the [pinned install command](#install-the-binary-bundle)
with `prefix` set to the directory you already use for 0.3.0.
After upgrading, run `qlirgo --version` and `qlirgo doctor`.

The [latest-release installer](https://github.com/MGYamada/qlirgo/releases/latest/download/install.sh)
without `--version` selects GitHub's latest **formal** release. To install a
particular prerelease or reproduce the workshop with a fixed version, use
its versioned installer and pass `--version` explicitly. If you publish
generated references or consume build indexes, review the
[guide links](documentation.md#link-to-a-guide-section) and
[public declaration kinds](commands.md#read-machine-readable-results) after an upgrade.

## Install with Cargo

Use Rust 1.85 or newer. On macOS, install the Xcode Command Line Tools for
Clang and libclang. Use a separate prefix and pin the published crate version.

```sh
cargo install qlirgo --version '=0.3.1' --locked --bins \
  --root "$HOME/.local/qlirgo-cargo"
export PATH="$HOME/.local/qlirgo-cargo/bin:$PATH"
qlirgo --version
```

See [crates.io](https://crates.io/crates/qlirgo) for published versions.
Select the native checker the same way for a Cargo installation.

Next, [create a library qrate](quickstart.md).
