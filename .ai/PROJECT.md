# gosanja

gosanja is a Rust engine that builds a deterministic map of a codebase from compiler facts: definitions, containment, references and calls, each with its source position and origin. No language model takes part in the analysis. Start at `docs/ARCHITECTURE.md` for how it is cut, `docs/CONVENTIONS.md` for the rules a change has to keep, and `docs/research/README.md` for the evidence behind the design.

## Goals

These say what to build toward, not what exists. When two goals conflict, the earlier one wins.

1. **What gosanja shows is established.** Every statement in the command line or on the map comes from a
   compiler, an indexer, Git or a file that the project keeps. What a file declares is shown as
   declared, not as proved by the code. The same input gives the same result.
2. **With the viewer open, people who have not read the code can talk about the program:** what it does
   today, and what adding, changing or removing something would affect. This is where a specification
   is reviewed.
3. **A codebase written by agents keeps the structure its owners declared.** This is the command
   line's work, where an implementation is reviewed.

## Principles

When options both work, choose by these and name the line that decided. When the owner overturns a
choice, change the line in the same work.

- **The program over its code, in the viewer.** Open on what someone can do with this particular
  system and where that stops, clear even with sizes, code names and file names hidden. Module maps,
  comparisons and cycles are the second view, for checking a claim or finding where to change the code.
- **One map that stays open over a view for each question.** People bring the topics, and things keep
  their places when the topic changes. When the scale changes, show what one unit stands for and how
  it fits into the whole. Scenarios, simulations and explanations prepared for a meeting open
  separately and name their source. The map itself never asks for a topic or proposes one.
  [unchecked: the author reads every label on the opening view for a question or a suggestion]
- **What the repository yields every time over a better picture made by hand.** Opening or refreshing
  the map needs no agent. Use what the project wrote down, such as specifications, `gosanja.toml` and
  database constraints, each only for what it states, and name the source. Where only structure is
  established, start from that and say what is not written down.

## Editing and verification

- Run `scripts/check.sh --fast` for guidance and formatting. The full gate is `scripts/check.sh` (also `--full`): format check, clippy with `-D warnings`, tests, doctests and `cargo deny`, then the viewer's, TypeScript adapter's and Go adapter's checks. Run it before calling a change done. For a change to code, also run `scripts/self-check.sh`, which maps the repository with gosanja itself before and after the change: read its report, fix what it shows (a layering edge, coupling between modules that should not know each other, a definition left with nothing referring to it, a gap kind that grew), and say in the handoff what remains and why; `docs/CONVENTIONS.md` describes each section. The tests read the indexes checked in under `fixtures/` and need no indexer on the host; those that run the Rust adapter's own analyser need the pinned toolchain's `rust-src` component, which `rust-toolchain.toml` names.
- `scripts/check-live.sh` runs all live checks with no arguments. Pass section names or `--changed <base>` to run a subset. The section names, their prerequisites and path selection are in `docs/CONVENTIONS.md`.
- For changes to the browser viewer or its model and bindings, run `scripts/check-live.sh viewer-browser` with the locked Chromium installed. `viewer/README.md` lists the browser build and test prerequisites.
- For an indexing change, add or use a small fixture with an expected fact and check the engine's output against it. A change in what a snapshot contains shows up in `fixtures/*/expected`; say why each difference is right. Try the engine with `cargo run -p gosanja -- index --scip fixtures/rust-basic/index.scip --root fixtures/rust-basic --out <dir outside the repository>` and `cargo run -p gosanja -- validate <dir> --root fixtures/rust-basic`.
- `spec/` is normative. A change to a document, its JSON Schema, the goldens and `CHANGELOG.md` go in one commit; the rules are in `spec/README.md`.
- The core (`crates/core`) knows no language and recovers nothing from source text. Language knowledge belongs in adapters, which are separate programs behind `spec/adapter-contract.md`. Finding installed adapters is the command line's job (`crates/cli/src/discover.rs`, described in `docs/adapters.md`); the core runs the one program it is given. Tests that run `gosanja` as a process build the child's environment themselves, so that nothing installed on the host can decide a result.
- The Go adapter (`adapters/go`) is a Go module of its own, outside the Cargo workspace. It builds with the scip-go source pinned under `adapters/go/indexer`. `scripts/check.sh` runs its Go version check, pin check, formatting, vet, tests and module verification offline. The embedded indexer's race test needs a C compiler. The end-to-end tests build `gosanja` with Cargo and use the installed adapter for compiler facts and an injected indexer for fabricated output. `scripts/check-live.sh` runs the Go tests behind the `live` build tag with Go and inotifywait. See `docs/adapters/go.md` for the adapter's behaviour and requirements.
- The TypeScript adapter (`adapters/typescript`) is a Node package of its own, written in TypeScript and run without a build step. It runs the scip-typescript and the TypeScript its `package-lock.json` pins, never a host's. `scripts/check.sh` installs the adapter lock offline and runs `prettier --check`, `tsc --noEmit` and `node --test` in an environment of its own. The tests run the real pinned indexer and use a stub in `test/support` only for fabricated indexes. The gate requires Node 22.23.4 through 22.x or Node 24 and later. It installs the separate `adapters/typescript/tools/eslint` lock offline in scratch and checks `src/` for explicit `any`. See `docs/CONVENTIONS.md` for cache setup and `docs/adapters/typescript.md` for adapter behavior.
- The Rust adapter (`adapters/rust`) depends on `gosanja-schema` and, outside its tests, never on the core. It analyses with rust-analyzer's libraries, pinned and patched under `adapters/rust/analyser` (`scripts/analyser-pin.sh` checks them; the README there says how to move the pin), and runs no `rust-analyzer` of the host. Gate tests that need a fabricated, malformed or failing index run a test-support build of the adapter (`adapters/rust/examples`) against a stub indexer in `fixtures/stub-tools`; the others run the adapter as installed; `scripts/check-live.sh` runs the ignored tests, which need rustup and inotifywait. `docs/adapters/rust.md` says what the adapter guarantees about the analysed tree and what it does not.
- The structure graph (`crates/structure-graph`) consumes loaded facts with caller-supplied rules and depends only on `gosanja-schema`. The viewer can use it on native Rust and WebAssembly, and the command line can use it for structure checks. The core's workspace dependency is the schema.
- The viewer model (`viewer/`) is a separate Cargo workspace. Its production code uses `gosanja-schema` and `gosanja-structure-graph`, with `gosanja-core` used only in native tests. The repository gate runs `viewer/check.sh`, which needs Node and the pinned toolchain's `wasm32-unknown-unknown` target.
- Never copy code, names or paths from a private project into a fixture, a test or a document.
- For changes under `docs/research/`, follow `.ai/rules/research.md`.
- Edit shared agent guidance in `.ai/PROJECT.md`. The root `AGENTS.md` points to it and `CLAUDE.md` imports the root file. Check the wiring with `cmp .ai/PROJECT.md AGENTS.md` and `cmp .ai/rules/research.md .claude/rules/research.md`.

## Scoped rules

In Codex, read the matching `.ai/rules/<rule>.md` source before changing a path below.
Claude Code uses the same sources through path-scoped files in `.claude/rules/`.
Read every applicable rule when a change spans areas.

| Rule | Paths |
| --- | --- |
| rust | `crates/**` `adapters/rust/**` `viewer/**/*.rs` `viewer/**/Cargo.toml` |
| go | `adapters/go/**` |
| typescript | `adapters/typescript/**` |
| viewer-web | `viewer/web/**` |
| wasm | `viewer/web-wasm/**` `viewer/map-wasm/**` `viewer/web/**` |

Edit the rule sources in `.ai/rules/` and run `scripts/check.sh --fast` to check the links and scopes.

## Versioning

Seven versions move independently. The workspace release is the SemVer package version in the root `Cargo.toml`. The snapshot schema, source-set schema, bundle schema, adapter contract, diff schema, and structure report schema have separate `major.minor` versions and change classes in `spec/README.md`. Record each interface change in `CHANGELOG.md` and explain what readers or adapter authors need to change.

Measure release compatibility against the previous release's documented CLI, public Rust API, and supported file formats and adapter contract. Apply the largest bump required by the changes in the release.

- **Patch** for compatible fixes, including indexing corrections that preserve the documented interfaces.
- **Minor** for compatible new functionality. In the `0.x` series, use a minor bump for incompatible changes as well.
- **Major** for incompatible changes starting with the `1.x` series.

Record each incompatible change and the migration steps in `CHANGELOG.md`. The workspace release follows SemVer 2.0.0. https://semver.org/

- For every workspace release, including patch releases, add a `diff (old -> new, tool-version: new)` entry following the procedure in `docs/self-index-history.md`. Record the Rust workspace, the Go adapter module, and the TypeScript adapter package. Use the new release's engine and adapters with the same toolchains and layers for both sources. Validate the snapshots and record each structural diff before tagging. Record a validated baseline when an adapter first appears.
- Tag the final release commit on `main` with an annotated `vX.Y.Z` tag matching the workspace package version. Push the tag with the release and verify it resolves to that commit on the remote.
