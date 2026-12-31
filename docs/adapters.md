# Adapters

gosanja's engine knows no programming language. Everything it learns about a project comes
from an adapter: a separate program that knows one language ecosystem and speaks the
[adapter contract](../spec/adapter-contract.md). Adapters are installed next to the engine,
not built into it, so a language can be added without rebuilding the engine.

Three adapters are in this repository. [The Rust adapter](adapters/rust.md) gives every
layer of the contract: the base layer from an index it makes with rust-analyzer's libraries, the syntax layer from the
source, and the calls layer from the LLVM IR of a build of the project. [The Go
adapter](adapters/go.md), a Go program under `adapters/go`, gives the base layer from
scip-go's index, the syntax layer from `go/packages`, the calls layer from the assembly that the
Go compiler prints and the build layer from the go command's package list. [The TypeScript
adapter](adapters/typescript.md), a Node program under `adapters/typescript`, gives the base
layer from scip-typescript's index, the syntax layer from the TypeScript parser and the build
layer from the tsconfig projects; it has no calls layer. This page describes how the engine
finds and uses whatever is installed.

## What an installed adapter is

An executable file named `gosanja-adapter-<name>`, where `<name>` is made of lower-case
letters, digits and `-`. On Windows the file name ends in `.exe`. A file such as
`gosanja-adapter-rust.sh` is not an adapter, because a dot is not part of a name.

The engine looks in these directories, in this order, and the first file found for a name is
that adapter:

1. each directory in `GOSANJA_ADAPTER_PATH` (a path list, like `PATH`);
2. the directory that holds the `gosanja` executable;
3. each directory in `PATH`.

Empty and relative entries are ignored. A later file of the same name is never looked at,
even when the first one turns out not to work. If a directory on the list cannot be read, or
a file with an adapter's name cannot be inspected, the engine stops with exit code 3 instead
of guessing what was there.

Installing an adapter is putting its executable in one of those directories. The
[install section](../README.md#install) has the commands for the three adapters of this
repository. The engine never downloads or installs an adapter, or a tool an adapter needs.

## Seeing what is installed

```sh
gosanja adapter list
```

```text
go 1.2.3 contract=0.9 languages=go layers=base,syntax,build markers=go.mod path=/usr/local/bin/gosanja-adapter-go
  requires go: found /usr/bin/go
old path=/usr/local/bin/gosanja-adapter-old unusable: written with version 0.8, this reader implements 0.9; 0.x versions are only compatible with themselves
rust 1.2.3 contract=0.9 languages=rust layers=base,syntax,calls,build markers=Cargo.toml path=/usr/local/bin/gosanja-adapter-rust
  requires cargo: found /usr/bin/cargo
```

Adapters are listed in name order, usable or not. Each adapter says which external tools it
needs. `found` means an executable file of that name is in an absolute directory of `PATH`;
`missing` means it is not. The engine does nothing more with this: it still runs an adapter
whose tool is missing, and what happens then is up to the adapter. A tool is looked up only
when its name is made of letters, digits, `.`, `_` and `-`; any other value, a path or a
name such as `g++`, is shown as `not checked`.

To list adapters, the engine runs `describe` on every one it finds, which means it executes
those programs. An adapter that does not return from `describe` holds the command up; there
is no time limit yet.

The text of `adapter list` is meant for people. It may change between releases, so do not
parse it; `gosanja adapter describe <name>` prints an adapter's manifest as JSON.

## Indexing a project

### Several adapter scopes

Declare the producer and project-relative directory for each run. Use `.`
for the project root. For this repository, the four runs are:

```sh
gosanja index --root . --out /tmp/gosanja-project.gj --bundle \
  --scope rust=. --scope go=adapters/go \
  --scope typescript=adapters/typescript --scope typescript=viewer/web
```

Give at least two `--scope` options. Each names an installed adapter by the
same name shown by `gosanja adapter list`. The engine does not discover
additional directories under a scope. The named adapter chooses its own
documents inside its root. Several producers can use the same directory,
but the command refuses the whole result if two of them index the same file.
`--scope` cannot be combined with `--adapter` or `--scip`.

The layer request applies to every run. A named cache stores each run under a
separate adapter and scope path. Missing or failed runs remain in the
manifest and gaps, with their reason. If all base runs are unavailable, or
the final snapshot fails validation, the command leaves the destination intact.
Report and source options apply to the result as a whole.

### One adapter

```sh
gosanja index --root <project> --out <dir>
```

The engine chooses the adapter by marker files. An adapter's manifest names the files that
mark its ecosystem, for example `Cargo.toml`; an adapter is a candidate when one of its
markers is a regular file directly in `<project>`.

| Candidates | What happens |
| --- | --- |
| exactly one | it is run |
| none | exit code 2, with the installed adapters, their markers and how many folders below `<project>` have one |
| several | exit code 2, naming them; choose one with `--adapter`, or give a `--scope` for each |

When the engine refuses, nothing is written: a snapshot already at `--out` stays as it was.

The other installed adapters may have projects in folders below. The engine maps none of them by
itself. It says how many there are and gives the path of one, in
[what the run prints](#what-a-run-prints) or in the refusal, with an example of the `--scope`
options that map several together. A folder inside another project of the same adapter is not
counted. Hidden folders, folders that a `.gitignore` in the tree names, caches marked with a
`CACHEDIR.TAG`, `node_modules` and `vendor` are not searched, and links are not followed. A folder
is passed over when it cannot be read, when its name is not Unicode text, or when its `.gitignore`
is a link, no ordinary file or larger than 1 MiB. With `--adapter` the engine does not look.

To choose yourself:

```sh
gosanja index --adapter rust --root <project> --out <dir>         # an installed adapter, by name
gosanja index --adapter ./my-adapter --root <project> --out <dir>  # a program, by path
```

An argument that is absolute or contains a path separator is a program; anything else is the
name of an installed adapter. A bare word is never looked up as a program in `PATH`: to run
one, give its path.

### What a run prints

A run that wrote a snapshot says on standard output what is in it and what is not:

```text
../map: 6 files, 44 definitions, 128 relations (go, linux-amd64)
Not in it:
  some facts of the calls layer in 1 file (indirect-call, package-initializer), flow.go
  code that this build leaves out, in 3 files, such as cgo.go
It also records 4 finer gaps: overlapping-bodies, open-call.
```

The first line names the snapshot, the adapters and, for one scope, the build. The lines below it
name each scope and layer that gave nothing, with the reason that was recorded. They count the files
that are missing or incomplete, with one file as an example, and the imports without a target. Facts
that were dropped without a file, such as calls of a build that the adapter did not describe, are
named by their layer. With several scopes each line names the scope that lacks something, and a file
that one adapter could not account for is not mentioned when another scope has it or says why it
does not. When there is nothing of this kind, the run prints `No file, build or layer is reported
missing.` That repeats what the adapter and the engine recorded. It does not show that the adapter
found every file.

When the engine chose the adapter, the list also counts the projects below the root that other
installed adapters would read, and an example of the options that map them together follows:

```text
  2 projects that the typescript adapter reads, such as viewer/web
Map them together with these options:
  --scope rust=. --scope typescript=viewer/web
```

These projects are not rows of `gaps.jsonl`.

Lines after that list the layers that `--layers` left out, what an adapter noted about a layer that
it completed, and how many other gaps there are, with their most frequent kinds. These concern
single places, such as a call or an attribute that matched no definition. Notes and gaps are rows of
`gaps.jsonl`, described in [the snapshot specification](../spec/snapshot.md#gapsjsonl). The text is
meant for people and may change between releases. Programs read the manifest and `gaps.jsonl`.

### Choosing layers

```sh
gosanja index --root <project> --out <dir> --layers base,syntax
```

`--layers` names the layers to ask the adapter for: `base`, `syntax`, `calls` and `build`, separated by
commas, each at most once, with no spaces, always including `base`. Without it all four are
asked for. Build contexts reported by an adapter whose manifest does not offer the calls layer
are not copied, and an entry the adapter wrote for a layer it does not offer is discarded
before the result is validated, so a malformed one does not fail the run by itself. A list that breaks
these rules exits with code 2 and says what is wrong with it, and no adapter runs. So does
`--layers` together with `--scip`: a snapshot made from an index has no adapter to ask.

The adapter is chosen first, by name, by path or by markers, exactly as above; the list plays
no part in that choice. The engine then passes the adapter `--layers` with the layers you
asked for that its manifest offers, always in the order `base`, `syntax`, `calls`, `build`. The
snapshot records each optional layer:

| You asked for it | The adapter offers it | State in the snapshot | Gap |
| --- | --- | --- | --- |
| no | either | `not-requested` | none |
| yes | no | `absent` | `missing-layer` |
| yes | yes | `present` or `failed` | as for any run |

`not-requested` is your choice, not a limit of the adapter, and a diff treats it so: a layer
that one side did not ask for is not compared (see [diff.md](diff.md#what-is-not-compared)).
Two snapshots made with different lists can also differ in rows the diff does compare: the
syntax layer can supply bodies, which decide which definition owns a reference, and accepted
call evidence can name files that the index does not list, such as generated code, which are
then added to `files.jsonl`. A run without the calls layer adds no such file, so its file rows
and counts can be smaller.

The engine reads only what it asked for: an entry, a build context or a file of a layer it did
not pass is dropped unread and can neither fail the run nor add a gap. What an adapter does
anyway is outside that. An adapter that ignores `--layers` still spends the time, can still
fail or crash the run, and the project code it runs, such as build scripts, can still change
what the requested layers see.

### Choosing the build

```sh
gosanja index --root <project> --out <dir> --target windows-amd64 --features debug,selfupdate
```

Some languages choose a project's files by platform or by tags, and one run shows one such
build. Without these options the adapter decides which. `--target` names the platform in the
adapter's own terms. `--features` names features, tags or flags, separated by commas, each at most
once, with no spaces. The snapshot records the build in its scope's `context`, whether you chose it
or not, when the adapter reports it. `gosanja adapter describe <name>` lists under `selects` what
an adapter lets you choose. [Go](adapters/go.md#the-build-context) offers both options.
[Rust](adapters/rust.md#choosing-a-platform) accepts a compiler target triple with `--target`.

A choice that the adapter does not offer exits with code 2, and so does either option together with
`--scip` or `--scope`. Nothing is written then.

### Keeping work between runs

```sh
gosanja index --root <project> --out <dir> --cache <dir>
```

`--cache` names a directory where the adapter may keep work it can use again in a later run.
The engine gives the adapter a directory of its own there, `<dir>/<adapter name>`, in the
environment variable `GOSANJA_CACHE_DIR`. Neither the directory nor the adapter's directory
in it, with links followed as far as the path exists, may lie inside the root or at or beneath
`--out`: either is refused with exit code 2 before anything is written, and so is `--cache`
together with `--scip`. Without `--cache` the engine removes `GOSANJA_CACHE_DIR` from the
adapter's environment, so a value set in yours does not change what `gosanja index` does.
What an adapter keeps there and when it trusts it is the adapter's to say: the Rust adapter
keeps its build layer's Cargo directories (see
[adapters/rust.md](adapters/rust.md#keeping-the-checks-directories-between-runs)), and the
Go adapter keeps the build cache of its calls layer (see
[adapters/go.md](adapters/go.md#what-it-costs)).

### Upgrading to adapter contract 0.3

An engine of contract 0.3 refuses an adapter of 0.2, and `gosanja adapter list` reports it as
unusable. The search order above decides which copy of a name counts: an older copy earlier in
`GOSANJA_ADAPTER_PATH`, the engine's directory or `PATH` hides a newer one later, and the
engine refuses the older one rather than look further. Remove or move the old copy, or name
the new executable with `--adapter <path>`. Of two adapters of different names whose markers
both match a project, an unusable one is set aside before markers are matched, so the usable
one runs; two usable ones are still refused as ambiguous.

### Upgrading to adapter contract 0.4

An engine of contract 0.4 refuses an adapter of 0.3, as above. An adapter of 0.4 may list in
its base entry's `merged` the symbols whose definitions at several sites declare one entity;
an adapter with nothing to list writes what it wrote under 0.3, with `0.4` as its contract.

### Upgrading to adapter contract 0.5

An engine of contract 0.5 requires `0.5` in the manifest and in `result.json`.
An adapter can offer the optional `build` layer to report targets and file membership in
`build.jsonl`. Syntax adapters can also write test evidence as separate test rows in
`syntax.jsonl`. The adapter contract specifies the row shapes and how each layer is read.

### Upgrading to adapter contract 0.6

A 0.6 engine requires `0.6` in the manifest and in `result.json`. In the syntax layer
an adapter can write tagged import and impl rows containing token ranges. An adapter
without those facts can keep writing the existing definition and test rows.

### Upgrading to adapter contract 0.7

A 0.7 engine requires `0.7` in the manifest and in `result.json`. Syntax adapters can write
an optional `name` range on a `closure` node when a declaration directly binds that function
to one name. Existing syntax rows can be written as before with the updated contract version.

### Upgrading to adapter contract 0.8

A 0.8 engine requires `0.8` in the manifest and in `result.json`. A syntax adapter can
write a `jsx` outline node with ranges for its opening tag name and its local closure's
binding name in that outline. Adapters with no such evidence only need to update their contract stamp.

### Upgrading to adapter contract 0.9

A 0.9 engine requires `0.9` in the manifest and in `result.json`. An adapter whose files depend
on the platform or on features can report the build it shows as `context` in `result.json`, and can
list `target` and `features` under `selects` in the manifest to be given `--target` and
`--features`. Use the code `build-constraint` in the base entry's `skipped` only for a file that
this build leaves out and another may include. For a region of an indexed file, report its
site in `inactive` with the build's `context`. Other adapters only need to update their contract
stamp.

## Limiting a run's memory and time

The engine has no limit of its own. A run is stopped by the operating system, which can
bound a whole group of processes exactly where the engine could only sample them. On Linux
with systemd and a user session, start the run as a transient unit:

```sh
systemd-run --user --wait --collect --pipe --same-dir -E PATH -E HOME \
    -p MemoryMax=5G -p MemorySwapMax=0 -p OOMPolicy=kill -p RuntimeMaxSec=3600 \
    -p CPUAffinity=0-3 \
    -- gosanja index --root "$ROOT" --out "$OUT"
```

`MemoryMax` is the kernel's hard limit on everything the unit's processes hold, the
adapter and the tools it starts included; `MemorySwapMax=0` keeps the unit from swapping
instead of failing, which is what makes an oversized run end quickly; `OOMPolicy=kill` ends
the whole unit when the limit kills one process; `RuntimeMaxSec` ends it at a deadline.
`MemoryHigh` is not a substitute: it slows the unit down inside its limit and does not stop
it. `CPUAffinity` is there only to hold the run to some of the host's CPUs: the unit is
started by the user's service manager, so `taskset` or `nice` in front of `systemd-run` do
not reach it. For the same reason the unit has the manager's environment and not the
shell's: `-E NAME` passes one variable of the shell, and `GOSANJA_ADAPTER_PATH`,
`XDG_CACHE_HOME`, `CARGO_HOME`, `RUSTUP_HOME` and `RUSTUP_TOOLCHAIN` each need it when the
run depends on them.

What a stopped run looks like: `systemd-run` exits with 1 for either cause, so the exit
status does not tell them apart; read the line it prints. With systemd 262, among other
lines:

```text
Finished with result: oom-kill
Main processes terminated with: code=killed, status=9/KILL
Memory peak: 300M (swap: 0B)
```

```text
Finished with result: timeout
Main processes terminated with: code=killed, status=15/TERM
```

A run that stays inside its limits ends with `Finished with result: success` and its own
exit status. The memory peak the unit reports is the kernel's count for the unit, file
cache included, so a run can show a peak equal to its limit and still succeed.

A stopped run has published nothing: a snapshot already at `--out` is as it was, because
the engine replaces it only at the end, by two renames. A run killed in the instant
between them leaves `--out` missing and the previous snapshot in a directory `.tmp…/previous`
beside it. A stopped run leaves two directories behind, which can be removed when no run is
in progress: its scratch directory, named `.tmp…`, under `gosanja` in the user's cache
directory (`$XDG_CACHE_HOME` or `~/.cache`; `~/Library/Caches` on macOS and
`%LOCALAPPDATA%` on Windows), and an empty `.tmp…` beside `--out`.

Choosing the limit. For the Rust adapter the largest processes of a run are measured in
[the research record](research/rust-adapter-measurements.md): on a workspace of 388
packages the analyser held 2,488 MiB and the largest compiler of the calls build
2,660 MiB, one after the other. With `MemoryMax=5G`, no swap and 4 CPUs, that workspace and
typst v0.15.1 both ran to the end. More CPUs mean more compilers at once and more memory.
The limit has to leave the rest of the host its memory.

Where this does not apply: without systemd or without a user session (`systemd-run --user`
fails to connect), use what manages the host's control groups instead, a system unit or the
memory and time limits of the container or CI job; on a host with cgroup v1, on macOS and on
Windows this recipe was not tried. `timeout` from coreutils alone stops the engine and not
necessarily the tools the adapter started.

## Trying it without a real adapter

The repository has a fake adapter for its tests, a shell script that serves the checked-in
index of `fixtures/rust-basic`. From the repository root, on a Unix system:

```sh
mkdir -p /tmp/gosanja-adapters
cat > /tmp/gosanja-adapters/gosanja-adapter-demo <<EOF
#!/bin/sh
exec "$PWD/fixtures/fake-adapter/adapter.sh" --name demo --markers '["Cargo.toml"]' "\$@"
EOF
chmod +x /tmp/gosanja-adapters/gosanja-adapter-demo
export GOSANJA_ADAPTER_PATH=/tmp/gosanja-adapters

cargo run -q -p gosanja -- adapter list
cargo run -q -p gosanja -- index --root fixtures/rust-basic --out /tmp/gosanja-demo
cargo run -q -p gosanja -- validate /tmp/gosanja-demo --root fixtures/rust-basic
cargo run -q -p gosanja -- index --root fixtures/go-basic --out /tmp/gosanja-demo2
```

The first command lists `demo`. The second finds `Cargo.toml` in the fixture, runs `demo` and
writes a snapshot whose manifest names that adapter. The last one is refused with exit code
2, because the Go fixture has no `Cargo.toml` and no installed adapter knows `go.mod`; with
the Go adapter installed, the engine would choose it there:

```text
gosanja: no installed adapter has a marker file in fixtures/go-basic
  demo: markers Cargo.toml
name one with --adapter <name or path>, or index a SCIP file with --scip <file>
```

If you have also built the Rust adapter (`cargo build -p gosanja-adapter-rust`), it sits
beside the `gosanja` executable and recognises `Cargo.toml` as well. The list then shows
`demo` and `rust`, the second command is refused because two adapters match, and you choose
with `--adapter demo`.

## What is not there yet

- On Windows discovery has been exercised with the Rust adapter only, the one adapter that runs
  there.
- A root that several adapters recognise needs `--adapter`, or a `--scope` for each part; the
  engine does not divide the project itself.
- The engine does not check the version of a required tool.
- The engine does not limit a run's memory or time and does not clean up the scratch
  directory of a run that was killed; see "Limiting a run's memory and time".

## Writing an adapter

The contract is [spec/adapter-contract.md](../spec/adapter-contract.md): two commands,
`describe` and `index`, and the files `index` writes. An adapter may be written in any
language. Name it `gosanja-adapter-<name>`, make `describe` print the same `name`, and list
your ecosystem's marker files under `markers` if the engine should choose it by itself.
`index` takes `--layers`, the layers it is asked for: produce only those, write a
`result.json` entry for each of them and none for another, and report build contexts only
when `calls` is among them. An adapter may keep work between runs in the directory
`GOSANJA_CACHE_DIR` names when it is set, and writes nothing outside `--out` when it is not.

When your language declares one thing at several sites, such as a Go package in each of its
files, list the symbol in the base entry's `merged` (global SCIP
symbols, sorted by bytes, each once): the engine then writes one entity with `decls` instead
of a collision group. Do not list a symbol whose definitions are distinct things, such as two
functions of one name; and do not send a syntax row at any of its sites, because a published
syntax row keeps the symbol a collision group. When the index gives a site an enclosing range,
that is the entity's body there, and references that no inner body contains belong to it. A
malformed list fails the run whatever the base layer's status.
