# Ecosystem policy

The design policy was adopted in 0.1.2. Schema 2 now supports the
[offline local dependency graph](qrate-graph-contract.md). Workspace
selection, registries and network acquisition remain outside that scope.

## Curated standard library first

The [qrate boundary policy](../QRATEBOUNDARY.md) applies equally to internal and
external qrates. qlilint, qlifmt, and qlidoc are three ordinary independent qrates
whose versions align with qlirgo for distribution convenience. This alignment
grants no privilege. Each qrate's Rust environment must be separable with it;
the [extraction plan](qrate-extraction-plan.md) describes the pending work.

Qlirgo borrows Cargo's familiar command structure. This does not commit Qleisli to Cargo's package governance, automatic version resolution, feature unification, or registry model.

The ecosystem's center is the curated Qleisli standard library, std: the sole privileged qrate, bundled with Qleisli itself and sharing its version. Its governance, reserved namespace, and semantic integration belong to Qleisli. Internal std modules may share one reviewed history and release snapshot without becoming separately published qrates. Other qrates retain their own environment boundaries even when they share a repository or release schedule.

Qlirgo consumes and records the selected Qleisli distribution and its stdlib identity. In 0.1.9 these are fixed by the linked Qleisli 0.2.1 library and bound to the host executable digest. Future selection must bind the checker, stdlib snapshot, profile, and any required proof environment without coupling their releases to qlirgo's release cycle. The [toolchain design](toolchains.md) states the protocol prerequisites.

External qrates may become useful, but a public registry and automatic semver dependency resolution are deferred until semantic interfaces, compatibility, provenance, and evidence scope have explicit contracts. Cargo-style version strings in schema 2 remain package metadata; they are not a dependency compatibility judgment.

## No arbitrary qrate build code

Qlirgo will not introduce qrate-controlled shell hooks, `build.rs` equivalents, native procedural macros, or executable dependency-install scripts. Managing a qrate must not execute arbitrary host code supplied by its sources or dependencies. Host-language compilation and Rust development tests remain explicit developer operations outside qlirgo and outside Qleisli semantic guarantees. This policy does not prohibit Cargo's own implementation-build machinery outside qlirgo operations.

Invoking an explicitly selected checker or standard tool is part of qlirgo's tool protocol. It must retain declared tool selection, exact input binding, result validation, and explicit failure without fallback. This is a distinct trust boundary from executing package-supplied hooks. Future QLT execution must follow a specified Qleisli test protocol; it cannot become a shell command runner. Any future declarative source expansion must remain inside specified Qleisli syntax and ordinary checking.

Qlirgo will not copy Cargo-style global feature unification. Different language, backend, capability, or stdlib choices must have explicit configuration identities and compatibility rules. A dependency cannot silently broaden another qrate's capabilities or change its acceptance profile by enabling a global boolean. Profile conflicts must be diagnosed until a defined composition rule exists.

## Provenance before dependency convenience

Future external dependency references must identify a trusted source and authenticated publisher namespace as well as the semantic package and fixed content identity. Official stdlib namespaces must be reserved and controlled by Qleisli's stdlib maintainers. Bare guessed names, resemblance to crates.io names, and first registration must not establish trust or ownership.

Namespace authentication establishes publisher identity, not that the publisher is trusted or its program correct. The qrate or its configured trust policy must explicitly admit the source/publisher. Content hashes bind bytes, not authenticity or mathematical validity. Failure to resolve or validate the admitted source must fail explicitly; it must not redirect to another registry or similarly named package. Diagnostic suggestions must not invent a registry dependency or silently add one.

The [external qrate version specification](specification.md#external-qrate-version-identity)
defines the binding required for Git-backed and qlirgo-managed releases. For
new repositories, select Git's SHA-256 object format with
`git init --object-format=sha256`. Git currently refuses direct fetches and
pushes between SHA-1 and SHA-256 repositories. Git detects known practical
attacks on SHA-1, and SHA-1 remains discouraged.

[Qleisli/example](https://github.com/Qleisli/example) demonstrates Git-backed
qrate versioning. Its `v0.1.0` tag resolves to SHA-256 commit
`8b176bc06de450383d666fc109b6ae024643430d4edc694d22bbd562eb5a96ad`. That commit
binds the `example` qrate and tracked files outside its declared inputs,
including `.github/workflows/ci.yml`.
The [CI regression](../scripts/verify_example_version.py) checks the pinned
release and reports whether its tag is unsigned or verified. A signed tag
requires successful verification with the available signer configuration.

For distributed dependencies, a separately specified lockfile should record exact resolved source/publisher identities, package content identities, dependency edges, and the selected checker/stdlib/profile binding. Normal checking and building should consume those pinned resolutions; changes to resolution should be an explicit operation. A lockfile provides reproducibility and provenance, never proof. Automatic semver solving is not a prerequisite for that first dependency model.

Local workspace convenience may be added independently of a registry once multi-qrate semantics are defined. A workspace must preserve each qrate's declared inputs, configuration, and check result; success for one member cannot certify the others. The local graph uses one root lock and checks all reachable bodies. Local paths carry no claim of publisher authentication.

## Honest command contracts

The familiar `check`, `build`, `test`, and `doc` names keep explicit Qleisli meanings. Build records and lint results remain metadata. QLT is explicitly unavailable until implemented; documentation and formatting remain syntax-only. No Cargo tests, Rustdoc, or host-language executable substitute for an unavailable Qleisli operation.

Current unsupported dependency commands and tables must report their limits and point to supported local operations. Adding a registry or workspace later requires a separately reviewed specification and any necessary schema versions; the name qlirgo does not itself authorize those features.

## Tooling implementation order

The adopted [tooling plan](adoption-plan.md) starts with qlirgo-owned diagnostic explanations, then a pinned positive/negative compatibility corpus, explicit documentation-example checks, and scoped review records. These can use the current supported checker. Toolchain selection, structured repairs, and QLT execution follow their upstream protocol prerequisites; Qleisli's language-development work is tracked in [issue 97](https://github.com/MGYamada/Qleisli/issues/97) for 0.5.0. The plan changes no current command or schema contract.
