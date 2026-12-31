# Adapter contract, version 0.9

An adapter is a program that knows one language ecosystem. The engine knows none: it runs an
adapter, reads the files the adapter wrote, and builds a [snapshot](snapshot.md) from them. An
adapter may be written in any language and may use any parser or compiler interface.

The conventions for paths, ranges and versions, and the rules a reader follows, are in
[README.md](README.md).

## Layers

An adapter produces up to four layers for one scope, a directory tree in one language
ecosystem. A run produces only the layers it is asked for (see [index](#index)).

| Layer | Content | File | Required |
| --- | --- | --- | --- |
| `base` | definitions, references and relationships | `index.scip`, a [SCIP](https://github.com/scip-code/scip) index | yes |
| `syntax` | bodies, visibility, qualifiers, attributes, directives and a control-flow outline | `syntax.jsonl` | no |
| `calls` | call evidence from a compiler or an equivalent whole-program analysis | `calls.jsonl` | no |
| `build` | build targets, which targets include each source file, file-level test code and build constraints | `build.jsonl` | no |

The base layer may come from an existing SCIP indexer that the adapter runs. Its document
paths must be relative to `--root`. Indexers also record the absolute project root in the index
metadata; the engine ignores it and copies no absolute path into a snapshot. An index may be
several `Index` messages written one after another, which is what scip-go and scip-typescript
produce; the engine reads them as one.

When an occurrence carries both forms of a range, the engine uses `typed_range` and ignores the
deprecated `range`; the same holds for `typed_enclosing_range` and `enclosing_range`.

## Commands

### describe

```text
<adapter> describe
```

Prints the adapter manifest as one JSON object on standard output and exits 0. It does no other
work and needs no project.

| Field | Type | Meaning |
| --- | --- | --- |
| `contract` | version | the contract version the adapter speaks |
| `name` | string | lower case letters, digits and `-` |
| `version` | string | the adapter's own version |
| `languages` | array of strings | languages it handles, lower case |
| `position_encoding` | `utf-8`, `utf-16` or `utf-32` | the unit of every column in `syntax.jsonl` and `calls.jsonl` |
| `layers` | array | the layers it can produce; always includes `base` |
| `requires` | array of `{tool, version?}`, optional | external tools it needs at run time |
| `markers` | array of strings, optional | file names whose presence in a project root marks the ecosystem, for example `Cargo.toml` |
| `selects` | array of `target` and `features`, each at most once, optional | the parts of the build that `index` lets the caller choose |

A marker is one portable file name: it matches `^[A-Za-z0-9._-]+$` and is not `.` or `..`. It
is present when `<root>/<marker>`, with links followed, is a regular file. Several markers
are alternatives. The engine uses markers to choose among installed adapters when the user
names none; an adapter without markers is used only when it is named.

How the command line finds installed adapters is described in
[docs/adapters.md](../docs/adapters.md); these rules bind it:

- It looks in each directory of `GOSANJA_ADAPTER_PATH`, then in the directory of the engine's
  executable, then in each directory of `PATH`. Of several executables with one name, the
  first found is the adapter of that name, and a later one is never looked at, even when the
  first is unusable.
- An adapter whose manifest names a contract the engine does not accept under the reader rules
  is reported and set aside before markers are matched. So when adapters of two names both
  match a root and only one of them speaks an accepted contract, that one runs.
- Two usable adapters whose markers both match a root are refused as ambiguous.
- `--adapter <name>` or `--adapter <path>` names the adapter directly; a path selects that
  executable whatever the search order would find.
- The layers asked for play no part in any of this.

### index

```text
<adapter> index --root <dir> --out <dir> [--layers <names>]
                [--target <platform>] [--features <names>]
```

Options may come in any order.

- `--root` is the scope to analyse, an absolute path. The adapter must not create, change or
  delete anything under it, and must make the tools it runs do the same, for example by
  redirecting a build directory. This rule covers what the adapter and its tools do of their
  own accord. Two things are outside it: code of the analysed project that its own build
  runs, such as a build script or a compile-time plug-in, and a destination that the
  project's or the user's own configuration gives a tool. An adapter may run such code and
  leave such configuration in force, and its documentation says which.
- `--out` is an existing empty directory, an absolute path outside `--root`. The adapter writes
  its files there and nowhere else, apart from the cache below. It may create a subdirectory
  for its own temporary files.
- `GOSANJA_CACHE_DIR`, in the adapter's environment, names a directory of that adapter's own
  where it may keep work it can use again in a later run. The engine sets it only when the
  user named a cache, to a directory for that adapter alone that lies outside `--root` and
  `--out`, and removes it from the adapter's environment otherwise. It is the one place
  outside `--out` where an adapter may write, and an adapter run without it writes nothing
  outside `--out`. An adapter may ignore it; what one keeps there and when it trusts it, the
  adapter's documentation says.
- `--layers` names the layers the run is asked for. `<names>` is a comma-separated list of
  layer names, each at most once, with no space and no empty element; it holds `base` and only
  layers the manifest lists, in any order. Without `--layers` the run is asked for every layer
  the manifest lists. The adapter does no work for a layer it was not asked for and writes no
  file of it. An adapter given a list it cannot accept exits 2 and writes nothing.
- The engine always passes `--layers`, so an adapter's default never decides what was asked.
  What it passes, the *argument*, is the *request* (the layers the user asked for, `base`
  always among them, all four when the user names none; see
  [snapshot.md](snapshot.md#manifestjson)) intersected with the layers the manifest lists, in
  the order `base`, `syntax`, `calls`, `build`. Which adapter runs is decided before, and the request
  plays no part in it (see [describe](#describe)).
- `--target` and `--features` choose the build the run shows, for a language whose files depend
  on the platform or on features, tags or flags. `<platform>` is a name the adapter defines, such
  as `windows-amd64`, and `<names>` a comma-separated list, sorted by bytes, each name once. The
  values follow the patterns of `context` below. The engine passes an option only when the user
  gave it and the manifest's `selects` lists it, and refuses a choice that is not listed without
  running `index`. Without an option the adapter decides, and must not let
  a variable of the user's shell decide for it. A value that names no build is a failed base
  layer, not another build.
- One run handles the whole scope. The engine does not run an adapter once per file.
- Standard output and standard error are free text for a human. The engine shows them and never
  parses them.

## Output directory

| File | Written when |
| --- | --- |
| `result.json` | always, when `index` exits 0 |
| `index.scip` | the base layer succeeded |
| `syntax.jsonl` | the run was asked for the syntax layer and it succeeded |
| `calls.jsonl` | the run was asked for the calls layer and it succeeded |
| `build.jsonl` | the run was asked for the build layer and it succeeded |

### result.json

| Field | Type | Meaning |
| --- | --- | --- |
| `contract` | version | as in the manifest |
| `layers` | object | one entry for each layer the run was asked for, and none for another |
| `context` | `{target, features?}`, optional | the build whose files the base, syntax and build layers show; required when the run was given `--target` or `--features` and its base layer succeeds |
| `builds` | array, optional | the build contexts actually used; reported only when the run was asked for `calls` |
| `tools` | array of `{name, version}`, optional | tools that were run |
| `inactive` | array of sites, optional | regions of indexed documents excluded from the recorded build |
| `unresolved_modules` | array of sites, optional | written module specifiers the base layer's resolver could not resolve |

Each `inactive` site is a distinct `[file, startLine, startCol, endLine, endCol]` with a
nonempty range in the adapter's coordinates. Reporting any requires `context`. A base
layer reports the same exclusions when requested alone. A region identifies code left
out by a build constraint, including the condition itself. Each region of an admitted
document becomes a base `skipped-file` gap with code `build-constraint` and the converted
range. A missing document or a position that cannot be converted counts against
`position-out-of-range` for the file. For a whole file absent from the index use
`skipped` below. An adapter reporting regions must do so consistently across builds.

An `unresolved_modules` site is `[file, startLine, startCol, endLine, endCol]` in the
adapter's coordinates. It covers the literal as written, including its delimiters. Each
site has a nonempty range and occurs once. The engine uses the sites when the base layer
succeeds, including in a base-only run. It discards sites for files omitted from the base
index. For each admitted file it converts the positions against the source, counts the sites
with unconvertible positions in the file's base `position-out-of-range` gap, and writes an
`unresolved-module` gap for each remaining site. The base layer can succeed with unresolved
modules.

`context` names the build in the form its options take: `target` matches
`^[A-Za-z0-9][A-Za-z0-9._-]*$`, and each of `features` matches `^_?[A-Za-z0-9][A-Za-z0-9_.+/-]*$`.
`features` holds what was selected beyond the adapter's defaults, sorted by bytes, each once, and
is left out when that is nothing. An adapter whose files depend on the build should report it in
every run, so that a reader knows which build a snapshot shows. The engine copies it into the
snapshot. It fails the run when an option of the user is not what `context` says.

A layer entry:

| Field | Type | Meaning |
| --- | --- | --- |
| `status` | `ok` or `failed` | |
| `diagnostics` | array of `{code, message?}`, optional | what went wrong |
| `skipped` | array of `{file, code}`, optional | files the layer was meant to cover and could not process, in whole or in part |
| `merged` | array of strings, optional, `base` entry only | global SCIP symbols whose definitions at several sites declare one entity; sorted by bytes, each once |

`code` matches `^[a-z][a-z0-9-]{0,63}$` and names a kind of problem, for example
`toolchain-missing`. `message` is free text for a human and may hold paths, process ids or
timings. Of a failed optional layer the first `code` is stored in the snapshot, on its
`failed-layer` gap. Of a layer whose status is `ok` and which the engine keeps, every distinct
`code` is stored, each as a `layer-diagnostic` gap; a layer that is missing, failed, discarded
or not requested contributes none. A `message` never is stored, so two equivalent runs give
identical snapshots. A code on an `ok` layer therefore becomes part of what a snapshot says:
give one for a condition a reader of the snapshot should know of, keep it stable, and
document what it means.

`skipped` lets a layer succeed without hiding what it left out: a source file that does not
parse, a file that is not valid text, or a file for which the layer reports some facts and had
to leave others out; the `code` says which. `file` is a path relative to `--root` and `code`
has the form of a diagnostic code. A base layer may also report
`unobserved-source` for a source path in its inventory that it cannot account for
in this index. It does not use that code for a document it indexed, a known input
it failed to analyse, or a known build constraint. The code makes no claim about
whether any project uses the file.

The base code `build-constraint` means the language leaves the file out of the build that `context` names, and another
build may include it. A reader that has a snapshot of such a build may take the file's facts from
there, so an adapter does not use the code for a file of this build that it failed to read or
analyse. What remains of `result.json` once the engine has removed
what it did not ask for (see [How the engine reads
result.json](#how-the-engine-reads-resultjson)) is checked against its schema, so a malformed
entry of a layer the engine asked for is an adapter failure whatever the layer's status. For a
layer whose status is `ok`, the engine records one `skipped-file` gap for each distinct file
and code of that layer, without opening the file. A layer that is missing, failed, discarded or
not requested contributes none.

`merged` states a fact of the language that the index cannot carry: that the definitions of a
symbol at several sites, such as a Go package's `package` clause in each of its files, declare
one entity rather than collide. For each listed symbol the engine folds the collision group into
one entity with `decls` (`snapshot.md`, entities), on the definitions it keeps after document
admission, the per-document range checks and the merging of repeated observations, and after
the syntax layer is read:

- two or more kept sites and no published syntax row at any of them: one entity with `decls`, each
  site with the body that the index's enclosing range gives it;
- one kept site: a plain definition with `def`, as without the list;
- no kept site: nothing changes; the symbol is an external, a virtual container or absent;
- a syntax row that the syntax layer publishes at a site: the list has no effect for that symbol,
  which stays a collision group with its gap. A row the syntax layer drops, and a layer it
  discards, do not count.

An adapter does not list a symbol whose definitions are distinct things, such as two `init`
functions of one Go package or the crate roots of one Rust package.

A build context:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | string | unique in this result; call evidence refers to it |
| `toolchain` | string, optional | compiler name and version |
| `target` | string, optional | target platform |
| `profile` | string, optional | for example `debug` |
| `features` | array of strings, optional | enabled features, tags or flags, sorted |

A build context states what the evidence is true for: a call observed with one feature set may
not exist with another. Only the fields above are copied into the snapshot manifest; any other
field is ignored. These values are names, not paths. `id`, `target` and `profile` may not
contain `/` or `\`. `toolchain` and each feature may contain `/`, as in Cargo's
`package/feature`, but may not be an absolute path: they may not start with `/`, `\`, `~` or a
drive prefix such as `C:\`. A build that the engine keeps (see
[How the engine reads result.json](#how-the-engine-reads-resultjson)) and that breaks this
fails the schema.

When the run is asked for `calls`, an adapter may report the build contexts it used whether the
calls layer succeeded or failed, and the engine copies them. When it is not, the adapter
reports none.

### How the engine reads result.json

The engine reads `result.json` in this order:

1. It decodes the file as JSON. A file that does not decode fails the run.
2. It compares `contract` with the contract of the manifest it accepted, and refuses a
   missing or different value before it looks at anything else. An old result is therefore refused as
   old, never for a schema error of the new reader.
3. In terms of the argument it passed, not the request: it removes every layer entry
   outside the argument, and removes `builds` unless `calls` is in the argument, since only
   call evidence refers to them. When `calls` is in the argument, `builds` are kept whether
   the calls layer succeeded or failed.
4. It removes `merged` from every entry but `base`, where it is an unknown field. It checks
   what remains against the schema, then the `base` entry's `merged`: every entry a global
   SCIP symbol, the list sorted by bytes and without repeats; then the build ids for
   duplicates. Each failure is a malformed result, whatever the base layer's status, and the
   first one found is the one reported. Then it reads the diagnostics. The engine uses
   `merged` only when the base layer is `ok`.

So once `result.json` decodes as JSON, an entry or a build the engine did not ask for, however
malformed or duplicated, can neither fail the run nor add a gap, and its diagnostics are never
shown. The engine never opens the file of a layer outside the argument. `tools` are kept,
since they describe the run. The adapter's standard output and standard error stay free text
that the engine shows, whatever they mention.

Whether a layer of the argument has an entry is not a rule of the schema but of this reading:
an optional layer passed to the adapter without an entry is recorded as failed, with detail
`no-status`, and the valid builds are kept when `calls` was passed.

The guarantee is about what the engine reads. Work that an adapter does for a layer it was not
asked for is outside it: it costs time, it can fail the run, and code of the project that
such work runs can change what the requested layers observe.

## Exit status and outcomes

A problem with the project is data, not a crash: the adapter reports a failed layer in
`result.json` and exits 0. A non-zero exit means the adapter itself could not do its job.

| Situation | Engine result |
| --- | --- |
| Manifest `contract` not accepted under the reader rules | refused before `index` is run; exit 2; nothing written |
| The user chose a target or features that the manifest's `selects` does not list | refused before `index` is run; exit 2; nothing written |
| `index` exits non-zero | adapter failure; exit 3; no snapshot published |
| `index` exits 0 and `result.json` is absent or is not valid JSON | adapter failure; exit 3; no snapshot published |
| `result.json`'s `contract` differs from the manifest's | adapter failure; exit 3; no snapshot published; refused before anything else in the file is read |
| What remains of `result.json` once the entries and builds the engine did not ask for are removed fails its schema, or repeats a build id | adapter failure; exit 3; no snapshot published |
| Base layer `failed`, without a status, or `index.scip` absent or unreadable | scope failed; exit 3; no snapshot published |
| The base layer is `ok` and `context` is not the build the user chose, or its `features` are not sorted | adapter failure; exit 3; no snapshot published |
| Optional layer not requested | snapshot published; layer `not-requested`; no gap; the adapter is not asked for it |
| Optional layer requested but not named in the manifest | snapshot published; layer `absent`; `missing-layer` gap |
| Optional layer `failed` | snapshot published; `failed-layer` gap, detail `reported-failed`, with the first diagnostic code |
| Optional layer passed to the adapter but without an entry in `result.json` | snapshot published; `failed-layer` gap, detail `no-status` |
| A layer `ok` and kept, with diagnostics | snapshot published; one `layer-diagnostic` gap for each distinct code |
| Optional layer `ok` but its file is absent | snapshot published; `failed-layer` gap, detail `file-missing` |
| Optional layer `ok` but a row fails its schema | the whole layer is discarded; `failed-layer` gap, detail `row-invalid` |

When no snapshot is published, a snapshot already at the engine's output path stays as it was.

## Anchors

Rows of `syntax.jsonl` and `calls.jsonl` point at definitions by position, not by symbol, so
that an adapter does not have to reproduce an indexer's symbol strings.

| Field | Type | Meaning |
| --- | --- | --- |
| `file` | path | relative to `--root` |
| `line` | integer | zero-based line of the definition's name token |
| `col` | integer, optional | start column of the name token, in the manifest's `position_encoding` |
| `name` | string, optional | the definition's name |

At least one of `col` and `name` is present. The engine matches an anchor against the
definitions of the base layer:

- with `col`: the definition whose name token starts exactly at `line`, `col`;
- without `col`: the only definition with the base descriptor name `name` whose name token is on `line`.

No match, or several, makes the row unusable: it becomes an `unanchored` gap and nothing is
attached. The engine never matches by nearness. An adapter that has columns should give them;
`name` alone exists for evidence that carries lines only, such as compiler debug information.

## Positions that cannot be converted

A column is converted from the adapter's unit to UTF-8 bytes against the text of its line. A
row of `syntax.jsonl` or `calls.jsonl` that holds a `body`, an outline range, a `callee`, a
`tag`, a closure `name`, a local `target` or a `site` whose position lies outside its line or
inside a character is dropped and counted in a `position-out-of-range` gap for its file;
the rest of the layer is kept, as with an occurrence of the base layer. An anchor whose
column cannot be converted matches nothing and is `unanchored`.

## syntax.jsonl

One row per definition the adapter describes, and at most one row for any definition. The
file may also hold rows tagged `"row": "test"`, `"row": "identity"`, `"row": "imports"`,
`"row": "renders"` or `"row": "impl"`.
An ordinary syntax row has no tag.

| Field | Type | Meaning |
| --- | --- | --- |
| `anchor` | anchor | the definition |
| `body` | range, optional | the whole definition, from its first token to its last |
| `visibility` | string, optional | as written in the source |
| `qualifiers` | array of strings, optional | keywords on the definition, source order |
| `attributes` | array of strings, optional | attributes, annotations or decorators directly on it, source order |
| `directives` | array of strings, optional | prologue directive strings of the file or function, in source order |
| `outline` | array of nodes, optional | control-flow outline of the body |

`body` matters when the base layer gives no extent for definitions: the engine uses it to
decide which definition a reference belongs to.

A file's directives go on its file container's row and a function's directives go on its
definition row. An adapter can record a nested function's directives on its `closure` node
when the function has no row of its own. Give the string contents as written between their
quotes, including escape spelling, empty strings and repetitions.

An outline node has `k`, `detail?`, `range`, `callee?`, `tag?`, `name?`, `target?`, `directives?`
and `children?`,
with the kinds and meanings given in [snapshot.md](snapshot.md#syntaxjsonl). These rules bind
the adapter:

- A `call` node gives `callee`, the range of the callee's name token alone: `foo` in
  `foo(bar)`, `m` in `x.m()`. Without a local `target`, the engine creates a call relation
  only when a reference of the base layer sits exactly on that range, and it labels the
  call `resolution: declared`, `mechanism: unknown`. The syntax layer says nothing about dispatch.
- When the callee is not a name, as in `make()(x)` or `(self.f)(x)`, the `call` node has no
  `callee`. An adapter never widens `callee` to an expression. The engine derives no call from
  such a node and records an `open-call` gap with the node's range.
- A `closure` node may give `name`, the non-empty range of the name token when a declaration
  directly binds the function to one name. A destructuring pattern or a reassignment carries
  no `name`. The name token may lie outside the closure's own range.
- A `call` with a non-empty, single-line `callee` may give `target` when the adapter proved
  that the callee binds to a local closure. The range must exactly match one closure's
  `name` in the same outline. The engine preserves the field as local call evidence in the
  outline, without a relation or an `open-call` gap.
- A `jsx` node spans the whole element. It has a non-empty, single-line `tag` inside that
  range, covering the name token of its opening or self-closing tag. Write the node only
  when the adapter proves that the tag resolves to a local closure. Its required `target`
  matches exactly one closure's `name` in the same outline. The engine preserves the node
  as syntax and derives no relation or gap from the node itself.
- What the adapter cannot read, it marks with an `opaque` node covering the region. Leaving the
  region out would claim that it holds nothing. When it can read part of the region, such as the
  written arguments of a macro it knows, it gives the nodes of that part as the node's children.
  They describe the source, never what an expansion makes of it.
- Nodes are nested by containment and listed in source order.
- Ranges are well-formed: a range does not end before it starts, a child node lies within its
  parent, and a `callee` lies within the `range` of its node.
- An outline covers the body of its own definition, and none of its nodes lies outside that
  body. It does not descend into a nested
  definition that the base layer knows as a definition of its own, because references there
  belong to that definition; a nested closure, which has no definition, is part of the outline.

A layer in which two rows resolve to the same definition, or in which a row breaks the range
rules above, is malformed. It is discarded as a whole, like a layer with a row that fails its
schema (`failed-layer`, detail `row-invalid`), so that the result cannot depend on the order of
the rows. The order in which these checks apply is given under
[How a layer is read](#how-a-layer-is-read).

### Identity rows

An identity row attaches source evidence to a definition the base layer already indexed.

| Field | Type | Meaning |
| --- | --- | --- |
| `row` | `"identity"` | marks this row as identity evidence |
| `anchor` | anchor with `col` | exact start of the definition's indexed name token |
| `name` | string, optional | the name the source declares |
| `key_stability` | `"positional"`, optional | the key depends on the definition's position among other declarations |

At least one of `name` and `key_stability` is present. Two identity rows resolving to one
definition discard the syntax layer. An identity row can accompany an ordinary syntax row
or a test row at the same definition. It contributes no body, outline or test evidence,
produces no published syntax row, and leaves `merged` folding to the usual rules. If folding
removes the definition row it resolved to, the evidence is dropped. The engine joins facts and
relations using base identity and applies the source name to the surviving entity at publication.

### Test rows

A test row states that a definition is test code on evidence the adapter read from the
definition itself:

| Field | Type | Meaning |
| --- | --- | --- |
| `row` | `"test"` | marks the row as a test row |
| `anchor` | anchor | the definition |
| `test` | `attribute` or `cfg` | the evidence |

- `cfg`: the definition's own conditional-compilation gate, together with the gates of what
  encloses it in its file, excludes it from every non-test compilation, and a test compilation
  read its file.
- `attribute`: the adapter proved that the definition is the language's built-in test or
  benchmark at its expansion site, read by a test-harness compilation, in a file that no
  non-test compilation the adapter observed read. An adapter that cannot prove this sends no
  `attribute`.

A test row is evidence about the entity, not a syntax property. The engine never publishes it to
the snapshot's `syntax.jsonl`, never counts it in `counts.syntax`, and never lets it decide
whether a symbol listed in `merged` folds. Adding or removing valid test rows therefore leaves
every published syntax row, every fold and every entity identity as they are. The entity's
`test` comes from it (see [snapshot.md](snapshot.md#entitiesjsonl)).

- At most one test row per definition: two test rows that resolve to one definition, through a
  column anchor and a name-only anchor for instance, make the layer malformed whatever their
  values. A test row and a syntax row for one definition are not a repetition.
- An adapter sends no test row at a site of a symbol it lists in `merged`; the engine discards
  such a row when it folds the symbol.
- A malformed or repeated test row discards the syntax layer like any bad row.
- An adapter may use the code `test-rows-incomplete` in the `syntax` entry's `skipped` to report
  that test rows of a file are missing. The code covers test rows only. If the file also lacks
  syntax rows it would otherwise have, or attributes on them, the adapter reports that under
  another code.

### Import, render and impl tokens

These rows carry exact written token ranges in the declared position encoding. A token
range has positive length and occupies one line. Coordinates precede any conversion.

| `row` | Other fields | Shape |
| --- | --- | --- |
| `imports` | `file`, `sites` | Unique per normalized relative file path. `sites` is a nonempty list of distinct token ranges in ascending order. |
| `renders` | `file`, `sites` | Unique per normalized relative file path. `sites` is a nonempty list of `{range, symbol}` pairs in ascending order by range then raw symbol, with no duplicate pair. The range names the component in an opening or self-closing JSX tag. For a member tag, use its final name token. The symbol is the exact global SCIP symbol of the value reference. |
| `impl` | `file`, `extent`, `members`, `self_type?`, `trait_type?` | Unique per (`file`, `extent`). The extent runs from the impl keyword through the closing delimiter. `members` lists the exact name tokens of directly declared members, with at least one token, sorted and unique. At least one of the two optional header tokens is present. |

Closing tags, intrinsic names, fragment delimiters and written runtime calls supply no
render tokens. The engine matches a render site to an attributed non-definition base
reference by file, range and raw symbol. A valid site without that match supplies no
role, site or gap. A type-only target at the same range retains its ordinary evidence.

All impl token ranges lie within the extent. Member ranges are strictly inside it. Header
tokens end before the first member starts and, when both are present, are disjoint.
Overlapping or nested block extents are allowed. The adapter emits these rows for written
syntax, including inactive code it can parse. The engine corroborates them against
the index before publishing a role or relation. See [snapshot.md](snapshot.md#relationsjsonl).

## calls.jsonl

One row per observation of a call.

| Field | Type | Meaning |
| --- | --- | --- |
| `caller` | anchor | the calling definition |
| `callee` | anchor | the called definition |
| `mechanism` | enum | as in [snapshot.md](snapshot.md#call) |
| `resolution` | enum | any value except `declared` |
| `site` | `{file, line, col?}`, optional | where the call was observed |
| `build` | string | `id` of a build context in `result.json` |

- A row needs no matching reference and no site: compiler-generated calls have neither.
- A `site` may be in any file under `--root`, including one the base layer does not mention,
  such as generated code. The engine reads that file through the same boundary as every other
  source, to check and convert the position. The file is listed in `files.jsonl` only when the
  row ends up in the snapshot.
- A site's `file` is a path like any other. An absolute path, or one with a `..` segment, fails
  the row's schema, which makes the layer malformed. A well-formed path that leads outside the
  root through a link, or names a missing or unreadable file, makes only that row unusable: it
  is dropped and counted in `position-out-of-range`.
- Each row stays one observation. The engine groups rows into one relation only when caller,
  callee, mechanism and resolution are all equal, and keeps one evidence entry per row.
- The engine handles a row in this order and stops at the first problem: `build` not listed in
  `result.json` (the row is dropped and counted in `unknown-build-context`); `caller` or
  `callee` not resolved (`unanchored`). A row with both problems is counted once, under
  `unknown-build-context`.

## build.jsonl

The build layer states which build targets the scope has, which targets include each source
file, which files are test code, and each file's build constraint as written. The engine joins
these facts to the snapshot's entities and files; it evaluates none of them.

Two row forms, told apart by `row`:

| Field | Type | Meaning |
| --- | --- | --- |
| `row` | `"target"` | |
| `key` | target key | unique in the layer |
| `kind` | string | lower-case word from an open set; recommended `lib`, `bin`, `test`, `bench`, `example`, `build`, `proc-macro`, `package`, `command` |
| `name` | string | the adapter's name for the target |
| `root` | `{symbol, anchor?}`, optional | the target's root: a global SCIP symbol, with an anchor when the symbol alone does not choose among several definitions |
| `required_features` | array of strings, optional | features the target needs, as the build tool reports them |
| `test` | `true`, optional | the target is built only for tests |

| Field | Type | Meaning |
| --- | --- | --- |
| `row` | `"file"` | |
| `file` | path | relative to `--root` |
| `targets` | array of target keys, optional | targets proven to include the file, sorted by bytes, distinct, at least one |
| `test` | `cfg`, `target` or `file`, optional | every compilation that read the file, as code or as text, was a test compilation; the value says on what evidence |
| `constraint` | string, optional | the file's build constraint as written, an opaque string |

A file row holds at least one of `targets`, `test` and `constraint`.

- A *target key* is 1 to 1024 bytes of UTF-8 without whitespace or control characters, in which
  `%` appears only before two upper-case hex digits; an adapter escapes `%`, whitespace and
  control characters that way. A reader must not parse a key.
- A root's `anchor` uses the manifest's `position_encoding` and matches as described under
  [Anchors](#anchors), except that it must resolve to a declaration of an entity with the root's
  symbol.
- `targets` proves inclusion and claims no exclusion. When another target may include the file
  too, the adapter lists the file in the build entry's `skipped` with code
  `targets-incomplete`. When it could not establish any target for the file, the row has no
  `targets` and the file is listed with code `target-unknown`; a file with no other fact gets
  only the skip. A file whose build constraint cannot be read is listed with
  `constraint-unreadable`.
- The adapter writes build facts and skips only for documents of its own base layer.

## How a layer is read

The engine reads an optional layer in phases, each over all rows, so that the outcome does not
depend on the order of the rows.

1. **Shape.** Every row must pass its schema and, in `syntax.jsonl`, the range rules. One
   failing row discards the layer (`row-invalid`). Test and identity rows pass this phase,
   phase 3 and phase 4 separately for each row type. Test rows also pass phase 5. Phase 6
   applies to ordinary syntax rows.
2. **Build contexts**, `calls.jsonl` only. A row naming a build context that `result.json`
   does not list is dropped and counted in `unknown-build-context`.
3. **Anchors.** A row with an anchor that does not resolve is dropped and recorded as
   `unanchored`.
4. **One row per definition**, `syntax.jsonl` only. If two of the remaining rows resolve to
   the same definition, the layer is discarded (`row-invalid`).
5. **Positions.** A remaining row with a position that cannot be converted, or a call site
   whose file cannot be read inside the root, is dropped and counted in
   `position-out-of-range`.
6. **Extent**, `syntax.jsonl` only. Every node, closure `name` and local call `target` of a
   remaining row's outline must lie within the body of the row's definition as the snapshot
   records it: the body the base layer gives, and the row's own `body` only when the base
   layer gives none. A row that falls outside it discards the layer (`row-invalid`).
   A definition with no body from either source is not checked.

Import, render and impl rows take part in phase 1, including geometry and duplicate wire key checks
even for files omitted from the base layer. They participate in no anchor or body check.
After ordinary syntax validation succeeds, the engine drops token rows for files the base
layer did not admit, with one syntax `unknown-file` gap per path. It converts every range
in each remaining row and drops a row with any nonconvertible position, counting the row
once in `position-out-of-range`. They add no files and are absent from snapshot
`syntax.jsonl` and its count. The engine joins valid tokens after definition folding.

A discarded layer contributes nothing but its one `failed-layer` gap: no rows, no bodies, no
file rows, none of the gaps that an earlier phase recorded for it, and no `skipped-file` gap.

The build layer is read after the syntax layer's phases and the folding of `merged` symbols,
on the entities and sites the snapshot keeps, in its own phases:

1. **Shape** (terminal). Every row passes its schema; a file row's `targets` is sorted by bytes
   without repeats; every `root.symbol` is a global SCIP symbol; every key fits the key grammar.
   A failure discards the layer (`row-invalid`).
2. **Keys** (terminal). Target keys are unique; every key a file row names is a target of the
   layer; a file appears in at most one file row; no file has both a row with `targets` and a
   `target-unknown` skip; no file has a `targets-incomplete` skip without a row with `targets`;
   every file row without `targets` has a `target-unknown` skip. A failure discards the layer
   (`row-invalid`).
3. **Roots** (per row). A root's anchor is converted to UTF-8 byte columns first; a conversion
   that fails leaves the target without its entity and without the anchor, with an
   `unresolved-root` gap. A root with an anchor resolves to the entity whose kept declaration of
   the root's symbol sits at the anchor, even when only one entity with that symbol survives; a
   root without an anchor resolves to the one entity with its symbol. Anything else leaves the
   target without its entity, with an `unresolved-root` gap. A target without `root` has no
   entity and no gap.
4. **Files** (per row). A file row or skip whose `file` is not a document the base layer
   admitted is dropped, and recorded once per file as an `unknown-file` gap; such a skip gives
   no `skipped-file` gap.

## Worked examples

**A call with arguments.** For `render(empty(x), y)` inside `fn page`, the syntax layer reports
two `call` nodes, one with `callee` on `render` and a child with `callee` on `empty`. `x` and
`y` are not callees. The snapshot gets `call` relations from `page` to `render` and to `empty`,
both `declared`; references to `x` and `y`, if they are not locals, stay `ref`.

**A call through a call.** For `make()(x)` inside `fn page`, the syntax layer reports an outer
`call` node without `callee` and, nested in it, a `call` node with `callee` on `make`. The
snapshot gets a `declared` call from `page` to `make` and an `open-call` gap over the outer
call. If the calls layer knows what the outer call reaches, it reports that as a row of its
own, and the relation and the gap stand side by side.

**A method on an interface.** For `s.Write(p)` where `s` has interface type, the base layer
binds `Write` to the interface's method. The syntax layer yields a `declared` call to that
method. If the calls layer knows that `File.Write` is what can run because `File` is converted
to the interface somewhere in the build, it adds a row to `File.Write` with
`mechanism: dynamic`, `resolution: coercion-filtered`. Both relations are kept.

**A conversion in Go.** For `score := int(meter.Double(int32(n)))` inside `func Flow`, the Go
adapter reports one `call` node, with `callee` on `Double`. `int(…)` and `int32(…)` are
conversions: Go writes them like calls, but they call no declaration, and the index records no
occurrence on the type name that could close the call. A builtin such as `len(s)` or
`append(s, v)` is the same. The Go adapter reports no node for either, so the snapshot gets a
`declared` call from `Flow` to `Double` and no `open-call` gap at the conversions. This is the
Go adapter's reporting policy for what a call node is in Go's grammar; `call` keeps its meaning
for every adapter.

**Scheduling and dispatch together.** For Go's `go x.M()` the calls layer reports the dispatch,
`mechanism: dynamic`. The scheduling is syntax: the outline holds a `spawn` node with the `call`
node inside it.

**No call token.** A value dropped at the end of a Rust function calls its `Drop`
implementation. The calls layer reports caller, callee, `mechanism: drop`,
`resolution: direct`, a `build`, and no `site`.

**Two builds.** The same call observed with and without a feature is two rows with different
`build` values. The snapshot holds one relation with two evidence entries.

**A file that does not parse.** A syntax layer that cannot parse `src/broken.rs` still reports
every other file, sets its status to `ok` and lists
`{"file": "src/broken.rs", "code": "parse-failed"}` under `skipped`. The snapshot records a
`skipped-file` gap for that file and layer.

**An unreadable macro.** A Rust adapter that does not expand macros reports an `opaque` node
over the body of `select! { … }`. The snapshot records an `opaque-region` gap there. Over
`assert_eq!(f(), 1)`, whose arguments it can tell, the node can hold the `call` of `f`, and the
gap stays.
