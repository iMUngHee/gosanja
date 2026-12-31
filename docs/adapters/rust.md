# The Rust adapter

`gosanja-adapter-rust` gives the engine four layers for a Cargo workspace:

- the base layer, an index made with rust-analyzer's libraries, which the adapter is built
  with at one pinned version;
- the syntax layer, read from the source with `syn`;
- the calls layer, read from the LLVM IR the compiler emits when the adapter builds the
  project's library and binary targets;
- the build layer, Cargo target information and file membership from compiler dependency info.

A call relation of the calls layer says this: in one build, the compiler emitted at a line of
the project's source a direct call to a function, and on that line the base layer holds a
reference, written as a call, to the symbol of the definition at the position the compiler
names. The relation gives the compiler's site and the two definitions: the one whose body
holds the call and the one the compiler named. It is not a mark on a reference, and it does
not say that the base layer resolved the call to that definition. Where two definitions share
a symbol, the reference shows only that the source calls something of that symbol there; the
compiler's position decides which of them is the callee.

Every call the syntax layer finds is also a `declared` call, as before: the callee name is
bound to that declaration, and nothing is claimed about what runs.

## Source ownership

`src/index/load.rs` loads the analyser database and supplies files to the
SCIP scheduler in `src/index/scip.rs`. Which files those are, and which `include!`
calls take them in, is decided in `src/index/files.rs`. Part emission and symbol construction
live in `src/index/scip/part.rs` and `src/index/scip/symbols.rs`, and what an included file
refers to outside its definitions is placed in `src/index/scip/included.rs`. The names of definitions
are decided in `src/index/scip/names.rs`, with the targets' part in `src/target.rs`. Ordered
publication and decisions about ownership across views live in
`src/index/scip/merge.rs` and `src/index/scip/scoped.rs`. The build module
owns the private cache under `src/build/cache.rs` and `src/build/cache/`.

The [adapter policy](../../adapters/rust/gosanja.toml) checks production
ownership and observed dependencies in the repository's self-check.

## What it does to your project

The adapter takes these measures to keep itself and the tools it runs from writing in the
project, and each is tested:

- Its tools do not inherit your environment. They get a fixed list of variables (`PATH`,
  `HOME`, the rustup home, toolchain and mirror settings, proxy and certificate settings), so a
  variable such as `RA_LOG_FILE`, `TMPDIR`, `RUSTFLAGS` or `CARGO_TARGET_DIR` that points into
  the project has no effect.
- Build output, intermediate build output and temporary files go to the adapter's own output
  directory, whatever the cargo configuration of the project or of your cargo home says about
  `build.target-dir` and `build.build-dir`. With a cache you name, the build layer's checks
  build in it instead (see "Keeping the checks' directories between runs").
- It refuses to run when cargo's home, its `registry` or `git` directory, or rustup's home lies
  inside the project.
- It never lets rustup install a toolchain.
- It checks with `cargo metadata --locked` that `Cargo.lock` exists and is complete before it
  runs anything that would write one.
- It resolves cargo's and rustup's homes to absolute paths before it starts a tool, and gives
  the tools exactly the paths it checked.

The calls layer compiles the project. Its build output, its IR files and its temporary files
go under the adapter's output directory, like the indexer's, and nothing is written under
the project: the layer is tested on a copy of a workspace whose every file and directory is
read-only.

Two things are outside these measures, as the adapter contract allows, and you should know
them:

- **Your build scripts and procedural macros run.** The adapter's Cargo checks and its
  analyser build and run them to see the code they generate, as `cargo build` and
  your editor do, and the calls layer's build runs them again for the targets it compiles. A
  build script can run more than once, and in the build layer's checks it finds the
  `OUT_DIR` an earlier check left. A build script that writes into its own source directory
  will do so. The check that captures the compiler's invocations goes on after a target
  fails (`--keep-going`), so build scripts that do not depend on the failure still run.
- **Your cargo configuration stays in force**, the project's and the one in your cargo home,
  apart from the two build directories and the compiler wrappers used to capture unit
  arguments. A compiler flag set there, for example an `--emit` path in `build.rustflags`, is applied as
  written.

## What it needs

`cargo` on `PATH`; `gosanja adapter list` shows whether it is found. No `rust-analyzer` of the
host is needed or run: the analyser is part of the adapter (rust-analyzer's libraries
0.0.374 with nine patches, under `adapters/rust/analyser`), and an index and `result.json`
name it as `rust-analyzer 0.0.374+gosanja.1`, the last number counting the patch sets. It reads the
standard library's sources and runs the procedural-macro server from the sysroot of the
compiler Cargo runs for the project, so that toolchain needs its `rust-src` component;
nothing is installed for you.

The compiler that counts is the one Cargo runs for the project, by its configuration, the
environment and the toolchain files, not the first `rustc` on `PATH`; the adapter learns it
by having Cargo ask its compiler for a version. The analyser was checked on the releases
1.90 to 1.101, and what the base layer does depends on where that compiler stands:

- older than 1.90: the layer fails with `toolchain-unsupported`. That release's macro server
  does not answer the analyser, and an index made without expanding the project's
  procedural macros would look whole.
- newer than 1.101, or a nightly, a beta or a version that cannot be read: the layer is
  `ok` and `result.json` carries the diagnostic `toolchain-untested`.
- the sysroot has no standard library sources: the layer is `ok` with the diagnostic
  `sysroot-sources-missing`, and what refers to the standard library is not resolved. A
  project built in several configurations (see "Cargo build configurations") fails instead,
  with `indexer-failed`.
- a procedural macro that some crate of the build depends on cannot be loaded, because the
  toolchain has no macro server, the server does not start or does not answer as the
  analyser expects, or the macro's library was not built: the layer fails with
  `proc-macro-server-unavailable` and no index is published. Not such a failure are a macro
  crate that Cargo only checked, which has no library to load; one that nothing depends on,
  or that exports no macro; one that Cargo lists but does not build for the project, such as
  one below an optional dependency that a feature names with `?`, which a line on stderr
  names; and one macro call that fails to expand. When the build that supplies the build
  scripts and the macros reports an error, the adapter cannot tell a macro crate that Cargo
  left out from one it could not build, and the layer fails for both. An error in code that
  this build does not compile makes no difference here.

A failure wins over a diagnostic, and every diagnostic that holds is given, these and
`targets-not-compiled` (see "A target that does not compile"). A line on
stderr says each of them, and the engine records each code of the `ok` layer in the snapshot
as a `layer-diagnostic` gap of layer `base`, so a snapshot made without the standard
library's sources says so itself. The build layer can report `targets-not-compiled` or
`all-features-check-failed` (see "A target that does not compile"). It also reports
`target-kind-unknown` when Cargo reports a target of a kind the adapter does not know.
That target has no row. On 1.85, 1.90 and 1.95 the standard library's own `cargo
metadata`, which the analyser runs to read its sources, was seen to download crates when
they were not in Cargo's cache; on 1.99.1 it was not.
The calls layer also needs the compiler that `cargo` runs and a linker on `PATH`, since it
links the binaries it builds, and that compiler must be a stable release: with a nightly or
beta toolchain the calls layer fails (see "What the calls layer builds"). The project must be
a workspace root with a `Cargo.lock` that matches its manifests.

The adapter was developed and tested with rustc and cargo 1.99.1, on
`x86_64-unknown-linux-gnu`. The snapshots checked in under `fixtures/` are those of that
toolchain. On `x86_64-pc-windows-gnu`, with the linker of MSYS2, `fixtures/rust-flow` gives the
same rows but for what "Choosing build facts" says is withheld on Windows. The MSVC toolchain has
not been tried. Other platforms and toolchains have not been verified for the calls layer.
The IR is read as text, so another LLVM version may write lines the reader does not know.
The reader then fails the layer rather than guess, and `result.json` names the compiler that
wrote each module.

A run that asks for the calls layer, as one without `--layers` does, compiles every selected
target once with debug information, so it needs a linker and takes the time and disk of a
debug build; a run without it runs no calls build. On ryu 1.0.23, a crate of 180 kB of
source, a whole run of the adapter took 7 to 8 seconds on a 16-thread x86-64 host and left
92 MiB under the output directory, nearly all of it Cargo's build directory; the IR read was
0.75 MB. The calls build runs before the base layer's indexer, so a project whose index then
fails has been compiled for nothing.

On a large workspace the analyser and the calls build's compiler each hold a few gibibytes;
[the research record](../research/rust-adapter-measurements.md) has measured peaks, and
[adapters.md](../adapters.md#limiting-a-runs-memory-and-time) says how to bound a run's
memory and time.

## Using it

Put `gosanja-adapter-rust` where the engine finds adapters (see [adapters.md](../adapters.md)),
then:

```sh
gosanja index --root <workspace> --out <dir>
```

The engine chooses the adapter because the workspace has a `Cargo.toml`. From a checkout of
this repository, with the real tools installed:

```sh
cargo build -p gosanja -p gosanja-adapter-rust
export GOSANJA_ADAPTER_PATH=$PWD/target/debug
target/debug/gosanja adapter list
target/debug/gosanja index --root fixtures/rust-flow --out /tmp/gosanja-rust-flow
target/debug/gosanja validate /tmp/gosanja-rust-flow --root fixtures/rust-flow
```

### Choosing a platform

```sh
gosanja index --root . --out ../linux --target x86_64-unknown-linux-gnu --layers base,syntax
gosanja index --root . --out ../windows --target x86_64-pc-windows-gnu --layers base,syntax
gosanja structure check ../linux --also ../windows
```

Use a built-in triple from the project's `rustc --print target-list`. Install its
standard library for Cargo checks with `rustup target add <triple>`. The calls layer
can need a cross linker as well.
The adapter supplies the target to Cargo and to the analyser. Without an option it
uses the single target Cargo probes, falling back to the compiler host. A shell's
`CARGO_BUILD_TARGET` is ignored. The snapshot scope records the triple in `context.target`.
A custom target file or several configured targets require choosing one built-in triple.
Cargo features cannot be selected through the adapter.

The base layer checks written `cfg` and `cfg_attr` predicates involving `windows`,
`unix` or `target_*` against the analyser's crate configuration. It filters tokens
inside disabled regions, including references the analyser could still resolve.
The adapter follows written external modules inside the root, including children
of a disabled module, literal `path` alternatives in `cfg_attr`, a directory's
`mod.rs` and a leading inner `#![cfg(...)]`. A file absent from the index gets a
file gap. Disabled code within a document gets a range. Both are `build-constraint`
gaps. For calls named `cfg_select!` and `cfg_if!` the adapter assumes the standard
first-match semantics for braced arms. It records disabled arms separately,
follows written module declarations in them and checks Cargo crate roots for
inner conditions, including roots of integration tests and examples.

This does not enumerate files introduced by macro expansion or by an `include!`
in disabled code, nonstandard macro syntax, or code gated only by features or
custom cfgs. An `extern crate` line behind a feature that is off leaves neither a
reference nor a gap. When the
file inventories still disagree, see the [comparison checks](../structure-policy.md#checking-several-builds-of-one-revision).
A target can have different build
dependencies. Check any build diagnostics before relying on the index.

### Files taken in with `include!`

A `.rs` file of a package whose items `include!` writes into a module has a document of its
own. Its definitions belong to that module and have their position in the included file.
`gosanja structure` therefore places what the file refers to under the file's own path, as
it does for a module's file.

A reference outside all definitions of the included file, such as a `use` at its top, stands
at the argument of the `include!` call. The module that holds the call is what refers
there. When that call is itself in an included file and outside its definitions, the
reference moves on to the call that takes that file in.

Several calls can take in one file, and a target can include a file that is another one's
module, as a build script does with `include!("src/cli.rs")`. The file is analysed for each
call. It has one document, which holds what each of its names refers to in any of these
places. Its definitions are named after one place (see "How definitions are named").

Not analysed are:

- a file taken in inside an item, such as an expression in `let table = include!("table.rs");`
  or the length in `[u8; include!("length.rs")]`
- a file taken in by a call that a macro writes, or in a module that an attribute macro rewrites
- a file that the analyser does not load: one with another extension, such as `items.in`, one
  outside the packages, one in another package, and what only such a file takes in

The adapter finds these calls in what the compiler's macros expand to, so a call among the
arguments of `println!` counts too. Each such file under the root that holds a name gets a file
gap with the code `included-source`, because what it refers to there is not in the index. A file
of literals alone gets no `included-source` gap. A file also gets that gap when another call
takes it in as a module's items and it has a document for that. When a file that is not loaded
takes in others, only the file that is not loaded gets the gap.

Files that a build script writes to its `OUT_DIR` lie outside the root and have neither a
document nor a gap. `include_str!` and `include_bytes!` take in data, which is not indexed.

### Source files that the index does not cover

A base skip with the code `unobserved-source` lists a `.rs` file in one of the project's packages
that has neither a document, under its own path or a link's, nor another base skip. It can be a
module behind a feature or a custom cfg that this build leaves off, a module declared inside a
function body, a file that only `include_str!` reads, a table of literals that `include!` takes
in, a module of a target that could not be analysed, or a file that nothing uses. In
`fixtures/rust-targets`, `src/opt_x.rs` needs the feature `x`. `gosanja structure review` shows
these files without holding the check. After a failed check, the root file of a target that
stderr says was not analysed or not compiled is not listed (see "A target that does not
compile").

The adapter looks at names only. It enters the packages that [are the project's](#which-files-are-the-projects)
and skips a directory with a `Cargo.toml` of another package, a directory that holds a
`CACHEDIR.TAG` or a `.rustc_info.json`, as Cargo's target directory does, hidden files, links
and what the tree's `.gitignore` files name. It reads those from the root down, without Git's
index or global settings, and passes over a directory whose `.gitignore` is a link, no ordinary
file or larger than 1 MiB.
Such a directory, one that it cannot read or an ignore pattern that is not valid leaves a
`source-inventory-incomplete` diagnostic.

### Choosing build facts

Use `--layers base,build` to publish Cargo targets and file membership without the syntax and
calls layers. The build layer reads Cargo metadata and dependency info from four
`cargo check --keep-going` runs. They share one pair of build directories, so a later check
compiles only what the earlier ones did not. The adapter pairs each unit Cargo finds fresh with the
command line an earlier check printed for it. When the earlier checks cannot explain a later
one (a fresh artifact with no such command line or several, a dep-info file no command line
wrote, a build script whose second run prints other directives or leaves other files in its
`OUT_DIR`, or whose `OUT_DIR` holds a symbolic link or cannot be read, or a check after the
first that fails), that check and every later one run again in directories of their own, and
the adapter says why on stderr. The first check starts from empty directories and is not
repeated. If it fails, later checks use separate directories. These checks select the active
toolchain's `rustc` and clear Cargo's configured compiler wrappers. They record proven
membership and report gaps where the
compiler output leaves membership uncertain. Test marks depend on the observed default
feature build. Other feature contexts can withhold a mark. On Windows the
adapter withholds Rust test marks and the targets that compile each file, and reports
`test-rows-incomplete` and `target-unknown`. A `cfg` mark on an item
can come from syntax evidence about its own gate or build evidence about its file.

The syntax evidence covers an item when no build without tests can have it, whatever else its
conditions ask for: `#[cfg(all(test, unix))]` and `#[cfg(test)] #[cfg(feature = "x")]` do, and
`#[cfg(any(test, unix))]` does not. Everything written in such an item is marked with it,
including what a macro called there defines. A condition that an attribute macro around the item
could remove is no evidence, and neither is `#[test]` alone.

These facts assume that compiler output describes the project honestly. In particular,
build scripts and wrappers can cause the reported build to diverge from the files the
adapter reads. The adapter withholds facts where it detects a divergence, such as an opaque
compiler invocation or unverified dependency file. A project crafted to defeat the checks
can make it publish a wrong mark.

### Keeping the checks' directories between runs

With `gosanja index --cache <dir>`, or with `GOSANJA_CACHE_DIR` set to an absolute directory
when you run the adapter yourself, the four checks share build directories kept there between
runs, so that a check compiles only what changed since an earlier run. For each project root
the adapter keeps the checks' Cargo directories as Cargo left them and a record of what the
checks saw: the command line of every compiler invocation, the first run of every build
script in those directories, and digests of what each read. The base layer's capture and the
calls layer's build keep their own directories under `--out`, as without a cache.

A run uses what an earlier run left only when that run ended with every check accepted and
nothing that decides what Cargo builds has changed since: the adapter's executable, the root,
`Cargo.lock`, the compiler's path and its `-vV`, `cargo -V`, every Cargo configuration file
read for the root (`.cargo/config.toml` and `.cargo/config` in the root and each ancestor,
`config.toml` and `config` in Cargo's home, and the files their `include` keys name, by name
and content) and the checks' environment. Otherwise, and when the record is missing,
unreadable or of another format, the directories start empty, and stderr says why:

```text
gosanja-adapter-rust: build cache at <dir> starts empty: <reason>
```

The adapter does not trust modification times, on which Cargo's own freshness rests. It
compares the content of every file that the dependency file of a recorded compiler invocation
lists, and, for each recorded build script, what the script declared with `rerun-if-changed`
in either spelling (a file's type, permission bits and content; a directory's entries, files
and directories, the same way) or, when it declared nothing, every entry under its package's
directory except `.git` and directories that hold a `CACHEDIR.TAG`. Only files inside the
sources Cargo unpacked for a registry or git package are left out, since the lock and their
checksums fix them; a path package is compared wherever it lies, Cargo's home included. A unit
whose inputs changed may not be reported fresh: Cargo has to compile it, or run the script,
again in this run, and from then on a later check may find it fresh. A check that cannot be
explained this way, or whose units are not all explained, is refused, and the run starts the
directories empty and runs the four checks from the first, as a run without a cache does:

```text
gosanja-adapter-rust: build check <i> in the cache: <reason>
```

for example `1 changed units reported fresh: <dependency file>`. Every check that ran in the
kept directories prints how many units Cargo found fresh and how many compiler invocations it
ran:

```text
gosanja-adapter-rust: build check <i> in the cache: <r> reused, <c> compiled
```

When the first or the second check fails there, which the cache's place on disk can cause,
the adapter runs the four checks again in its output directory, without the cache, before it
reports anything, and says so; a project that fails there too fails as without a cache.

What the cache promises: with it, the build layer and the test marks are those of a run
without it, as long as what Cargo's own incremental builds rest on holds. That is, what a
build script prints and writes and what a procedural macro expands to depend only on inputs
declared to Cargo (the compiler's dependency file, `rerun-if-changed`, `rerun-if-env-changed`,
or by default the script's package), not on what a script's earlier run left in its `OUT_DIR`
and not on the paths of the build directories; and the sources Cargo unpacked into its home
are not edited. Two examples outside it: a build script that reads `settings.json` but
declares only `rerun-if-changed=build.rs` keeps printing the `cfg` of the old `settings.json`
after it is edited, since Cargo finds the script fresh and nothing it declared changed; and a
script that writes a generated file only when its `OUT_DIR` holds none yet keeps the old file.
A procedural macro that reads a file the compiler does not track is the same. The result is
then what `cargo check` in a target directory it used before would give.

Also:

- One run at a time uses a root's directories. A run takes a lock on them and never waits: a
  run that finds them in use runs its checks in its output directory and says so.
- The record is written only when every check ran in the kept directories and was accepted,
  and it is removed before the first check, so a run that is interrupted leaves none and the
  next one starts empty. A workspace whose `--all-features` check always fails, as some do,
  never keeps a record and gains nothing.
- A value that is not absolute, that holds `:` or a control character, which a compiler's
  dependency file cannot carry, or that lies inside the root or the output directory is
  ignored with `build cache ignored: <reason>` on stderr, and the run goes on without it. Every
  absolute path on Windows holds `:`, so there the cache is never used.
- Cargo runs the build scripts and loads the procedural macros it finds fresh in the cache,
  so whoever can write there can run code as the user. The adapter ignores the cache, with
  `build cache ignored: … can be written by another user`, when the directory or the one
  that holds it belongs to another user, can be written by anyone, or can be written by a
  group other than the one the user's own files get.
- A root package whose build script declares no input makes every file under the root part
  of the comparison, which costs time and starts the directories empty after any change,
  including to a file Cargo ignores.
- The directory grows with every unit Cargo builds for a new identity, and a change of
  `Cargo.lock` starts it empty. Directories that a crashed run left are removed at the next
  run's start; nothing else is evicted. The directory is the adapter's own, and another tool
  writing there is not detected. Delete it at any time no run is using it.

### Without the calls layer

```sh
gosanja index --root <workspace> --out <dir> --layers base,syntax
```

When it is not asked for the calls layer, the adapter selects no target, runs no
`cargo rustc` and writes no `calls.jsonl` and no build context; the snapshot records the calls
layer `not-requested`. The base indexer still builds and runs the project's build scripts
and procedural macros. The syntax layer can run the Cargo checks to prove item test marks,
including when the build layer is unrequested.
When it is not asked for the syntax layer (`--layers base` or `--layers base,calls`), it does
not parse the sources for that layer and writes no `syntax.jsonl`. The calls layer, when it is
asked for, still reads the files its IR names to check its sites, whatever the syntax layer
does. The base layer's status depends on its own index only, not on the syntax layer.

The calls build runs before the indexer, and a build script may write into its source
directory (see "What it does to your project"). A run without the calls layer skips that
build, so what the base and syntax layers read can differ from a run with it.

## When it cannot index

Once the adapter runs, a problem with the project is reported as a failed base layer with a
code, and the engine exits 3 with `base layer failed: <code>`. The adapter forwards tool errors.
For Cargo checks it prints compiler errors and Cargo's failure messages, omitting progress
and verbose compiler commands. (When you name no adapter and the root has no `Cargo.toml`,
the adapter is never chosen: the engine exits 2 and says that no installed adapter has a
marker file there.)

| Code | Meaning |
| --- | --- |
| `manifest-missing` | no `Cargo.toml` in the root (seen only when the adapter was named with `--adapter`) |
| `tool-home-inside-root` | cargo's or rustup's home, or cargo's `registry` or `git`, is in the project, or its path holds a `.` or `..` in a part that does not exist yet and so cannot be placed |
| `tool-home-unresolvable` | such a home could not be resolved |
| `toolchain-missing` | `cargo --version` could not be started or failed, or Cargo did not name the compiler it runs, or that compiler does not print its sysroot |
| `toolchain-unsupported` | the compiler Cargo runs is older than 1.90 |
| `manifest-invalid` | `cargo metadata` rejects the manifests |
| `not-workspace-root` | the root is not the root of its workspace |
| `lockfile-missing` | no `Cargo.lock`; create one with `cargo generate-lockfile` |
| `locked-metadata-failed` | the lockfile is out of date, or a dependency cannot be fetched |
| `indexer-failed` | the analyser, which runs in a child process of the adapter, failed or wrote no index; the child's message is on stderr |
| `proc-macro-server-unavailable` | a procedural macro that a crate of the build depends on could not be loaded |
| `index-unreadable` | the index could not be decoded |
| `target-unsupported` | the selected platform is unknown or Cargo names more than one target |
| `index-incomplete` | the index lists no file, or lacks the root file of a library, procedural macro or binary of the workspace (a binary with `required-features` may be absent); after a failed check of split configurations, see "A target that does not compile" |

These codes are what you see through `gosanja index`, which creates the output directory
itself. Run directly, the adapter also refuses an invocation that is itself wrong (a root
that is not a directory, an output directory that is missing, not empty, or inside the root):
it exits 2 and writes nothing.

## What the syntax layer reports

One row for each function, method, struct, enum, union, trait, type alias, associated type,
constant, static, inline module and `macro_rules!` definition written in a file the index
lists: its visibility, its qualifiers (`const`, `async`, `unsafe`, `extern "C"`, `default`,
`mut`, `auto`) and its attributes as written, without doc comments. For a function with a
body it adds an outline: branches and their arms, loops, exits (`return`, `break`, `continue`,
`?`), `.await`, closures and `async` blocks, and calls.

| Rust | Node |
| --- | --- |
| `&&`, `\|\|` | `branch` with the operator as detail, the left operand's nodes followed by an `arm` over the right operand |

A closure used directly as the initializer of a single local name, as in `let f = |x| x`,
carries the binding's `name` range. A typed or mutable identifier binding also qualifies.

A call names its callee by the callee's name token. The engine turns it into a `declared`
call when the index has a reference exactly there. A call whose callee is not a name, such as
`make()(x)`, is reported without one and becomes an `open-call` gap.

A call of a local closure gets the closure's `name` as its `target`, and no gap, when the index
refers the callee token to that binding. The adapter compares positions and never names, so a
shadowed name leads to the binding in force at the call. When the builds of a file refer one
token to different definitions, the call gets no target. A `let mut` binding with a written type
gives none either: it can hold a function pointer that is later given other code. A `let mut`
binding without one has the type of its closure, which no other closure has. A parameter, a name
bound by a pattern, by a macro or after its declaration, and a name bound to a value other than a
written closure keep the `open-call` gap. Like the rest of the outline, the link is about the code
as written: an attribute macro can replace what the binding holds, and the target does not show it.

The adapter also reports the written tokens of `use` trees, including re-exports and
block-local uses, and the crate that an `extern crate` line names. For a positive impl with
named members, it reports the direct member names, the final path segment of a path-shaped
self type and, where present, the final segment of the trait path, and none from the input of
a macro. The engine uses exact indexed references and member declarations to corroborate those
ranges. Indexing with `--layers base,syntax` is enough to derive import roles and impl header
links even when the Cargo probe for test evidence is unavailable.

## Which files are the project's

A file under the root is the project's, with one exception. The project's packages are the
workspace members and what they reach through dependencies declared by `path`. Any other
path package of the build was put there by Cargo in place of a package from a registry or a
git repository, through `[patch]`, `[replace]` or a `paths` override, and stands for that
package: its files are a dependency's wherever the directory lies, so a patched copy of a
crate kept inside the tree is not mapped as project code. The adapter reads this from
`cargo metadata`. A workspace member that is also patched in stays the project's, and so does
a path dependency kept out of the workspace; a file belongs to the nearest package directory
around it, links resolved.

Such a package's definitions are externals in the snapshot, as the registry package's would
be: a reference from project code to one of them is kept, its files have no rows, and code
of it that the compiler places in a member's object code gives no call facts and no gap for
an omitted call.

## How definitions are named

The SCIP symbol of a Rust definition, and the snapshot key made from it, holds the package, the
Cargo target that compiles the definition and its path in that target:

| Compiled by | Starts with | Example key |
| --- | --- | --- |
| the library | `lib/` | `cargo:app:lib/config/load().` |
| a procedural macro crate | `proc-macro/` | `cargo:derive:proc-macro/expand().` |
| the build script | `build/` | `cargo:app:build/main().` |
| a binary | `bin/<name>/` | `cargo:app:bin/server/main().` |
| an integration test, a benchmark, an example | `test/<name>/`, `bench/<name>/`, `example/<name>/` | `cargo:app:test/api/starts().` |
| two or more targets of the package | `shared/` | `cargo:app:shared/support/setup().` |

`<name>` is the target's name as Cargo gives it, with its hyphens. A target's root module is
the prefix alone, `lib/` or `bin/server/`, and is the parent of the definitions at the top of the
crate. The part before a target's name, such as `bin/`, is a virtual container in the snapshot,
and so is `shared/`. Definitions of dependencies and of the standard library are named the same
way, `cargo:core:lib/mem/`.

`shared/` stands for the case that two or more targets of one package mount one file at the same
module path, for example `mod support;` in several integration tests, or take one file in with
`include!` at the same module path. The definition is then one entity that every target's references
name. Its key does not list the targets. The rules at the edges:

- Sharing is a property of the file and its module path, read from the module trees of all
  targets and not from who refers to what. An item of a shared file that `#[cfg]` leaves in
  one target only is still under `shared/`.
- One file can be at several module paths, by `#[path]` or by `include!`. Its definitions are
  recorded once, under one of the paths, and references from every place name them so. A
  module comes before an `include!`, then the library, a procedural macro crate, the binaries,
  the integration tests, the benchmarks, the examples and the build script, then the targets'
  names and the paths in alphabetical order. The definitions are under `shared/` when several
  targets have the file at the path that is chosen.
- rust-analyzer gives an item of an `extern` block without its modules. It is named by the file:
  `bin/server/outside().` when one target compiles the file, `shared/outside().` when several do.
- Code in a shared file can name something that differs between the targets, such as `crate`,
  the root of each. The reference is then there once for each thing it names.
- A library and its unit test build are one target.
- When two targets have the same root file, their common root module is `shared/crate/`, and the
  definitions at its top have the parent `shared/`. Unrelated files can share a path under `shared/`, for example two `support` modules, each
  mounted by two other tests. They then have one symbol and form a collision group.

A key therefore changes when a second target starts to compile a file and when only one is left:
`test/api/support/setup().` becomes `shared/support/setup().`. A third target changes nothing.
Moving code from `src/main.rs` into the library changes its key from `bin/<name>/` to `lib/`. A
diff shows such a definition as removed and added, and as a candidate pair when enough else about
it stayed the same.

The adapter writes the package, the target and the separators itself and takes the names along
the path from rust-analyzer.

A field of a tuple struct or a tuple variant is named by its position,
`cargo:app:lib/config/Limit#0.`. Nothing in the source spells that name, so its definition
stands at the field's type and its extent is the whole written field. A field of an item that
a macro writes, takes as its input or, as an attribute, expands has no definition; a reference
to one names an external symbol.

## Cargo build configurations

The base layer records the units that Cargo actually checks. If Cargo emits multiple build
script outputs for the same package or reports different features for the same Cargo target,
the adapter generates a `rust-project.json` for rust-analyzer. Each compiler invocation
gets its own configuration, and each dependency points to the unit that produced the
artifact passed to `rustc --extern`. This avoids the package-level overwrite measured in the
[original reproduction](../research/rust-analyzer-reference-variance.md).

The adapter indexes those units together, each as a crate of its own over the sources where
they lie: a file that several units compile is indexed once for each of them, as that unit
sees it, and the answers are merged into the file's one document. A unit's document for a
file is kept only when the compiler read that file for the unit, by the unit's dependency
file, and a file reached through a symbolic link is published under its real path. If Cargo
reports split configurations and the adapter cannot reconstruct the compiler units, the base
layer reports `indexer-failed`. Indexing split configurations requires the analysed
toolchain's `rust-src` component.

Every unit publishes its symbols under its package and Cargo target, as a build in one
configuration does. A symbol has no part for the configuration. What the snapshot then holds for
code that several units of one target compile:

- an item that is the same in two configurations is one entity, with the references both
  configurations make from it;
- a reference that the configurations resolve differently is there twice at one place, once
  for each thing it names;
- a name that the configurations define at different places is one symbol with two
  definitions, which the engine reports as a `symbol-collision` group with a member for
  each place, and a reference to it from elsewhere names the group;
- an item at one place whose signature differs between configurations is one entity.

So a snapshot does not say which configuration a definition or a reference comes from.

### Items declared within a function

The base index can give an item in a named function's direct body a symbol under the
written owner's full descriptor: a free function, a constant, a static, a struct, an enum,
a union, a type alias, a trait or an impl. What such an item owns follows it: its
variants, fields and associated items. `static CACHE` in `fn load` of the library `kit` is `cargo:kit:lib/load().CACHE.`, and the method of
`impl Drop for Guard` there is `cargo:kit:lib/load().impl#[Guard][Drop]drop().`. A
reference to one of them then names that definition. Method owners include their impl or
trait in the descriptor, so two methods with the same name can keep separate local items.
An item in the direct body of a named `async fn` can qualify, while an item in an
anonymous `async` block keeps the symbol of its module, as if it were declared there.

The analyser must prove the written declaration and owner. A built-in `#[test]` body can
qualify when it maps back to that exact written body. Macro-generated items, a macro or an
`extern` block's item in a body, custom test attributes, deeper blocks and ambiguous owners
keep their existing symbols, and so does an item in the body of a local function or of a
local impl's or trait's method, whose owner is itself inside a block. An item is
renamed together with all it owns or not at all: if observations disagree for one
declaration site and its original symbol, or a proposed symbol is occupied, the item and
its members keep their original symbols. If one of those names several definitions, the
snapshot retains the collision group.

The producer change can alter keys, parents and references without any source edits.
Reindex both source revisions with the same gosanja, Rust adapter and analyser build,
toolchain, layers and configuration before comparing them. A mixed-producer diff compares
what each index recorded. It may show additions and removals or pair a surviving symbol
that now names a different declaration. An owner rename changes the qualified symbol of
its local items. Moving a declaration into or out of an eligible body can also change which
declaration a surviving symbol names.

### Which cfgs the analyser takes as set

The base layer's analyser decides which items exist by a set of cfgs for each crate. It is
close to the compiler's and not the same:

- The cfgs of the target come from the compiler (`rustc --print cfg`), asked as for an
  optimised build: once for the workspace when the build is in one configuration, and once
  for each `--target` the compiler was given in split configurations. That query lists no `debug_assertions`, which the
  dev profile of the adapter's own builds does set, so the adapter sets it on every crate. A
  project whose dev profile turns debug assertions off is indexed with them on.
- `miri` is not set. rust-analyzer's own defaults set it on every crate; the compiler does
  not in any build the adapter observes, so a module under `#[cfg(miri)]` is not part of the
  index and one under `#[cfg(not(miri))]` is. A `miri` the compiler really was given, by a
  `--cfg` among its arguments, stays.
- `rust_analyzer` is not set. The analyser's library sets it on the project's own crates,
  for code that wants to know it is being analysed, and the adapter takes it off again, so
  that an item under `#[cfg(not(rust_analyzer))]`, which is compiled, is indexed, and one
  under `#[cfg(rust_analyzer)]` is not. It stays where the compiler was given it: for every
  crate when the compiler's own account of its cfgs holds it (`--cfg rust_analyzer` in
  `build.rustflags`, for one, as far as Cargo's query of the compiler's cfgs reports it), for a package whose build script prints it, and in split
  configurations for each invocation that has it among its `--cfg` arguments. Code that a
  project hides from an editor's analyser in this way, because it is slow or does not
  resolve there, is therefore indexed.
- `test`: when the build is in one configuration, it is set on the project's crates, with
  every target analysed; in split configurations each unit has it exactly when the compiler
  was given `--test`.
- Features and the cfgs a build script prints are taken for each package when the build is
  in one configuration, and for each compiler invocation, from its `--cfg` arguments, in
  split configurations. Other per-invocation settings that change cfgs, `-C target-feature`
  for one, are not followed.
- The standard library's own crates keep the cfgs the analyser's library gives them, which
  include `miri` and `debug_assertions`.

### A target that does not compile

When Cargo reports split configurations and its check fails because a target does not
compile, the target costs its own precision and not the index. The adapter records how each
compiler invocation ended. One whose compiler rejected the code is still a unit: its
arguments are the ones Cargo gave, its dependencies were built, and the compiler's
dependency file says which files it read. The analyser, which indexes code with errors,
analyses it like any other unit. The base layer is then `ok` with the diagnostic
`targets-not-compiled`, and stderr carries Cargo's own messages and, a line for each target:

| Line | The target |
| --- | --- |
| `did not compile and was analysed: <package> <kind> "<name>"` | is in the index, analysed from its invocation |
| `did not compile and could not be analysed: ...` | left no usable dependency file (a syntax error stops the compiler before it writes one) and has no unit. An invocation that names no one target of its package is listed here as `rustc unit <name>`, whichever package it is of, and its target then also appears in the last list |
| `did not compile and is not the project's: ...` | belongs to a dependency, which is not analysed either way |
| `no compiler invocation was matched to: ...` | is a target of a workspace member, without `required-features`, that nothing compiled |

The last list is an observation. Cargo does not say which units it meant to compile, so a
target can be on it because it waited for one that failed, because a build script failed
when it was run, or because Cargo leaves it out by design. A file that only such targets
compile has no document. If it is not the root file of one, the base layer lists it as
`unobserved-source`. `as a test harness` after a name is the target
compiled with `--test`.

The layer still fails, with `index-incomplete`, when the root file of a library, procedural
macro or binary that a unit of the graph had is missing from the index, or when no unit of a workspace member, build scripts apart,
gave a published document: what only a build script or a package outside the workspace
gave is not the project's code. It fails with `indexer-failed`, as before, when the capture
does not add up: Cargo was interrupted, a compiler ended without an exit code, as after a signal, or its
outcome was not recorded, an invocation and Cargo's artifacts do not pair one to one, or a unit names a
dependency that no unit produced. The last can follow from a failure: a unit built for
linking can let a dependent start before it fails, and whether the dependent had started
depends on Cargo's scheduling, so such a tree can fail on one run and be `ok` on the next.
A type error stops the compiler before that point.

A check that fails without showing split configurations, because the failure hides them,
takes the path of a project that has none: the analyser loads the workspace as Cargo
describes it.

The other layers judge the build themselves. The calls layer builds libraries and binaries.
A broken test or benchmark need not affect it.

The build layer can use a failed check that Cargo ran to completion with `--keep-going`.
The adapter must match each missing artifact to a compiler invocation and a compiler error
for its target. A failed compilation contributes file membership only if the adapter can
verify the compiler's dependency file.

- A failed test harness (`rustc --test`) cannot block a production unit. A test or benchmark
  target compiled with `--cfg test` and no harness also counts as a test compilation.
  The flag alone does not make another kind of target a test.
- A failed example or binary compiled as production must have a verified dependency file.
  Any file it read, even as text, loses its claim to be test-only.
- For these failures the build layer reports `targets-not-compiled`. It can still mark tests
  if all targets were observed and the production reads are accounted for.
- A library that fails to compile or a build script that fails to run can block other
  targets. Either failure stops a required check (`check-failed`). If it happens only
  with `--all-features`, the adapter reports `all-features-check-failed`. It can keep
  marks from the default checks under the same conditions. The failed check can
  disprove a mark but cannot supply one. A script failure also requires a compiled
  build script and no concurrent compiler errors.

A missing target, an unexplained failure in a supplemental check or unverified production
reads withhold test marks (`test-rows-incomplete`), and so does a file that a test build reads
through a symbolic link. Missing test dependency files and
blocked targets with all features leave membership incomplete (`targets-incomplete`).
A file without any proven membership gets `target-unknown`. Failed checks leave no reusable
cache record.

rust-analyzer runs a procedural macro from its compiled library, so a macro crate from
outside the project reaches it without its own dependencies when the crate's root file
declares every macro it exports in written items: no macro invocation other than a
`macro_rules!` definition at the root, and no attribute there beyond the inert ones listed
under "Attributes", the procedural-macro attributes and `macro_use`. A crate that only such
a macro needed is left out of the graph. Any other macro crate keeps its dependencies, as
does a workspace member.

## What it cannot see

- **Macro invocations.** The adapter does not expand macros and does not guess what their
  tokens mean, except for the standard macros below. An invocation inside a function body, or
  written as an item in a trait, a module or a file, is an `opaque` node and an `opaque-region`
  gap. One in a place that has no outline is not reported at all: a field type, a function's
  parameter or return type, the initializer of a constant or static. On test-heavy code this is
  most of the gaps: `assert_eq!` alone accounts for many. The references inside the invocation
  are still in the base layer.
- **What a standard macro makes of its arguments.** For `format!`, `format_args!`, `print!`,
  `println!`, `eprint!`, `eprintln!`, `write!`, `writeln!`, `panic!`, `todo!`,
  `unimplemented!`, `unreachable!`, `assert!`, `assert_eq!`, `assert_ne!`, the three `debug_`
  forms of the asserts, `vec!` and `matches!`, the nodes of the written arguments are children
  of the `opaque` node, and their calls are `declared` calls or `open-call` gaps as elsewhere.
  The node and its gap stay, because the branch, comparison or loop of the macro itself is not
  described: `matches!(f(), A | B)` shows the call and no `match`. The index decides which macro
  a name means, so a project's own `matches!` is not read and a renamed `vec!` is. Arguments that
  do not parse as that macro takes them are not read, and an outline that only such arguments
  make deeper than 32 levels is sent without them.
- **Items that exist only after expansion** have no syntax row.
- **Items under a `#[cfg]` that is not active.** In a file the index lists, the adapter sees
  them and may report an `unanchored` syntax gap. The base layer separately reports
  [platform exclusions](#choosing-a-platform), even without the syntax layer.
- **Enum variants, fields and items in `extern` blocks** have no syntax row, and constants and
  statics have no outline.
- **The attributes of `mod name;`** are in no syntax row, because the definition is the file.
  For `#[cfg(test)] mod checks;` the entities of that file get their `test` from the build
  layer. A structure rule without a pattern of its own reads that mark. One that recognises tests
  by `test-attribute-pattern` sees no attribute there and needs the file in its
  `test-site-pattern`.
- **A file that does not parse, is not UTF-8, cannot be read or starts with a byte-order
  mark** is reported as a `skipped-file` gap; the other files are unaffected. `syn` lags the
  compiler for the newest syntax, so a file using it may be skipped.
- **An outline that would mislead** is withheld, with a `skipped-file` gap for its file: one
  whose nodes fall outside the extent the index gives the definition
  (`outline-outside-definition`), and one nested more than 32 levels deep, which a long chain
  of method calls can reach (`outline-too-deep`).
- Constant items named `_` have no row: the index does not define them.

## What the calls layer builds

Of each workspace member, the adapter builds:

- its library target, whatever its crate types, once;
- each binary whose `required-features` are all enabled by the package's `default`
  features, directly or through other features.

A binary that needs more is outside the layer, and so are tests, examples and benches. Build
scripts and procedural macros that a built target depends on are compiled and run as
prerequisites.

Each target is compiled by itself, in the order package, kind and name, with

```text
cargo rustc --locked --offline --message-format=json -p <package>@<version> (--lib | --bin <name>) --
    --emit=llvm-ir=<path> -C codegen-units=1 -C debuginfo=line-tables-only -C opt-level=0
```

in the same restricted environment as the adapter's other tools. A row is therefore what one
`dev` build shows: a build for which the adapter asked for optimisation level 0 and whose
module reports itself as not optimised. The project's and your Cargo configuration stay in
force, as for the base layer. A `[profile.dev]` optimisation level gives way to the adapter's
`-C opt-level=0`. Configured `rustflags` that raise the level after it give a module that
reports itself as optimised, and the layer then fails with `build-unsupported`. That flag of
the module is what the layer checks; it does not show that no optimisation pass ran.

The adapter does not choose the compiler. rustup's own rules choose it (an override in the
environment or for the directory, the project's toolchain file, the default toolchain), and
so does your Cargo configuration, which may name another compiler or a wrapper. The build
context of each target names the compiler that produced its module, as the module records
it.

The calls layer takes only modules of a stable release. A module whose compiler version has a
pre-release part, as `1.102.0-nightly` or `1.100.0-beta.3`, makes the layer fail with
`build-unsupported` before any row is made: on such a compiler, unstable features, and flags
such as `-Z crate-attr` that Cargo configuration can pass, can change code in ways its source
does not show. A project built with a nightly or beta toolchain therefore gets the base and
syntax layers and no calls layer.

### Build contexts

Every relation of the calls layer names the build it was observed in. The manifest lists one
build context per compiled target:

| Field | Value |
| --- | --- |
| `id` | `<package>-<kind>-<target>`, `kind` being `lib` or `bin`, every character outside `[A-Za-z0-9._-]` replaced by `_` |
| `toolchain` | `rustc` and the version the module's compile unit records, as in `rustc 1.99.1 (58cf8f9c3 2026-10-13)` |
| `target` | the module's target triple |
| `profile` | `dev` |
| `features` | the features Cargo reports for the target, sorted |

The `id` holds no version, so two releases of a package that differ only in their version
have equal build contexts, and `gosanja diff` compares their calls. No path of the machine
enters a build context.

A build context does not capture configured flags or profile settings other than these, and
its `target` is the module's triple, which two different Rust targets can share:
`riscv32imc-unknown-none-elf` and `riscv32imac-unknown-none-elf` both give `riscv32`, and
differ in a `target_feature` that source can test. Equal build contexts therefore do not show
equal builds.

## From an instruction to a row

For each direct call instruction of a module, the adapter makes five checks in this order.
The first that fails ends the instruction, and the omission is recorded as the table under
"What the calls layer leaves out" says.

1. **A site in the project.** The instruction's debug location lies at a line above 0 of a
   file of the project, with the content the compiler read (see "Files and the state of the
   project").
2. **A callee in the project.** The module itself defines the called function, with debug
   information that places it in a file of the project. A function the module only declares
   gives no row (see "Calls into another target"). The callee's position is that file, the
   line the compiler records for the function and its name, a trailing generic argument list
   removed.
3. **The base layer's callee.** In that file, the base index holds exactly one definition of
   that name whose name token is on that line. A definition is counted once however often the
   index repeats it.
4. **The base layer's reference.** On the site's line, the index holds references to that
   definition's symbol that are written as calls: the token is followed, after optional white
   space and an optional `::<...>`, by `(`, or it is an operator. A reference that only names
   the function, as `let f = leaf;` or a path passed as an argument, does not count. Each
   counted reference has an owner: the innermost function or method definition of the index
   whose range holds it. The definitions whose ranges hold a reference must nest strictly, one
   inside the next; two with equal ranges, or two that overlap without one holding the other,
   leave the reference without an owner. All counted references must have the same owner,
   the **caller**, so references in a nested function and in the function around it give no
   row. The line must hold at least as many counted references as any one emitted function
   holds instructions at that line calling the callee; a generic function is emitted once per
   instantiation, each with its own copy of the call.
5. **Written items, and the caller's own position.** Both ends must be definitions written
   in the source, at positions nothing else can take:
   - neither end may be under an attribute macro or a derive (below);
   - no line its signature touches, from `fn` to its name, may be taken, or hold another
     `fn` signature or a macro invocation;
   - no other definition of the index may start at its name token;
   - the instruction's site may not be on a taken line, and the innermost `fn`, `const` or
     `static` item written around the site must be the caller;
   - the compiler must record the instruction in the caller itself, or in a closure, an
     `async` block, an `async` closure or the body of an `async fn` that the caller owns
     alone: written on a line that lies in the caller, that no other written `fn`, `const`
     or `static` touches unless it encloses the caller, and that is neither taken nor shared
     with a macro invocation.

   A line is **taken** when it holds any part of a `macro_rules!` definition, of syntax the
   parser keeps as unparsed tokens, or of the owner of an attribute that is not allowed (a
   `derive` included), as "Attributes" below says. A macro can give the code it generates
   the position of a token of its input or of its own invocation, so a position on a taken
   line may be generated code.

A row then names the caller and the callee by the file, line and column of their name
tokens, with the column in characters, and records `mechanism: static`, `resolution: direct`,
the site and the build context. Equal rows are kept: one row per instruction.

### Attributes

The layer judges every attribute written in a file, outer (`#[...]`) and inner (`#![...]`),
at any depth: on items, on the items of an `impl`, a trait or a foreign block, and on fields,
variants, parameters, generic parameters, statements, expressions and match arms. An
attribute is **allowed** when it is one of the inert attributes the compiler owns and no
import can replace:

`cfg`, `doc`, `inline`, `cold`, `must_use`, `deprecated`, `allow`, `warn`, `deny`, `forbid`,
`expect`, `track_caller`, `no_mangle`, `export_name`, `link_section`, `target_feature`,
`repr`, `path`, `automatically_derived`, `ignore`, `should_panic`;

or when it is written as an inner attribute and is one of the crate-level attributes

`no_std`, `no_main`, `no_implicit_prelude`, `recursion_limit`, `type_length_limit`,
`crate_name`, `crate_type`, `windows_subsystem`,

or `feature` naming only rustdoc's documentation gates: `doc_cfg`, `doc_notable_trait` and
`doc_auto_cfg`, an older spelling that published crates still write. Written as an outer
attribute, as `#[no_std]` on an item, none of these is allowed.

`unsafe(...)` counts as the attribute inside it. `cfg_attr(predicate, attributes)` is allowed
when all its attributes are, at any nesting, whatever the predicate: the adapter cannot
establish the `cfg` of a definition's own build, so it takes the predicate as the tokens
before the first comma and does not evaluate it, and `true` or `false` is read like any
other. `#[cfg_attr(feature = "fast", inline)]` leaves a function an end, and
`#[cfg_attr(feature = "off", some_macro)]` does not, even with the feature off.

The allowed inner attributes cannot make a row state something false. `no_std`, `no_main`
and `no_implicit_prelude` change which library a name resolves to and which entry shim
exists: the compiler and the indexer both resolve the written name, the shim has no call
with a site in the project, and a callee outside the project gives no row. The limits and
the names change no lowering of a written item, and the documentation gates act in rustdoc
only. Any other gate is not allowed, because a gate can change what written code calls
without a second attribute: under `feature(try_trait_v2)`, `x?` can call the project's own
`Try` implementation at the written site. `no_builtins`, which changes how LLVM treats calls
to library functions, is not allowed either.

An attribute that is not allowed takes the lines of its owner, from the owner's first token
to its last:

| Attribute | Its owner |
| --- | --- |
| outer, on any node | that node: an item, a field, a variant, a parameter, a generic parameter, a statement, an expression or an arm |
| inner, at the top of a file | every item of the file |
| inner, in an inline `mod`, an `impl`, a trait, a foreign block or a function body | that module, block or item |
| inner, in a block, a `match`, a loop, an `unsafe` or `async` block or a closure body | the whole expression, a `match`'s scrutinee included |

So `#[my_attr] let x = leaf();` withholds the call on the lines of that statement, and a
function whose body holds `#![my_attr]` is no end of a row, since its signature lines are
taken. An inner attribute of an empty block takes that block only.

Syntax that the parser keeps as unparsed tokens, which it does for syntax it does not know,
as `become leaf();`, takes its own lines, since an attribute inside it cannot be seen; an
empty one takes none. The parser also drops some attributes it has read, as the outer
attributes of a closure parameter it keeps as tokens. The adapter therefore scans each file's
tokens as well, outside the arguments of macro invocations, for every `#[...]` and `#![...]`
that the parsed tree did not hold. Such an attribute, when it is not allowed, takes the
innermost item around it. A macro invocation is not unparsed syntax in this sense: its
lines follow step 5, so a call written in its arguments, as `m!(leaf())`, keeps its row.

So functions and methods under `#[async_trait]`, `#[tokio::main]`, `#[instrument]`, `#[test]`
or `#[rustfmt::skip]` have no rows. `test`, `bench` and `derive` are not on the list, and
neither is any tool attribute written with a path, as `rustfmt::skip` or `clippy::...`: a
project can bring its own macro under each of those names. Code built around attribute
macros, as async services often are, gets correspondingly fewer rows. A crate whose root
holds only allowed inner attributes, as `#![no_std]` with lint attributes, keeps the rows of
its root file.

### What a row does and does not show

- **The callee** is the definition at the position the compiler names. The base layer's
  reference on the site's line shows that the source calls something of that symbol there.
  When two definitions share the symbol, as items of one name in two functions of a module can,
  the snapshot's `ref` points to the group of both, and the call relation to the one the
  compiler named.
- **The caller** is the definition whose body holds the reference and in which the compiler
  compiled the instruction. For a call written in a closure, an `async` block, an `async`
  closure or the body of an `async fn`, that is the function it is written in. The row then says that the call is
  in that function's code, not that calling the function runs it.
- **A call to a closure** has no row: a closure's body has no definition.
- **Inlining.** For an instruction the compiler inlined from `g` into `f`, the site lies in
  `g`'s source and the caller is `g`.
- **Generics.** `direct` holds for a generic callee at any instantiation; the layer never
  writes `mono-instantiated`.
- **An end is a source item.** A file compiled under two module names, or in two crates,
  gives its rows on the one item, also when the index holds it under the module or crate the
  build did not use. When the index itself holds two definitions at one position, no row is
  written: if they have one name, step 3 finds no single one; if their names differ, step 5
  refuses the position as an end, since another definition starts at its name token.
- **The base layer's reference decides.** No row is written for a call the base layer holds
  no reference for at its line: a call made by generated code, a call through a macro that
  supplies the parentheses, or a call written over two lines when the compiler's line is not
  the reference's. An overloaded operator is treated like any call and gives a row only where
  the index references its implementation at the operator. The analyser does: for `a + b` it
  gives one reference, at the `+`.
- **`cfg(test)`.** The indexer and the build can differ, as rust-analyzer indexes with
  `cfg(test)` on and the build compiles without it. A row needs both records, so a
  difference costs rows and never adds one.
- **A procedural macro's entry function** has no rows: the index holds it as a macro, not as
  a function, so calls written in it have no caller.

Two things remain possible and are not detected:

- **An equal file in place of the indexed one.** A debug path remapped onto another file of
  the project with the same content and the same definitions at the same positions, whether
  of another release of a crate, of an alternative the indexer's `cfg`s did not select, or a
  second file read by `include!` under a module of the same name. The row then stands on the
  indexed file for a call the other file's code made; the two are the same text.
- **A redirected call to a function the line also calls.** A configured pass that merges
  functions can make an instruction call `leaf` where the source calls `twin`, on a line
  that also calls `leaf` in a call the compiler removed.

Both need an unusual configuration and a coincidence.

### Calls into another target

A target is compiled against the other targets of the workspace as Cargo built them for that
compilation. The adapter does not read those builds, and the IR of the other target's own
build may differ from them, for example by a `cfg`. A callee that the calling target's IR
only declares therefore gives no row, as most calls from a binary into its library do.

The rule is about what the calling target's IR defines, not about where the callee was
written. A function of a library that the calling target's IR defines itself gives rows like
any other: an instance of a generic function, or an `#[inline]` function when the compiler
emits a copy there. Of two calls to one generic function at two types, one may have a row
and the other not. Measured: a binary that calls a library's `generic` at `u32`, which the
library itself instantiates, and at `u64` only declares `generic::<u32>` in its IR and
defines `generic::<u64>`, so only the `u64` call can give a row.

A call whose callee is only declared marks the calling file `callee-unresolved` when the
callee's symbol is a `v0` symbol whose path begins in a crate with a workspace member's name:
the crate that begins the demangled path, or, for a method of an `impl`, the crate of its type
or of its trait. This is a test of a crate's name and not of where the item was written:
crate names inside generic arguments are not looked at, and a crate outside the project that
shares a member's name is reported too. It neither catches every item written in a member
nor only those.

### Not covered

Destructor calls, which have no reference in the source to be corroborated by; dynamic
dispatch; and calls to a function the calling target's IR only declares.

## Files and the state of the project

A debug location names its file by a directory and a file name. The adapter takes the file as
a file of the project only when:

- the two make an absolute path;
- that path resolves inside the project;
- the file's bytes give the MD5 the compiler recorded for it.

So a build whose debug paths name no file of the project, as one that remaps its source
directory to `.`, gives a layer with no rows and no `skipped` entry. An empty calls layer
without `skipped` entries therefore does not show that the compiler saw no calls.

The calls build runs first, then the indexer, then the adapter compares each file the IR
names with what the compiler recorded. The project must stay unchanged while it is indexed.
A file whose bytes at the end of indexing differ from what the compiler read gives no rows,
which catches an edit that lasts. It does not catch an edit made during indexing and undone
before the adapter reads the file.

Columns are converted from the compiler's UTF-8 bytes to the snapshot's characters against
the text of the line. A column that is 0 or falls inside a character gives a site without a
column, and step 5 then gives no row.

A file that the syntax module's parser cannot read, or that begins with a byte order mark,
gives no site and no end, and is marked `parse-failed`.

## When the calls layer fails

The calls layer is optional. When it fails and the base layer succeeded, the base and syntax
layers are published as usual, the snapshot records a `failed-layer` gap for calls, and no
row and no build context of the run is kept. When the base layer fails, the engine writes no
snapshot at all (see "When it cannot index"), and the calls layer's `base-failed` is seen only
in the adapter's own `result.json`.

The situations are checked in the order of this table. The first that holds decides the code,
for the first target in build order it holds for; a later situation is not looked at, even
for an earlier target. So an output path with a comma in a project whose two targets share a
build context id gives `build-unsupported`, while two such targets whose modules say they
were optimised give `build-context-ambiguous`. The comma, the metadata, an empty selection
and a shared id are decided before anything is compiled; a base layer that fails gives
`base-failed` even when the calls build has already run.

| Situation, in the order it is checked | Code |
| --- | --- |
| the base layer failed, so no row can be made | `base-failed` |
| the adapter's output directory has a comma in its path, which the compiler's `--emit` option cannot name | `build-unsupported` |
| Cargo's metadata lacks what the selection of targets needs | `build-failed` |
| no target is selected | none: the layer succeeds, empty |
| two selected targets give one build context id | `build-context-ambiguous` |
| a selected target does not compile | `build-failed` |
| Cargo reports more than one artifact for a target, as a `build.target` naming several platforms gives | `build-unsupported` |
| Cargo reports no artifact for a target, or no IR file is at the path the adapter gave | `ir-missing` |
| the reader cannot follow an IR file, or the file is not a module of rustc for one target | `ir-unreadable` |
| a module reports itself as optimised, or names a compiler that is not a stable release | `build-unsupported` |

**A comma in the output path.** For `gosanja index` the directory the adapter writes to is
the engine's cache directory, not the snapshot's destination; for an adapter run by hand it
is its `--out`. A comma there disables the calls layer.

**A dependency missing from the local cache** is met in one of two places:

- The base layer's locked metadata command comes first. Whether it may use the network is
  your Cargo configuration: it may fetch the dependency and go on, and if it cannot, the base
  layer fails with `locked-metadata-failed`, and with it the run.
- The calls build runs offline. When it then lacks a dependency, only the calls layer fails,
  with `build-failed`, and its message says that `cargo fetch`, which needs the network,
  restores registry and git dependencies, and that a path dependency has to be there.

A project with no target to build gives an empty calls layer without failure.

## What the calls layer leaves out

What the layer omits it names per file in `skipped`: one entry per file and code, so a file
can carry several codes, once each. A snapshot shows each entry as a `skipped-file` gap.

| Code | The file named is | When |
| --- | --- | --- |
| `indirect-call` | that of the call's site | a call there goes through a function pointer or a vtable |
| `no-debug-location` | that of the function holding the call | a direct call has no debug location, or one at line 0 |
| `callee-unresolved` | that of the site | the callee is only declared in the calling module and its symbol passes the test of names above |
| `parse-failed` | the unreadable file | a site or an end lies in a file the parser cannot read, or one beginning with a byte order mark |
| `callee-not-indexed` | that of the site | the callee's body is in a file of the project and the index has no definition of its name in that file, as for a closure's or a coroutine's body, a method that a derive wrote, or a function that only the build's cfgs include |
| `uncorroborated` | that of the site | the callee's body is in a file of the project, and step 3, 4 or 5 does not hold for another reason, or the index gives a definition in that file a position the adapter cannot read |

An omission whose file is not a file of the project is not reported, and neither is an
indirect call without a site there. Calls to code outside the project are outside the layer
and are not `skipped`, except as `callee-unresolved` says.

`callee-not-indexed` and `uncorroborated` mark a file in which the compiler made at least one
call to a body in the project that the layer did not publish. They are marks per file, not
counts. The first says that the snapshot has no entity in that file such a call could name. The
compiler places a function that a macro wrote in the macro's file, and the index defines it
where the macro is called, so a function made by another file's macro has the first code too.
The second says that it may have one, and the adapter could not show which definition the call
was written in or which one it calls. A derived `clone` in a file that also has a written
`clone` is of the second kind. On ryu 1.0.23 the layer published 49 rows.
A scratch reader of the same rules, measured before the layer was finished, gave the same 49
of the 65 direct calls whose site is in the project and whose callee the calling module
defines there, and 1 736 of 1 969 on regex-syntax 0.8.12. The layer itself gives regex-syntax
0.8.12 1 736 rows; eight of them are in files whose root carries `#![no_std]` and
`#![cfg_attr(docsrs_regex, feature(doc_cfg))]`.

## What the calls layer trusts

The toolchain that rustup or your configuration selects, Cargo, and the project's build
scripts and procedural macros, which the base layer already runs. The layer is built to be
right for projects as people configure them; it does not claim to withstand a project
arranged to deceive it.

That includes a stable compiler unlocked with `RUSTC_BOOTSTRAP`, set in the environment or
in the project's Cargo configuration (`[env]`), with unstable features injected by flags
such as `-Z crate-attr`. Such a project uses what the compiler withholds from stable code and
can change code in ways its source does not show. No rule over the source can see an injected
feature, and the layer does not read Cargo configuration, so this is outside what the layer
trusts and can produce false rows.


Measurements behind the base and syntax layers, and how often each case occurs on real
crates, are in [research/rust-adapter-measurements.md](../research/rust-adapter-measurements.md).
Those behind the calls layer are in
[research/rust-call-evidence-measurements.md](../research/rust-call-evidence-measurements.md).
