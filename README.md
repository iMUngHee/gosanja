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
between them. A Rust adapter gives the base graph, syntactic facts and compiler-backed call
evidence: calls that a build of the project emitted and that a reference in the source on the
same line corroborates. Both the Rust and Go adapters report build targets, file membership
and test evidence. A TypeScript adapter gives the base graph, syntactic facts and the tsconfig
projects of TypeScript and JavaScript code. The snapshot is at version 0.9, the
adapter contract at 0.8 and the diff at 0.10.

The structure policy is experimental. Its JSON reports and exit codes follow the
[structure report specification](spec/structure.md). `gosanja structure check` applies
`gosanja.toml` to a snapshot and reports confirmed violations and judgments held for insufficient evidence.
A release script can use its exit status. For a stricter release check, `gosanja structure review`
also flags files outside the module assignment, new mutually reachable pairs in cycle rules
and observed dependencies that a policy change permits. `gosanja structure explain` shows the applicable
rules and source evidence for a module or file. See the
[structure policy guide](docs/structure-policy.md).

## Try it

Run `gosanja --help` (or `gosanja index --help` for the same usage guide)
and `gosanja --version` to check the installed release.

```sh
cargo run -p gosanja -- index --scip fixtures/rust-basic/index.scip \
    --root fixtures/rust-basic --out /tmp/gosanja-demo
cargo run -p gosanja -- validate /tmp/gosanja-demo --root fixtures/rust-basic
```

The output directory holds eight files, described in [spec/snapshot.md](spec/snapshot.md). To
index your own project, produce a SCIP index for it first, for example with
`rust-analyzer scip .`, and pass it the same way. The output path must be outside the project.

With the Rust adapter installed (see [docs/adapters/rust.md](docs/adapters/rust.md)), the
engine runs it on a Cargo workspace itself. To leave out the calls layer and the build it
needs:

```sh
gosanja index --root <workspace> --out <dir> --layers base,syntax
```

The snapshot then records the calls layer as not requested; [docs/adapters.md](docs/adapters.md)
says what the option does and does not change.

To compare two snapshots of one project:

```sh
cargo run -p gosanja -- diff fixtures/diff-basic/old/expected fixtures/diff-basic/new/expected
```

This prints which files gained or lost a dependency on another file. Add `--out <dir>` to write
every difference instead.

A row of the diff says that one snapshot holds a statement and the other does not, never that
the code changed, and a rename or move is only ever suggested. [docs/diff.md](docs/diff.md)
says how to read it.

## Documentation

| | |
| --- | --- |
| [spec/](spec/README.md) | The snapshot, the adapter contract and the diff, with JSON Schemas |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | How the engine is cut and why |
| [docs/diff.md](docs/diff.md) | Comparing two snapshots: the command, what a row claims, candidates |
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
