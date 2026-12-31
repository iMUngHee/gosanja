# Contributing to gosanja

Start with [the architecture](docs/ARCHITECTURE.md) and
[the conventions](docs/CONVENTIONS.md). The conventions link to each area's
rules and the [specification index](spec/README.md) lists the public contracts
and their versions.

## Getting started

You need the Rust toolchain named in `rust-toolchain.toml` (rustup installs it on first use),
[`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny), Go 1.27.3 for the Go adapter
in `adapters/go`, a C compiler for the embedded Go indexer's race test, and a
[gate-supported Node release and npm](docs/CONVENTIONS.md#the-gate). The viewer gate
uses the pinned Rust toolchain's `wasm32-unknown-unknown` target and Node. The gate never
downloads a Go module or an npm package, and its first Cargo steps run offline: it keeps your
module cache and `GOPATH` and drops every other Go setting of yours, `GOPRIVATE` and
`GONOPROXY` included, and it reads npm's cache and no other npm or Node setting of yours. So
fill the caches once, the one step that needs the network. The Go adapter's tests also read
the module graph of `fixtures/go-flow`, which has versions of its own:

```sh
rustup target add wasm32-unknown-unknown
cargo fetch --locked
cargo fetch --locked --manifest-path viewer/Cargo.toml
(cd adapters/go && go mod download && go list -m -json all >/dev/null)
(cd fixtures/go-flow && go mod download && go list -m -json all >/dev/null)
npm --prefix adapters/typescript ci --ignore-scripts
scripts/check.sh
```

See [the full prerequisite and cache setup](docs/CONVENTIONS.md#the-gate) for the
pinned wasm-bindgen and the viewer and ESLint package caches. The full gate is
`scripts/check.sh`. Run `scripts/check.sh --fast` for a quick pass while editing
or install the [local pre-push hook](docs/CONVENTIONS.md#local-pre-push-hook). The tests need no indexer; they read the indexes
checked in under `fixtures/`. Run it as an unprivileged user: one Go test needs an output
directory it cannot write to, which the super-user can. The only tests it skips are the
case-alias cases, which need a case-insensitive volume, as macOS's default one is; on Linux
they skip with that reason.

## Kinds of contribution

**A fix or a feature in the engine.** Add a test that fails without your change. If the change
alters what a snapshot contains, the goldens under `fixtures/*/expected` change too; say in the
pull request why each difference is right.

**A change to an interface.** The snapshot and the adapter contract are specified under
[spec/](spec/README.md). Open an issue first and describe what a reader or an adapter author
would have to do differently. A change touches the document, the JSON Schema, the goldens and
`CHANGELOG.md` together. When a snapshot change affects the in-tree viewer reader or
its tests, update them in the same commit.

**A language adapter.** An adapter is a separate program; it does not have to live in this
repository or be written in Rust. [docs/adapters.md](docs/adapters.md) says how the engine
finds an installed adapter, and [spec/adapter-contract.md](spec/adapter-contract.md) is
everything it has to satisfy, and `spec/schema/` lets you test its output on your side.

**A fixture.** Write the project yourself and keep it small. Do not copy code from anywhere
else. Add its regeneration command to `fixtures/regenerate.sh` and its known fact to
`fixtures/README.md`.

**Research.** Records of what was measured or read live in `docs/research/`; follow the rules
at the top of [docs/research/README.md](docs/research/README.md).

## Licence

gosanja is licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you state otherwise, any contribution you
submit for inclusion is licensed the same way, without additional terms or conditions.
