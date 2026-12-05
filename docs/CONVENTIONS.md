# Conventions

Rules that the code does not show by itself. The reasons behind the larger ones are in
[ARCHITECTURE.md](ARCHITECTURE.md) and the records under [research/](research/README.md).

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
  a diff (`write.rs`, `publish.rs`). Source text reaches it through one reader, so a test can see what
  was asked for. The command-line crate does the rest.
- **The engine and its adapters leave the analysed tree alone.** The engine creates, changes
  and deletes nothing under the root being indexed, and the output path may not overlap it.
  A diff's output may not overlap either of the snapshots it compares, and both are only read.
  An adapter and the tools it runs do the same of their own accord; what the project's own
  build code or configuration writes there is outside the rule, as the adapter contract
  states, and an adapter documents it.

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
  present.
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

## Rust

- Edition 2024; the toolchain is pinned in `rust-toolchain.toml`.
- Lints come from `[workspace.lints]` and warnings are errors in the gate. An exception is an
  item-level `#[expect(lint, reason = "...")]`, never `#[allow]`.
- `unsafe` is not used.
- An error that a caller can act on is a typed error; a broken invariant panics with a message
  that says what was expected.
- Before using a dependency's API, read the locked version (`cargo tree -i <crate>`), not
  memory. A new dependency's licence must be in `deny.toml`; adding a licence there needs a
  reason in a comment.

## Go

The Go adapter in `adapters/go` is a Go module of its own.

- `gofmt` formats it, and `go vet` passes.
- The adapter links the pinned scip-go source in `adapters/go/indexer`. Its tests
  build the environment of each subprocess they start. Compiler facts come from the
  installed adapter. Tests that need fabricated indexes inject a writer, with
  `fixtures/stub-tools/scip-go` serving files for subprocess tests. A test fails
  when it needs the engine and the engine does not build.
- Before using a dependency's API, read the version `go.mod` requires (`go list -m <module>`),
  not memory. A new module in the build list needs its licence recorded in
  `docs/research/go-adapter-measurements.md`; there is no Go counterpart of `cargo deny`.

## TypeScript

The TypeScript adapter in `adapters/typescript` is a Node package of its own, written in
TypeScript and run by Node's type stripping.

- `prettier --check` formats it, and `tsc --noEmit` type-checks it with the settings in its
  `tsconfig.json`, which refuse syntax Node cannot strip.
- Its tests that run the adapter or the engine build the environment of every process they
  start. They run the pinned scip-typescript itself, and a stub indexer only for an index
  that has to be fabricated, malformed or missing.
- Every dependency is an exact version in `package.json`, locked in `package-lock.json`, and
  no install script runs. Before using a dependency's API, read the installed version's
  declarations, not memory. A new package in the lock needs its licence recorded in
  `docs/research/typescript-adapter-measurements.md`.

## The gate

```sh
scripts/check.sh
```

It runs the format check, clippy with `-D warnings`, the tests, the doctests and `cargo deny`.
It then runs `viewer/check.sh` in the separate viewer workspace, including the native
and WASM dependency checks and a WASM fixture run in Node. Install the pinned toolchain's
WASM standard library once with `rustup target add wasm32-unknown-unknown`.
The browser binding requires `wasm-bindgen-cli` 0.2.130 on PATH, installed with
`cargo install --locked wasm-bindgen-cli --version 0.2.130`, and Node 22.23.4 or
later with npm. Prime the web lock with
`npm --prefix viewer/web ci --ignore-scripts --no-audit --no-fund`
on the target OS and CPU, with the target C library on Linux and optional
dependencies enabled. This caches the matching native Oxlint binding.
The gate generates the bindings, installs the lock offline, checks browser
types, runs pinned Oxlint with only `typescript/no-explicit-any` enabled in
`viewer/web/src`, checks licenses, and builds the static bundle in scratch.
Then, for `adapters/typescript`, with an environment of its own that reads npm's cache and no
other npm or Node setting of the caller's (it keeps a `PATH` of Node's, npm's and Cargo's
directories and the Cargo and rustup homes, for the tests that build the engine), it checks that Node is 22.23.4 or later and that no `NODE_` variable reaches it,
installs the adapter lock offline with `npm ci --offline --ignore-scripts`, checks and applies the
pinned scip-typescript patches, and runs `prettier --check`, `tsc --noEmit` and the tests.
On Node 22.23.4 through the end of the Node 22 series and on Node 24 or later,
the gate also installs the separate `adapters/typescript/tools/eslint` lock offline
in scratch and checks the adapter's `src/` for explicit `any` annotations.
Prime this tool's cache once with
`npm --prefix adapters/typescript/tools/eslint ci --ignore-scripts --no-audit --no-fund`.
On Node 23 the gate prints a skip for ESLint and runs the other adapter checks.

Then, for `adapters/go` and with `GOFLAGS=-mod=readonly GOPROXY=off GOTOOLCHAIN=local
GOWORK=off`, it checks that `go version` is Go 1.27.3, that `gofmt -l` prints nothing, and
runs `go vet`, `go test -count=1 -v` and `go mod verify`. It checks the embedded
scip-go pin and uses a C compiler to run the named bridge test under the
race detector with the adapter's build list. The only tests it may skip are the
case-alias cases, which need a case-insensitive volume, and the tool-tag case on an
architecture that has no architecture-level build tag.
There is no hosted CI yet, so this script is what a change has to pass.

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
  1.90.0 and 1.100.0 toolchains in addition to the pinned workspace toolchain.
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
Both TypeScript sections need Node 22.23.4 or later, npm, and the packages from the adapter's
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
  imports and Cargo dependencies crossing the two Rust workspaces. A forbidden direction,
  held judgment, unowned file, missing production source or undeclared scoped package fails
  the check.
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

`scripts/check.sh` first runs `scripts/analyser-pin.sh check`, which proves that the
rust-analyzer libraries under `adapters/rust/analyser` are the published crates plus the
patches checked in beside them and that Cargo builds exactly those. It needs `jq`, `patch`,
`tar` and `sha256sum` or `shasum`.

## Commits

Conventional Commits: `feat(core): …`, `docs(spec): …`, `test(fixtures): …`. The subject is an
imperative phrase of about fifty characters; the body says why when the reason is not obvious.
