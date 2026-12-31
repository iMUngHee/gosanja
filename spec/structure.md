# Structure report schemas 0.1, 0.2, 0.3 and 0.4

The report gives the result of applying a structure policy to recorded facts
or explains what the policy declares for a path. This specification governs
`gosanja structure` JSON on standard output and the command's exit codes.
The [policy guide](../docs/structure-policy.md) describes the TOML declaration,
human-readable output, and optional `--timings` diagnostics on standard error.

## Version and encoding

The [report schema](schema/structure-report.schema.json) defines the three
forms. Each report has an integer `format-version`. Revision **4** is
schema **0.4** and covers checks and snapshot explanations with a rule of the
kind `no-cycles`, for ordinary and composite inputs. It records
`schema: "0.4"` and with a composite input what revision 3 adds. No other
report has this revision, that kind of rule or a violation of the kind
`cycle`. Revision **3** is
schema **0.3** and covers the other checks and snapshot explanations when any
input is composite. It records `schema: "0.3"`, the exact manifest scopes with their
IDs and requested producers, and `scope-id` on notices tied to a composite
owner. Paths remain project-relative locations. Revision **2** is schema
**0.2** and is the ordinary check form. Revision **1** is schema **0.1** and
defines ordinary explanations, config-only explanations and archived checks. Every
published schema version, including a minor, has a distinct wire integer.
Readers select a supported integer before interpreting fields and ignore
unknown members of a supported report. A missing required field, unknown
revision or unknown value of a closed enumeration makes a report invalid.
Minor compatibility applies only to readers that recognize the new wire
integer. A strict reader that knows only an older integer rejects it.
The report describes one result as a whole.

The CLI writes one UTF-8 JSON object followed by LF. Object member order
carries no meaning. For the same input bytes, policy and invocation, a writer
produces the same report bytes. Standard error may carry separate diagnostics.

The experimental `v0.5.0` CLI also wrote revision 1. Its snapshot explanation
predates `snapshot-id`, rule guidance and declaration-only explanations.
Such explanations fail the normative schema. Experimental check reports can
have the same shape as normative check reports. Use the CLI build or
installation release for writer provenance. The integer and schema validation
alone cannot establish the writer of an archived revision 1 report.
The first release shipping this specification identifies the normative writer
in its release notes.

## Invocation and exit codes

| Command with `--format json` | Produced report | Result exits |
| --- | --- | --- |
| `structure check SNAPSHOT [--previous PREVIOUS]` | Snapshot report for the whole configured check. | `0` for `no-observed-violations`, `1` for `violation`, `4` for `indeterminate`. |
| `structure explain SNAPSHOT SUBJECT [--previous PREVIOUS]` | Snapshot explanation for a module name or repository-relative file. | `0` when it produces the explanation. Its `status` may still be `violation` or `indeterminate`. |
| `structure explain --config-only FILE` | Declaration-only explanation. The file may be new or outside policy scope. | `0` when it produces the declaration report. |

`structure check SNAPSHOT --also SNAPSHOT [--also SNAPSHOT ...]` is
text-only and produces no JSON profile. It applies one policy to separate
builds in target and feature order. It accepts `--config` or
`--snapshot-config` (the first snapshot supplies the policy). It refuses
`--timings`, JSON output and a nonzero number of `--previous` arguments
different from the number of builds with exit `2`. A previous set must
have the same build contexts as the current set. Each set independently
requires single-scope adapter snapshots with present base layers,
distinct recorded contexts, the same scope path, adapter, indexers and
engine, identical path sets (files plus base-layer skipped files), and
matching SHA-256 for each file indexed more than once. A file cannot be
both indexed and skipped in full for a build constraint in the same snapshot.
Mismatches exit `3` before output.

For each build, a base-layer `skipped-file` with code `build-constraint`
without a range is covered if that path occurs in another build's files in
the same set. A gap with a range needs another build that indexed the
file without excluding any part of that range. Such a path can establish
that a declared group has files in scope. A base skip with code `unobserved-source` is an observation note in
single and multiple builds. It creates no file group and holds no judgment.
Other gaps retain their effect.

The policy's optional `scope.selected-builds-only` boolean defaults to
false. When true, uncovered base build constraints become observation
notes, and constrained paths count toward group membership. A missing
layer, an unrelated gap or an empty observed scope still affects coverage.
Changing the setting changes the comparison basis. Relations and cycles are evaluated only
within each build, with matching previous evidence if supplied. Any
violation gives exit `1`, otherwise any indeterminate result gives exit
`4`, otherwise the exit is `0`. For all structure commands, conflicting
recorded contexts on matching current and previous scopes give exit `3`.
Single-build comparisons still accept missing context metadata.

`structure review SNAPSHOT` is text-only. It accepts `--config`, `--previous`
and `--previous-config`. With `--previous`, it accepts
`--previous-snapshot-config` instead of `--previous-config` to select the
previous snapshot's verified policy. It includes the ordinary check outcome and
also exits `1` for ambiguous or missing in-scope file ownership under module
rules, new mutually reachable pairs under `no-cycle-regression` rules, or newly
permitted observed dependencies under a comparable previous policy. It exits
`4` for an indeterminate judgment, including an unavailable cycle comparison or
a removed or incomparable rule, unless a violation takes precedence. It
otherwise exits `0`. Review produces no JSON profile and does not change the
check and explain reports. Review lists the distinct in-scope
`unobserved-source` paths of the current snapshot, excluding paths with a file
row or a gap that explains a missing document in any scope. With both `--brief`
and `--previous`, review counts paths on both lists instead of printing them
individually. Both lists use the current policy scope. An `unobserved-source`
gap alone does not satisfy `--require-file`.

`structure draft SNAPSHOT [DIRECTORY...]` writes a policy as TOML and no
report. It exits `0` when it has written one, `2` for a snapshot without
syntax or build facts, without production code, without any in a named
directory, or with a path that no module can be called after, and `3`
for a snapshot it cannot read. A check of the
same snapshot under the written policy has no violation. The policy excludes
targets of the kind `rust:module` when references to them alone make a
direction between two modules of the policy inside one crate. Two files are in
one crate when their `targets` have an entry in common. A comment names the
directions between crates that the exclusion hides.

`structure diagram SNAPSHOT` writes the text of a Mermaid flowchart and no
report. It accepts `--config` or `--snapshot-config`, and `--rule NAME` to
select a rule that groups by module or workspace package. The default is the
first such rule in the policy. The text names every group of the rule's
check and every direction in `directions.observed` or `held.pairs`, as an
arrow or in a comment. A `forbidden-dependency` is always an arrow. A group
is marked when `held.scope` is true or `held.incident` or `held.outgoing`
names it, and the rule does not permit every direction of the group that is
held that way. The group at the other end is not marked on that account.
Directions held that way are not listed.
The command has no previous snapshot and does not judge a `no-cycle-regression`
rule. For such a rule it marks the groups of the notes that could hold the
comparison, or every group when such a note names none. It exits `0` when it
has written the text, whatever the verdict, `2` for a policy without a matching
rule and for a snapshot without a layer that the rule needs, and `3` for a
snapshot it cannot read. The layout of the text is for renderers and people,
and its wording may change.

`structure cycles SNAPSHOT` writes text and no report. Without `--rule` it
groups by file, places references as `target-placement = "unique-group"`
does, leaves out targets of the kinds `rust:module` and `go:package`, and
leaves out tests when every scope with a base layer has the layers that tell
them. A scope without a base layer is named in the text. `--rule NAME`
selects a rule of the policy, which `--config` or `--snapshot-config` can
name, and takes its scope, groups and settings. It reads all sites whatever
the rule's `reference-site`. The rule's `kind` and its `allowed` list do not
matter. A direction is listed when the members of its cycle no longer all
reach each other once that direction alone is removed. The text also counts
the groups that may have more references than the snapshot settles, and
`--all` names them. The causes are those for which a check holds a direction,
and for workspace packages also an unresolved external reference or a
relation without a site. When it can be any group, the text says that
instead. The command exits `0` when it has written the text, `2` for an
unknown rule, for a snapshot without a layer that the named rule needs and
for one without any base layer, and `3` for a snapshot it cannot read. The
wording may change.

Each `--require-file PATH` on `review` asserts that the current snapshot
shows an indexed document and at least one applicable rule places it in a
group. A file row without a language, definition or declaration is
indeterminate because call evidence alone can add a file row. PATH
must be a repository-relative UTF-8 file path without control characters.
The option accepts repetitions and checks each distinct path once. A path
outside the policy scope or an indexed path excluded as a test by every
rule is a violation. An in-scope path missing from the index or without
observed membership is indeterminate. Other review findings still apply,
including violations for missing or ambiguous module assignment. A violation
takes precedence over an indeterminate result. `--brief` omits the inventory
from the text review without changing the checks or their exit code.

For commands with a snapshot, `--snapshot-config` selects the policy in a
verified structure attachment of the current snapshot. It excludes `--config`
and `--config-only`. The CLI evaluates the policy again. It fails with exit
`3` if either requested attachment is absent or invalid, without falling back to the
working directory. This input option does not change report schemas.

All three commands use exit `2` for invalid usage, an invalid policy
declaration, or a snapshot whose manifest declares an unsupported schema
version. Declaration-only explain also refuses an exact declared module
name or a trailing-slash path with exit `2`.

Exit `3` covers an unreadable policy, unreadable or invalid snapshot input
(including a missing or malformed schema declaration), an unknown snapshot
subject or a subject that no rule can place, and a report write failure
when diagnostics can be written. A reader that closes standard output before
the end of the report, as `head` does, is no write failure: the status is the
one the whole report has. Input failures happen before any report is written.
If standard error is unwritable, including when writing `--timings` after a
complete report, the exit status is unspecified and the command may terminate
abnormally. Exact diagnostic wording is for humans.

## Snapshot reports

A check writes `format-version`, `status`, `inputs`, `rules`, `policy-id`, and
`modules`. `policy-id` is `sha256:` followed by 64 lowercase hex digits from
the exact original UTF-8 TOML bytes. Check `modules` lists all declarations
by name, with `name`, `paths`, optional `description` and optional `package`
(`manager` and `name`). A snapshot explanation writes `module` with the requested subject, including a
file path when the subject is a file. It writes `modules` when at least one
declaration matches. Each entry gives `name`, declared `paths`, optional
`description`, and the indexed in-scope `files` that matched. A file can
match more than one module. The writer orders modules by name, files by path,
and rules by name.

`status` is one of the three closed values in the exit-code table. It is the
most severe rule result in the report, with `violation` taking precedence
over `indeterminate`, and `indeterminate` over `no-observed-violations`. A
report can contain both confirmed violations and held directions.
`no-observed-violations` concerns the evidence and rules evaluated.

### Inputs

`inputs.current` describes the snapshot that was read. `inputs.previous`
describes the additional snapshot when supplied. Each input has these members.

- `schema`, the **snapshot** schema version as a string.
- `tool` with the snapshot producer's `name` and `version`. This is distinct
  from the CLI version that produced the report.
- `scopes` in snapshot path order. A scope gives `path` (relative root or
  `.`), optional `adapter` (`name`, `version`, `contract`), `indexers`
  (each with `name` and `version`), `layers` (`base`, `syntax`, `calls`,
  `build`) and `builds`. A build has `id` and may contain `toolchain`,
  `target`, `profile` or `features`. These are recorded provenance. Layer
  states are snapshot-origin strings, such as `present`, `absent`, `failed`
  and, for optional layers, `not-requested`.
- `snapshot-id` on the inputs of a check from revision 2 on and of a snapshot
  explanation. Revision 1 check inputs omit it. It is `sha256:` followed by
  64 lowercase hex digits. The writer hashes the loaded files in the order
  `manifest.json`, `files.jsonl`, `entities.jsonl`,
  `externals.jsonl`, `relations.jsonl`, `syntax.jsonl`, `targets.jsonl`,
  and `gaps.jsonl`. For each file the hash input is its UTF-8 filename,
  a zero byte, and a presence byte (0 for absent, 1 for present). A present
  file is followed by its byte length as an unsigned 64-bit big-endian
  integer and then its loaded bytes. The ID identifies the snapshot
  contents. Freshness against a checkout is a separate question.

### Rules and directions

Every rule reports `name`, `status`, `coverage` and a `violations` array.
`allowed` lists declared permissions and is omitted when empty. Snapshot
explain selects permissions that touch the explained groups. Each permission
has `from`, `to` and `scope` (`all` or `test`), ordered by source, target
and scope. Endpoints are group names or file paths according to grouping.
An `all` permission covers both production and test evidence. A `test`
permission covers only test evidence.

A check from revision 2 on also gives the rule's `kind` and `group-by`, its
`relations`, `reference-site`, `target-placement`, `exclude-target-kinds`,
`exclude-tests`, and `test-entity-and-ancestors` with their effective
values. It carries `test-attribute-pattern` when declared and
`non-increasing` for a `no-cycle-regression` rule. A declared `test-site-pattern` is paired
with `test-file-paths`, the distinct bytewise-sorted paths from the current
snapshot's file table that match it, including matches outside the rule
scope. A path named only by a gap is outside this list. A present empty
list means the pattern matched no indexed file. Both fields are omitted
when there is no path pattern. Without either pattern, test code is what
the snapshot [marks](snapshot.md#test-code): `test-entity-and-ancestors` is
then `true`, and `reference-site` is `all` unless the policy sets it. With
a pattern it is `first` unless the policy sets it.

The rule's `membership` gives a `basis` and `groups` in name order. Each
group has a `name` and its distinct in-scope `files` in bytewise path order.
The basis is `file` for file membership and `path-selector` for module
membership. `compiler-package-witnesses` gives the definition, declaration
and selected source-site paths associated with known compiler package
identities. These observations can be partial or associate one file with
multiple packages. Coverage describes unresolved or unassigned placement.

The rule's `directions` contains two arrays, both present even when empty.

- `declared` gives every permission with `from`, `to`, `scope`,
  `count`, `unresolved-count`, and `evidence-held`. It includes
  permissions with zero occurrences. `count` counts placed references
  selected by the rule. `unresolved-count` counts selected unresolved
  external occurrences for known workspace-package endpoints. An `all`
  row includes production and test occurrences, so its count can overlap
  a `test` row. The writer orders rows by source, target and scope.
- `observed` gives each observed direction split by `scope` (`production`
  or `test`) and `kind` (`placed` or `unresolved-external`). Each row
  gives `from`, `to`, a positive `count`, Boolean `declared` indicating
  a matching permission at that scope, and `evidence-held`. The writer
  orders rows by source, target, scope and kind. A test-only permission
  leaves production evidence uncovered. Unresolved-external evidence
  does not establish a violation. Cycle rules have an empty `declared`
  list, and their observed directions are evidence for the cycle analysis.

Both arrays count site occurrences before the deduplication used for
displayed sites. Counts describe the whole rule scope. A zero records no
selected occurrences. `evidence-held` means additional occurrences could
be unplaced or unclassified, or a declared endpoint is absent. It describes
the raw evidence before permission exemptions, independently of the
rule's verdict and the holds counted in coverage.

Each violation reports `kind`, `from`, `to`, `scope`, `sites`,
`remaining-sites` and `remaining-cycle-edges`. A
`forbidden-dependency` has scope `production` or `test` and
`remaining-cycle-edges: 0`. Direction violations are ordered by source,
target and then production before test. A `cycle-regression` has scope
`all`. Its top-level evidence names a new direction in the cycle. Its
`cycle` array gives up to 12 directions in traversal order around the
cycle, each with its own scope `all` and site evidence.
`remaining-cycle-edges` counts the additional directions in that path.

A `cycle` has the same fields with scope `all`, and `members`, the sorted
names of all groups that reach each other. There is one for each such set,
ordered by `members`. Its `cycle` array gives one way around in the set: two
directions between a pair of members when there is such a pair, otherwise
the first direction in name order and a shortest way back. It need not visit
every member. The top-level evidence repeats the first direction of `cycle`.

Site evidence consists of up to three distinct selected sites ordered by
file and range and `remaining-sites`, the number left out. A source site
is `{file, line}` with a repository-relative file and a one-based line.
Distinct ranges on the same line can yield repeated displayed locations.
For a rule using `reference-site = "first"`, selection takes the first
recorded site per relation before counting distinct sites. For `all`, it
takes every recorded site that the rule selects.

An explanation includes `group-by` (`file`, `module` or
`workspace-package`), `reference-site` (`first` or `all`), `incoming`
and `remaining-incoming` for each emitted rule. The incoming directions
enter the explained groups from outside those groups. They respect rule
relation, placement and test filters. A module or package row describes
its group even when the subject is a file. A file-grouped row requires the
rule to place the target file. The writer emits at most 20 directions ordered
by source then target. Each has `from`, `to` and site evidence. The rule's
`remaining-incoming` counts omitted directions. The list is present even
when empty. The corresponding verdict and evidence limits are in
`violations` and `coverage`.

### Coverage and held directions

Coverage gives policy selectors `include` and `exclude`, observed `files`
and `groups`, `observed-pairs` (distinct observed ordered directions),
`held`, `gap-rows` (counts by recorded gap kind), `notes`, and `previous`
(notices from previous cycle evidence, empty when there are none). Check
also gives `excluded-files`, the number of indexed files excluded from
the policy scope. It counts both `excluded` and `not-included` paths.
For snapshot explain the file and group counts describe
the selected groups and the observed pairs touch those groups.
Selectors may be an exact relative path, a directory prefix with trailing
slash, or `.` for the root.

`held.count` counts distinct ordered directions whose decision needs more
evidence. An empty detail list is omitted.

| Field | Meaning |
| --- | --- |
| `scope` | Boolean for a scope-wide hold on directions between distinct groups. |
| `only-production` | Boolean restricting held directions to production evidence. |
| `incident` | Groups for which both incoming and outgoing directions are held. |
| `outgoing` | Groups whose outgoing directions are held. |
| `pairs` | Additional held directions with `from`, `to`, and scope `all` or `production`. |
| `touching` | For explanations, retain directions that touch these selected groups. |
| `except` | Fully permitted directions to remove from the hold, with scope `all`. |
| `test-permitted` | Directions where permission for scope `test` leaves only production evidence held. |

A notice has `reason` and `groups`. It may carry `path`, `line`, `gap`,
`layer`, `code` and `occurrences`. Notice reasons and snapshot-origin
labels are extensible text. Examples include `unassigned-file`,
`overlapping-groups`, `empty-group` and `required-layer-unavailable`. A
consumer uses `status` for the overall verdict. A gap such as an unresolved
import can limit observation without giving a resolved direction. An
explanation gives the notices of the explained groups. For a held direction it
also gives the notices of missing evidence at its other end. All of those are
given, also one that would not hold this direction alone.

### Cycles

A `no-cycles` rule judges the current snapshot alone. Its status is
`violation` when groups reach each other by observed directions, whatever
else is missing. Otherwise it is `indeterminate` when a direction that the
snapshot cannot settle could close a cycle, or when no group could be
observed, and `no-observed-violations` when neither holds. `coverage.held`
describes the unsettled directions when all of them together could close a
cycle or add a member to one, and is empty when they could not. Its fields
have the meaning that they have for an allowed-dependencies rule, without
permissions. `pairs` leaves out a direction that is observed, because more
references in it change no cycle. For workspace packages an unresolved
external reference and a relation without a site are unsettled directions.
Each such direction that is not observed has a notice. Its reason is
`unresolved-external-reference`, `reference-site-unavailable`, or
`test-classification-unavailable` when the rule leaves out tests and the
reference may be one. The first gives the earliest `path` and `line` of the
occurrences that the rule selects in that direction and their number in
`occurrences`. Like every notice it is also given when the direction could not
close a cycle. Under file and module grouping
a relation without a site makes no direction and holds nothing, and an
`unattributed-references` gap is an observation note, as for an
allowed-dependencies rule. The rule has neither `comparison` nor
`workspace`, and an empty `directions.declared`.

In an explanation the status, the violations and `coverage.held` are about
the cycles with a member among the explained groups. `held` then names every
unsettled direction and has no `touching`, because one that has no end among
these groups can still close a cycle through them.

### Cycle comparison and workspace evidence

A `no-cycle-regression` rule has `comparison`. It reports the observed `current` and
`previous` totals for `nodes-in-cycles` and `edges-in-cycles`, and the
sorted member lists of `added-components` and `removed-components`.
The cycle metrics describe the whole rule scope, including in an explanation.
`observed-comparison` is `violation` or `no-observed-violations` from the
observed totals. The rule's final `status` can also consider comparability
and missing evidence. Without a previous snapshot, `previous` and
`observed-comparison` are both present as null and both component arrays
are empty. `reason` is required when `previous` is null and optional
otherwise. It explains an indeterminate comparison in human-readable
language, and its wording may change.
`allowed` is unrelated to identifying whether a rule is a cycle comparison.

An allowed-dependencies workspace-package rule has `workspace` with four
arrays.

- `internal` and `unresolved-external` describe observed directions by
  `from`, `to`, and `scope` (`production` or `test`). Each row has a
  positive `count` of selected occurrences, a representative source
  `site`, and a Boolean `forbidden` under the rule. An external row
  uses a recorded target that matches a declared package identity. An
  unresolved row may record a forbidden direction without making it a
  confirmed violation.
- `undeclared-packages` lists package `manager` and `name` with a
  representative definition `site`.
- `holds` lists `reason` and optional `path`, `line`, `gap`, or
  `record`. A record's `file` names the snapshot file and its `line`
  is the one-based record number, such as row 1 of `gaps.jsonl`.

## Declaration-only reports

A declaration explanation writes `format-version`, `mode: "config-only"`,
`subject`, `policy-scope`, `modules` and `rules`. The subject is the
requested repository-relative file. `policy-scope` is `included` when an
include selector matches and no exclude selector matches, `excluded` when
both match, and `not-included` when no include selector matches. The last
case applies even if an exclude selector matches.

`modules` lists matching declarations in name order. Each has `name`,
`paths`, optional `description`, and optional `package` (`manager` and
`name`). Each rule has `name`, `group-by` and `allowed`. For file and
module groupings, `membership` is populated only when `policy-scope` is
`included`. It lists the included file itself for file grouping and the
matching module names in sorted order for module grouping. An excluded or
not-included path produces an empty array, as does an included path under
module grouping when no module matches. Workspace-package
rules omit `membership` because actual package membership requires
snapshot evidence. Each rule's `allowed` array contains permissions
touching the matching in-scope file or declared groups and can be empty. It is
always empty for a rule about cycles, which lists no permissions and does not
forbid directions for it.
The report describes declarations before snapshot evaluation.

## Scope fields and closed values

The scope fields are identified by their full report paths.

| Path | Meaning |
| --- | --- |
| `rules[].allowed[].scope` | Permission for `all` evidence or `test` evidence only. |
| `rules[].directions.declared[].scope` | `all` or `test` for the permission being counted. |
| `rules[].directions.observed[].scope` | `production` or `test` for the observed occurrences. |
| `rules[].violations[].scope` | `production` or `test` evidence for a forbidden dependency, or `all` for a cycle regression and a cycle. |
| `rules[].violations[].cycle[].scope` | `all` for a direction in the displayed cycle. |
| `rules[].coverage.held.scope` | Boolean indicating a scope-wide hold. |
| `rules[].coverage.held.pairs[].scope` | `all` or `production` for an explicitly held direction. |
| `rules[].coverage.held.except[].scope` | `all` evidence is permitted, removing the direction from the hold. |
| `rules[].coverage.held.test-permitted[].scope` | `test` evidence is permitted, leaving production evidence held. |
| `rules[].workspace.internal[].scope`, `rules[].workspace.unresolved-external[].scope` | `production` or `test` for the evidence counted by the row. |
| `inputs.current.scopes`, `inputs.previous.scopes` | Arrays of indexed snapshot scopes with their provenance. |

The string-valued scope fields in the table are closed. The remaining
closed enumerations of the report are listed below.

| Path | Values |
| --- | --- |
| `status`, `rules[].status` | `no-observed-violations`, `indeterminate`, `violation` |
| `rules[].kind` | `allowed-dependencies`, `no-cycle-regression`, and `no-cycles` in revision 4 |
| `rules[].target-placement` | `unique-group`, `direct-definition` |
| `rules[].relations[]` | `ref`, `implements` |
| `rules[].non-increasing[]` | `nodes-in-cycles`, `edges-in-cycles` |
| `rules[].membership.basis` | `file`, `path-selector`, `compiler-package-witnesses` |
| `rules[].directions.observed[].kind` | `placed`, `unresolved-external` |
| `rules[].violations[].kind` | `forbidden-dependency`, `cycle-regression`, and `cycle` in revision 4 |
| `rules[].group-by` | `file`, `module`, `workspace-package` |
| `rules[].reference-site` | `first`, `all` |
| `policy-scope` | `included`, `excluded`, `not-included` |
| `mode` | `config-only` |
| `rules[].comparison.observed-comparison` | `no-observed-violations`, `violation`, or JSON null when the previous snapshot is absent |

The following values are extensible strings.

- `reason`, `gap` and `layer` in `rules[].coverage.notes[]` and
  `rules[].coverage.previous[]`.
- The keys of `rules[].coverage.gap-rows`, which name gap kinds.
- The layer states under `inputs.current.scopes[].layers` and
  `inputs.previous.scopes[].layers`.
- `reason` and `gap` in `rules[].workspace.holds[]`.

Consumers can display unfamiliar values and use the report's status to
interpret its verdict.

## Examples and regeneration

| Command result | Exact output |
| --- | --- |
| Check passed | [check-pass.json](../fixtures/snapshot-structure-report/expected/check-pass.json) |
| Check with a violation | [check-violation.json](../fixtures/snapshot-structure-report/expected/check-violation.json) |
| Check held for missing previous input | [check-held.json](../fixtures/snapshot-structure-report/expected/check-held.json) |
| Held directions with permissions and coverage detail | [check-held-directions.json](../fixtures/snapshot-structure-report/expected/check-held-directions.json) |
| Cycle comparison | [check-cycle.json](../fixtures/snapshot-structure-report/expected/check-cycle.json) |
| Cycle regression with a path of observed directions | [check-cycle-regression.json](../fixtures/snapshot-structure-report/expected/check-cycle-regression.json) |
| Cycle refused without a previous snapshot | [check-no-cycles.json](../fixtures/snapshot-structure-report/expected/check-no-cycles.json) |
| Workspace-package check | [check-workspace.json](../fixtures/snapshot-structure-report/expected/check-workspace.json) |
| Workspace hold and undeclared package | [check-workspace-held.json](../fixtures/snapshot-structure-report/expected/check-workspace-held.json) |
| Policy-bearing bundle report | [example-report.json](../fixtures/snapshot-structure-report/expected/example-report.json) |
| Snapshot explanation with a reported violation | [explain-snapshot.json](../fixtures/structure-report/expected/explain-snapshot.json) |
| Declaration explanations | [included](../fixtures/structure-report/expected/explain-config-included.json), [excluded](../fixtures/structure-report/expected/explain-config-excluded.json), [not included](../fixtures/structure-report/expected/explain-config-not-included.json) |
| Workspace-package declaration explanation | [explain-config-workspace.json](../fixtures/structure-report/expected/explain-config-workspace.json) |

The [CLI tests](../crates/cli/tests/structure_policy.rs) run the executable
against synthetic snapshots and policies. They compare raw stdout to these
goldens and assert the corresponding exit codes. Use the same tests to
capture fresh output outside the checkout.

```sh
scratch=$(mktemp -d)
GOSANJA_STRUCTURE_GOLDEN_OUT="$scratch" cargo test --locked -p gosanja --test structure_policy
for report in "$scratch"/check-*.json; do
    diff -u "fixtures/snapshot-structure-report/expected/${report##*/}" "$report"
done
for report in "$scratch"/explain-*.json; do
    diff -u "fixtures/structure-report/expected/${report##*/}" "$report"
done
```

Review any differences before replacing the checked-in reports. The capture
mode writes each output once and refuses to overwrite a file. A change to
snapshot provenance or contents can change a golden's data values without
changing the report schema.

The revision-1 check files under `fixtures/structure-report/expected`
remain schema conformance witnesses. The attachment fixture reproduces
the canonical archive in the
[bundle CLI tests](../crates/cli/tests/bundle_cli/structure.rs).
