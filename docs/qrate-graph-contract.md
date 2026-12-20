# Captured local qrate graphs

The development build implements the offline workflow in
[issue #178](https://github.com/MGYamada/qlirgo/issues/178) using the
[shared cases from #177](https://github.com/MGYamada/qlirgo/issues/177).
The released 0.3.3 CLI predates this workflow.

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
directory is reused. Equal copies share one logical node after checking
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
single-project check. Managed builds and tool commands requiring a
single qrate refuse graphs. They cannot silently certify only the root.
A graph with no source modules requires no native decisions. A root
with no source modules still checks all reachable modules.

## Root lock schema 1

`Qlirgo.lock` is generated UTF-8 TOML. The schema is independent of
the tool version and the manifest schema. Only the starting qrate's
lock is read. A dependency's standalone lock takes effect when that
dependency becomes the root. No lock provides an alias, a target path
or a previous checking decision. A locked check compares the complete
canonical bytes against a fresh selection. Missing or changed bytes
produce `lock_missing` or `lock_drift` before any native check.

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
  each checking report. Its source, tests and docs can change without
  requiring a lock update.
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

Qlirgo freezes immutable input tables. The canonical qlilint checker
adapter includes the exact [Qleisli graph module](https://github.com/MGYamada/Qleisli/tree/42e95cf959ccc1ae81fac9423db8f1dd690b9de1/src/qrate_graph)
and [entry point](https://github.com/MGYamada/Qleisli/blob/42e95cf959ccc1ae81fac9423db8f1dd690b9de1/src/qrate_graph.rs).
The bridge supplies the private digest interface with the existing
`sha2` library. This source backport keeps the released
`qleisli-tooling = "=0.3.3"` library, std and matching native checker
together. The embedded module and the caller's release route are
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
the original qrate-relative file, half-open UTF-8 byte range, line and
column. `graph.failure` adds the referring qrate, module and dependency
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
