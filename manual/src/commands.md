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
| `qlirgo metadata [--manifest-path=PATH]` | Report the selected manifest, qrate fields, declared paths and direct dependencies. Available from alpha. |
| `qlirgo doctor` | Inspect the companion tools and run a native checker probe. Available from beta. |
| `qlirgo set-version VERSION [--dry-run]` | Preview or write the qrate's version literal. Available from beta. |
| `qlirgo lock` | Create the root lock. Pass `--update` to record reviewed changes. |
| `qlirgo check` or `qlirgo check --locked` | Check all reachable sources against the lock for a graph. |
| `qlirgo check --trial` | Check current inputs without reading or updating the lock. |
| `qlirgo build` | Check the source and save a snapshot, public module index and build record under `target/qlirgo/`. |
| `qlirgo lint [source-root]` | Report lints after checking a single qrate or parsing a graph root. See [Configure linting](linting.md) for policy options. |
| `qlirgo fmt [source-root]` | Format in place. Use `--check` to preview or `--backup` when writing. See [Preview and apply formatting](formatting.md). |
| `qlirgo doc` | Generate Markdown by default. Use `--output-format=html` or `both` for a browsable reference. |
| `qlirgo doc --test [file.md]` | Run marked Markdown examples. Omit the file to use the declared documentation root. |
| `qlirgo test` | Reports `backend_unavailable`. For runnable Markdown examples, use `qlirgo doc --test`. |

Use an explicit companion path with `--qlilint` on `lint`, `--qlifmt`
on `fmt` or `--qlidoc` on reference generation. Without one, qlirgo
looks for an executable sibling and then on `PATH`. A selected tool
must match the full qlirgo product version.

## Local dependencies

From 0.3.4, declare a sibling qrate in your application's manifest.

```toml
[dependencies]
gates = { path = "../gates" }
```

Use `@gates::api::run` to call a public `run` in `gates/src/api.qli`.
Run `qlirgo metadata`, `qlirgo lock` and `qlirgo check` from the application.
After editing a dependency, use `check --trial`. Review the inputs before
`lock --update` and run `check` again. Locked checks require the same tool
images, including the native checker for nonempty sources.

Development builds after 0.3.4 support the following workflow from the
application directory, even when the sibling directory is missing.

```sh
qlirgo fmt --check
qlirgo lint
qlirgo doc
```

These commands use the application's own sources. They leave the dependency
and `Qlirgo.lock` alone. Formatting preserves the `@` marker. Documentation
shows external signatures and reexports without linking to a dependency's
definition. Lint runs local syntax rules and reports `not_run/syntax_only`
for the Qleisli step. Restore the sibling directory and use
`qlirgo check --trial` to verify all reachable bodies.

Published 0.3.4 lacks these three graph-root operations and rejects
`@alias` paths in standalone tools. Managed `build`, `test` and `doc --test`
still reject graphs. Qlirgo has no `run` or `sample` command yet. The
v0.4.4 [workspace plan](https://github.com/MGYamada/qlirgo/issues/347)
tracks those operations and checker-backed graph linting.

## Standalone tools

```sh
qlilint --list-rules
qlilint --explain nested_bit_repetition
qlifmt src/lib.qli --emit=diff
qlifmt src/lib.qli --print-config=current
qlidoc src --output-format=html --output=api
```

When you pass a source directory to `qlilint`, it needs a Qleisli
edition declaration. It can discover a manifest in an ancestor directory
unless you use `--no-inherited-manifests`. In development builds after
0.3.4, a nonempty `[dependencies]` table in that manifest selects
syntax-only linting. If a nearer edition manifest hides the dependencies,
use `qlilint src --syntax-only` to select the same rules explicitly.

`qlifmt` accepts a directory,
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
