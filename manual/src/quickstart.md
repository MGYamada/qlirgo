# Create your first qrate

Install the bundle and select the native checker before running
`check`, `build`, and `lint`. See [Installation](installation.md).

The latest formal release supports the manual quickstart below. To generate a
starter with `qlirgo new`, follow [Generate a qrate](#generate-a-qrate).

## Create a qrate manually

Create a qrate directory.

```sh
mkdir -p hello/src hello/tests hello/docs
cd hello
```

Save this manifest as `Qlirgo.toml`.

```toml
schema-version = 2

[qrate]
name = "hello"
version = "0.1.0"
edition = "2026"

[source]
root = "src"

[tests]
root = "tests"

[docs]
root = "docs"
```

Create `src/identity.qli` with a public unitary identity operation.

<!-- qlirgo-example {"id":"manual-qrate-identity","edition":"2026","expect":"check","files":["identity.qli"]} -->

```qli
pub unitary fn identity(q: Q<Bit>) -> Q<Bit> {
    q
}
```

## Generate a qrate

`qlirgo new`, `qlirgo init`, and `qlirgo metadata` require qlirgo 0.3.0-alpha
or later. Use the published installer's `--version 0.3.0-alpha` option and
activate the dedicated prefix before running them. [Exact installation steps](installation.md#install-the-alpha-prerelease) · [Alpha installer](https://github.com/MGYamada/qlirgo/releases/download/v0.3.0-alpha/install.sh)

Run `qlirgo new hello` and change into `hello`. The generator writes a library
source, a manifest and a runnable Markdown example. Use `qlirgo metadata`
to inspect the qrate, then use the verification commands below. Run
`qlirgo doc --test` to execute the generated example. For an existing
directory, run `qlirgo init` to add a manifest and any missing roots.
If you are using 0.3.0-alpha and will commit the starter to Git, add an
empty `tests/.gitkeep` file so that clones include the declared test root.

## Verify the qrate

Run these commands from the qrate directory.

```sh
qlirgo check
qlirgo build
qlirgo lint
qlirgo fmt --check
qlirgo doc --output-format=html
```

- `check` verifies the library source with the linked Qleisli checker. A
  library qrate can omit `main`.
- `build` verifies the same source and writes an input snapshot, a public
  module index, and a build record under `target/qlirgo/`.
- `lint` checks the source and reports the default lint rules.
- `fmt --check` previews formatting differences. Run `qlirgo fmt` to apply
  them, or `qlirgo fmt --backup` to retain sibling backups.
- `doc` reports the generated directory under `target/qlidoc/`. Open its
  `index.html` to browse the reference.

Keep the declared directories even when `tests` and `docs` are empty.
Run `qlirgo check --manifest-path ./hello/Qlirgo.toml` from the parent
directory to select the qrate explicitly.
