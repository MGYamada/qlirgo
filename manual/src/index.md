# qlirgo User Manual

qlirgo manages a local [Qleisli](https://github.com/MGYamada/Qleisli) package,
called a *qrate*. A `Qlirgo.toml` file defines its source, test, and
documentation directories. The standard bundle provides four executables.

| Executable | Purpose |
| --- | --- |
| `qlirgo` | Check and snapshot a qrate, and run its formatting, linting, and documentation workflows. |
| `qlinties` | Check Qleisli source and report lints under an optional policy. |
| `qlifmt` | Format source files or preview changes for review and editor integration. |
| `qlidoc` | Generate Markdown and searchable HTML references. |

Start with [Installation](installation.md), then
[create your first qrate](quickstart.md). The [command reference](commands.md)
summarizes input selection, output paths, and exit statuses. The
[specification](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md)
defines manifest fields and machine-readable reports.
