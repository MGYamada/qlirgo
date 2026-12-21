# Create your first qrate

Create a library with one public operation, then check it and run its
first example. Use the [installation guide](installation.md) to set up
the bundle and native checker. The starter workflow is available from
0.3.0-alpha.

## Generate a qrate

Run these commands from a directory where you can create a new child.

```sh
qlirgo new bit-lab
cd bit-lab
qlirgo metadata
```

`new` requires an existing parent and an unused destination. To use an
existing directory, see [Adopt and version a qrate](projects.md). Pass
`--name` if you need a qrate name different from the directory name.

The first line of `metadata` reads `bit-lab 0.1.0 (edition 2026)`. It
then shows `Qlirgo.toml`, schema 2 and the three declared roots. Open the
files to see what the generator gave you.

| Path | What to look for |
| --- | --- |
| `Qlirgo.toml` | The qrate name, version, explicit edition and roots. |
| `src/lib.qli` | A public `identity` operation that receives and returns the same quantum owner. |
| `docs/examples.md` | A runnable example that prepares a zero qubit and measures it. |
| `tests/` | The declared test root. Keep this directory even when it contains no tests. |
| `.gitignore` | Keeps the generated `target/` tree out of Git. |

The beta creates `tests/.gitkeep` so the root survives a clone. If your
starter lacks that file, run `touch tests/.gitkeep` before committing.
Git only retains directories that contain tracked files.

## Verify the qrate

```sh
qlirgo check
qlirgo build
```

`check` reads the source root named in the manifest and submits the
library to the ordinary Qleisli checker. A library may have public
functions without a `main`. `build` also writes an artifact directory
under `target/qlirgo/`. Read the path printed by the command.

| In the artifact | What you can inspect |
| --- | --- |
| `snapshot/` | The captured manifest and declared inputs used for the build. |
| `module-index.json` | The public declarations. Look for `identity` in module `lib`. |
| `build-record.json` | The recorded input and tool identities and check status. |

The build produces a checked source artifact and metadata. To run a
concrete example, use the next command.

## Run the generated example

```sh
qlirgo doc --test
```

Open `docs/examples.md`. The annotation selects `example::emit_bit`,
a public function defined by the following QLI block. Predict the result
from `measure_z(init0())` and compare it with the expected bit in the
annotation. The command checks the example, simulates the entry and
passes when the only outcome is `0`. The initial state is \\(\ket{0}\\),
so the probability of measuring zero is \\(\lvert\braket{0}{0}\rvert^2=1\\).

```sh
qlirgo doc --output-format=html
```

Open `index.html` in the directory printed by this second command. It
links to the library API and the rendered example guide. Generation reads
the syntax and comments, while `doc --test` runs the explicit examples.
The [documentation lesson](documentation.md) shows how to add a second
example and see a mismatch reported.

## Create a qrate manually

To see the minimum setup or follow along with 0.2.9, create another
directory and add the manifest and source yourself.

```sh
mkdir -p manual-lab/src manual-lab/tests manual-lab/docs
cd manual-lab
```

Save this as `Qlirgo.toml`.

```toml
schema-version = 2

[qrate]
name = "manual-lab"
version = "0.1.0"
edition = "2026"

[source]
root = "src"

[tests]
root = "tests"

[docs]
root = "docs"
```

Save this as `src/lib.qli`, then run `qlirgo check`.

<!-- qlirgo-example {"id":"manual-qrate-identity","edition":"2026","expect":"check","files":["lib.qli"]} -->

```qli
pub unitary fn identity(q: Q<Bit>) -> Q<Bit> {
    q
}
```

Return to `bit-lab` for the [formatting](formatting.md) and
[linting](linting.md) lessons, or learn how to
[adopt an existing project](projects.md).
