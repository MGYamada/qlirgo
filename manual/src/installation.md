# Installation

## Choose a version

The 0.3.3 pair is undergoing qualification. Its four tools link
`qleisli-tooling = "=0.3.3"` and require the matching 0.3.3 checker.
Use the [0.3.2 release](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.2)
for the installation examples below until the 0.3.3 pair is approved.
Keep 0.3.2 and 0.3.3 in separate prefixes.

The product version selects the four qlirgo executables. The 0.3.2 bundle
links qleisli-tooling **0.3.2** and uses the Qleisli **0.3.2** checker. A qrate's own version and language
edition are declared in its manifest. From 0.3.1, use `qlilint` and
`qlirgo lint --qlilint=PATH` for explicit tool selection.

| Bundle | What to try |
| --- | --- |
| [0.3.0-alpha](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0-alpha) | Create or adopt a qrate with `new` and `init`, inspect it with `metadata`, and run the formatting, linting and documentation workflows. |
| [0.3.0-beta](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0-beta) | Run the entire workshop, including `doctor` and `set-version`. |
| [0.3.0](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0) | Install the stable bundle or upgrade from 0.2.9 or 0.3.0-beta. |
| [0.3.1](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.1) | Install the stable bundle with `qlilint`, the updated formatter, and project documentation preparation for GitHub Pages. |
| [0.3.2](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.2) | Use the matching Qleisli 0.3.2 checker and the expanded standard library. |

## Install the binary bundle

On Linux x86_64 or macOS x86_64/ARM64, use the installer for the version you
want. This example installs 0.3.2 in its own prefix. It requires a POSIX
shell, curl, tar and SHA-256 tooling.

```sh
version=0.3.2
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

For the standalone bundle, follow the
[Qleisli 0.3.2 release instructions](https://github.com/MGYamada/Qleisli/releases/tag/v0.3.2)
to authenticate and install the package for your machine. On Intel and
Apple Silicon Macs, use the matching signed installer. On Ubuntu x86_64,
use the GNU archive. Select the absolute path for your platform.

```sh
# macOS
export QLEISLI_KERNEL=/Library/Qleisli/0.3.2/bin/qleisli-kernel
# Ubuntu, with the default prefix from the Qleisli guide
# export QLEISLI_KERNEL="$HOME/.local/opt/qleisli-0.3.2-x86_64-unknown-linux-gnu/bin/qleisli-kernel"
```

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

To upgrade to 0.3.2 from 0.3.1, use the [pinned install command](#install-the-binary-bundle)
with `prefix` set to the directory you already use for 0.3.1.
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
cargo install qlirgo --version '=0.3.2' --locked --bins \
  --root "$HOME/.local/qlirgo-cargo"
export PATH="$HOME/.local/qlirgo-cargo/bin:$PATH"
qlirgo --version
```

See [crates.io](https://crates.io/crates/qlirgo) for published versions.
A tracked Cargo install needs [authenticated registry records](https://github.com/MGYamada/qlirgo/blob/v0.3.2/docs/offline-pair-qualification.md#ordinary-cargo-installation)
before `doctor` and `check` can select the checker. Native `build`, `lint` and
`doc --test` require the standalone bundle for this release.

Next, [create a library qrate](quickstart.md).
