# Summary and scope queries

The native viewer model builds a Summary from a loaded snapshot with
`SnapshotModel::summary`. Open a whole snapshot, lexical directory or named
policy module with `Summary::view`. A cycle returned by a view opens its own
scope with the parent query's members and reference filter. Keep the
Summary while requesting successive pages. The item totals do not depend on
the page size.

Reference figures use recorded `ref` sites from one indexed file to an
actual primary definition in a different indexed file. A file participates
in the cycle denominator when it appears at either end of an eligible
reference inside the selected scope. A cycle has at least two member files.
Fan-in counts distinct source files for each target file or declared module
and can include sources outside the selection. File and definition totals
are recorded item counts even when test paths are excluded from the reference
figures.

For cycles, a target without a primary definition also counts if all its
declarations or all members of an overload group share one file. A path
inherited solely from a parent does not count. The default `structure
cycles` command can place a virtual target from its descendants instead. It
also omits `go:package`, which the viewer retains when it has a unique file.

A reference to `rust:module` is excluded even when it names a module that
re-exports a definition. The direction survives when another site on it
targets an eligible definition. Other reference queries and policy verdicts
keep their own rules.

`SummaryView::cycle_splits` considers each directed pair of files in a
selected cycle. Each result gives the number of eligible sites on that
direction and the number of unordered file pairs that would lose mutual
reachability if only that direction disappeared. An empty list means that no
single direction splits the group. The method returns `None` outside a cycle
or when the file count times the eligible direction count exceeds 1,048,576.
This bounds repeated graph traversals in the worker. The browser also omits
the list when a role filter or minimum above 1 could hide the evidence
behind a split.

All paths are included by default. To exclude tests, supply the selected
policy rule's path pattern and the complete set of indexed paths matched by
the CLI when available. Both endpoints must be visible. A supplied rule
can match zero files. With no policy test pattern, the model uses recorded
file and test-target classifications. On that basis, cycles and the map
of a selected cycle also exclude references marked as test code inside
production files. If only those site marks are available, the browser uses
them when each indexed scope has syntax and build coverage. An explicit
policy path pattern still supplies the entire test classification.

The root gap total counts each recorded row, including rows from test files
and rows with no known place. The place of an unresolved-root gap can come
from its recorded anchor. Directory, module and cycle queries select gaps
with a file in the chosen scope. Kind and place counts count rows, with
any multiplicity still available on the original row.

Selection panels group reference evidence by depending file or referenced
definition. Scope selections report directions crossing their boundary.
File and definition selections refer to separate identities. Definition
neighbours include references involving owned members and retain
unlocated observations and unplaced targets separately. Open a returned dependency group to
page its source sites. Role totals describe the roles carried by those
retained observations and can overlap. Unlocated observations and targets
without a primary definition stay explicit.

Policy queries accept typed rule evidence from the CLI projection.
Declarations, observations, external unresolved evidence and violations
remain separate. The counts use the CLI's relation, site and placement
choices. A count of zero with held evidence describes zero recorded
occurrences within partial coverage. A matching complete report group can
show its incident directions. For a folder or cycle without required
file-level evidence, scoped policy counts are unavailable.

Two native views can be compared directly from their snapshots. For each
figure family the model returns the values on both sides and the reasons
a change is unavailable. It supplies cycle files and observed directions
that enter or leave when their scope and evidence are comparable. The
Compare binding keeps both graphs in its worker and reuses those native
queries for scoped comparisons.
Reference figures check both the Base and Syntax layers because syntax can
change the attribution of a base reference. They also check Build when a
recorded test file list filters the graph. The paired map checks Build for
direction changes even when tests are included, since the compared records
include the per-site test flag. An unavailable comparison still carries the
observed values and its reasons.
Paired map directions distinguish moved reference locations from changed
reference facts. The source and destination keys and files, roles, test
flags, provenance and multiplicity must match. A changed reference or
target definition range within the same file then counts as a location
change, with both original reference lists available.
An opened bundle can provide its policy and report with the snapshot, with
source byte identity checked before the report becomes query evidence.

## Native interface for a binding

Types live under `gosanja_viewer_model::structure::summary` unless named
otherwise. Returned rows borrow the loaded model or the report. Keep owned
paths or keys in a binding handle, then use them to look up the evidence in
the originating query.

| Rust operation | Input and result |
| --- | --- |
| `SnapshotModel::summary` | `SummaryOptions<'_>` → `Result<Summary<'_>, SummaryError>` |
| `Summary::view` | `Scope<'_>, ReferenceFilter` → `Result<SummaryView<'_, '_>, SummaryError>` |
| `SummaryView::cycle_counts`, `cycles` | `CycleCounts`, or `PageRequest` → `Result<SummaryPage<Cycle<'_, '_>>, SummaryError>`. The cycle provides `files`, `directory` and `view`. |
| `SummaryView::file_fan_in`, `module_fan_in` | `PageRequest` → `Result<SummaryPage<FanIn<'_>>, SummaryError>` |
| `SummaryView::gap_kinds`, `gap_places`, `gap_rows` | Kind totals, paged places, or paged rows with an optional `GapKind` filter. |
| `SummaryView::gap_files`, `gap_file_rows` | Page files for one kind by descending observation count, then by path. Page the recorded observations for that kind and file. Use `None` for rows with no recorded file. |
| `SummaryView::item_counts`, `dependencies` | A `DependencySelection` and, for dependencies, `Direction` and `DependencyGrouping` → `ItemCounts` or `Dependencies<'_>` on success. Open its `groups` and each group's `evidence` with `PageRequest`. |
| `SummaryView::file_dependencies`, `file_dependency_sites` | Page the file pairs inside the view, then page a pair's `EdgeReferenceSite` rows by source and target path. |
| `SummaryView::compare` | The other `SummaryView<'_, '_>` → `Comparison<'_>` with figure values and compatibility reasons. |
| `SummaryView::compare_map`, `compare_map_changes` | The other view and a shared `MapQuery` → paired cards, directions, counts, and filter totals. |
| `SummaryView::policy`, `compare_policy` | Typed `PolicyRule<'_>` evidence → `PolicyView<'_>` or `PolicyComparison<'_>`. Policy pages are optional when the selected scope cannot be attributed from the report. |

For the map, call `view.filtered_map(query: MapQuery<'_>)` and use its `FilteredMap<'_>` as the source for cards, directions and filter
chips. The view supplies the test file basis. Set the grouping and expanded item IDs
in `MapQuery`, and the selected roles and minimum site count in `MapFilter`. Roles are an OR selection.
One site contributes once, including when it carries several selected roles.
The minimum is applied to each actual direction after tests and roles. Expand
a shown parent by including its `MapItemId` in the next request. A child
carries the parent ID for layout. Sites move to visible descendants when
their endpoint location identifies the descendant. A site without a placed
target definition stays on its original aggregate endpoint. Thresholds and
hidden counts describe the resulting visible directions.
`hidden` attributes each removed dependency to the first filter that removed it.
Files hidden by tests are counted separately. Items remain visible when
their references disappear. Call the filtered direction's `evidence` to page
the exact sites used in its `references()` count. Use the direction's
`grouped(DependencyGrouping)` to consume those same sites by source file or
referenced definition. For standalone file, definition or scope panels, use
`SummaryView::filtered_dependencies` with the chosen roles. These panels
use the view's test basis and the selected roles, with no minimum arrow size.

A representative source file is a viewer navigation choice based on the names of visible indexed files, outside the snapshot fact schema.

Compare uses the same projection on each side. It pairs cards by their
typed paths or policy names and dependencies by their ordered endpoints.
Tests and reference roles apply independently. Either side can satisfy
the minimum count, and a selected change kind applies last. A recorded
direction filtered to zero keeps its identity. An absent or unavailable
observation has its own state. The binding opens the retained sites of
the selected side using the same grouping and paging as the Map panel.

Use the parent scope route, reference filter and `Cycle::id() -> String` in
an address. Resolve the ID with `SummaryView::cycle_by_id(&str)` after opening
the snapshot. The ID is safe to use in a URL and is stable across reloads
when the ordered membership remains the same. If the membership is no
longer a cycle in the current view, retain the parent scope.

The query's origin comprises the loaded snapshot, selected scope and
reference basis. Include that information in a binding handle for a cycle
or dependency group and validate it on the next request. Do not put a
snapshot-local numeric index on the wire as an identity across loads.

## File definition maps

Call `SummaryView::filtered_definition_map(path, query)` for a recorded file
in the scope. The outline contains the placed definitions that pass the test
filter. The scene contains the visible groups and definitions. By default it
folds structs, enums and unions with members. Pass
`DefinitionExpansion::Collapsed` with the closed keys for a subsequent query.
A focused view uses the anchor's exact endpoints, includes placed peers in
other files and displays the recorded local containing definitions.

Each reference observation keeps its original endpoints. Rows for the same
original pair and source range coalesce with the surviving roles and
provenance. Folding redirects drawn endpoints to the visible ancestor.
Observations within one folded item remain available through
`group_evidence`, and a genuine self-reference on the visible definition
draws a line. `direction_evidence` pages the same located sites as the visible
line count.

The test filter uses the selected policy's complete paths when supplied and
the recorded definition and source-span classifications. The query includes
all evidence when the test filter is unavailable. Dependency impact counts
use the visible endpoints and attribute removed lines to tests, roles and
the line minimum in that order. The recorded definition total still includes
test-hidden definitions.

Use `neighbors` with an exact definition key for its incoming and outgoing
tabs, including unplaced endpoints and site-less evidence. These tabs apply
tests and roles and keep their observations when the line minimum changes.
Use only rows with a recorded site for located-site totals, and keep peers
without a primary definition explicit.

The browser's file scope carries a parent scope and the Whole file or
Selected definition view. Definition identities are full SHA-256 digests
of the exact snapshot keys, encoded as unpadded URL-safe Base64. A focused
address carries the anchor once. Expand and collapse state stays with the
file and view in the current tab. The native projection supplies the
original endpoints and the placed target for each reference site. The
source pane can follow that target from the highlighted name.

## Loading attached policy evidence

Use `ReportedSnapshotBuilder::begin(manifest_bytes, Limits)` to open a
snapshot with report verification. Feed the other graph members in
`gosanja_schema::bundle::GRAPH_NAMES` order using
`read_table(Table, Option<&[u8]>)`. Preserve the difference between an
absent member and present empty bytes. In a bundle, check each entry's
header and CRC before supplying its body. Pass the three optional bytes
together in `PolicyAttachment` to `finish`. The existing plain snapshot
builder continues to take its existing table order.

The returned `ReportedSnapshot` exposes the graph through `snapshot()`,
`policy_availability()` and the verified `policy_rule_names()`. Call
`summary(rule)` for module memberships and the selected rule's test paths.
Use `with_policy_rule(rule, visitor)` to query typed direction evidence and
serialize the requested page within the visitor. A missing or rejected
attachment leaves the graph available and uses the snapshot's own test
evidence. A scope without matching complete report membership has
unavailable policy counts.

## Release figures

To check the Rust 0.5.0 and 0.6.0 workspaces, generate and validate both
snapshots using the source commits and common toolchain recorded in
[release self-index history](../../docs/self-index-history.md). The
historical 0.6.0 CLI accepts the same index command with
`--without-sources` omitted. Run the optional native test from the
repository root with the two output directories:

```sh
GOSANJA_SUMMARY_BASELINE_OLD=/path/to/rust.old \
GOSANJA_SUMMARY_BASELINE_NEW=/path/to/rust.new \
cargo test --manifest-path viewer/Cargo.toml --locked -p gosanja-viewer-model \
  --test structure_release historical_summary_matches_both_release_captures \
  -- --ignored --nocapture
```
