# Captured local qrate graphs

This is the v0.3.3 design and shared corpus for [qlirgo #177](https://github.com/MGYamada/qlirgo/issues/177).
It requires a future Qleisli linked API. Today the exact
`qleisli-tooling = "=0.3.2"` frontend checks one project. Schema 2 continues to
reject dependency tables. The integrated v0.3.4 work owns project dependency
syntax, lockfiles and public commands. Do not ship a resolver-only command.

## Proposed typed call

Qlirgo captures each local qrate once and calls
`check_graph(request: FrozenGraph, checker: NativeConfiguration) -> GraphReport`.
The names describe logical types. No wire protocol or filesystem lookup is
implied. Supply these values together.

| Field | Required content |
| --- | --- |
| Request | Unique run ID, root instance ID, immutable table of reachable instances, ordinary checking mode, edition and profile requirements, expected linked frontend, std and native identities. |
| Instance | Logical name/version, explicit edition, exact selected manifest labels and bytes, normalized effective configuration, captured source and input identities, immutable modules, declared direct aliases and their exact resolved target IDs. |
| Module | Canonical path, original qrate-relative diagnostic path, exact UTF-8 bytes and digest. The relative path locates diagnostics. The canonical module and defining instance determine declaration identity. |
| Native configuration | Exact selected checker image and protocol, native options and limits, verified pair/route identity, actual frontend build and bundled std descriptor including content ID. Keep local launch paths out of portable identity. |

Use a single rooted, closed, acyclic local graph for this increment. Reject
ambiguous aliases, duplicate modules or instances, substitutions, dangling,
unreachable and cyclic nodes, missing editions, unsupported profiles and
attempts to replace bundled std. Capture each shared instance once. Capture
direct declarations independently from the resolution and compare both,
including the referring instance. Hash the effective configuration, edition,
canonical modules and bodies, and sorted direct alias → target identities
bottom up. A changed transitive body or edge changes the affected instance
and every ancestor. Preserve raw manifest and path provenance separately
from semantic identity. Moving storage alone cannot create a new nominal
declaration. See [Qleisli #172](https://github.com/MGYamada/Qleisli/issues/172)
and [#174](https://github.com/MGYamada/Qleisli/issues/174).

Qlirgo owns selection, capture and validation of the returned binding.
Qleisli must independently validate the graph and reconstruct the checked
subject from the supplied bytes. It resolves names, checks visibility,
types, ownership, contracts and **all** bodies, including unused dependency
bodies. It performs ordinary native acceptance for every required judgment.
Do not concatenate namespaces, infer aliases from directories, reopen files,
run build hooks or turn a previous success into a fresh decision.

## Name resolution

The corpus uses `@alias::module::item` for an explicit external reference
and `module::item` for a local one. Qleisli owns the final spelling. The
external form must be distinct in imports, calls, type paths and public
re-exports. Lookup starts in the **referring** instance's direct edges.
Neither fully qualifying a path nor knowing a target ID grants access.
Missing aliases never fall back to local modules or transitive dependencies.

For `app → gates → algebra`, only `gates` can import from `algebra` until
`app` declares its own edge. A public re-export of `algebra::api::State`
by `gates::api` grants access to that item through the public path. It
preserves the original instance, module, declaration and nominal identity.
It grants no access to siblings. A private item cannot be re-exported.
An identically shaped local enum remains a different type.

## Report and qualification

Return the run ID, full request digest, independently reconstructed subject
and root, per-instance source and effective configuration identities, checked
module coverage, resolved declaration origins, observed frontend, std,
protocol and native checker identities, decision counts, assurance and
diagnostics. Bind each decision to its actual checked subject. Reject stale
or replayed runs, mismatches, missing coverage, unverified decisions and
unaccounted extra nodes. A graph error must reject the root. No partial
success can authorize a build. Identify the referring instance, canonical
module, original relative path, half-open UTF-8 byte range and diagnostic
class. For a dependency body error use that dependency's own file and span.
Report the reference chain separately.

The [shared corpus](../tests/fixtures/qrate-graph.json) supplies ten cases.
Run the development scripts from a checkout.

```sh
python3 scripts/qrate_graph_cases.py
python3 scripts/qrate_graph_cases.py --case transitive-qualified
python3 scripts/test_qrate_graph_cases.py
python3 scripts/test_qrate_graph_cases.py --local-controls target/debug/qlirgo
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

For a future integration run, translate the fixture markers to the adopted
syntax with a byte source map. Supply only the captured inputs to Qleisli.
Compare the bound report against the expected status and every listed
origin, or the diagnostic class, instance, module, file and a primary span
within the marked expression. Retain the actual report and mapping. Repeat
after relocation, mutation of the original files after capture and deliberate
checker, std, graph and response substitutions. Qualify the exact shipped
support library, std, native kernel and qlirgo artifact on each supported
host and route under [#81](https://github.com/MGYamada/qlirgo/issues/81).

The local controls need built tools and a matching kernel. They project five
cases onto distinct modules of one qrate to exercise real bodies, nominal
typing and ownership. They cannot establish graph acceptance. Upstream still
needs the typed multi-instance call, external names and re-export origins,
per-instance diagnostics and graph-bound native reports before that test can
run against an actual pair.
