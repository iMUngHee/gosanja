# Architecture

gosanja turns a source tree into a snapshot: a set of facts about what is defined, what
contains what, what refers to what and what calls what, each with its source position and its
origin. The facts come from compilers and indexers. Nothing is guessed.

## Shape

```text
            adapter (external program, one per language ecosystem)
              │  index.scip      definitions, references          (base layer)
              │  syntax.jsonl    bodies, outline, attributes      (syntax layer, optional)
              │  calls.jsonl     compiler-backed call evidence    (calls layer, optional)
              │  build.jsonl     targets, file membership         (build layer, optional)
              ▼
  ┌────────────────────────────── core ──────────────────────────────┐
  │ decode ─► keys ─► entities, containment ─► ownership ─► relations │
  │                         ▲                                         │
  │               anchors join the side-cars                          │
  └──────────────────────────────┬───────────────────────────────────┘
                                 ▼
                    snapshot graph ──────────► validate
                                 │
                                 ▼  two of them, old and new
                 validate ─► pair ─► compare ─► candidates      (core: diff)
                                 │
                                 ▼
                         diff (five files)
```

Gosanja specifies and versions four interfaces.

- The [snapshot](../spec/snapshot.md) is what consumers read.
- The [adapter contract](../spec/adapter-contract.md) defines what a language adapter is
  asked for and writes: it produces only the layers the engine asks for, and the snapshot
  records a layer that was not asked for as `not-requested`.
- The [diff](../spec/diff.md) describes the differences between two snapshots.
- The [structure report](../spec/structure.md) specifies the JSON reports
  and exit codes of the structure commands.

## Why it is cut this way

**The core owns its model; SCIP is an input.** SCIP is a transmission format: it has no call
relation, its symbol strings embed a package version, and indexers differ in position units,
range forms and which optional fields they fill. The core reads SCIP for the base layer and
writes its own schema, with its own keys.
See [research/engine-architecture.md](research/engine-architecture.md) and
[research/scip-indexer-differences.md](research/scip-indexer-differences.md).

**Languages live outside the core.** Precise facts need each ecosystem's own tools: a Go
call graph needs `go/ssa`, TypeScript needs its compiler API. Those cannot be linked into one
Rust binary, so every adapter is a separate program behind a file contract, the Rust one
included. Adding a language means writing an adapter; the core is not rebuilt. Installed
adapters are executables named `gosanja-adapter-<name>` that the command line finds and
chooses by marker files in the project root; see [adapters.md](adapters.md).

**Side-cars join by position.** An adapter points at a definition by the position of its name,
not by a symbol string, so it does not have to reproduce an indexer's symbol grammar. An anchor
that matches nothing becomes a gap. Exact syntax token ranges can also join to base
references and declarations. The adapter identifies the written import or impl tokens,
and the core uses indexed occurrences and containment to establish the endpoints.

**Uncertainty is data.** A reference is recorded as a reference. A call exists only with
evidence, and carries how far its target was established, from `declared` to `direct`. What
could not be established is listed in `gaps.jsonl`. This is what lets a reader trust an absent
edge as little, and a present edge as much, as the inputs justify.
See [research/call-relations.md](research/call-relations.md).

**Identity is a key string.** Keys come from symbols without their package version, qualified
only when two symbols would otherwise clash. There are no numeric ids, so a row can be read,
compared and tested without a table of ids.
See [research/structural-diff-identity.md](research/structural-diff-identity.md).

**A diff compares records, not code.** It reads two snapshots and nothing else, so it works for
every adapter and lives in the core. Rows of the two sides are the same thing only where the
pairing rules justify exactly one partner; everything else is removed or added. A rename or a
move is never asserted: a removed and an added definition may be listed as candidates, with the
evidence they were ranked by. See [diff.md](diff.md) and
[research/snapshot-diff-prestudy.md](research/snapshot-diff-prestudy.md).

## Workspace

| Crate | Path | Responsibility |
| --- | --- | --- |
| `gosanja-schema` | `crates/schema` | Types of the three interfaces and the version compatibility rules. Shared with adapters written in Rust. |
| `gosanja-core` | `crates/core` | Decoding, keys, the graph, side-car joins, writing, validation, running adapters, comparing two snapshots. Knows no language. |
| `gosanja-structure-graph` | `crates/structure-graph` | Module placement, directed reference counts, strongly connected components, the directions that split one, and stable layout from loaded facts. Depends on the schema. |
| `gosanja` | `crates/cli` | The command line. Reads files, finds installed adapters (`discover`), calls the core, sets exit codes. |
| `gosanja-adapter-rust` | `adapters/rust` | The Rust adapter makes the base layer's index with rust-analyzer's libraries, pinned and patched under `adapters/rust/analyser`, and reads source with `syn` for the syntax layer. It depends on `gosanja-schema`, and its tests also use the core. |

Build the command line with `cargo build -p gosanja` and the Rust adapter with
`cargo build -p gosanja-adapter-rust`. Both builds use the root workspace's `Cargo.lock`.

The Rust adapter owns Cargo preparation, indexing and the optional layers.
Within SCIP emission, the scheduler dispatches parts, the part emitter
produces records, and the merge publishes them in order and resolves
function-local ownership across views. The [adapter module policy](../adapters/rust/gosanja.toml)
checks these directions on the root Rust snapshot alongside the root
package rule.

The TypeScript adapter, `gosanja-adapter-typescript`, is a Node package of its own in
`adapters/typescript`, written in TypeScript and run by Node without a build step. It runs the
scip-typescript its lock pins for the base layer and reads source with the same TypeScript's
parser for the syntax layer; its build layer is the tsconfig projects. It shares no code with
the workspace, and its tests check every file it writes against `spec/schema` and run the
engine as a process.

The Go adapter, `gosanja-adapter-go`, is a Go module of its own in `adapters/go`. It
links the pinned `scip-go` in `adapters/go/indexer` for the base layer and reads
source with `go/packages` and `go/types` for the syntax layer. Its contract types are
Go structs in `adapters/go/internal/contract`, and its tests check every file it writes against
`spec/schema` and run the engine, built from the workspace, as a process.

Core modules:

| Module | Responsibility |
| --- | --- |
| `scip_stream` | Reads an index one top-level field at a time, so large and concatenated indexes work. |
| `identity` | Base keys, qualifiers, collision groups, containers. |
| `graph` | Entities, containment, ownership of references, relations. |
| `anchor` | Matches adapter anchors against definitions. |
| `sidecar` | Reads the syntax and calls layers and joins them to the graph. |
| `outline` | Checks the shape of syntax facts and their outlines. |
| `names` | The names closed enumeration values are written with. The public function remains in `write`. |
| `token_sites` | Checks exact token ranges and joins impl headers and direct members. |
| `build` | Validates and joins the build layer and applies item and file test evidence. |
| `adapter` | Runs one given adapter program and classifies what it produced. The program that was described is the one that is run. |
| `write` | Serialises a snapshot or a diff deterministically, and reads snapshots from disk. |
| `source` | The one reader through which the text of the indexed tree reaches the core. The public types remain in `write`. |
| `publish` | Moves a finished snapshot or diff into place, and protects what was there and the inputs it was made from. |
| `validate` | Checks a snapshot on disk against the specification. |
| `schemas` | The normative JSON Schemas of `spec/schema`, compiled in once for the validator and the adapter runner. |
| `comparison` | Holds the in-memory result shared by the comparison engine and the writer. The public type remains `diff::Comparison`. |
| `changes` | Pairs the rows of two validated snapshots, and finds the entity, external and relation changes and the candidates. |
| `diff` | Reads and validates two snapshots and hands them to `changes`. |
| `changes::similarity` | The two pure measures of the candidates, in millionths: the edit-distance similarity of two sequences, and the ratio of the intersection of two multisets to their union. |

The command line depends on core and schema. Core's workspace dependency is schema.
The command line shares the schema-backed structure graph with the viewer. The structure
commands validate snapshots, interpret [experimental project policy](structure-policy.md),
and report observed violations and gaps under the [structure report specification](../spec/structure.md).
The graph receives resolved module IDs and recorded sites. The CLI owns TOML parsing
and evidence coverage judgments.

The CLI entry point dispatches commands and sets process exits. Adapter
discovery, indexing and snapshot commands own their calls into core. The
[impact command](impact.md) follows the relations of one snapshot from a
definition to what depends on it. It reads the stored sources only to name
places where the definition's word stands without a recorded use, and claims
no use from them. The structure command admits snapshots and evaluates rules.
Release review uses the ordinary check and its coverage, recovering sites from
the same projection when a new cycle needs an example. Its text renderer reads
the resulting report and shared evidence. The [CLI module
policy](../crates/cli/gosanja.toml) checks these directions on the root
Rust snapshot, alongside the root package policy.

## Snapshot viewer

The [viewer model](../viewer/README.md) is a consumer of the published snapshot. It
loads the manifest and tables from bytes, indexes their recorded relationships, and
exposes the same queries on native Rust and WebAssembly. Its Cargo workspace depends
on the shared schema and structure graph. The diff passes preloaded facts and chosen
grouping and test rules to the graph, then applies its own comparison and edge policy.
The graph runs with the same inputs on either target, without host imports. The repository
gate runs the viewer's own checks against the producer and schema in the same checkout.
The single-snapshot structure query projects a directory or group into its children,
reference edges, and paginated source evidence.

The viewer's native and WebAssembly packages own these boundaries.

| Package | Responsibility | Other viewer package it uses |
| --- | --- | --- |
| [Model](../viewer/model/) | Admits snapshot and diff input, indexes facts, verifies source and projects queries. File and outside-reference queries live behind the model query API. | None |
| [Model WASM](../viewer/web-wasm/) | Admits browser data and translates the model's queries into typed snapshot, Structure, source and comparison replies. Scope, map and site projections stay behind the exported session API. | Model |
| [Commit evidence](../viewer/commit-evidence/) | Produces verified comparison evidence from Git, including the mapping to recorded reference sites. | Model |
| [Map scene](../viewer/map-scene/) | Lays out and routes cards, computes view transforms and handles geometry selection. | None |
| [Map WASM](../viewer/map-wasm/) | Admits browser scene inputs and exposes the packed geometry and viewport operations. | Map scene |

Map scene runs without a browser or a snapshot model. Its standalone
[Iced proof](../viewer/map-scene/proof/iced/) consumes the scene
outside the viewer workspace. The model uses shared schema and graph types
from the engine workspace. Its native tests can use the core to check that
producer output remains readable.

The static browser app keeps snapshot intake and queries in a dedicated worker.
The snapshot and comparison workers call the same model APIs as native consumers
and release the active session on replacement or cancellation. Main-thread
transport owns request IDs, progress and cancellation. The Structure and
Compare map views load geometry bindings as needed. Browser rendering owns
CSS sizes, gestures and painting.

The browser shell opens the Snapshot and Compare features. Both features use
common UI, shared data and worker transport. Common UI and workers can use
shared data, and shared data can use generated types. Feature code belongs
with the feature that owns its state and interaction. Put reusable presentation
in common UI once both features use the same behavior. The
[web policy](../viewer/web/gosanja.toml) declares each group and the allowed
directions, including generated types. The runtime check also limits model
and geometry binding loads to their owners and keeps the worker's implementation
out of main-thread imports.

## Boundaries and extension paths

The CLI resolves an installed adapter and owns process exit translation. A selected
adapter is a trusted executable. The core treats its result as untrusted data. The
runner validates the contract and holds scratch output until the join finishes.
Rooted source reads assume the analysed tree stays stable for the run. The
publisher owns staging, the destination lock, rollback, and final publication.
New compiler facts belong in the relevant adapter, and a user-facing failure goes
through CLI error translation. See [adapter discovery](adapters.md) and the
[adapter contract](../spec/adapter-contract.md).

The viewer's model owns loaded facts. Its worker owns session handles and request
replacement. Browser code owns rendering, state and user actions. An exported
model operation changes the WASM exporter, worker message, caller and boundary
test together. Use [the area conventions](CONVENTIONS.md#sources-and-area-rules)
to find test and fixture placement.

The current policies live next to their owners in
[the engine](../gosanja.toml), [the core](../crates/core/gosanja.toml),
[CLI](../crates/cli/gosanja.toml),
[the Rust adapter](../adapters/rust/gosanja.toml),
[the viewer model](../viewer/gosanja.toml),
[viewer web](../viewer/web/gosanja.toml), [Go](../adapters/go/gosanja.toml)
and [the TypeScript adapter](../adapters/typescript/gosanja.toml).
The full gate checks Cargo declarations within each workspace and across
the viewer-to-engine boundary, including unused declarations. Self-check
measures source references and also checks browser runtime import ownership.
Where a target design splits a feature into more modules, put
the new placement and dependency rule in its owning policy and show a passing
path and a refused neighbour before changing the rule's status.

### Open enforcement decisions

A Rust adapter module policy can reuse the root Rust snapshot with an
adapter-specific source inventory. Keep the root package rule and retire
this entry when the adapter's policy and witnesses exist.

## What is deliberately not here

- No query interface in the engine and no storage engine. A snapshot is files.
- The eight graph files carry paths, sizes and digests. The [source set and structure attachment](../spec/snapshot-bundle.md) carry exact originals and the policy with its input-bound report. The snapshot bundle transports these optional members with the graph. A comparison bundle carries the ordered snapshot graphs, their attachments and the diff, sharing originals by content digest. The native reader recomputes the diff from the carried graphs.
- No incremental indexing. Every row is tied to a file, which keeps that possible later.
- No adapter for a language other than Rust, Go, TypeScript and JavaScript, and no calls layer
  for TypeScript (see [adapters/typescript.md](adapters/typescript.md)). The Rust adapter's calls
  layer covers direct calls between definitions of the project that the calling target's own
  build defines; destructor calls, dynamic dispatch and calls into another target's build are
  not recorded (see [adapters/rust.md](adapters/rust.md)). That of the Go adapter covers direct
  calls between functions of the module outside its tests (see
  [adapters/go.md](adapters/go.md#what-the-calls-layer-reports)).
- No assertion that something was renamed or moved, and no diff of gaps, of more than two
  snapshots or of snapshots with several scopes.
- No defence against a tree that changes while it is being indexed. A path is resolved, checked
  to lie inside the root and then opened by its resolved name; a link swapped in between those
  steps is not detected. Index a tree that is not being written to.
