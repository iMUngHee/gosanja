# Commit evidence attachments 1.0, 1.1 and 1.2

The native producer accepts two snapshots, their structural diff, a Git repository root
or bare repository, and the two revisions. Revisions may be tags, refs or object IDs.
The producer resolves them to full commit IDs and reads the local object database.
Source identity is checked against the recorded file size and SHA-256 before a line
can contribute evidence.

The producer requires Git 2.45 or newer and reports an error before reading
repository history with an older version. The producer fixtures and a release
comparison were verified on Git 2.45.0 and 2.56.0.

The default command emits version 1.0. Pass `--reference-sites` to select
version 1.1 and include reference-site evidence, or `--reference-site-counts`
to select version 1.2 and include the omission index. Select one mode.
Compare reads all three versions. With 1.2 it reports unchanged and
omitted first reference sites separately for the selected direction
and test filter. Readers that support only 1.0 and 1.1 reject version 1.2.

## JSON representation

The attachment is one UTF-8 JSON object followed by an LF. JSON numbers are integers
within JavaScript's exact integer range. The root contains these fields.

| Field | Value |
| --- | --- |
| `format` | `gosanja-commit-evidence` |
| `version` | `1.0` by default, `1.1` with `--reference-sites`, or `1.2` with `--reference-site-counts` |
| `object_format` | `sha1` or `sha256` |
| `git_version` | The version string reported by the Git executable, such as `2.45.0` |
| `revisions` | Object with `old` and `new` full lowercase commit IDs, 40 or 64 hexadecimal digits according to `object_format` |
| `history` | `first-parent-interval` or `unsupported-interval` |
| `bundles` | Object with `old`, `new` and `diff` arrays of `[filename, sha256]` tuples |
| `interval_commits` | Object with `coverage`, `reasons` and `items` |
| `entries` | Array of definition evidence entries ordered by side, old first, then canonical `entity_key` in UTF-8 byte order |
| `reference_sites` | Required in 1.1 and 1.2. Object with `coverage`, `counts`, `reasons`, `git_calls` and `items`. Version 1.2 also requires `omission_index`. |

The supported interval runs from just after Old through New along New's first-parent
chain. Its empty form has equal endpoints. A shallow repository or a New revision
that is an ancestor of Old is an input error. Divergent revisions or an ancestry
that cannot be established within the history limit yield `unsupported-interval`.

The `old` and `new` arrays each contain these eight roles in order.

1. `manifest.json`
2. `files.jsonl`
3. `entities.jsonl`
4. `externals.jsonl`
5. `targets.jsonl`
6. `relations.jsonl`
7. `syntax.jsonl`
8. `gaps.jsonl`

The `diff` roles in order are `manifest.json`, `entities.jsonl`, `externals.jsonl`,
`relations.jsonl` and `candidates.jsonl`. Each SHA-256 is 64 lowercase hexadecimal
digits computed over the supplied file bytes, including empty files and line endings.

### Definition entries

| Field | Value |
| --- | --- |
| `side`, `entity_key` | `old` or `new` and the exact canonical entity key. The pair is unique. |
| `anchor` | `null` or an object with `definition_key`, `path`, `name`, `body`, `file_bytes`, `file_sha256` and `anchor_scope` |
| `status` | `attributed`, `unavailable` or `ambiguous` |
| `reason` | `null` for `attributed`, otherwise a reason string |
| `commits` | Nonempty for `attributed`, empty for the other states |

An anchor uses the definition's own key, the root-relative snapshot path, the raw
name range, the raw body range or `null`, and the corresponding file metadata.
A range is `[start_line, start_column, end_line, end_column]`. Lines and UTF-8 byte
columns are zero-based and the end is exclusive. The producer traces from the name
line through the last included name or body line. For a collision group with one
usable definition, the group key and `definition_key` can differ.
`anchor_scope` is `whole_file` when a verified name or body span covers the
complete file, `definition` for a smaller span, or `null` before source and
range verification. Treat a `whole_file` anchor as file history when presenting
its line counts. `file_scope` describes a commit's patch in that file.

Each commit has `oid`, `subject`, `added`, `removed`, `methods` and `file_scope`.
The counts come from distinct lines in the commit's first-parent patch. New
counts additions in the traced range. Its removal count can include adjacent
deleted lines in the same contiguous patch hunk. Old counts confirmed deletions
and always carries `added: 0`. Methods
are `line_history` followed by `reverse_blame_deletion` when both are present.
The producer's side-specific entries currently carry one method. Commits are
ordered by decreasing sum of counts, then newest first in the first-parent
interval, with the full ID as the final tie-breaker. The subject is empty when its
encoding or size exceeds the supported representation.

Repeated lines can move a hunk boundary or change how adjacent edits are grouped.
The producer checks same-size shifts of the unindented Myers patch. It also
compares unindented Myers, indented Myers, and indented Histogram from parent
to child and from child to parent. A difference in whether or where a line maps
makes it ambiguous. The producer checks the Old-to-New patch and projects the
definition range through the intervening first-parent patches, including when
the Git trace reports no edits. For a New definition, the forward alignments
must agree on the removal-bearing hunks that contribute edit counts or supply
its parent range. When Git supplies a clipped hunk in the range trace, a
pure insertion can still contribute when its boundaries differ, provided
the alignments agree that the traced lines are additions and those lines
are stable under the checked hunk shifts.
An affected definition entry reports
`line_mapping_ambiguous`. The line-level guarantees cover these three configurations.
Other Git alignments, including Patience, can place lines differently.

File scope is `whole_file` for creation or deletion. It is `broad` for an existing
file when the full patch's added and removed line count reaches half the combined
parent and child file lengths, rounded up. Smaller changes are `narrow`.
`unknown` means the file scope could not be counted.

Representative entry shape from an added source definition. The IDs and digest
are illustrative.

```json
{
  "side": "new",
  "entity_key": "added",
  "anchor": {
    "definition_key": "added",
    "path": "src/added.rs",
    "name": [0, 3, 0, 8],
    "body": [0, 0, 1, 0],
    "file_bytes": 14,
    "file_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "anchor_scope": "whole_file"
  },
  "status": "attributed",
  "reason": null,
  "commits": [{
    "oid": "0123456789abcdef0123456789abcdef01234567",
    "subject": "Add an item",
    "added": 1,
    "removed": 0,
    "methods": ["line_history"],
    "file_scope": "whole_file"
  }]
}
```

| Reason | Meaning |
| --- | --- |
| `no_definition` | No recorded definition match for the side and key |
| `multiple_definitions` | Several recorded definitions could apply |
| `file_missing` | No matching tracked regular blob for the anchor |
| `source_mismatch` | Blob size or SHA-256 differs from the snapshot |
| `range_invalid` | Source or its recorded range cannot be used as text line evidence |
| `unsupported_history` | The requested first-parent interval cannot be established |
| `trace_failed` | The Git query did not complete successfully |
| `git_output_invalid` | The output could not be parsed as the expected Git format |
| `trace_limit` | The query or its entry exceeded a work limit |
| `no_line_changes` | The supported trace returned no verified line changes |
| `line_mapping_ambiguous` | A patch, rename, merge or line correspondence failed qualification |

### Reference-site evidence in 1.1 and 1.2

The lookup key is `(side, raw from, raw to, sorted roles, path, raw UTF-8 range)`.
It identifies one `ref` site in the snapshot for that side. `from` and `to` retain
the snapshot's full keys. Roles are sorted by their UTF-8 bytes. The path is
root-relative and `range` uses the same zero-based, end-exclusive representation
as a definition anchor. The producer uses the verified snapshot file size and
SHA-256 before reading token bytes. The reader checks the site against the exact
relation and site in the bound snapshot. It can use the same key for any site,
including the first site chosen by the module dependency model.

Each item adds `status`, `reason` and `commits` to the lookup fields. An attributed
site has one commit and a null reason. Its method is `line_history` with `added: 1`
for New, or `reverse_blame_deletion` with `removed: 1` for Old. The other count
is zero. Ambiguous and unavailable items have empty commit lists. Items are
ordered by lookup key, with Old before New.

```json
{
  "side": "new",
  "from": "route",
  "to": "added",
  "roles": ["read"],
  "path": "src/route.rs",
  "range": [2, 4, 2, 9],
  "status": "attributed",
  "reason": null,
  "commits": [{
    "oid": "0123456789abcdef0123456789abcdef01234567",
    "subject": "Replace the reference",
    "added": 1,
    "removed": 0,
    "methods": ["line_history"],
    "file_scope": "narrow"
  }]
}
```

An unchanged line maps across the endpoint patch without an edit. Its reference
sites contribute to `counts.unchanged` and are omitted from `items`. A changed
line must survive exact coordinate and byte checks against the first-parent
patch selected by the trace. A line that could be left intact or mapped to a
different line under the checked alignments or hunk shifts is ambiguous.
The producer checks the endpoint patch and the first-parent patches used to
project the site.
The producer checks for surviving or moved tokens
in opposite edits of the endpoint file patch and the textual first-parent patches
of the selected commit. An identifier edge must meet an identifier boundary.
The movement check treats a dollar sign as part of an identifier in JavaScript
and TypeScript. On a line with invalid UTF-8 it checks for the exact token bytes.
Cross-file checks skip paths with clearly different filename language families
and recognized documentation or data files when the site's language is known.
Unknown extensions remain eligible. Possible movement yields `unverified_movement`.
Old requires a matching direct first parent and a verified deletion. New uses
range history and the same merge qualification as definition evidence. These
observations establish textual edits at recorded sites. Symbol resolution at
the historical commit is outside the evidence the producer establishes.

`counts.recorded` counts snapshot ref sites. The other counts partition them
into `unchanged`, `attributed`, `ambiguous`, `unavailable` and `omitted`. The
three evidence statuses count retained items. `reasons` counts the individual
reasons for ambiguous, unavailable and omitted sites. An empty or multiline
site is omitted with `unsupported_range`. An incomplete interval path list
produces `unavailable` coverage with `path_coverage_incomplete`, or
`unsupported_history` when the first-parent interval cannot be established.

Site collection runs after the 1.0 sections. It uses up to 8,000 additional Git
commands within the same 24,000-command global budget. `git_calls` counts that
additional work, including unsuccessful commands. The section allows up to
25,000 items and 16 MiB within the 64 MiB attachment limit. Patch history per file
and repeated-line comparisons per patch also have limits. The producer visits
first sites before remaining sites and uses stable side, path and relation
ordering within each pass. Budget exhaustion and other work limits produce
`truncated` coverage with counted `trace_limit`, `entry_limit` or `byte_limit`
reasons. The producer stops site Git work when the next item exceeds the byte
allowance. Rename boundaries can retain ambiguous items and consume the site
allowance. A missing site can still use the independently labeled file history.

#### Reference-site omission index in 1.2

`reference_sites.omission_index` has `old` and `new` objects. Each
contains `recorded` and a lowercase hexadecimal string `omitted_bits`.
Number the sites independently on each side starting from zero. Walk the
original `relations.jsonl` in row order and each `rel: "ref"` row's
`sites` in array order. A missing or empty array contributes zero slots.
Count every recorded site before evaluating its range, target, history,
work ordering or any comparison filter. The 21 bundle digests bind this
ordering to the exact input bytes, including both relation tables.

The string encodes exactly `ceil(recorded / 8)` bytes. Ordinal `i` selects
byte `i / 8` by integer division and bit `i % 8` counting from the least
significant bit. Unused high bits in the last byte are zero. For example,
`{"recorded":3,"omitted_bits":"02"}` marks only ordinal 1. A side with zero
sites uses `{"recorded":0,"omitted_bits":""}`.

A set bit marks a site counted by `counts.omitted`, including omissions
caused by work limits and unavailable history. Sites with retained items
have their existing item statuses. Every other recorded site is counted
as unchanged. A reader validates all bundle digests, exact membership
and uniqueness of retained keys, and both per-side lengths and counts.
Reject malformed hex, incomplete or mispadded bitmaps, count disagreement
and overlap between an item and a set bit. The sum of set bits equals
`counts.omitted`. The sum of the side totals equals `counts.recorded`.
Compare can use these classifications for the same first sites and test
filter it uses to count a direction.

The producer reserves space for the index within the 16 MiB section and
64 MiB attachment allowances before retaining site items. If a complete
index cannot fit, the opt-in command fails with a size error before
writing an attachment. Request `--reference-sites` for version 1.1.

### Interval file changes

The items run newest first and exclude Old. An item has `oid`, `subject`,
`path_coverage` and `paths`. Each path record has `old_path`, `new_path`,
`added`, `removed` and `binary`. An addition or deletion has a null path for
the missing side, an ordinary modification repeats the path, and a rename
records both names. Rename detection uses Git's 50% similarity threshold.
Binary records have null numeric counts. Paths are sorted by the nullable
old/new pair in UTF-8 byte order.

Section and path coverage are `complete`, `truncated` or `unavailable`.
Reasons are `commit_limit`, `path_limit`, `byte_limit`, `path_unrepresentable`,
`git_read_failed`, `git_output_invalid` and `unsupported_interval`. Capacity limits retain a stable
commit prefix and sorted path prefixes. Use coverage when deriving module
weights, wide-change folds and lists of paths outside the structural comparison.
A mixed commit can contain both indexed and outside paths. A definitive
outside-only classification requires complete path coverage. File-level
changes and whole-file anchors provide file evidence. Other verified anchors
provide definition evidence.

## Admission and attribution

An attachment can contain up to 64 MiB of bytes including its final LF,
250,000 entries and 64 commits per entry. Subjects are capped at 4 KiB of UTF-8.
The file section allows 4,096 commits, 16,384 paths per commit, 200,000 paths
total and 24 MiB serialized for the section. The producer also bounds local Git
work, retained data and the interval search. An over-limit line trace omits the
entry's whole commit list. The 24,000-command budget is shared by file history
and line tracing. Entries are visited in Old/New and UTF-8 key order, so later
keys are more likely to receive `trace_limit` when the budget is exhausted.

The consumer checks format and version, all 21 filename/hash tuples, entry
uniqueness, field and size limits, and the complete anchor before presenting
evidence. Independent expected revision IDs, when available, must also agree.
Snapshot and diff bundles typically supply no revision label. In that case the
UI labels these revisions as reported by the producer. The digest checks bind
the specific comparison bytes, and revision labels and contents are supplied
by the attachment author. Subjects are text. Sharing the attachment discloses
commit subjects and paths. Attach and detach leave the comparison usable in
both states.

New-side evidence follows Git's first-parent range trace. The trace selects
ranges and the full first-parent patch supplies the edits. The producer can
recover a hunkless range trace only for a merge at the New endpoint, when a
unique in-range hunk in that merge's first-parent patch has the same
coordinates across the checked forward alignments. An earlier
merge without a trace hunk makes the entry ambiguous. Old-side evidence uses
reverse blame to find a possible successor. The last survival commit must be
the successor's first parent, and its patch must delete the exact old line.
A surviving old line contributes no deletion. Rename boundaries or
unverifiable movement can leave an ambiguous entry. Treat candidate sides as
separate evidence. Several commits can contribute to one range.

The producer reads the repository without checkout and uses literal paths for
tree and patch queries. It suppresses ambient Git settings and configured
helpers for those reads. Attributes recorded by the repository can affect
binary classification. Missing objects, altered line endings, invalid ranges
and paths the output cannot represent can limit evidence. A failed Git command
reports its arguments and up to the last 2,048 bytes of stderr. Results are
deterministic for the same input bytes, Git version and local object graph
within the work limits.
