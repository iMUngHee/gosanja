# gosanja

gosanja is a Rust engine that builds a deterministic map of a codebase from compiler facts: definitions, containment, references and calls, each with its source position and origin. No language model takes part in the analysis. Start at `docs/ARCHITECTURE.md` for how it is cut, `docs/CONVENTIONS.md` for the rules a change has to keep, and `docs/research/README.md` for the evidence behind the design.

## Editing and verification

- The gate is `scripts/check.sh`: format check, clippy with `-D warnings`, tests, doctests and `cargo deny`, then the TypeScript adapter's and the Go adapter's checks. Run it before calling a change done. For a change to code, also run `scripts/self-check.sh`, which maps the repository with gosanja itself before and after the change: read its report, fix what it shows (a layering edge, coupling between modules that should not know each other, a definition left with nothing referring to it, a gap kind that grew), and say in the handoff what remains and why; `docs/CONVENTIONS.md` describes each section. The tests read the indexes checked in under `fixtures/` and need no indexer on the host; those that run the Rust adapter's own analyser need the pinned toolchain's `rust-src` component, which `rust-toolchain.toml` names.
- `scripts/check-live.sh` runs all live checks with no arguments. Pass section names or `--changed <base>` to run a subset. The section names, their prerequisites and path selection are in `docs/CONVENTIONS.md`.
- For an indexing change, add or use a small fixture with an expected fact and check the engine's output against it. A change in what a snapshot contains shows up in `fixtures/*/expected`; say why each difference is right. Try the engine with `cargo run -p gosanja -- index --scip fixtures/rust-basic/index.scip --root fixtures/rust-basic --out <dir outside the repository>` and `cargo run -p gosanja -- validate <dir> --root fixtures/rust-basic`.
- `spec/` is normative. A change to a document, its JSON Schema, the goldens and `CHANGELOG.md` go in one commit; the rules are in `spec/README.md`.
- The core (`crates/core`) knows no language and recovers nothing from source text. Language knowledge belongs in adapters, which are separate programs behind `spec/adapter-contract.md`. Finding installed adapters is the command line's job (`crates/cli/src/discover.rs`, described in `docs/adapters.md`); the core runs the one program it is given. Tests that run `gosanja` as a process build the child's environment themselves, so that nothing installed on the host can decide a result.
- The Go adapter (`adapters/go`) is a Go module of its own, outside the Cargo workspace. `scripts/check.sh` runs its version check, `gofmt -l`, `go vet`, `go test` and `go mod verify` offline; its tests run against the stub `scip-go` in `fixtures/stub-tools`, and the end-to-end ones build `gosanja` with cargo; `scripts/check-live.sh` runs the tests behind the `live` build tag, which need the real `scip-go`. `docs/adapters/go.md` says what the adapter does to the analysed module and what it does not.
- The TypeScript adapter (`adapters/typescript`) is a Node package of its own, written in TypeScript and run without a build step. It runs the scip-typescript and the TypeScript its `package-lock.json` pins, never a host's. `scripts/check.sh` installs the lock offline (`npm ci --offline`; fill npm's cache once with `npm --prefix adapters/typescript ci`) and runs `prettier --check`, `tsc --noEmit` and `node --test` in an environment of its own; the tests run the real pinned indexer, and a stub in `test/support` only for fabricated indexes. `docs/adapters/typescript.md` says what the adapter does to the analysed project and what it does not.
- The Rust adapter (`adapters/rust`) depends on `gosanja-schema` and, outside its tests, never on the core. It analyses with rust-analyzer's libraries, pinned and patched under `adapters/rust/analyser` (`scripts/analyser-pin.sh` checks them; the README there says how to move the pin), and runs no `rust-analyzer` of the host. Gate tests that need a fabricated, malformed or failing index run a test-support build of the adapter (`adapters/rust/examples`) against a stub indexer in `fixtures/stub-tools`; the others run the adapter as installed; `scripts/check-live.sh` runs the ignored tests, which need rustup and inotifywait. `docs/adapters/rust.md` says what the adapter guarantees about the analysed tree and what it does not.
- Never copy code, names or paths from a private project into a fixture, a test or a document.
- For changes under `docs/research/`, follow `.ai/rules/research.md`.
- Edit shared agent guidance in `.ai/PROJECT.md`. The root `AGENTS.md` points to it and `CLAUDE.md` imports the root file. Check the wiring with `cmp .ai/PROJECT.md AGENTS.md` and `cmp .ai/rules/research.md .claude/rules/research.md`.

## Versioning

Four versions move independently. The workspace release is the SemVer package version in the root `Cargo.toml`. The snapshot schema, adapter contract, and diff schema have separate `major.minor` versions and change classes in `spec/README.md`. Record each interface change in `CHANGELOG.md` and explain what readers or adapter authors need to change.

Measure release compatibility against the previous release's documented CLI, public Rust API, and supported file formats and adapter contract. Apply the largest bump required by the changes in the release.

- **Patch** for compatible fixes, including indexing corrections that preserve the documented interfaces.
- **Minor** for compatible new functionality. In the `0.x` series, use a minor bump for incompatible changes as well.
- **Major** for incompatible changes starting with the `1.x` series.

Record each incompatible change and the migration steps in `CHANGELOG.md`. The workspace release follows SemVer 2.0.0. https://semver.org/

- For every workspace release, including patch releases, add a `diff (old -> new, tool-version: new)` entry to `docs/self-index-history.md`. Build Gosanja and its Rust adapter from the new release, use them to index both releases with the same toolchain and layers, validate both snapshots, and record the structural diff before tagging.
- Tag the final release commit on `main` with an annotated `vX.Y.Z` tag matching the workspace package version. Push the tag with the release and verify it resolves to that commit on the remote.
