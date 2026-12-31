# Conventions

Rules that the code does not show by itself. The reasons behind the larger ones are in
[ARCHITECTURE.md](ARCHITECTURE.md) and the records under [research/](research/README.md).

## Sources and area rules

Apply the public contracts in [spec](../spec/README.md) and the
[architecture decisions](ARCHITECTURE.md) first, then the conventions
here and the rules for the area. Follow an established project choice
when a language guide offers several approaches. Use neighbouring code
as an example and check it against these rules before copying it.

- [Rust engine, CLI, adapter and viewer](../.ai/rules/rust.md)
- [Go adapter](../.ai/rules/go.md)
- [TypeScript adapter](../.ai/rules/typescript.md)
- [Viewer web](../.ai/rules/viewer-web.md)
- [WASM boundary](../.ai/rules/wasm.md)

The area rules build on the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/dependability.html),
[Go review guidance](https://go.dev/wiki/CodeReviewComments),
[TypeScript narrowing](https://www.typescriptlang.org/docs/handbook/2/narrowing.html),
[React effects](https://react.dev/reference/react/useEffect),
[WCAG focus visibility](https://www.w3.org/WAI/WCAG22/Understanding/focus-visible.html)
and [wasm-bindgen exported types](https://wasm-bindgen.github.io/wasm-bindgen/reference/types/exported-rust-types.html).

## Repository-wide rules

- Edit scoped agent rules under `.ai/rules/`. Keep the Claude links and the Codex path index consistent with the source frontmatter. [check: guidance]
- State the reason itself in a tracked file. Do not cite a working plan, which a reader cannot open. The check knows the common wordings. [check: guidance]
- Keep the root Cargo declaration policy aligned with the observed root package rule and preserve the recorded viewer boundary. [check: cargo-declarations]
- Review observed package and module directions using the existing policy files. [unchecked: run scripts/self-check.sh and inspect its structure report]

## What the engine may claim

- **Facts come from compilers and indexers.** No language model takes part in the analysis,
  and nothing is inferred from names or text patterns.
- **A gap, never a guess.** When an input does not establish something, the engine leaves it
  out, and when it can tell that something is missing it writes a row to `gaps.jsonl`. A
  reference is not a call; a declaration is not what runs.
- **Every row says where it came from.** A row of a snapshot has `src`, and a call says how far
  its target was established (`resolution`). A row of a diff is a comparison of two snapshots,
  and the diff names its two inputs in its manifest; only a relation row of a call carries a
  `src`, the snapshot's, because the layer that recorded a call is part of what the call is.
- **Same input, same bytes.** Output is sorted and does not depend on the order in which an
  indexer happened to write things. The engine adds no timestamp and no path of the machine it
  runs on; every path field is relative to the analysed root. A value copied from an input, such
  as an attribute an adapter reported, is written as it was recorded, whatever it contains.

## Boundaries

- **The core knows no language.** Language knowledge lives in adapters, which are separate
  programs speaking the [adapter contract](../spec/adapter-contract.md). Code in `crates/core`
  that branches on a language name, or recovers meaning from source text, is a defect.
- **Indexer quirks are keyed by SCIP scheme** and kept in one small module. A trait is
  introduced when a second indexer needs different behaviour, not before.
- **The core does no I/O** except running an adapter (`adapter.rs`) and writing a snapshot or
  a diff (`write.rs`, `publish.rs`), and transporting stored snapshots and source sets (`bundle.rs`).
  Original project text reaches it through one rooted reader, so a test can see what
  was asked for. The command-line crate does the rest.
- **The engine and its adapters leave the analysed tree alone.** The engine creates, changes
  and deletes nothing under the root being indexed, and the output path may not overlap it.
  A diff's output may not overlap either of the snapshots it compares, and both are only read.
  An adapter and the tools it runs do the same of their own accord; what the project's own
  build code or configuration writes there is outside the rule, as the adapter contract
  states, and an adapter documents it.

### Core ownership

Give each production Rust file under `crates/core/src/` to exactly one module
of the [core policy](../crates/core/gosanja.toml). Its modules do not depend on
each other in a circle. When a change needs a direction that closes one, move
what both sides use into a module of its own.

### CLI ownership

Keep each production Rust file under `crates/cli/src/` in exactly one group in
the [CLI policy](../crates/cli/gosanja.toml). Self-check builds the inventory
from tracked and unignored source paths, independently of the policy scope.
The rule checks production references to directly defined items on the
existing root Rust snapshot and omits Rust module targets. Self-check reports
forbidden directions at their recorded sites. Files missing from the
snapshot, outside the policy scope or without an owner also fail the check.

### Rust adapter ownership

Keep production Rust files under `adapters/rust/src/` in exactly one group
in the [adapter policy](../adapters/rust/gosanja.toml). The check uses the root
Rust snapshot and builds its inventory from tracked and unignored source paths
independently of the policy scope. It verifies the guards on the known
out-of-line test modules before omitting their exact files, and uses syntax
attributes to classify inline tests. Give a new production file an owner
even when its name resembles a test file.
Self-check includes new out-of-line test files in the production inventory
until their guarded declarations and exact policy exclusions are registered.

The policy follows references to directly defined items, including items
reached through a re-export. The SCIP driver may dispatch parts and merge
their output. Part emission and merging use shared path and scope helpers
within their recorded directions.

### Viewer ownership

The [viewer architecture](ARCHITECTURE.md#snapshot-viewer) assigns ownership
for native packages, bindings, workers and browser rendering. Keep new
production paths covered by the [viewer Rust policy](../viewer/gosanja.toml)
or [viewer web policy](../viewer/web/gosanja.toml). The Rust policy names
viewer crate groups by their workspace-relative directories. The declaration
gate checks Cargo metadata against those same names, including declared
dependencies that source indexing does not observe.

Use the [viewer web placement rules](../.ai/rules/viewer-web.md) when adding
feature, shared UI, worker or data files. Keep browser dependency directions
and runtime import ownership aligned with the policy and
[WASM rules](../.ai/rules/wasm.md). Self-check uses the production source
inventory for the runtime inspection. Type-only imports of generated
declarations are checked as references. Runtime imports of generated model
and map modules, and value imports of worker entry modules, must follow
their runtime owners. A client can still start its worker through Vite’s
literal module worker construction.

Move tests only within their owning contracts and check the selected test
inventory before and after. For a source move verify the generated declarations
and binding smoke cases, and use the browser gate and affected layout and focus
comparisons to check the unchanged behavior.

## Specifications

`spec/` is normative. A change to a document, its JSON Schema, the goldens under `fixtures/` and
`CHANGELOG.md` go in one commit; the change classes and the version rules are in
[spec/README.md](../spec/README.md).

## Fixtures and tests

- Fixtures are small projects written for this repository. Never copy code, names or paths from
  a private project into a fixture, a test or a document.
- Each fixture has a checked-in `index.scip` and one source-level fact a test asserts.
  `fixtures/regenerate.sh` rebuilds the indexes, and the snapshots that hold the Rust
  adapter's output (`rust-flow`, `rust-calls`, both sides of `diff-basic`), in an environment
  it makes and with the toolchain `rust-toolchain.toml` names. It replaces such a snapshot only
  when its calls layer is present and holds the control relation `fixtures/README.md` names.
  It also rebuilds `go-flow/expected` with the Go adapter and `ts-flow/expected` with the
  TypeScript adapter, which it replaces only when the base, syntax and build layers are
  present, and for `go-flow` also the calls layer with its control relation.
  With `--out` it writes elsewhere and touches nothing under `fixtures/`. The tests need no
  indexer.
- `fixtures/diff-public` is the exception: a frozen pair of snapshots of a public crate, kept as
  the measurement read them, with its provenance and licence in `NOTICE.md` and the pairs listed
  before any matcher ran in `truth.tsv`. It has no index of its own and is never rebuilt; a
  change to it changes what the matcher's test measures. Its snapshots keep the schema they
  were written in when the schema moves on, and the reader refuses them, as it must refuse any
  other minor. The matcher's test therefore copies them and re-stamps only the copies'
  `schema` to the current version, which holds only while the matcher reads no field that the
  two schemas write differently, and the tests check that the originals are refused.
- Edge cases (encodings, colliding symbols, malformed input) are built in tests from `scip`
  types, not stored as binary files.
- Goldens under `fixtures/*/expected` are compared byte for byte. Tests that look for a
  particular fact find rows by name and file, not by key, so a change of key format shows up in
  the goldens and nowhere else.
- A test must be able to fail: assert the expected value, not only that two outputs agree.

## The gate

```sh
scripts/check.sh --fast     # guidance and root/viewer Rust format
scripts/check.sh            # full gate, also available as --full
```

Fast checks Node up front so a push uses the same Node prerequisite as full.
It uses the installed pinned Rust toolchain and does no installation, compilation
or indexing. The gate accepts Node 22.23.4 through 22.x or Node 24 and later.
Node 23 fails preflight. Full gate verification on Linux used Node 22.23.4 and
26.14.0. The published adapter's runtime requirements are in its package and
adapter documentation.

Full runs the format check, clippy with `-D warnings`, the tests, the doctests and `cargo deny`.
It then runs `viewer/check.sh` in the separate viewer workspace, including the native
and WASM dependency checks and a WASM fixture run in Node. The language and source layout
rules live in the [area rules above](#sources-and-area-rules). Install the pinned toolchain's
WASM standard library once with `rustup target add wasm32-unknown-unknown`, and fetch the
crates of both workspaces with `cargo fetch --locked` and
`cargo fetch --locked --manifest-path viewer/Cargo.toml`.
The browser binding requires `wasm-bindgen-cli` 0.2.132 on PATH, installed with
`cargo install --locked wasm-bindgen-cli --version 0.2.132`, a Node version
accepted by the gate, and npm. Prime the web lock with
`npm --prefix viewer/web ci --ignore-scripts --no-audit --no-fund`
on the target OS and CPU, with the target C library on Linux and optional
dependencies enabled. This caches the matching native Oxlint binding.
The gate generates the bindings, installs the lock offline, checks browser
types, runs pinned Oxlint with only `typescript/no-explicit-any` enabled in
`viewer/web/src`, checks licenses, and builds the static bundle in scratch.
Then, for `adapters/typescript`, with an environment of its own that reads npm's cache and no
other npm or Node setting of the caller's (it keeps a `PATH` of Node's, npm's and Cargo's
directories and the Cargo and rustup homes for the tests that build the engine), it checks that no `NODE_` variable reaches it,
installs the adapter lock offline with `npm ci --offline --ignore-scripts`, checks and applies the
pinned scip-typescript patches, and runs `prettier --check`, `tsc --noEmit` and the tests.
The gate also installs the separate `adapters/typescript/tools/eslint` lock offline
in scratch and checks the adapter's `src/` for explicit `any` annotations.
Prime this tool's cache once with
`npm --prefix adapters/typescript/tools/eslint ci --ignore-scripts --no-audit --no-fund`.

Then, for `adapters/go` and with `GOFLAGS=-mod=readonly GOPROXY=off GOTOOLCHAIN=local
GOWORK=off`, it checks that `go version` is Go 1.27.3, that `gofmt -l` prints nothing, and
runs `go vet`, `go test -count=1 -v` and `go mod verify`. It checks the embedded
scip-go pin and uses a C compiler to run the named bridge test under the
race detector with the adapter's build list. The only tests it may skip are the
case-alias cases, which need a case-insensitive volume, and the tool-tag case on an
architecture that has no architecture-level build tag.

### Hosted run

`.github/workflows/check.yml` runs the full gate on Linux for each push to `main`, on a new
machine. It lists the prerequisites itself, so change it together with the instructions above
and in `CONTRIBUTING.md`. It keeps the caches of npm and Go and the installed tools between runs.
It runs after the push and holds nothing back: a change has to pass the gate before it is merged.
The live checks and `scripts/self-check.sh` are not part of it.

### Local pre-push hook

Install once per clone with `.githooks/pre-push --install`. The launcher is
installed in the common Git hooks directory and applies to all linked worktrees.
Use a clean worktree whose HEAD is the commit you are pushing. A branch and a
release tag at that commit share one fast run. A deletion needs no run. To push
different commits, check out each commit cleanly and push its refs separately.
Integrate the baseline first if an older branch lacks the tracked hook.

The installer preserves other hooks and refuses to overwrite a different
pre-push hook or a custom `core.hooksPath`. For a custom hook, add an invocation
of the tracked `.githooks/pre-push` and pass Git's arguments and ref-update input
to it. If both hooks consume stdin, save the input once and feed it to each hook.

## The live checks

```sh
scripts/check-live.sh                        # all sections
scripts/check-live.sh ts-fixtures ts-live    # explicit sections
scripts/check-live.sh --changed main        # select by paths changed against main
```

The sections run in order. Every skipped section is printed with its reason.

- `rust-repeat` regenerates `rust-targets` twice and compares the results.
- `rust-fixtures` compares the regenerated Rust indexes and snapshots with the checked-in
  files. It uses the first `rust-targets` regeneration when `rust-repeat` also runs.
- `rust-live` runs the Rust adapter's ignored tests. It needs `inotifywait` and the Rust
  1.90.0 and 1.101.0 toolchains in addition to the pinned workspace toolchain.
- `go-fixtures` regenerates `go-basic` and `go-flow` and compares their snapshots with
  the checked-in files. It also compares base snapshots decoded from the two `go-flow` indexes.
- `go-live` runs the Go adapter's live tests and needs `inotifywait`.
- `ts-fixtures` regenerates `ts-basic` and `ts-flow` at the fixed fixture paths and compares
  both SCIP indexes and snapshots byte for byte.
- `ts-live` indexes a relocated read-only copy of `ts-flow` and compares the snapshot with
  the checked-in one. It needs `inotifywait` to observe writes in the copy and the caller's
  HOME. The gate also runs the pinned TypeScript indexer and checks the resulting snapshots.
- `viewer-browser` serves the built application and fixture snapshots over loopback and
  runs browser tests against the pinned Chromium. Install it with
  `npm --prefix viewer/web exec -- playwright install chromium` after priming the web lock.

Both Go sections need the Go version named in [fixtures/README.md](../fixtures/README.md).
Both TypeScript sections need a Node version accepted by the gate, npm, and the packages from the adapter's
npm lock in the local cache. They share a temporary installation and apply the pinned indexer
patches there. Prime the cache with `npm --prefix adapters/typescript ci` if needed.
The fixture sections and `ts-live` share one build of the engine and the adapters they use.

`--changed <base>` considers commits, staged and unstaged changes, and non-ignored untracked
files. Workspace crate, specification and Cargo toolchain changes select every section.
Changes to the TypeScript adapter or `ts-flow` select both TypeScript sections. Changes
to `ts-basic` select `ts-fixtures`. Changes to `rust-basic`, `go-basic`, `go-flow` or `ts-basic`
also select `viewer-browser`.
Changes to `fixtures/regenerate.sh` or `fixtures/README.md` select the fixture checks.
| Other changed paths | Live sections |
| --- | --- |
| `viewer/web/*`, `viewer/web-wasm/*`, `viewer/map-scene/*`, `viewer/map-wasm/*`, `viewer/model/*`, `viewer/Cargo.*`, `viewer/check.sh`, `viewer/deny.toml`, `docs/assets/icons/*` | `viewer-browser` |
| Other `viewer/*` | None. The repository gate runs `viewer/check.sh`. |
| Documentation under `docs/`, the root README, contributing guide and changelog, agent guidance, `scripts/check.sh`, and `scripts/self-check.sh` | None |
| Paths without a mapping | All |

## The engine's map of its own code

```sh
scripts/self-check.sh            # against the merge base of HEAD and main
scripts/self-check.sh <base>     # against any commit
```

A change to code is checked with the engine itself, beside the gate. Self-check builds
the engine and adapters from the working tree and indexes five candidate roots with the
base and syntax layers. The [structure policy](structure-policy.md#repository-checks)
lists the roots, declarations and coverage. The report covers the following checks.

- **Function.** Every snapshot validates with the requested layers. A comparison prints
  row counts, gaps by kind and a `gosanja diff`. A gap kind that grows without a reason is
  a defect of the change or a finding about the engine.
- **Layering.** `gosanja structure check` evaluates each candidate against its declaration.
  The root package section counts internal relations and unresolved targets in declared
  packages separately. The script also checks production source coverage, browser binding
  imports and Cargo dependencies crossing the two Rust workspaces. A forbidden direction, a
  cycle that a policy refuses, held judgment, unowned file, missing production source or
  undeclared scoped package fails the check.
- **Coupling.** The pairs of source modules whose references to each other grew, largest
  growth first. Rust groups top-level files and directories under a crate's `src/`, Go
  groups by directory, and TypeScript groups top-level files and directories under
  `src/` and `indexer/`. A new pair or a large increase between loosely related modules needs a
  reason. Move the references into the module that owns the concept when they belong there.
- **Dead code.** Definitions that nothing in the snapshot refers to and that this change added
  or left unreferenced, leaving out what is reachable from outside (`pub` items, exported Go
  names, TypeScript exports, `main`, trait implementations) and test code. The list is of
  candidates: a use the indexer does not record, inside a `macro_rules!` body or in an
  attribute string, leaves a used item listed. Each line is removed with the code or explained.

The root Cargo workspace always runs a before/after comparison. Go and TypeScript run
comparisons when their adapter directories changed, ignoring edits to the policy file alone.
Each side is indexed twice because an indexer can give different references on two runs of
the same tree. The report gives the number of differing rows so changes of that size can be
interpreted against the measured variation. A comparison reuses its candidate policy snapshot.
The TypeScript comparison also lists source reference cycles, including type-only imports,
and the largest source files and callable bodies.

Self-check needs `jq` and the toolchains used by the gate, including Go, Node and npm,
the WASM target and the pinned `wasm-bindgen`. Prime the locks as for the gate. The script
installs npm dependencies offline, derives the browser bindings from the working tree and
keeps temporary dependencies and snapshots outside the checkout. A missing candidate
prerequisite fails the check. An unavailable base adapter or offline base dependency can
prevent that comparison. The corresponding candidate policy still runs.

`scripts/check.sh` runs `scripts/analyser-pin.sh check`, which proves that the
rust-analyzer libraries under `adapters/rust/analyser` are the published crates plus the
patches checked in beside them and that Cargo builds exactly those. It needs `jq`, `patch`,
`tar` and `sha256sum` or `shasum`.

## Maintaining these rules

Record a missed check in the issue or review that exposed it. Include the affected
owner, a concrete counterexample and the nearest case that should pass. On
recurrence, convert the note into a check or an explicit review rule and close
the note with evidence. When a boundary changes, update its architecture text,
policy and tests together. A scoped exception names its owner, reason and
removal condition. Remove the rule or exception when its cause disappears.

## Commits

Conventional Commits: `feat(core): …`, `docs(spec): …`, `test(fixtures): …`. The subject is an
imperative phrase of about fifty characters; the body says why when the reason is not obvious.
