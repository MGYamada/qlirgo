# Captured local qrate graphs

Qlirgo 0.3.4 through 0.3.6 implement the offline workflow in
[issue #178](https://github.com/MGYamada/qlirgo/issues/178) using the
[shared cases from #177](https://github.com/MGYamada/qlirgo/issues/177).
Use 0.3.5 or 0.3.6 for graph-aware root tools. The 0.3.3 CLI predates this workflow.

## Declare and check local paths

A team's checkout can place `app`, `gates` and `algebra` in sibling
directories. Each qrate has its own schema-2 manifest and three declared
input directories. The example below is the application manifest.

```toml
schema-version = 2

[qrate]
name = "app"
version = "0.1.0"
edition = "2026"

[source]
root = "src"
[tests]
root = "tests"
[docs]
root = "docs"

[dependencies]
gates = { path = "../gates" }
```

The `gates` manifest can specify
`algebra = { path = "../algebra", version = "0.1.0" }` under
`[dependencies]`. The name on the left is a direct alias and a Qleisli
identifier. It also names the logical package unless a `package` string
selects one explicitly. For example,
`ops = { package = "team-gates", path = "../gates" }` selects the
qrate named `team-gates` under the local alias `ops`. A path names a
directory relative to its own declaring manifest. Parent components
are allowed. Absolute paths, links in the dependency path, network
sources, arbitrary hooks, hashes in dependency declarations, version
ranges, patch tables, dev dependencies and attempts to replace bundled
`std` are rejected. Version strings must match exactly, including any
prerelease suffix. A path-only edge selects the version present there.

The declaring qrate owns each edge. A root can add its own direct edge.
It cannot change a selection made by a child. Each captured physical
directory is reused by device and inode. Spell each directory component as
stored on disk, including on case-insensitive filesystems. Equal copies share one logical node after checking
their descendants relative to both copies. Conflicting versions or
contents show both selection paths. A cycle shows its closed path.
The local profile admits 128 directories, 64 levels, 256 MiB of qrate
file bytes, 1024 source modules, 1 MiB per source and 16 MiB of source
text in the graph. The existing per-qrate and ordinary checker limits
also apply.

From `app`, use the following commands. All accept `--manifest-path`
and `--format=json`. Pass the same custom filename for locking and
checking when using `--manifest-path=Custom.toml`. The selected file
declares the root even if a conventional manifest also exists. The
reserved output `Qlirgo.lock` cannot act as a graph manifest.

| Command | Reads and effects |
| --- | --- |
| `qlirgo lock` | Resolve the inputs and create the initial root lock. Succeed without writing if identical. Refuse drift. |
| `qlirgo check` or `qlirgo check --locked` | Require an exact lock for a dependency graph. Check every captured module. |
| `qlirgo check --trial` | Check local edits with the same version, identity and ordinary checker rules. Leave the lock untouched. |
| `qlirgo lock --update` | Resolve and record the selected local graph, including changes. Run a separate check to verify bodies. |

A single qrate with no dependencies and no lock uses the existing
single-project check. From 0.3.5, `fmt`, `lint` and
`doc` accept a root with dependencies. They capture the declared root
inputs without following edges or consulting a lock. Their source and
input identities cover the same local inputs as for a single qrate.
[Root linting](specification.md#local-dependency-graphs) reports the skipped
check explicitly. The separate [`lint --review`](specification.md#checked-lint-review)
operation follows the graph under the same rules as `check --trial`.
Managed `build`, `test` and `doc --test` refuse graphs.
[Issue #347](https://github.com/MGYamada/qlirgo/issues/347) tracks the
v0.4.4 workspace operations, including `run` and `sample`.

A graph with no source modules requires no native decisions. A root
with no source modules still checks all reachable modules.

## Working on several qrates

Each root keeps its own lock. Workspaces, a shared workspace lock, and the
`--workspace` and `-p` selectors are unsupported. Use `--manifest-path` to
choose a member. For example, if `app` depends on `gates` and `gates` on
`algebra`, a change to a captured file in `algebra` affects both dependents.
From their common parent, inspect each root, then record the reviewed inputs.

```sh
qlirgo check --trial --manifest-path=gates/Qlirgo.toml
qlirgo check --trial --manifest-path=app/Qlirgo.toml
qlirgo lock --update --manifest-path=gates/Qlirgo.toml
qlirgo lock --update --manifest-path=app/Qlirgo.toml
qlirgo check --locked --manifest-path=gates/Qlirgo.toml
qlirgo check --locked --manifest-path=app/Qlirgo.toml
```

Updating the lock in `gates` does not update the lock in `app`.

## Root lock schema 1

`Qlirgo.lock` is generated UTF-8 TOML. The schema is independent of
the tool version and the manifest schema. Only the starting qrate's
lock is read. A dependency's standalone lock takes effect when that
dependency becomes the root. No lock provides an alias, a target path
or a previous checking decision. A locked check compares the complete
canonical bytes against a fresh selection. Missing or changed bytes
produce `lock_missing` or `lock_drift` before any native check. When only
the frontend version, bundled std, executable, checker or route differs,
`lock_toolchain` names the changed fields and reports a version transition.
A new frontend or std changes derived instance IDs. Diagnostics compare
the other row fields to identify concurrent local edits. A checker binding
added or removed with the first or last module counts as `lock_drift`.
`check --trial` can detect a lock entry to select graph checking after
the last dependency is removed. It never opens the entry or writes a lock.

Commit the lock when the team pins identical tools. A different build of the
same version or another host can require a different lock. Check the tool
selection before `lock --update`. The checker digest now carries the same
`sha256:` prefix as the other digests. Regenerate older nonempty 0.3.4 locks
once after reviewing that change. A single-qrate `build` captures its own
inputs and ignores the lock. Use `check --locked` for lock validation.

A lock cannot exceed the 1 MiB input limit or land inside a dependency's
captured inputs. Directory identities determine containment, including
when different mount paths reach the same directory. Move the consumer
outside those inputs to install a lock.
A lock-only report gives `lock_only` as the reason for skipping the ordinary
checker.

A trial still validates the entire graph. Under the source, test and docs
roots, every `Qlirgo.toml` and `Qargo.toml` must be valid TOML with
`schema-version = 2` and `edition = "2026"` in `[qrate]`. Nested manifests
may omit other project metadata but cannot declare dependencies. A graph
diagnostic identifies the route and the captured file. Give deliberately
invalid fixtures other filenames.

For example, suppose
`lib/tests/example` depends on `lib` through `path = "../.."`. With the
0.3.4 frontend, `check --trial` succeeds for this layout. The 0.3.5 and 0.3.6 frontends
reject dependency declarations in nested `Qlirgo.toml` and `Qargo.toml`
files under all three declared roots, including tests and docs. Both
`check --trial` and `lock` then report `invalid_graph`.

For a trial inside that test tree, use `Example.toml` as the consumer's
only manifest and run `qlirgo check --trial --manifest-path=Example.toml`
from its directory. The explicit selection declares the consumer's
dependencies. The library captures the file as ordinary input. Both
`lock` and `lock --update` with the same selection report `lock_overlap`
because writing `Qlirgo.lock` would change the library's captured input.

- `schema-version = 1` and `root` identify the format and logical root.
- `frontend`, `frontend-image`, `route`, `std-content-id`, `profile`,
  `protocol` and, for a nonempty graph, `native-checker` bind the exact
  checking configuration. The image digest covers the linked qlirgo
  executable. The checker digest covers the selected file. No absolute
  launch path is a lock key. The same files may move together.
- Each `[[qrate]]` binds the logical name, exact version, edition,
  `selected-manifest` filename, digest of all captured top-level
  manifest labels and bytes, and declared direct
  aliases with their paths, versions and package names. Names are unique
  in the graph. An alias therefore selects exactly one node.
- Every dependency also carries `content-id` and `instance-id`.
  The content ID is the existing `qlirgo.qrate.v1` digest of the raw
  manifest files and every relative file path and byte in the source,
  test and docs roots. It includes non-Qleisli files. It excludes a
  dependency's own root lock. The root's current `input_id` appears in
  each checking report. Ordinary root edits preserve the lock while the
  required checker and profile stay the same. Adding the first module
  to an empty graph introduces a native checker binding. Removing the
  last module removes that binding. Run `qlirgo check --trial` to inspect
  either change without writing, then `qlirgo lock --update` and
  `qlirgo check --locked`.
- Hidden files, including `.gitkeep`, count as captured content. For a
  changed dependency, drift reports identify up to three current OS or
  editor artifacts such as `.DS_Store` or swap files. These are candidates
  for inspection. Schema 1 stores only a digest for the whole input, so it
  cannot establish which individual files changed or disappeared.
- Lock creation and replacement stage complete bytes and recheck the
  captured directory and prior lock before atomic installation. A failed
  resolution, missing input, write failure or rejected replacement
  preserves the previous lock. A type error alone does not prevent
  locking. A digest does not authenticate the author of local code.

## Name resolution

The graph grammar uses `@alias::module::item` for an explicit external reference
and `module::item` for a local one. The
external form must be distinct in imports, calls, type paths and public
re-exports. Lookup starts in the **referring** instance's direct edges.
Neither fully qualifying a path nor knowing a target ID grants access.
Missing aliases never fall back to local modules or transitive dependencies.
Grouped uses resolve each full leaf path, including
`use @gates::{api::run, api::State};`. Enum constructors and match
labels preserve their type name if a module has the same spelling.

For `app → gates → algebra`, only `gates` can import from `algebra` until
`app` declares its own edge. A public re-export of `algebra::api::State`
by `gates::api` grants access to that item through the public path. It
preserves the original instance, module, declaration and nominal identity.
It grants no access to siblings. A private item cannot be re-exported.
An identically shaped local enum remains a different type.


## Checking and report binding

Qlirgo freezes immutable input tables and passes them to the
`qrate_graph` module in `qleisli-tooling = "=0.3.6"`. The same library
provides the bundled std and the adapter for the matching native checker.
The linked code and the caller's release route are
covered by the host identity. Managed installations use the existing
qualified pair for both lock and check. A developer path remains a
local selection without a publisher claim.

Qleisli independently reads each manifest and compares the declared
edges with the resolved targets. It reconstructs the reachable graph
from the captured bytes and derives each instance identity bottom up
from its effective configuration, canonical module bodies and direct
alias-to-instance bindings. An edit in a transitive source changes
each ancestor identity. A documentation edit affects the input
identity. Relative diagnostic paths and raw manifest provenance stay
separate from nominal declaration identity.

The lexer distinguishes external markers from comments. Each module
gets its own internal key for its defining instance and canonical name.
No user path can select an internal key in another instance. There is
no concatenation of sources. Original byte maps accompany individual
module inputs. The ordinary project checker resolves declarations and
public uses, checks every body, and makes fresh native requests for
concrete obligations. It never reopens the selected project files.

The parent envelope stays at version 2. `result.graph` identifies the
run, full request, semantic subject, root, complete instance and module
inventory, reference origins, pair and lock mode. The caller validates
the binding against its own capture and the actual ordinary native
report. `result.native_decisions` contains observed checker paths and
counts. A failure rejects the entire graph. A located error carries
a path relative to the starting qrate, half-open UTF-8 byte range, line and
column. `graph.failure.path` stays relative to the referring qrate.
`graph.failure` adds the referring qrate, module and dependency
chain. A lock command returns no native decisions. The report supplies
no execution handle, source-preservation theorem or release approval.

## Integrated corpus

The [shared corpus](../tests/fixtures/qrate-graph.json) supplies ten cases.
Run the development scripts from a checkout.

```sh
python3 scripts/qrate_graph_cases.py
python3 scripts/qrate_graph_cases.py --case transitive-qualified
python3 scripts/test_qrate_graph_cases.py
python3 scripts/test_qrate_graph_cases.py --local-controls target/debug/qlirgo
python3 scripts/verify_qrate_graph.py target/debug/qlirgo
```

The expander emits a list of `id`, `subject` and `expected` objects. Each
subject includes all manifest and module bytes. Tests and docs roots are
empty. The direct table is an explicit fixture side input separate from
the valid schema-2 manifests. The local name doubles as the alias here.
Fixture instance IDs are SHA-256 of the node without its own `instance`
field. Hash the entire subject for the expected subject ID. Both hashes
use compact, key-sorted UTF-8 JSON without a trailing newline. These IDs
identify fixture captures only. Do not use them as production lock or
semantic identities.

| Cases | Required observation |
| --- | --- |
| `reexport-and-local` | Accept the public call and re-export, record both origins of State at the same algebra declaration, resolve local gates separately. |
| `transitive-import`, `transitive-qualified`, `declared-qualified` | Reject the first two in app. Accept the same qualified call when the direct edge is added. |
| `private-direct`, `private-reexport`, `local-is-not-external` | Refuse private access, visibility escalation and external lookup of a local name. |
| `nominal-mismatch` | Reject the lookalike State passed to the external function. |
| `unused-dependency-type`, `unused-dependency-ownership` | Report the original algebra type error and gates ownership error respectively, even though app never calls the bad functions. |

The integration runner writes direct declarations, creates the root
lock, moves the entire checkout and checks each case through the CLI.
The fixture spelling is the accepted graph spelling, so the mapping
from the authored fixture to the materialized source is the identity.
It compares the actual origins, module inventories and locations.
It also exercises API and documentation drift, trial and update,
version constraints, diamonds, conflicts, cycles and failed writes.
The single-qrate controls remain separate checks of the linked library.
Host and route qualification under [#81](https://github.com/MGYamada/qlirgo/issues/81)
is required for a release.

Set `QLIRGO_SECOND_BUILD` to the path of a second build of the same
version when running `scripts/verify_qrate_graph.py` to exercise tool drift
with different executable images sharing one lock.
