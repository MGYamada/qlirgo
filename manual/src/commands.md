# Command reference

## Select inputs

Run a managed command at the qrate root or from one of its descendants.
It uses the nearest `Qlirgo.toml` or legacy `Qargo.toml`. Pass
`--manifest-path=PATH` to select a particular manifest file. If both
conventional names exist in that directory, their bytes must match.

`lint` and `fmt` also accept an explicit standalone source root.
Choose either a source root or `--manifest-path` for those commands.
Path options accept both `--option=PATH` and `--option PATH`.

## Managed commands

| Command | What it does |
| --- | --- |
| `qlirgo new PATH [--name NAME]` | Create a starter library at an unused path with an existing parent. Available from alpha. |
| `qlirgo init [PATH] [--name NAME]` | Adopt an existing directory, defaulting to the current one. Available from alpha. |
| `qlirgo metadata [--manifest-path=PATH]` | Report the selected manifest, qrate fields and declared paths. Available from alpha. |
| `qlirgo doctor` | Inspect the companion tools and run a native checker probe. Available from beta. |
| `qlirgo set-version VERSION [--dry-run]` | Preview or write the qrate's version literal. Available from beta. |
| `qlirgo check` | Check captured Qleisli source. |
| `qlirgo build` | Check the source and save a snapshot, public module index and build record under `target/qlirgo/`. |
| `qlirgo lint [source-root]` | Check source and report lints. See [Configure linting](linting.md) for policy options. |
| `qlirgo fmt [source-root]` | Format in place. Use `--check` to preview or `--backup` when writing. See [Preview and apply formatting](formatting.md). |
| `qlirgo doc` | Generate Markdown by default. Use `--output-format=html` or `both` for a browsable reference. |
| `qlirgo doc --test [file.md]` | Run marked Markdown examples. Omit the file to use the declared documentation root. |
| `qlirgo test` | Reports `backend_unavailable`. For runnable Markdown examples, use `qlirgo doc --test`. |

Use an explicit companion path with `--qlinties` on `lint`, `--qlifmt`
on `fmt` or `--qlidoc` on reference generation. Without one, qlirgo
looks for an executable sibling and then on `PATH`. A selected tool
must match the full qlirgo product version.

## Standalone tools

```sh
qlinties --list-rules
qlinties --explain nested_bit_repetition
qlifmt src/lib.qli --emit=diff
qlifmt src/lib.qli --print-config=current
qlidoc src --output-format=html --output=api
```

When you pass a source directory to `qlinties`, it needs a Qleisli
edition declaration. It can discover a manifest in an ancestor directory
unless you use `--no-inherited-manifests`. `qlifmt` accepts a directory,
one or more files, or `-` for stdin. `qlidoc` accepts a source directory,
a single QLI or Markdown file, or `--stdlib`. Put explicit output
directories outside the selected inputs.

<a id="scripts-and-exit-status"></a>

## Read machine-readable results

All four executables support `--help`, `--version` and `--format=json`.
JSON mode writes one response object to stdout. Read the `outcome` and
`diagnostics` fields and check the exit status before using a result.
For successful managed builds or reference generation,
`result.artifact_path` is relative to the qrate root.

From the qrate root, use `jq` to inspect the public index in the
directory returned by a successful build.

```sh
build_dir=$(qlirgo build --format=json | jq -er '.result.artifact_path') &&
  jq '[.[].declarations[] | {name, kind}]' "$build_dir/module-index.json"
```

A script upgrading from 0.2.9 needs to accept `enum`, `struct` and
`reexport` declaration kinds alongside function kinds. Try the public
types and reexports in the [documentation lesson](documentation.md#generate-a-qrate-reference).

| Exit status | Meaning |
| --- | --- |
| `0` | Success, including warnings allowed by the policy. |
| `1` | Execution or validation failed, policy denied a lint, or a format check found differences. |
| `2` | Invalid command-line usage. |

See the [command specification](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md#commands)
for complete flags and result contracts.
