# Adopt and version a qrate

Use `qlirgo init` when you already have source files. This lesson keeps
the source in its original directory and shows how to change the package
version independently of the installed bundle.

## Adopt an existing source tree

From the parent directory of the [quickstart qrate](quickstart.md), make a
practice project whose sources live in `code/`.

```sh
mkdir -p existing-lab/code
cp bit-lab/src/lib.qli existing-lab/code/lib.qli
qlirgo init existing-lab --name=reused-library
cd existing-lab
```

`init` writes a manifest and creates any missing default roots. Existing
files stay in place. If your project already has a manifest, go straight
to [selecting it](#select-a-manifest-from-elsewhere). In beta, `init` reports that
`src` has no QLI sources. The source is in `code`, so edit the `[source]`
section of `Qlirgo.toml` to read:

```toml
[source]
root = "code"
```

```sh
qlirgo metadata
qlirgo check
```

Verify that `metadata` names the qrate `reused-library` and says
`source: code`. Read the source count in the check report to confirm it
found `code/lib.qli`. A valid empty source root yields a skipped Qleisli
check. `metadata` reports declared paths without opening their roots.

For your own project, run `qlirgo init` inside its directory or give its
path from elsewhere. For example, in beta you can adopt an existing sibling
with `qlirgo init ../another-lab`. Beta also accepts directory aliases
at the project path. Keep source, test and documentation roots as real
directories inside the qrate. Track a placeholder in any empty declared
root that lacks one, so Git clones retain the layout.

## Complete a standalone Qleisli manifest

Some Qleisli examples already have a schema-2 `Qlirgo.toml` that selects an
edition but has no package fields. Start with a working copy of the example.
Keep `schema-version = 2` and the explicit `edition = "2026"`. Add `name`
and `version` to the existing `[qrate]` table.

```toml
schema-version = 2

[qrate]
name = "example-library"
version = "0.1.0"
edition = "2026"

[source]
root = "src"

[tests]
root = "tests"

[docs]
root = "docs"
```

Create the declared directories with `mkdir -p src tests docs`. Move the
example's QLI files into `src`, preserving their paths relative to each
other so local imports still resolve. Then run `qlirgo metadata` and
`qlirgo check`. Builds after 0.3.0-beta suggest this migration when
`qlirgo init` finds an edition-only manifest.

## Select a manifest from elsewhere

Managed commands search the current directory and its ancestors for the
nearest `Qlirgo.toml` or legacy `Qargo.toml`. From the parent of
`existing-lab`, select that manifest directly.

```sh
qlirgo metadata --manifest-path=existing-lab/Qlirgo.toml --format=json
qlirgo check --manifest-path=existing-lab/Qlirgo.toml
```

Read the JSON fields `result.qrate` and `result.roots` if you need the
metadata in a script. A legacy `Qargo.toml` still works. If both names are
present, their bytes must match, even when passing an explicit manifest.

## Preview and write a version change

Return to `existing-lab`. In 0.3.0-beta or 0.3.0, preview
the new version, apply it and read back the manifest metadata.

```sh
qlirgo set-version 0.2.0 --dry-run
qlirgo set-version 0.2.0
qlirgo metadata
```

The preview shows `0.1.0 → 0.2.0`. After the write, `metadata` reports
`0.2.0`. Only the `[qrate].version` literal is edited during the write,
so comments and the rest of the manifest are preserved. Repeating the
same version succeeds without a write. You can also choose a specific
prerelease version such as `0.2.1-rc.1`.

A change to a conventional manifest, including a preview, requires one
conventional filename. Migrate dual `Qlirgo.toml` and `Qargo.toml` copies
to one before retrying. Builds after 0.3.0-beta also support
`--manifest-path=custom.toml` alongside an existing conventional manifest.
The selected file must be writable and have a single hard link for a write.
For automation, add
`--format=json` and read
`result.previous_version`, `result.version`, `result.written` and
`result.dry_run`.

The change is local to the qrate. Updates to the installed tools follow
the [installation guide](installation.md#upgrade-an-existing-installation).

For the repository, commit and tag that bind a published qrate version,
see [Verify an external qrate release](external-qrate-releases.md).
