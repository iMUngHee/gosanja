# gosanja specifications

These documents define the normative interfaces of gosanja.

| Document | Interface | Version |
| --- | --- | --- |
| [snapshot.md](snapshot.md) | the snapshot the engine writes | schemas 0.11 and 0.12 |
| [snapshot-bundle.md](snapshot-bundle.md) | source and structure attachments and snapshot/comparison transport | source-set 1.0, bundle profiles 1.0 and 1.1 |
| [adapter-contract.md](adapter-contract.md) | what an adapter program is given and must produce | contract 0.9 |
| [diff.md](diff.md) | the differences between two snapshots that `gosanja diff` writes | diff schemas 0.12 and 0.13 |
| [structure.md](structure.md) | the JSON reports and exit codes of `gosanja structure` | structure report schemas 0.1, 0.2, 0.3 and 0.4 |

The JSON Schemas under [schema/](schema/) define the shapes of files and command reports.
Where a document and a schema disagree, report the defect. Until it is fixed the schema
decides the shape and the document decides the meaning.

A snapshot change that affects the in-tree viewer reader or its tests updates them in the
same commit as the specification, schemas, goldens and changelog.

## Conventions shared by all interfaces

- Text is UTF-8 with LF line endings. A `.jsonl` file holds one JSON object per line, no blank
  lines, and ends with a newline. An empty table is an empty file.
- A path is relative, uses `/` as its separator, and has no empty, `.` or `..` segment.
- A range is `[startLine, startCol, endLine, endCol]`. Lines and columns are zero-based and the
  end is exclusive. In a snapshot, columns count UTF-8 bytes. In adapter output, columns count
  the unit the adapter declares, and the engine converts them.
- An interface version is `major.minor`, two non-negative integers. Structure reports
  encode the version as an integer `format-version` with a documented mapping.
- Field order in a JSON object carries no meaning. The file writers use the order
  specified in their interface documents. Structure reports use a deterministic
  serialization order without requiring an order for readers.

## Interface and release versions

| Version | Where it is recorded | Governs |
| --- | --- | --- |
| gosanja release | the workspace package version, semver | the command line and the Rust API |
| snapshot schema | `schema` in `manifest.json` | the eight graph files |
| source-set schema | `schema` in `sources.json` | the declaration and original bytes keyed by digest |
| bundle schema | `schema` in `bundle.json` or `comparison.json` | the archive profile, member names and envelope |
| adapter contract | `contract` in an adapter's manifest and `result.json` | `describe`, `index` and every file an adapter writes |
| diff schema | `schema` in a diff's `manifest.json` | every file of a diff |
| structure report schema | `format-version` in a JSON report, 4 with a `no-cycles` rule, 3 for composite inputs, 2 for ordinary checks and 1 for ordinary explanations and archived checks | `structure` JSON and command exit codes |
| structure timings | `format-version` in the timing record, 1 | `--timings` diagnostics on stderr |

A release may change without any interface changing, and the reverse. A diff records the
schema of the two snapshots it compares. The implemented profiles determine which schemas
can be read together.

## Change classes

| Change | Class |
| --- | --- |
| Add an optional field | minor |
| Add a value to a closed enumeration | minor |
| Remove a field, change its type or meaning, or make an optional field required | major |
| Remove or rename a value of a closed enumeration | major |
| Change a sort order, an escaping rule, the key format or an exit code's meaning | major |

While the major version is 0, a minor change may also break compatibility. The changelog says so
for each such change.

The composite profiles were classified this way:

- **Snapshot schema 0.10, now 0.12.** Scope identifiers and explicit file ownership
  are required, and keys carry a scope frame. The new profile uses a minor
  version under major 0 and keeps the other profile, 0.9 and now 0.11.
- **Diff schema 0.9, now 0.13.** Comparisons that include composite input
  require coverage by scope and use scoped keys. Two ordinary inputs keep
  the other profile, 0.8 and now 0.12.
- **Bundle profile 1.1.** This minor identifies a bundle with composite
  graph payloads. The source-set format stays at 1.0.
- **Structure report schema 0.3.** Wire revision 3 identifies composite
  inputs and records their manifest scope and coverage. Existing wire
  revisions retain their layouts and exit semantics.

Other current profiles were classified this way:

- **Structure report schema 0.4.** The closed kinds of a rule and of a violation gain
  `no-cycles` and `cycle`, and such a violation has `members` (minor). A report without that
  rule keeps its revision and layout. The declaration of a structure attachment gains the
  value 4 for `report-version`.
- **Adapter contract 0.9, snapshot schemas 0.11 and 0.12, `unobserved-source`.**
  The code of a skipped file is open. An earlier reader can treat this
  advisory code as loss of base facts. No fields or status meanings change.

- **Adapter contract 0.9.** The manifest gains the optional `selects`, `index` the options
  `--target` and `--features`, which the engine passes only to an adapter that lists them, and
  `result.json` the optional `context` and `inactive` sites (minor). The code
  `build-constraint` of a skipped file has a meaning that readers act on. A symbol in
  `merged` is one entity also when the index gives its sites an extent, where an engine
  of 0.8 kept a collision group. The engine requires a 0.9 adapter, which has nothing
  else to change.
- **Snapshot schemas 0.11 and 0.12.** A scope gains the optional `context`, the build
  that its layers show. A base `build-constraint` can carry the range of an inactive
  region (minor). A site in `decls` can have the `body` and `body_src` that a `def` can
  have, and owns references as a definition's body does. A reader of 0.9 would refuse
  these fields, so under major 0 this is breaking. A reader of 0.11 and 0.12 reads 0.9
  and 0.10 too, which have neither.
- **Diff schemas 0.12 and 0.13.** A side gains the optional `context` and its `schema` can be any
  of 0.9 to 0.12 (minor under major 0). They replace 0.10 and 0.11, and neither side reads the
  other's.
- **Adapter contract 0.8 and snapshot schema 0.9.** The closed outline kind enumeration
  gains `jsx`, a JSX element with a `tag` token and a `target` naming a local closure in
  the same outline (minor). The engine requires a 0.8 adapter and a 0.9 snapshot.
- **Diff schemas 0.10 and 0.11.** They replace 0.8 and 0.9, for two ordinary inputs and for a
  comparison with composite input. In a changed file, the only member of a kind that a collision
  group has there on each side is a pair, where it was a removed and an added row. The fields are
  the same. A reader that derives the pairs again would find other rows in a diff of the earlier
  rule, so neither side reads the other's (minor under major 0).
- **Snapshot schemas 0.9 and 0.10, a container and its only child of one extent.** The child
  owns the references that were unattributed before, and the pair has no `overlapping-bodies`
  row. Fields, values and what a row says are the same, so the versions stay. A reader of 0.10
  that recomputes owners across scopes by the earlier rule refuses such a reference as
  `cross-scope-reference`; the changelog names the releases.
- **Adapter contract 0.8 and snapshot schemas 0.9 and 0.10, children of an `opaque` node.** The
  schemas always allowed them; the documents now say what they mean, so the versions stay. A
  reader that takes every `opaque` node for a leaf misses the calls below it.
- **Adapter contract 0.8 and snapshot schemas 0.9 and 0.10, `test-rows-incomplete`.** Codes of
  skipped files are an open set, and this one tells a reader more than an unknown code does, so
  the versions stay. A reader that does not know it treats the file as it treats any skipped
  file.
- **Structure report schema 0.3, a reader that closes standard output.** The status is then that
  of the whole report, where it was 3. Each status means what it meant: 0, 1 and 4 are verdicts,
  and 3 is a run without one, so the versions stay.
- **Structure report schema 0.1.** Initial minor publication of the existing JSON
  and exit codes as a normative contract. The wire revision remains integer 1.
  The [structure report](structure.md) documents the compatibility boundary
  with experimental writers that also use 1.

Previous changes:

- **Diff schema 0.8.** A side's `schema` is 0.9 (minor under major 0). The existing
  outline count map can include `jsx`. A 0.8 reader refuses a 0.7 diff.
- **Adapter contract 0.7.** A `closure` node can carry its binding's `name` range, a `call`
  can carry that range as its local `target`, and `syntax.jsonl` accepts tagged identity and
  render rows with exact value symbols. The result can carry unresolved module sites (minor).
  The engine requires a 0.7 manifest and result.
- **Snapshot schema 0.8.** A `closure` node can carry its binding's `name` range, a `call`
  in the same outline can record it as its local `target`, and a definition can carry
  `name_src` and `key_stability`. References can carry the `render` role, and gaps can be
  `unresolved-module` (minor). An adapter
  may now supply the entity's `name`,
  which used to be the unescaped last descriptor of its symbol. This changes the field's
  meaning under major 0. A 0.8 reader requires a 0.8 snapshot.
- **Diff schema 0.7.** A side's `schema` is 0.8, added and removed entities can carry
  `key_stability`, reference changes can carry `render`, and the sides can count
  `unresolved-module` gaps (minor). It reads snapshot 0.8
  inputs only, so a 0.7 reader refuses a 0.6 diff.

- **Adapter contract 0.6.** Unchanged in shape. The engine now stores the diagnostic codes
  of a layer that is `ok`; an adapter has nothing to change.
- **Snapshot schema 0.7.** `layer-diagnostic` is a value added to the closed enumeration of
  gap kinds (minor), and `scope` and a `src` naming `base` may appear on it. The `keys` of an
  `overlapping-bodies` gap held exactly two entities and now hold two or more, a change of
  the field's meaning for that kind. A 0.7 reader requires a 0.7 snapshot, so under major 0
  this is breaking.
- **Diff schema 0.6.** A side's `schema` is `0.7` and its `gaps` may count the new kind. It
  reads snapshot 0.7 inputs only, so a 0.6 reader refuses a 0.5 diff.

- **Adapter contract 0.6.** `syntax.jsonl` gains two optional tagged forms for import and
  impl tokens. A 0.6 engine requires a 0.6 adapter manifest and result.
- **Snapshot schema 0.6.** Adds `syntax_import_sites` on references, two impl relation
  kinds and the `ambiguous-impl` gap. A 0.6 reader requires a 0.6 snapshot.
- **Diff schema 0.5.** Adds the two impl relation kinds and projects base reference roles
  when syntax is excluded. It reads snapshot 0.6 inputs and writes 0.5 diffs.

Earlier versions:

- **Adapter contract 0.5.** A fourth optional layer, `build`, with its own file `build.jsonl`,
  its `result.json` entry and its `--layers` name, and test rows in `syntax.jsonl`
  (`"row": "test"`), which the engine never publishes as syntax. Both are additions, but an
  engine of 0.5 passes `build` by default and reads test rows, so under major 0 it refuses a 0.4
  manifest and a 0.4 `result.json`.
- **Snapshot schema 0.5.** An eighth file, `targets.jsonl`; `files.jsonl` rows gain `targets`,
  `test` and `constraint`; entities gain `test`; a scope's `layers` gains `build`; `counts` gains
  `targets`; gaps gain the kinds `unresolved-root` and `unknown-file` and the fields `target`
  and `scope`, and `skipped-file` may name `build`. A reader of 0.4 would not expect the eighth
  file or the new layer, so under major 0 this is breaking.
- **Diff schema 0.4.** `not_compared` gains `build` and `test`, and each side's `layers` gains
  `build`. It reads snapshot 0.5 inputs only, so a 0.4 reader refuses a 0.3 diff.

- **Adapter contract 0.4.** The `base` entry of `result.json` gains an optional `merged`, the
  symbols whose definitions at several sites declare one entity (minor). An engine of 0.4
  checks the list whatever the base status and refuses a malformed one; under major 0 it
  refuses a 0.3 adapter, and an adapter of 0.3 that lists nothing would otherwise be read
  unchanged.
- **Snapshot schema 0.4.** An entity may carry `decls` instead of `def`: one entity declared at
  several sites, where 0.3 wrote a collision group with members and a `symbol-collision` gap.
  The field is optional, but a reader that assumes every non-group, non-virtual entity has
  `def` reads it wrongly, so under major 0 this is stated as breaking.
- **Diff schema 0.3.** An `added` or `removed` entity row for an entity declared at several
  sites has no `file`, as a group's row has none; 0.2 required `file` on every such row but a
  group's or a virtual container's. A reader of 0.2 would refuse the row, so the minor rises,
  breaking under major 0: a 0.3 reader refuses a 0.2 diff. It reads snapshot 0.4 inputs only.
- **Adapter contract 0.3.** `index` takes `--layers`, and `result.json` holds entries only for
  the layers the run was asked for. These are additions an adapter of 0.2 does not honour, so
  the minor rises, and the change breaks compatibility: an engine of 0.3 refuses a 0.2 adapter.
  An adapter reports build contexts only when it was asked for `calls`; when it was, an
  adapter may report the contexts it used whether the calls layer succeeded or failed, as
  under 0.2. This narrows when the field may appear and is part of the same minor.
- **Snapshot schema 0.3.** `not-requested` is a value added to the closed enumeration of the
  `syntax` and `calls` states (minor). `builds` keeps its meaning, the build contexts the
  adapter reported, but the engine now copies only those reported in a run that passed
  `calls`, so a snapshot of an adapter that reports contexts without offering calls has none.
  A reader sees no new meaning, only fewer rows in that case; under major 0 this is stated as
  breaking.
- **Diff schema 0.2.** The snapshot state it copies gains the value (minor), and the comparison
  rule gains one exclusion, a side whose layer is `not-requested`, which no input of diff 0.1
  could trigger.
- **Rust API**, governed by the release. `LayerState` gains a variant, which breaks an
  exhaustive `match` downstream; the migration is to add the arm. `Described::run` keeps its
  signature and asks for all known layers, as before; a new method takes the request. The
  release version is raised when a release is cut, not with the interface change.

## What a reader must do

These rules bind the engine when it reads adapter output or a snapshot, and any program that
reads a snapshot or a diff.

1. Ignore fields it does not know.
2. While the writer's major is 0: accept only its own minor. Refuse anything else before doing
   any work.
3. From major 1: refuse a different major. Accept a writer minor at or below its own in full.
   For a newer writer minor, skip every row that holds an unknown value in a closed enumeration,
   and count the skipped rows.
4. A row that depends on a skipped row is skipped and counted as well: a relation whose endpoint
   was skipped, an entity whose parent or group was skipped. A reader never keeps a dangling key.
5. Rule 3 comes before any other treatment of a malformed row. A row that fails its schema only
   because of an unknown enumeration value under a newer minor is skipped, not treated as
   malformed. A row that is malformed in any other way is handled as the interface says, which
   for adapter output means discarding the layer.

The engine implements rules 2 to 5 in one function, `gosanja_schema::compat`.

**Explicit backward reader profiles.** The composite snapshot 0.12 reader also implements
snapshots 0.11, 0.10 and 0.9. The scoped diff 0.13 reader also implements diff 0.12. Each reader
selects the declared profile before applying its checks. The ordinary indexing and comparison
routes still write their own profile. These are named exceptions to rule 2. They introduce
no other 0.x compatibility, and no exception for adapter contracts.

Source-set and bundle readers use the closed profiles in [snapshot-bundle.md](snapshot-bundle.md).
They admit only implemented revisions and the fields and member names those revisions define.
A new optional member namespace in a published bundle revision requires a new bundle minor and has an explicit allowlist.
A reader that does not implement that minor refuses it before processing graph or source payloads.

Structure report readers select a supported integer `format-version`, validate
the report's form and ignore unknown members in that revision. Each published
schema version has a distinct integer. An unknown value in a closed enumeration
invalidates the report as a whole. See the [structure report's version rules](structure.md#version-and-encoding).

## Changing a specification

One commit changes all of the following together: the document, the JSON Schema, the affected
goldens under `fixtures/`, the version number if the change class requires it, and an entry in
`CHANGELOG.md` naming the interface, the old and new version, and what a reader or an adapter
author has to do.
