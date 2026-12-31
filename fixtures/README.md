# Fixtures

Small projects written for this repository. The compiler fixtures with a checked-in
`index.scip` have a known source-level fact that a test asserts. Edge cases such as other position encodings,
colliding symbols and corrupt input are built in the tests from `scip` types and are not
stored here. What each indexer writes for these fixtures is recorded in
[`docs/research/scip-indexer-differences.md`](../docs/research/scip-indexer-differences.md).

| Fixture | Known fact (zero-based, end exclusive, in the document's unit) | Checked-in index produced by |
| --- | --- | --- |
| `rust-basic` | `render` is defined at `src/views.rs` [2,7,13] with body [2,0,8,1]; the reference to `empty` at [4,8,13] lies in that body | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1 |
| `rust-flow` | a workspace of two path-linked crates; `flow` is defined at `app/src/main.rs` [16,9,13] and holds every construct of the syntax layer's outline; its hand-derived outline and the item facts of both crates are the literals of `adapters/rust/tests/syntax_cases.rs` | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1 |
| `rust-recall` | every identifier token in `src/lib.rs` that names a definition of the crate, other than that definition's own name, is a row of `expected-refs.tsv`: file, line, start byte column, then the file, line and column of the name token it names | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1 |
| `rust-calls` | a workspace of a library, three binaries (one never built) and a procedural macro, holding the constructs the calls layer has to publish or withhold; `NOTE.md` records, per call, the reference the index holds on its line, the definition the call may reach and the rows that follow | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1 |
| `rust-calls-variants` | three copies of the package `calls-variant`: `v0.1.0`, `v0.2.0` (only the version differs) and `no-default` (version 0.1.0, `default` enables no feature); each copy has its own `Cargo.lock` and `index.scip`, and its library's `direct` calls `leaf` | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1 |
| `rust-targets` | a Cargo workspace with ordinary and test targets, conditional items, and shared source files. Its library's `control_caller` calls `control_callee` | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1 |
| `go-basic` | `greet` is defined at `main.go` [2,5,10]; the reference to it at [7,5,10] lies in `main`'s body [6,0,8,1] | the Go adapter's embedded scip-go 0.2.10+gosanja.3 with Go 1.27.3 |
| `go-flow` | a module with ordinary, internal-test and external-test documents, generic and promoted calls, value and pointer interface implementations, build constraints and physical positions after `//line`, with its snapshot in `expected/`. `NOTE.md` gives the source and index controls | the Go adapter's embedded scip-go 0.2.10+gosanja.3 with Go 1.27.3; snapshot by this workspace's engine and Go adapter |
| `ts-basic` | `greet` is defined at `src/index.ts` [0,16,21]; the reference to it at [5,9,14] lies in `run`'s body [4,0,6,1] (UTF-16 columns) | `@sourcegraph/scip-typescript` 0.6.2+gosanja.23 with TypeScript 6.0.3, as the TypeScript adapter pins them, on Node 26 |
| `ts-flow` | two tsconfig projects, one referencing the other, with TypeScript, TSX, JavaScript, JSX and two Svelte components, one of which does not compile, holding every case of the TypeScript adapter's syntax layer, with its snapshot in `expected/`; `NOTE.md` derives the expected definitions, outlines, calls and memberships from the source by hand | the TypeScript adapter's base layer (the pinned scip-typescript 0.6.2+gosanja.23); snapshot by this workspace's engine and TypeScript adapter |
| `diff-basic` | two versions of one crate, `old/` and `new/`, each with its index and with its snapshot in `expected/`; one case of every kind of change a diff reports, the three candidate scores worked by hand in `NOTE.md`; the diff of the two snapshots is `expected/`, equal to `spec/examples/diff-basic` | the Rust adapter's analyser, `rust-analyzer 0.0.374+gosanja.1`, rustc 1.99.1; snapshots by this workspace's engine and Rust adapter |
| `diff-public` | a frozen pair of public snapshots, base64 v0.20.0 and v0.21.0, with `truth.tsv`, the pairs listed before any matcher ran; provenance and licence in `NOTICE.md`; no index, and not rebuilt; at snapshot schema 0.2, which the reader refuses, so the matcher's test reads copies re-stamped to the current schema | gosanja 0.2.0 from `rust-analyzer 0.3.3049-standalone` indexes, rustc 1.99.1 (see `NOTICE.md`) |

The raw SCIP `rust-basic` golden records base references only. The Rust adapter integration
tests also index that fixture with syntax and check that `pub use views::render` marks two
exact tokens and the `Joined` impls link to their self type and `Display`. The `rust-calls`
snapshot exercises grouped targets, external traits and aliases.

The `snapshot-bundle` fixture reuses the small `rust-basic` SCIP index and source.
Its graph records `render` in `src/views.rs`. The sourceful `expected/` directory
and canonical `example.gj` check that the graph and its exact originals travel
together. Generate the directory outside the fixture root with `gosanja index
--scip fixtures/snapshot-bundle/index.scip --root fixtures/snapshot-bundle
--out <scratch>/expected`, then pack it as `example.gj`.

The [multi-language fixture](multi-language/README.md) uses three adapter scopes
and checks the complete and partial snapshots and their coverage-aware diff.

The `comparison-bundle` fixture reuses the two `diff-basic` source
trees and SCIP indexes. In a scratch directory, copy each `src/` into
`old/` and `new/`, and copy `comparison-bundle/gosanja.toml` into
the scratch `new/` only. Run `gosanja index` once per scratch root,
passing its `fixtures/diff-basic/<side>/index.scip` and an output
outside that root. Pass the two outputs to `gosanja diff --bundle`.
Validate the resulting `example.gj` and retain its `comparison.json`
in `expected/`. The identical `src/main.rs` has one physical ZIP
member, and only the new graph carries a structure attachment.

## Regenerating the indexes

The tests read the checked-in indexes and need none of the indexers. The Rust indexes are
made by this workspace's Rust adapter with the analyser it is built with, and the TypeScript
indexes by the scip-typescript the TypeScript adapter pins, after `npm ci` and
`node indexer/pin.ts apply` in `adapters/typescript`. Go indexes are made by
the embedded indexer of this workspace's Go adapter. To regenerate the indexes and snapshots, run:

```sh
fixtures/regenerate.sh                          # every fixture
fixtures/regenerate.sh rust-basic               # one fixture
fixtures/regenerate.sh rust-flow rust-recall
fixtures/regenerate.sh --out /var/tmp/regen rust-calls   # write elsewhere, touch nothing here
fixtures/regenerate.sh --indexes-only diff-basic         # indexes, no snapshots
```

Indexers write the directory they ran in into the index metadata, so the script copies each
fixture to the fixed path `/tmp/gosanja-fixtures/<fixture>`, indexes it there and copies
back only what it made. Nothing is built inside the repository. That path is shared by every
checkout on the machine, so a run holds the lock `/tmp/gosanja-fixtures.lock` for its whole
length; a second run stops and names the process that holds it. A lock left by a run that
was killed has to be removed by hand.

The Rust fixtures are indexed in an environment the script makes, not in the caller's:
- of the caller's environment only `PATH` is kept, with the indexer's directory first;
- the toolchain is the one `rust-toolchain.toml` names;
- the home and the Cargo home are made for the run and hold no configuration.

A flag in the contributor's environment or Cargo home therefore cannot give an index of other
definitions than the snapshot beside it. Only a fixture's own Cargo configuration, such as
`rust-calls/.cargo/config.toml`, is in force. Cargo also reads the configuration of every
directory above the one it runs in, so the script stops when `/tmp/gosanja-fixtures`, `/tmp`
or `/` holds a `.cargo/config` or `.cargo/config.toml`.

Without `--out`, the script replaces the checked-in files. With `--out <dir>`, it writes each
file to the same relative path under `<dir>` and writes nothing under `fixtures/`. It indexes
at the same fixed path, so the bytes are those of a normal run. `scripts/check-live.sh` uses
this to compare a fresh run with the checked-in files.

The snapshots of `rust-flow`, `rust-calls` and both sides of `diff-basic` are the adapter's
output. The script builds this workspace's `gosanja` and `gosanja-adapter-rust` into a
temporary directory, or uses those in the directory named by `GOSANJA_BIN`. It then runs
`gosanja index --adapter <that adapter>` on each copy, in the same environment as the
indexer.

A staged snapshot of these fixtures or of `go-flow` replaces nothing unless both of these hold:
- every scope of its `manifest.json` has `layers.calls` equal to `present`;
- its `relations.jsonl` holds a `call` row with `src` `adapter:rust/calls`, or `adapter:go/calls`
  for `go-flow`, from the control caller to the control callee named below.

A failed or empty calls layer therefore cannot become a golden. A fixture's files are put
in place only once all of them are staged and checked, so a failed run leaves the fixture as
it was. The script does not touch the diff `expected/`, which is the specification's
example, nor `diff-public`.

### Control relations

The script reads this table. Each row names a snapshot, then the entity keys of its control
call's caller and callee. Each control is a direct call between two functions of one target,
each on lines of its own, chosen from the source and the fixture's index. The IR of rustc 1.99.1
at opt-level 0, or the code of Go 1.27.3 without optimization, holds each of the calls, and each
regenerated snapshot must hold its control relation.

| Snapshot | Caller | Callee | Where |
| --- | --- | --- | --- |
| `rust-flow/expected` | `cargo:flow-kit:lib/ping().` | `cargo:flow-kit:lib/pong().` | `kit/src/lib.rs` 53-55 |
| `rust-calls/expected` | `cargo:calls-lib:lib/direct().` | `cargo:calls-lib:lib/leaf().` | `calls-lib/src/lib.rs` 16-18 |
| `rust-targets/expected` | `cargo:rust-targets:lib/control_caller().` | `cargo:rust-targets:lib/control_callee().` | `src/lib.rs` 33-35 |
| `diff-basic/old/expected` | `cargo:diff-basic:lib/caller().` | `cargo:diff-basic:lib/hidden().` | `old/src/lib.rs` 31-33 |
| `diff-basic/new/expected` | `cargo:diff-basic:lib/caller().` | `cargo:diff-basic:lib/hidden().` | `new/src/lib.rs` 31-33 |
| `go-flow/expected` | `` gomod:example.com/goflow:`example.com/goflow`/Flow(). `` | `` gomod:example.com/goflow:`example.com/goflow`/signal(). `` | `flow.go` 68 |

### Control membership

Each listed snapshot has to report build present in every scope and list the control
file in the given target. Regeneration checks these facts before installing a snapshot.

| Snapshot | File | Target |
| --- | --- | --- |
| `rust-flow/expected` | `kit/src/lib.rs` | `cargo:flow-kit:lib:flow_kit` |
| `rust-calls/expected` | `calls-lib/src/lib.rs` | `cargo:calls-lib:lib:calls_lib` |
| `rust-targets/expected` | `src/lib.rs` | `cargo:rust-targets:lib:rust_targets` |
| `diff-basic/old/expected` | `src/lib.rs` | `cargo:diff-basic:lib:diff_basic` |
| `diff-basic/new/expected` | `src/lib.rs` | `cargo:diff-basic:lib:diff_basic` |
| `go-flow/expected` | `flow.go` | `gomod:example.com/goflow:example.com/goflow:package` |
| `ts-flow/expected` | `src/flow.ts` | `tsconfig:tsconfig.json` |

### Indexers that do not repeat themselves

Repeated runs of the Rust adapter's analyser and of scip-typescript gave identical bytes on
the small `rust-basic` and `ts-basic` fixtures, respectively. With rust-analyzer, seen with
0.3.3049, references can vary between runs when Cargo builds the same package in more than
one feature context.
See the [Rust adapter guide](../docs/adapters/rust.md#what-it-cannot-see).

In the embedded scip-go, the order of `Document.symbols` can change between runs, so regenerated
`go-basic/index.scip` and `go-flow/index.scip` can differ from the checked-in files without
any change in their facts. The indexes are kept as the indexers wrote them. For the Go
fixtures, compare decoded facts or the snapshot built from a fresh index.

To regenerate both Go fixtures, put Go 1.27.3 on PATH and have
`golang.org/x/mod` v0.43.0 in the Go module cache for `go-flow`. Both run offline
for `linux-amd64`, whatever the host, with cgo disabled.
`fixtures/regenerate.sh --out <dir> go-basic go-flow` stages the indexes and
snapshots outside the checkout. The `go-basic` snapshot is made from the raw
index. Its raw project symbols carry the adapter's fixed `v0.0.0` module
version. The `go-flow` snapshot is made through the adapter with all supported
layers. The live check compares both snapshots.

## The fake adapter

`fake-adapter/adapter.sh` is a shell script that speaks the adapter contract and serves the
checked-in index of `rust-basic`. Tests use it to exercise the engine's side of the contract
and the discovery of installed adapters without any real adapter. Options before the command
set what its manifest says (`--name`, `--version-json`, `--languages`, `--layers`,
`--encoding`, `--markers`, `--requires`), `--mode` selects one of its misbehaviours, and
`--record <file>` appends each command it is asked to run to a file. A test never lets
`GOSANJA_FAKE_MODE` from the developer's shell reach it.
