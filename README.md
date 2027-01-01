![gosanja, Code Atlas: mapping the paths between definitions](docs/assets/banner.png)

# gosanja

gosanja builds a precise map of a codebase from compiler facts: what is defined where, what
contains what, what refers to what and what calls what. The map shows how modules and files
fit together. Comparing snapshots shows how those relationships differ between revisions.
It helps people who maintain code written mostly by coding agents understand those
relationships without reading every line.

- **Deterministic.** The same input gives the same bytes. No language model takes part.
- **Honest about uncertainty.** A reference is not reported as a call, a declaration is not
  reported as what runs, and what could not be established is listed as a gap.
- **Language-neutral core.** Languages are handled by separate adapter programs behind a
  documented contract.

Project maintainers decide what structure to require. They can declare allowed dependency
directions and limits on cycle growth in `gosanja.toml`. gosanja checks a release candidate's
snapshot against those rules so a release script can block candidates that violate them.

The name is the pen name of Kim Jeong-ho (古山子), who drew the Daedongyeojido, a map of Korea
made from surveyed facts.

## Status

Early. The engine reads a [SCIP](https://github.com/scip-code/scip) index, or runs an
installed adapter, and writes a snapshot; it compares two snapshots and writes what differs
between them. A Rust and a Go adapter give the base graph, syntactic facts and compiler-backed
call evidence: calls that a build of the project emitted and that a reference in the source on
the same line corroborates. Both report build targets, file membership and test evidence. A
TypeScript adapter gives the base graph, syntactic facts and the tsconfig
projects of TypeScript and JavaScript code. The snapshot is at version 0.11 for one adapter
scope and 0.12 for several, the diff at 0.12 and 0.13, and the adapter contract at 0.9.

The structure policy is experimental. Its JSON reports and exit codes follow the
[structure report specification](spec/structure.md). `gosanja structure check` applies
`gosanja.toml` to a snapshot and reports confirmed violations and judgments held for insufficient evidence.
A release script can use its exit status. For a stricter release check, `gosanja structure review`
also flags files outside the module assignment, new mutually reachable pairs in `no-cycle-regression` rules
and observed dependencies that a policy change permits. `gosanja structure explain` shows the applicable
rules and source evidence for a module or file. See the
[structure policy guide](docs/structure-policy.md).

## Install

These steps are for Linux and macOS; of the adapters, only the Rust one also runs on Windows.
You need Git, [rustup](https://rustup.rs) and a C linker. The first build installs the Rust
toolchain that the checkout names.

```sh
git clone https://github.com/iMUngHee/gosanja.git
cd gosanja
cargo install --locked --path crates/cli
```

Then install an adapter for each language you use, from the same checkout. These commands put
it in `~/.cargo/bin`, beside `gosanja`.

**Rust.** Your project has to build with stable Rust 1.90 or later. Run
`rustup component add rust-src` once in your project's folder, for the toolchain it uses.

```sh
cargo install --locked --path adapters/rust
```

**TypeScript and JavaScript.** Needs Node 22.23.4 or later in the 22 line, or Node 24 and later.
The link points into the checkout, so keep it.

```sh
npm --prefix adapters/typescript ci --ignore-scripts
(cd adapters/typescript && node indexer/pin.ts apply)
ln -s "$PWD/adapters/typescript/bin/gosanja-adapter-typescript" ~/.cargo/bin/
```

**Go.** Needs Go 1.26 or later.

```sh
(cd adapters/go && go build -o ~/.cargo/bin/ ./cmd/gosanja-adapter-go)
```

`gosanja adapter list` shows the adapters it finds, and `gosanja --help` every command. For a
language without an adapter, `gosanja index --scip <file>` reads a
[SCIP](https://github.com/scip-code/scip) index that another tool made.

## Map your project

```sh
cd <your project>
gosanja index --root . --out ../project.gj --bundle
```

The output has to be outside the project, and a file that exists is not replaced. The file holds
the map and the source files it was made from, so whoever gets it can read them;
`--without-sources` leaves them out.

- The Rust adapter compiles the project, which runs its build scripts and procedural macros, so
  map only a project you would build. See
  [what it does to your project](docs/adapters/rust.md#what-it-does-to-your-project).
- Install a TypeScript project's own dependencies first. Without them the map can miss links.
- For a project with several languages, name one adapter with `--adapter`, or map them together
  with [a `--scope` for each](docs/adapters.md#several-adapter-scopes). A run that chose its own
  adapter says how many projects of the others lie below the root, and where one is.

When it is done, the command says how much the map holds and what is not in it, such as files for
another platform. What could not be established is recorded as a gap, which the viewer counts and
lists as **Unindexed places**. A large project has thousands, and its map is still usable.

## See the map

The viewer is a web page that opens the file in your browser and does not upload it.
[Build it once](viewer/README.md#build-and-host-the-web-viewer), then start it, open the address
it prints and choose `project.gj`:

```sh
cd <gosanja checkout>/viewer/web
npx --no-install vite preview
```

## Follow a feature across files

Start with a file or the name of a function. Add the files that work together to
see which steps are internal and which go to another part of the program.

```sh
gosanja context ../project.gj src/store/save.go
gosanja context ../project.gj src/store/save.go src/store/validate.go
```

[Read the paths](docs/impact.md#following-a-feature) as leads. Check the decisions
in the source at each location. A reference alone cannot show which branch ran.

## Ask what a change can affect

```sh
gosanja impact ../project.gj src/store/save.go:120
```

This lists the lines that use the definition around that line, counts what depends on those, and
names the files whose tests reach it. It takes a name or a file as well. It also says where a use
can be that the map lacks. [docs/impact.md](docs/impact.md) says how to read the answer.

## See what a change did

Map the project before and after the change, then compare the two files:

```sh
gosanja index --root . --out ../before.gj --bundle
# change the code
gosanja index --root . --out ../after.gj --bundle
gosanja diff ../before.gj ../after.gj
```

This prints which files gained or lost a dependency on another file. Add `--out <dir>` to write
every difference instead. A row of the diff says that one snapshot holds a statement and the
other does not, never that the code changed, and a rename or move is only ever suggested.
[docs/diff.md](docs/diff.md) says how to read it.

To hold a project to its structure, let gosanja write down the one it has:

```sh
gosanja structure draft ../after.gj > gosanja.draft.toml
gosanja structure check ../after.gj --config gosanja.draft.toml
```

The check fails once a module depends on another one in a new direction. Remove a line of the file to
forbid a direction that exists, and keep the file as `gosanja.toml`. To see the modules, let gosanja
draw them as a Mermaid flowchart, which GitHub renders in a Markdown file:

```sh
gosanja structure diagram ../after.gj > modules.mmd
```

Files that all depend on each other in a circle are hard to change one at a time. To see which ones do,
and which single dependency to remove to split them:

```sh
gosanja structure cycles ../after.gj
```

Where there is none, a rule of `kind = "no-cycles"` in `gosanja.toml` keeps it so, without a list of
allowed directions.

The [structure policy guide](docs/structure-policy.md) has the rest.

## Documentation

| | |
| --- | --- |
| [spec/](spec/README.md) | The snapshot, the adapter contract and the diff, with JSON Schemas |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | How the engine is cut and why |
| [docs/impact.md](docs/impact.md) | Asking what can depend on a definition or a file |
| [docs/diff.md](docs/diff.md) | Comparing two snapshots: the command, what a row claims, candidates |
| [docs/structure-policy.md](docs/structure-policy.md) | Declaring a structure and checking a snapshot against it |
| [viewer/README.md](viewer/README.md) | The web viewer: building it, hosting it and reading the map |
| [tools/cycles/](tools/cycles/README.md) | Inspect viewer feature contracts and run their Rust cases |
| [docs/CONVENTIONS.md](docs/CONVENTIONS.md) | Rules for changing the code |
| [docs/research/](docs/research/README.md) | The papers, tools and measurements behind the design |
| [docs/adapters.md](docs/adapters.md) | How the engine finds and chooses installed adapters, and how to limit a run's memory and time |
| [docs/adapters/rust.md](docs/adapters/rust.md) | The Rust adapter: what it needs, builds, reports and cannot see |
| [docs/adapters/go.md](docs/adapters/go.md) | The Go adapter: what it does to a module, needs, reports and cannot see |
| [docs/adapters/typescript.md](docs/adapters/typescript.md) | The TypeScript adapter: what it does to a project, needs, reports and cannot see |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to contribute, including writing an adapter |

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
