# Preview and apply formatting

Use `qlirgo fmt` to format the source root declared by the qrate. Use
`qlifmt` directly when you want to select particular files or preview an
editor buffer. Both use the linked syntax parser.

## Preview a change

In `bit-lab`, save this deliberately compact function as `src/flip.qli`.

<!-- qlirgo-example {"id":"manual-formatter-input","edition":"2026","expect":"syntax","files":["flip.qli"]} -->

```qli
pub fn flip(value:Bit)->Bit{not value}
```

Compare the managed check and the single-file patch.

```sh
qlirgo fmt --check
qlifmt src/flip.qli --emit=diff
```

The first command exits 1 with `formatting_required` when a change is
needed. The second prints a unified patch and exits 0 if it produced a
candidate. Both leave the file untouched. The patch shows spaces around
the type and return arrow and an indented function body.

## Configure and apply the layout

Save this as `src/qlifmt.toml`. The formatter looks for it inside the
selected source root.

```toml
max_width = 72
print_misformatted_file_names = true
```

```sh
qlifmt src/flip.qli --print-config=current
qlirgo fmt --check
```

The resolved configuration shows your width. With this setting in the
0.3.0 release line, the managed command lists the changed source paths
on stdout. A clean run omits the changed-file list. Run the write and
repeat the check.

```sh
qlirgo fmt --backup
qlirgo fmt --check
```

Open `src/flip.qli.bk` to see the original bytes of the changed file.
Choose what to do with the backup before a later formatting write of
the same file. An existing backup would block another `--backup` write.
A clean `--check` exits 0, which makes it suitable for CI.

## Choose a style or override one setting

The standard layout is the default. Beta keeps one blank line at an
existing break between items, statements or comments. Its long signatures
and named calls wrap at parameter or argument boundaries when possible.
Use a narrow width to see where beta wraps even this small signature.

```sh
qlifmt src/flip.qli --config-option=max_width=20 --emit=diff
```

The parameter moves to the next line, with two levels of indentation.
The override applies only to this run. For a tree formatted with the
earlier layout, preview it with `qlirgo fmt --style=legacy --check`.

In builds after 0.3.0-beta, set `single_line_if_else_max_width` for
single-expression branches and `single_line_fn_max_width` for short
function bodies. Both default to zero. A positive value only applies when
the expression and the formatted line fit the configured widths.

Use `--config=PATH` to select another file. The configuration file
applies over the defaults, and command-line settings apply over the file.
See the [formatter configuration reference](https://github.com/MGYamada/qlirgo/blob/main/docs/specification.md#formatter-configuration)
for layout knobs and opt-in token transformations.

For a buffer, send source to stdin and read the complete candidate from
stdout. The editor can decide whether to apply it.

```sh
qlifmt - < src/flip.qli
```

## Format two changed regions

Select the original lines in a single file. For example, in a longer
`src/main.qli`, review lines 3 and 7 together.

```sh
qlifmt src/main.qli --line-range=3:3 --line-range=7:7 --emit=diff
qlifmt src/main.qli --line-range=3:3 --line-range=7:7 --check --summary
qlifmt src/main.qli --line-range=3:3 --line-range=7:7 --edits --format=json
```

Review `result.selection.requests` for the reasons the ranges expanded.
The summary counts additional lines in those regions. The edit list uses
byte offsets into the original file. An editor applies the last edit first.

To write the reviewed change, set `preview` to `result.preview_id` and run
the following command with the same file and settings.

```sh
qlifmt src/main.qli --line-range=3:3 --line-range=7:7 --apply-preview="$preview"
```

If the file, settings or executable changed, get a new preview. For a
buffer, use `-` as the input and pass the same `--config` path as CI.
Check the buffer ID before editing. File application requires a file preview.

Use `qlirgo check` after source changes to run type, ownership and contract
checks through the ordinary Qleisli checker.
