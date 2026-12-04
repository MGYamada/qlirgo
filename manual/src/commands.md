# Command reference

## Managed commands

Create a library with `qlirgo new PATH` or adopt an existing directory with
`qlirgo init`. Use `qlirgo metadata` to inspect the selected qrate. With
qlirgo 0.3.0-beta or later, preview a version change before applying it.

```sh
qlirgo set-version 0.2.0 --dry-run
qlirgo set-version 0.2.0
```

`qlirgo doctor` checks the installed bundle and selected native checker from
any directory.

Run `qlirgo` from a qrate directory or one of its descendants. It discovers
the nearest `Qlirgo.toml` or legacy `Qargo.toml`. Two files at the same level
must have identical bytes. Use `--manifest-path=PATH` to choose a manifest.
Standalone source roots passed to `lint` or `fmt` select their own input scope
and cannot be combined with `--manifest-path`.

| Command | Options and result |
| --- | --- |
| `qlirgo check` | Check captured Qleisli source. |
| `qlirgo build` | Check source and place a snapshot, public module index, and build record under `target/qlirgo/`. |
| `qlirgo lint [source-root]` | Check source and report lints. See [Configure linting](linting.md) for policy and exit options. |
| `qlirgo fmt [source-root]` | Format source in place. Use `--check` to preview differences, `--backup` when writing, or `--style=legacy` to select the legacy layout. |
| `qlirgo doc` | Generate Markdown by default. Use `--output-format=html` or `--output-format=both` for a browsable reference. |
| `qlirgo doc --test [file.md]` | Execute explicitly marked Markdown examples. Omit the file to select Markdown in the declared documentation root. |
| `qlirgo test` | Reports `backend_unavailable` because the QLT runner is pending. For executable Markdown examples, use `qlirgo doc --test`. |

For CI, `qlirgo fmt --check` leaves inputs untouched and exits 1 if formatting
is required. The formatter looks for `qlifmt.toml` or `.qlifmt.toml` in the
selected source root. Pass `--config=PATH` to select another file and
`--config-option=KEY=VALUE` for an override. A backup is saved as
`FILE.qli.bk` when a changed file is written with `--backup`.

## Standalone tools

```sh
qlinties --list-rules
qlinties --explain unused_import
qlifmt src/identity.qli --emit=diff
qlifmt src/identity.qli --print-config=current
qlidoc src --output-format=html --output=api
```

For `qlinties` on a standalone source directory, the selected source scope
needs Qleisli edition configuration. The tool can inherit the nearest
ancestor manifest unless `--no-inherited-manifests` is supplied.
`qlifmt` accepts a source directory, an explicit list of files, or `-` to
read standard input. Use `--emit=diff` to preview a replayable patch.
`qlidoc` also accepts one source file, a Markdown file, or `--stdlib`.
Keep an explicit output directory separate from the selected inputs.

## Scripts and exit status

All four executables support `--help`, `--version`, and `--format=json`.
JSON mode writes one response object to standard output. Use the
`artifact_path` field to locate a successful build or documentation output.
Managed artifact paths are relative to the qrate root.

| Status | Meaning |
| --- | --- |
| `0` | Success, including warnings that are allowed by policy. |
| `1` | Execution or validation failed, a lint was denied, or `fmt --check` found differences. |
| `2` | Invalid command-line usage. |
