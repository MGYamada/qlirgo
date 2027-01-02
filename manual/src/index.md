# qlirgo User Manual

Check the [release list](https://github.com/MGYamada/qlirgo/releases) before
starting. Until 0.3.6 is available, use the [0.3.5 instructions](https://github.com/MGYamada/qlirgo/blob/v0.3.5/README.md#installation).

For this workshop, install the [standalone 0.3.6 bundle](installation.md#install-the-binary-bundle)
and [select the matching Qleisli checker](installation.md#select-the-native-checker).
If you installed with Cargo, read the [pairing requirements](installation.md#install-with-cargo)
before your first check.

A *qrate* is a local Qleisli package. Its `Qlirgo.toml` names the package
and tells qlirgo where to find its source, tests and guides. In this
workshop you will create a small library called `bit-lab`, check it, make
a change and see the result in a searchable API reference.

## Choose a starting point

| I want to… | Start here |
| --- | --- |
| Install a matching tool bundle and native checker | [Installation](installation.md) |
| Create a library from scratch and run its first example | [Create your first qrate](quickstart.md) |
| Keep my existing source tree or change a qrate's version | [Adopt and version a qrate](projects.md) |
| Review a formatting diff before writing files | [Preview and apply formatting](formatting.md) |
| Enable a specific advisory or enforce a team policy | [Configure linting](linting.md) |
| Publish an API reference or check an example in a guide | [Generate and test documentation](documentation.md) |
| Find a flag, a report field or an exit status | [Command reference](commands.md) |

## Know which tool to run

Use `qlirgo` when a command should follow the manifest of your qrate.
The other three executables also work on explicitly selected inputs.

| Tool | Use it to… |
| --- | --- |
| `qlirgo` | Create and inspect qrates, check their source, and run formatting, linting and documentation workflows. |
| `qlifmt` | Format files or preview changes to files or editor buffers. |
| `qlilint` | Inspect the lint catalog or check Qleisli source under a policy. |
| `qlidoc` | Generate Markdown and searchable HTML references, including a reference for the bundled standard library. |

This manual follows the 0.3.6 release. The
[installation guide](installation.md#choose-a-version) describes the
available bundle versions and checker pairing.

For the language itself, start with the
[Qleisli handbook](https://github.com/MGYamada/Qleisli/blob/main/docs/src/introduction.md).
The [qlirgo specification](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md)
defines manifest fields and machine-readable reports.
