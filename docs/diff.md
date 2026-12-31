# Comparing two snapshots

A row of a diff says that one snapshot holds a statement and the other does not. It never says
that the code changed. A snapshot that observed less, because a file was skipped, an anchor did
not resolve or a position could not be converted, lacks statements for that reason and says so
in its gaps, so the manifest of a diff gives each side's gap counts per kind and its layer
states beside the rows. Read a row as a difference between two records of the code, and weigh
it with those counts.

Compare snapshots that one build of the engine and of the adapter made. A snapshot names the
engine and the indexer that wrote it (`tool` and each scope's `indexers` in `manifest.json`),
and another release can name, find or attribute the same code differently; set against each
other, two such snapshots differ in rows that say nothing about the code. To compare two
revisions of a project across releases of gosanja, index both revisions again with one build.

The format is specified in [spec/diff.md](../spec/diff.md). This page says how to use it and
what it does not claim.

## The command

```sh
gosanja diff <old> <new>
gosanja diff <old> <new> --out <dir>
```

Without `--out` the command prints a [summary](#the-summary) and writes no file. With it, the
command writes the diff and prints nothing on standard output.

Two snapshots of different builds, such as `linux-amd64` and `windows-amd64`, are compared like any
two. What only one of the builds has is then among the differences, though the project did not
change. A line in the summary, or on standard error with `--out`, says so when both snapshots
record their build.

`<old>` and `<new>` are snapshot directories, as `gosanja index` writes them, or snapshot
bundles (`.gj`). Both must be of a snapshot schema the engine reads (0.11 or 0.9 for one scope,
0.12 or 0.10 for several), and each must pass `gosanja validate`; the diff checks this itself, without the
sources, before it writes anything.

| Exit | When |
| --- | --- |
| 0 | the summary was printed or the diff was written, whatever they hold |
| 2 | a usage error; an input of another schema version, a comparison bundle, or an ordinary snapshot with no scope or several; an output path that is not allowed (below) |
| 3 | an input that fails validation, with its first diagnostic; a file system failure |

## The summary

The summary answers which files now depend on which others, and which no longer do. `fixtures/diff-basic`
gives:

```text
files: 1 added, 0 removed
entities: 9 added, 4 removed, 6 changed
gaps: 4 -> 5 (skipped-file 2 -> 3)
not compared: build, calls

file dependencies added: 1
  src/lib.rs
    src/bin/extra.rs:2 (new file)

file dependencies removed: 0
```

A file depends on another when a recorded reference (`ref`) in it reaches a definition in the
other. The dependencies are grouped by the file they reach. Each line below it is one file with
such a reference and the line of the first, or of the first outside tests when there is one. So
40 references from one file to another are one line. Calls are not counted beside the references
they are made with.

- **Tests.** A dependency that only tests have is listed apart, by the test marks of files and
  entities. When a dependency is in both snapshots, but in one of them only in tests, it is
  listed as added or removed with that note. `seen in tests only` says that other code in the
  file may use the dependency too, in a reference the snapshot lacks or could not link. Where
  the two snapshots have different syntax or build layers for a file, they mark tests
  differently, and the summary says that it does not tell tests apart.
- **Missing facts.** A dependency is `possibly added` or `possibly removed`, with the reason,
  when the snapshot without it may have missed it. That is so when this snapshot
  - could not read one of the files or place a position in it, or did not index its scope;
  - has an import without a module in the file, a reference to a name that several scopes
    declare, or more references without an owner than the other snapshot;
  - has a definition of the name in each of several files; or
  - shows the dependency in tests only, and the other snapshot lacks test marks of the files.

  The first line counts files in the same way.
- **What is not listed.** The summary gives two numbers for each side: references to a name of
  this project that has no definition file or several, such as a Go package, and references
  without an owner, such as a Go import in a snapshot made by release 0.9 or older, together with
  imports without a module. Added and removed speak of the recorded references. Where the number
  of references without an owner did not grow, a dependency may still be among them. Weigh the
  gap counts as well: an `opaque-region` or a `layer-diagnostic` gap does not hold a dependency.
- **Moves.** A file that moved is a removed and an added file, with its dependencies.

The text is for reading and may change. A program should read the files that `--out` writes, or
the report of `gosanja structure check --previous <old> --format json`.

## What it writes

| File | Holds |
| --- | --- |
| `manifest.json` | both inputs (schema, project name, adapter, the build shown, layer states, builds, row counts, gap counts per kind), the candidate weights, row counts of the diff, the packages reached on one side only, and `not_compared` |
| `entities.jsonl` | entities `added`, `removed`, `changed` (with the properties that differ) or `rekeyed` |
| `externals.jsonl` | externals `added`, `removed` or `rekeyed` |
| `relations.jsonl` | relations `added` or `removed` |
| `candidates.jsonl` | removed and added entities that may be the same thing, ranked, with the evidence |

An entity or external is named by `old`, its key in the old snapshot, and `new`, its key in
the new one; one is absent when it is on one side only. The same two inputs always give the
same bytes.

## What counts as the same thing

Two rows are the same thing only when the pairing rules of [spec/diff.md](../spec/diff.md) pair
them: by their symbol, by their symbol under a package version that moved on, or, for members
of a collision group, by their file. Equal key text is not
identity. A key such as `cargo:pair:lib/f().` can name version 1.0.0 of a function in one snapshot
and version 2.0.0 in the other. In `fixtures/diff-basic` the package `pair` is reached in both
versions on each side, so its change of version is a change of dependency: the diff reports a
removed and an added row for that `f`. Had each side seen one version of `pair` only, the two
rows would pair, as a dependency that moved on.

A row that the rules do not pair is reported as removed or added. That is noise, never a false
statement: the diff states what the two snapshots establish and nothing more.

**A new collision.** When a second definition of a symbol appears, the symbol's key names a
collision group in the new snapshot. The diff then shows the old definition as removed and the
group and its members as added. A reference to the symbol is removed as a reference to the
definition and added as one to the group, and a relation that left the definition is removed
from it and added from a member.

**Members of a collision group** pair only within one file. While its digest is the same on both
sides, they pair by kind and position. In a changed file, a group's only member of a kind pairs
with the other side's only member of that kind; where there are several, they are removed and
added with their relations.

**A package in several files.** An entity declared at several sites (`decls`, see
[spec/snapshot.md](../spec/snapshot.md)) and a plain definition of the same symbol share the
definition variant, so a Go package that goes from one file to two, from two to one or from two
to three is the same entity on both sides: its sites changing gives no entity row. `file` and
`lines` are compared only when both sides have `def`, so they are not compared for it. It is
never a rename candidate, on either side. When it is added or removed, its row has no `file`, as
a group's row has none.

**One project.** Pairing assumes that both snapshots describe one project, at two moments.
That is yours to know: the engine cannot check it, because `project.name` is only a display
name. A diff of two unrelated projects is written all the same, and its pairs mean nothing.

## Candidates

The diff keeps removed and added definitions or collision groups as separate rows.
A row of `candidates.jsonl` shows a possible match and its weighted score. The score
uses six features (name, file, parents, size, outgoing and incoming relations), each
a number from 0 to 1 000 000. At most three candidates at or above the threshold in
the manifest are written for a removed definition or group. Groups compare with
groups of the same member kind and combine evidence from their members.

Candidates are suggestions. A removed definition with nothing corresponding to it can still have
candidates: two short functions in one file score above the threshold on file, parents and size
alone. Check a candidate against the code before you rely on it.

## What is not compared

`not_compared` in the manifest lists the comparisons the diff did not make. Whether the syntax
layer and the calls layer are each compared follows from their states on the two sides, which
the manifest also gives:

| Old side | New side | Compared |
| --- | --- | --- |
| `present` | `present` | yes; for calls, only when both sides were built with the same build contexts |
| `not-requested` | any | no |
| any | `not-requested` | no |
| `present` | `absent` or `failed`, or the reverse | no |
| `absent` or `failed` | `absent` or `failed` | yes, with nothing to compare; the word is not listed |

A layer that one side did not ask for (`gosanja index --layers`, see
[adapters.md](adapters.md#choosing-layers)) is therefore left out even when the other side has
it. What a comparison left out covers:

- `syntax`: syntax properties (visibility, qualifiers, attributes, outline), syntax calls,
  and impl header links. Syntax-derived import sites are compared under their base
  reference roles. Import roles supplied by an indexer still participate in the diff;
- `calls`: the calls from that layer.
- `build`: targets and file build facts, when either side has the build layer present.
- `test`: entity and file test marks, when either side has any.

Excluded comparisons produce no rows. Excluded calls are also left out of the candidates'
`outgoing` and `incoming` features and of the package lists.

### Snapshots made with and without the syntax layer

One effect is not covered by `not_compared`. Where the index gives a definition no extent, an
adapter's syntax layer can supply its body, and bodies decide which definition owns a
reference. Those references come from the base layer and are compared whatever the state of
the syntax layer, so two snapshots of unchanged code, one with such a syntax layer and one
without it (not requested, absent or failed), can differ:

- a reference can belong to another definition, or to none: where the syntax layer supplied
  the only body that holds it, the snapshot without it records the reference as unattributed
  (an `unattributed-references` gap), and its relation is gone from the rows, from the
  candidates' `outgoing` and `incoming` features and from the package lists;
- a syntax body that crossed a body of the index set both aside (`overlapping-bodies`);
  without it the index's body can own references again, unless another overlap or an inner
  body takes them;
- a candidate's `size` is 0 when either definition has no body, so a missing body can change a
  score or drop a candidate below the threshold, whatever its relation features.

A syntax layer can also decide whether a symbol the adapter lists in `merged` is folded: for a
symbol that otherwise meets the folding rules, a syntax row published at one of its sites keeps
it a collision group. Two snapshots of the same
index, one with such a row and one without it, then show a group with members on one side and
one entity with `decls` on the other, and the diff reports the removed and added rows that
change implies. The Go adapter sends no syntax row at the sites it lists, so its snapshots fold
the same way with and without the syntax layer.

The Rust adapter's syntax layer supplies no `body`, so every body in its
snapshots comes from the index, and leaving out its syntax layer changes syntax properties and
declared calls, which are then not compared, and the gaps the syntax layer reports, such as
`open-call` and `opaque-region`, which changes that side's gap counts in the diff's manifest.

A gap count also depends on the engine that wrote the snapshot. An engine from before
`overlapping-bodies` became one row for each set of entities wrote one row for each pair, so
two snapshots of one source by the two engines differ in that count and in nothing the diff
compares. A snapshot with a row of three or more entities is read only by an engine that
writes such rows, since `diff` validates its inputs.

## Inputs and the output

Both inputs must stay unchanged while the command runs. The diff reads each of them table by
table; a snapshot that another run replaces meanwhile is outside what a diff guarantees.

The output path follows the rules of a snapshot's (see [spec/snapshot.md](../spec/snapshot.md),
Publication), with these differences: it may not be, contain or lie inside either input, after
links are resolved; and an existing directory there is replaced only when it is an earlier diff.
A snapshot at the output path is refused, as a diff at a snapshot's output path is.

## An example

`fixtures/diff-basic` holds two versions of one small crate with one case of every kind of
change; [fixtures/diff-basic/NOTE.md](../fixtures/diff-basic/NOTE.md) lists them. From the root
of this repository:

```sh
cargo run -q -p gosanja -- diff fixtures/diff-basic/old/expected \
    fixtures/diff-basic/new/expected --out /tmp/gosanja-diff-demo
grep '"changed"' /tmp/gosanja-diff-demo/entities.jsonl
grep 'wander' /tmp/gosanja-diff-demo/candidates.jsonl
```

The six changed entities are the crate root, which grew, a function that gained a call, one
that grew, one whose visibility changed and two other modules that grew, the second of them a
member of a collision group:

```text
{"change":"changed","old":"cargo:diff-basic:lib/","new":"cargo:diff-basic:lib/","properties":{"lines":{"old":49,"new":57}}}
{"change":"changed","old":"cargo:diff-basic:lib/caller().","new":"cargo:diff-basic:lib/caller().","properties":{"outline":{"old":{"call":1},"new":{"call":2}}}}
{"change":"changed","old":"cargo:diff-basic:lib/grows().","new":"cargo:diff-basic:lib/grows().","properties":{"lines":{"old":3,"new":5}}}
{"change":"changed","old":"cargo:diff-basic:lib/hidden().","new":"cargo:diff-basic:lib/hidden().","properties":{"visibility":{"new":"pub"}}}
{"change":"changed","old":"cargo:diff-basic:lib/util/","new":"cargo:diff-basic:lib/util/","properties":{"lines":{"old":3,"new":7}}}
{"change":"changed","old":"cargo:diff-basic:shared/crate/~1","new":"cargo:diff-basic:shared/crate/~2","properties":{"lines":{"old":3,"new":4}}}
{"old":"cargo:diff-basic:lib/wander().","new":"cargo:diff-basic:lib/inner/meander().","rank":1,"score":824285,"name":714285,"file":1000000,"parents":500000,"size":1000000,"outgoing":1000000,"incoming":1000000}
{"old":"cargo:diff-basic:lib/wander().","new":"cargo:diff-basic:lib/added().","rank":2,"score":630000,"name":500000,"file":1000000,"parents":1000000,"size":1000000,"outgoing":0,"incoming":0}
{"old":"cargo:diff-basic:lib/wander().","new":"cargo:diff-basic:lib/width().","rank":3,"score":579999,"name":333333,"file":1000000,"parents":1000000,"size":1000000,"outgoing":0,"incoming":0}
```

`wander` was moved into the module `inner` and renamed `meander`. The diff reports it as removed
and `inner/meander` as added, and ranks `meander` first among its candidates. Its name is close,
and it has the same caller and refers to the same `Sub` implementation, which is what
`incoming` and `outgoing` measure. The two unrelated new functions after it score on sharing
the file, the parents and the size. That ranking is evidence for a reader, not a decision.
