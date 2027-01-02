# Installation

## Choose a version

For the workshop, choose the standalone bundle. The four tools link
qleisli-tooling **0.3.6** and use the Qleisli **0.3.6** checker. Check
the [available releases](https://github.com/MGYamada/qlirgo/releases)
before using the commands below. If you need the
[0.3.5 installation](https://github.com/MGYamada/qlirgo/blob/v0.3.5/README.md#installation),
keep it in a separate prefix with its matching checker.

The bundle version selects the four executables. A qrate's own version and language
edition are declared in its manifest. From 0.3.1, use `qlilint` and
`qlirgo lint --qlilint=PATH` for explicit tool selection.

| Bundle | What to try |
| --- | --- |
| [0.3.0-alpha](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0-alpha) | Create or adopt a qrate with `new` and `init`, inspect it with `metadata`, and run the formatting, linting and documentation workflows. |
| [0.3.0-beta](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0-beta) | Run the entire workshop, including `doctor` and `set-version`. |
| [0.3.0](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.0) | Install the stable bundle or upgrade from 0.2.9 or 0.3.0-beta. |
| [0.3.1](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.1) | Install the stable bundle with `qlilint`, the updated formatter, and project documentation preparation for GitHub Pages. |
| [0.3.2](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.2) | Use the matching Qleisli 0.3.2 checker and the expanded standard library. |
| [0.3.3](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.3) | Use the matching native checker, try the ten new opt-in lint rules and check links through reexports. |
| [0.3.4](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.4) | Lock local dependencies, check changed graphs and inspect transitive diagnostics. |
| [0.3.5](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.5) | Format, lint and document the graph root. Review individual lint findings and preview repairs. |
| [0.3.6](https://github.com/MGYamada/qlirgo/releases/tag/v0.3.6) | Preview disjoint formatting selections and try twelve new opt-in lint rules. |

## Install the binary bundle

On Linux x86_64 or macOS x86_64/ARM64, install the standalone developer
bundle in a versioned prefix. The example requires a POSIX shell, curl, tar
and SHA-256 tooling. It checks the 0.3.6 installer before running it.
If your Linux host provides `sha256sum`, you can replace `shasum -a 256 -c -`
with `sha256sum -c -`.

```sh
version=0.3.6
tool_prefix="$HOME/.local/qlirgo-$version"
curl --proto '=https' --tlsv1.2 -fsSL \
  "https://github.com/MGYamada/qlirgo/releases/download/v$version/install.sh" \
  -o install.sh &&
printf '%s  %s\n' a1d6756d90cc82a706e9b83e2fd00f7cfa02c96e13a53e87ecbde933fd705700 install.sh | shasum -a 256 -c - &&
sh install.sh --version "$version" --prefix "$tool_prefix" &&
export PATH="$tool_prefix/bin:$PATH" &&
qlirgo --version
```

Read the version that `qlirgo --version` prints. The command also reports
the linked Qleisli version. Keep the four executables from one installation
together. Add the same `PATH` entry to your shell configuration if you
want to reuse it in a new terminal.

### Install the alpha prerelease

Use the installation instructions and checksums from the selected release.
The digest in the example above applies only to the 0.3.6 installer. Give
a prerelease such as `0.3.0-alpha` or `0.3.0-beta` explicitly with
`--version`. Check `qlirgo --version` after switching prefixes.

## Select the native checker

For the standalone bundle, follow the
[Qleisli 0.3.6 installation guide](https://github.com/MGYamada/Qleisli/releases/download/v0.3.6/INSTALL.md)
to authenticate and install the package for your machine. Select the
absolute path for your platform.

On Intel and Apple Silicon Macs, use the signed installer's versioned path.

```sh
export QLEISLI_KERNEL=/Library/Qleisli/0.3.6/bin/qleisli-kernel
```

On Ubuntu x86_64, extract the GNU archive as shown in the Qleisli guide. If
`prefix` is still set from the extraction step, use

```sh
export QLEISLI_KERNEL="${prefix:?Set prefix to the Qleisli extraction directory}/qleisli-0.3.6-x86_64-unknown-linux-gnu/bin/qleisli-kernel"
```

Use the Qleisli extraction directory for `prefix`. The earlier
`tool_prefix` variable points to the companion tools.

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

To upgrade from 0.3.5 to 0.3.6, follow the [pinned installation steps](#install-the-binary-bundle)
with `tool_prefix` set to the existing standalone bundle directory.
[Select the 0.3.6 checker](#select-the-native-checker) before running
`qlirgo --version` and `qlirgo doctor`.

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
cargo install qlirgo --version '=0.3.6' --locked --bins \
  --root "$HOME/.local/qlirgo-cargo-0.3.6"
export PATH="$HOME/.local/qlirgo-cargo-0.3.6/bin:$PATH"
qlirgo --version
```

See [crates.io](https://crates.io/crates/qlirgo) for published versions.
A tracked Cargo install needs [authenticated registry records](https://github.com/MGYamada/qlirgo/blob/main/docs/offline-pair-qualification.md#ordinary-cargo-installation)
before `doctor` and `check` can select the checker. The same requirement
applies to an [installer-managed prebuilt pair](https://github.com/MGYamada/qlirgo/blob/main/docs/offline-pair-qualification.md#paired-prebuilt-installation).
Cargo and the standalone installer do not issue these records. If you see
`pair_qualification`, obtain fresh records for your exact installation
from its distributor. A checker override cannot repair a missing or expired
record. For native `build`, `lint` and `doc --test`, use the
[standalone developer bundle](#install-the-binary-bundle).

Next, [create a library qrate](quickstart.md).
