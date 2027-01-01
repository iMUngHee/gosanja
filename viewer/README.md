# Gosanja viewer

The static web viewer opens individual snapshots and release comparisons.
Choose **Explore Rust example** to try the map and source reader with the bundled
two-file project. The viewer fetches the example from its own site on demand.
It stays out of the recent snapshots list. The overview starts with the
project's file tree and recorded counts at each path. Open a file to reach its
definitions, then follow relationships or inspect gaps. Browse targets, layers and
external package uses separately. Attach the original file to inspect code
with an index anchor. Source is displayed only after the model verifies its size
and SHA-256. The worker keeps the open snapshot and attached bytes in memory.

The source pane scrolls continuously through the verified file. Use
**Find in source** to search the whole file or **Select and copy source** to
select across the rendered rows. The read-only selection field initially selects
the recorded body or the current search match when available. Syntax colors for
Rust, Go, JavaScript, TypeScript, JSX/TSX and the code of Svelte and Astro
components load from the static app.

Press **Ctrl+K** or **Command+K** to find files, definitions and commands in
an open snapshot. The list holds every match, and the arrow keys, **Page Up**
and **Page Down** move through it. In **Compare**, this shortcut finds commands
only. Returning to **Map** restores search in the open snapshot.

Opening a source location selects its file in the tree. In relationship
evidence, **Previous site** and **Next site** step through the recorded
locations. Source starts
with wrapping off. Enable **Wrap lines** to keep continuations aligned
with the line's indentation.

Choose the source project folder to attach files as you browse. The viewer
uses the relative paths returned by the browser. A browser can return only
part of a large checkout with symbolic links such as pnpm's dependency
directories. If the reported paths omit a known source file, attach it
directly or select a source-only copy with the same project-relative paths.

The browser address carries the current view and theme. A same-origin snapshot
reopens from the saved URL. For a snapshot on another origin, the viewer fills
the URL field and waits for you to open it. For a local snapshot, choose the same
files again to resume the saved selection. The snapshot switcher retains opened
inputs in memory for the current tab.

## Discuss a boundary

Open **Layer map** in Map with a verified module policy. Select one or more
modules to see which references enter, leave or stay within the selection.
The map starts at the snapshot root with all reference roles and no minimum
above one. Select a direction to see its evidence, then use Back to restore
the boundary. The URL carries the selection. A module description comes from
the snapshot. A reference does not establish execution order or traffic.

The map covers links between displayed modules. It sums placed observations
when the active rule supplies them, omitting test observations by default.
Otherwise it uses the detailed map counts. The two views can differ in their
reference kinds, treatment of inline tests and target placement. A held
verdict leaves observed counts visible without establishing conformance.

## Discuss a feature

Open the Rust example and choose a step above the map. Each step keeps the
question in sight and opens the file at the line behind that part of the
explanation. Use **Back** to revisit a step. On narrow screens the reader
opens below the map. Collapse the question to give both panes more room.

To prepare a discussion, index a snapshot directory with originals and use
`gosanja context` to find the relevant definitions. Read the source and write
a question with up to 12 steps. Use paths relative to the indexed root and
line numbers starting at 1. For the two-file Rust example, save this as
`notes.json`.

```json
{
  "question": "What happens when the list is empty?",
  "steps": [
    { "title": "Choose a branch", "note": "render checks for an empty list.", "file": "src/views.rs", "line": 4 },
    { "title": "Format the result", "note": "empty returns the text (none).", "file": "src/views.rs", "line": 12 }
  ]
}
```

With [the viewer built](#build-and-host-the-web-viewer) and `gosanja` on
PATH, run these commands from the repository root. Choose a new directory
outside the source tree.

```sh
npm --prefix viewer/web run discussion -- "$PWD/fixtures/snapshot-bundle/expected" "$PWD/notes.json" "$PWD/../discussion"
python3 -m http.server 4174 --bind 127.0.0.1 --directory ../discussion
```

Open `http://127.0.0.1:4174/`. The command checks paths and lines, packages the
snapshot, and copies the static viewer. The output includes the original
sources when present. The address fragment contains the notes and a viewer
identity for the graph. A link to another graph cannot activate the steps.
The notes are the author's interpretation. The viewer verifies the source
and does not check that the explanation follows from it. Share the directory
and links only with people who may read both. Use localhost or HTTPS for
the browser's integrity checks.

## Display language

Use **Language** on the open screen or in the viewer header. **Browser default**
uses the first supported language in the browser's preference list and falls back to
English. Choosing English or Korean explicitly adds `lang=en` or `lang=ko` to the current
address. Select **Browser default** to remove that preference. Bookmarks carry any explicit
language choice together with the current view. Going back to an address without a language
keeps a language chosen in the same open document.

The viewer localizes its controls, counts and descriptions. Recorded names, paths, source,
provenance, schema values and gap codes keep their original spelling. Kind badges and coverage
notes explain recorded codes in the display language. File, line and column coordinates
use plain digits. Open **Technical diagnostic** to read the original error detail along with
the file and record number when available. The copy button appears when the browser supports
clipboard access.

## Explore snapshot structure

Open **Structure** to see recorded files and directories as a directed map. Double-click
a card to open it, or open **File tree** to browse paths and **Map properties** for
scope details. **Fit map** fits the scope while keeping names readable at 53% zoom
or higher. Use **Map direction** in the Structure header to choose **Left to
right**. The default lays out dependencies from top to bottom. A bookmark
stores the left-to-right choice in `map-direction=right`. In either direction
the map uses shared corridors, with separate ports for incoming directions and
dashed arrivals on directions that return to an earlier or the same layer. Independent lines stay at least four CSS
pixels apart at Fit. Scroll,
drag, or use the visible controls to see the rest of a large map. Use the zoom buttons or Ctrl-scroll (Command-scroll on macOS) to zoom and
**Reveal selection** to find the selected card or edge.

While nothing is selected, **Overview** beside the map lists the modules with
their roles when the map shows modules, the largest dependencies between its
items and the files most others depend on. Choose a row to follow it. A folder
that holds everything in the scope starts open, and stays closed in the bookmark
once you collapse it.

A selected folder or module opens on **Overview**, with the parts that use it
and the parts it depends on. A part is the module that alone owns a file, or the
file's folder when no module does, so this also works without a structure policy.
With one, modules show the role it describes, and a dependency between two whole
modules shows whether the rule allows it. Open a part to see which definitions
are used, and a definition to reach the lines. A selected file opens on its
source, and the link beside its name leads up to the module or folder that holds
it. These counts follow the test and role filters and include imports, while
`gosanja context` leaves imports out and counts lines.

Use **Ctrl+K** to find a package or another entity declared in several files.
**Source** opens the first visible declaration. Choose a file and line under
**Definitions** to open another. **Incoming** and **Outgoing** use references
recorded for the selected entity. A declaration spanning files does not assign
the entire package to the first file on the map.

Select a directed edge on the map or in a list to see its recorded reference
sites and open the first site in the reader. Hover or select a card to highlight
its recorded incoming and outgoing directions. Use **Select card** in the map
controls to do the same with the keyboard. Hover a shared line to highlight its
recorded directions, or select it to list them. Other lines and cards fade while
card names stay readable. For a selected folder or file, the panel counts incoming and outgoing
sites beyond the current map scope separately. Hidden directions within the scope
do not contribute to these counts. The outside-reference drawer lists incoming and outgoing
targets. Choose another site to move the reader to it. On a
wide screen the reader opens below the map. On a compact screen, **Source**
and **Structure map** switch between the reader and the map. Attach the recorded
source to verify it and use **Open target** when the snapshot records an exact
target. Escape returns focus to the button that opened the reader or drawer.
The scope, selection, camera and attached source persist when a panel closes.

Numbers beside branches count references in that direction. The legend explains
shared lines and the map reports branch labels and card file counts omitted for
space. Hover a branch or open its list entry to see the count. Type, constant,
and other partition the reference sites using the target's recorded kind.
Calls and implementations count separate records and may describe the same
relationship as a reference. The map shows when call facts are unavailable.
**Minimum references** filters directions by their displayed reference counts
and reports how many it hides. On compact screens, open **Map controls** for
the filter and scroll controls. **Include tests** reports hidden observations.
Coverage reports external and unassigned references separately.

Use **Reference role** to inspect one recorded role or sites with no recorded role.
On compact screens, open **Map controls** for the selector and totals. The map
keeps its layout and dims directions with no matching sites. The site list and on-map counts use
the selected role. **Minimum references** also uses that count. The scope notice
reports matching sites, role mismatches, test exclusions, and separate totals
for dimmed map and outside directions left by the cutoff. Changing roles keeps
the attached source open until you choose another site. A bookmark restores the role together with
the scope and selection.
Each site shows its recorded roles and raw provenance. Expand **Recorded roles
and provenance** for totals for the whole direction under the current test
filter. One site can count under several roles.

Review the recorded definition locations under **Grouping suggestions** before applying
a group. Use **Remove group** to return its files to directory placement. A bookmark
restores the groups you applied and the selected scope when you reopen the same snapshot.

## Summarize a snapshot

Open **Summary** from the rail to inspect reference cycles, verified structure
rules, the files most depended on and places the index could not resolve.
Select a tile or a row to open its evidence in **Map**. Structure rule figures
are available when the snapshot includes a report verified against its graph
and policy. If the report is incomplete or fails verification, the Summary
shows the cause when known. Choose **Open snapshot bundle (.gj)** there to
load a complete bundle.

The rules table separates report references, map references and references
whose target definition could not be resolved. It names what each count covers.
Files in scope that the report places in none of the rule's modules appear below
the table and beside the number of violations. A dependency through such a file
has no verdict, so zero violations alone does not cover it. On a narrow screen,
**Check first** leads to the item to inspect first.

The Summary uses the available rule or index test-file list for its reference figures and
preview. When the index supplies that list, cycles and their maps also
exclude test code marked inside other files. Use the switch in **Map**
to change whether tests are shown.
You can still find a hidden test file by name. Its **Definitions** tab shows
how many definitions the filter hides. Choose **Include tests** to see them
with their reference counts. The **Incoming** and **Outgoing** tabs also
show the filter notice while the file is hidden.

**Summary** and **Compare** leave references to `rust:module` out of cycle
counts. The fraction in **Summary** counts files on either end of an
eligible reference. References to overloads or multiple declarations count
when the group shares a file. The default `gosanja structure cycles` command
includes files with no such reference in its total. A path such as
`crate::api::run` can refer to both the module and the function. The
reference to the function still counts. A dependency visible only through a
module re-export can disappear from the cycle. An `extern crate` reference
also targets the crate's root module. **Map** and the reference lists keep
both kinds of evidence. A saved cycle whose members changed opens its parent
scope with a notice.

Open a cycle from **Summary** and show the reader. **Directions that split
this cycle** lists the effect of removing all counted references from one
file to another, assuming no replacement. The first row loses the most
mutually reachable file pairs. Ties favour fewer reference sites. Select a
row to inspect the actual references before deciding what to change. When
counts differ, each candidate also gives the total on the map. Open the
direction to see which targets and locations count toward the split.
**Largest dependencies** ranks by number of sites instead. Clear the role
filter and set the minimum to 1 to see split estimates. Large cycles can
exceed the viewer's [interactive limit](docs/summary-queries.md).

Open **Unindexed places** from the Summary to see kinds by count. Expand a kind
to see its files in count order. Choose a file to open its recorded locations
and verify the original when available.

When a snapshot records a build, the Summary header names its target and lists
any selected features in brackets. If both snapshots record different builds for
the same scope, Summary and Compare show the previous and current builds above
the results. Files and references may differ even when the source did not change.
To isolate a code change, index both revisions with the same target and features.

Use **Choose a snapshot to compare** to open a previous bundle or directory
directly. The Summary can compare two snapshots without a diff. If a layer or
tool affects comparability, both observations stay visible and the screen gives
the reason a change is unavailable. **Open in Compare** opens the same two
snapshots. Select an added or removed dependency or a cycle change to open its
evidence in Compare. See [the comparison query notes](docs/summary-comparison.md)
for the counting and matching rules.

## Compare releases

Choose **Compare releases** on the open screen or **Compare** in the snapshot
navigation. Choose a comparison `.gj` file, drop it on the comparison chooser,
or enter its address. Export one with
`gosanja diff OLD NEW --bundle --out comparison.gj`. The viewer verifies the
two snapshot identities and the included diff before replacing the open
comparison. Choose **Open separate comparison inputs** to supply earlier
snapshot folders or URLs and their structural diff independently. A comparison
requires HTTPS or a loopback origin for SHA-256 verification.

Compare uses the same explorer, map and source reader as Map. The scene starts
with the current snapshot's positions and routes. It marks added and changed
items and places removed items and dependencies beside their former groups.
Open a scope or choose an item or direction to see its old and current
observations. The filters use the available test-file classifications, the
selected reference roles and the minimum count. The comparison explains when
the two snapshots have incompatible tools, layers or classifications.
The status bar names both snapshots, shows tool and layer agreement, and
can switch test inclusion. Map and direct comparisons start with classified tests hidden.
An explicit choice to include tests survives a bookmarked address.
Without a test list, the viewer keeps the files visible. Comparisons opened from Summary use its recorded test basis
for each snapshot.

With no item selected or change filter applied, **First changed file** opens
the first visible file added, removed or edited under the current scope in
path order. On small screens, open **Changes in scope** to see the button.
A change in counts alone does not qualify. Use **Back** once to
return to the same map level.

Bundled originals open automatically after their size and SHA-256 match. When
originals are unavailable, attach the source folder for each side independently.
Selecting a changed item or reference opens the recorded locations side by side
where they exist. If only one side records a definition, the other side can show
the verified file at the same path when present.

A structural diff supplies definition and rename candidate results. Open
**Commit evidence** in the change panel to inspect those groups and attach Git
evidence for a definition or direction. When comparing two snapshots directly,
the panel shows the command that produces a comparison bundle.
**Attach commit evidence** accepts [versions 1.0, 1.1 and 1.2](docs/commit-evidence.md).
The worker checks the ordered hashes of all 21 bundle files and resolves the
attachment's definition anchors and reference sites against the corresponding
snapshots. Enter both full commit IDs to check the attachment against those IDs.
The viewer marks Git revisions read solely from the attachment as
attachment-reported. Definition evidence can report line counts. Whole-file
anchors report file history. A direction reports commits tied to the exact
counted reference sites from a 1.1 or 1.2 attachment. When no commit matches those
sites, it can show how many commits touched the files and how many file paths
the counted sites cover. An unconfirmed counterpart is labeled separately from
a retained, new, or removed reference. **Paths outside the snapshot indexes**
checks both sides of a rename.

## Build and host the web viewer

Building needs Node (22.23.4 through 22.x, or 24 and later) with npm. From the
repository root, install the WASM target and the matching `wasm-bindgen` once,
then build the binding and app with the default Cargo target directory.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.132
cargo fetch --locked --manifest-path viewer/Cargo.toml
cargo build --manifest-path viewer/Cargo.toml --locked --release \
  --target wasm32-unknown-unknown -p gosanja-viewer-web -p gosanja-viewer-map-wasm
wasm-bindgen --target web --out-dir viewer/web/bindings --out-name gosanja_web \
  viewer/target/wasm32-unknown-unknown/release/gosanja_viewer_web.wasm
wasm-bindgen --target web --out-dir viewer/web/bindings --out-name gosanja_map \
  viewer/target/wasm32-unknown-unknown/release/gosanja_viewer_map_wasm.wasm
npm --prefix viewer/web ci --ignore-scripts --no-audit --no-fund
npm --prefix viewer/web run build
```

To use the viewer on your own machine, start it with
`(cd viewer/web && npx --no-install vite preview)` and open the address it prints.

To host it, serve the entire `viewer/web/dist/` directory over HTTP(S), keeping its relative
asset paths and third-party notices. Serve JavaScript as `text/javascript` and
the WASM asset as `application/wasm`. The app can live under a URL prefix.

If the host sets a Content Security Policy, the app response must permit its
same-origin worker with `worker-src 'self'`. The app and worker script responses
must permit WebAssembly compilation with `script-src 'self' 'wasm-unsafe-eval'`.
The app document also needs `connect-src 'self'` to fetch the map WASM.
Allow the app origin and any approved
snapshot origins in the worker's `connect-src` allowlist. For a host that applies the same
header to both responses, one example is

```http
Content-Security-Policy: default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self' 'sha256-38RhXrc7EdReTKsOm23ZPOCUgniTUUcjky8QOOrQx6o=' 'sha256-gYiS/BvZvRcK27JIXTuwhZ3hs2+VJ1X+2gUlE+farlg='; img-src 'self'; font-src 'self'; connect-src 'self' https://snapshots.example; base-uri 'none'
```

The two style hashes name styles emitted by the pinned `react-aria` 3.54.0
package. The first is `usePress` button touch behavior. The second is
`usePreventScroll` scroll containment for the modal on iOS. Blocking the
first changes touch activation behavior. Blocking the second allows nested
modal scrolling to reach the background on iOS.

Drop a local `.gj` into the viewer, choose it from the file picker, or open
its HTTP(S) address. Directory input can be dropped, selected or opened
from its base URL. A direct `.gj` address downloads the bundle once and
then opens it through the same admission and source checks as a local file.
A sourceful export opens verified originals as soon as a file is selected.
Thin exports support attaching a source file or folder.

Serve the graph files, including empty tables, at one static base URL. To display
attached originals, serve `sources.json` and each `source-<sha256>` beside them.
A different origin must allow the app's origin in its CORS response. A signed
object URL authorizes one object. Hosted `.gj` files can be downloaded and opened
locally. Use `index --without-sources` or `pack --without-sources` when distributing
only graph data. A sourceful export shares the original file contents.

The browser uses the model's default limits: 256 MiB per snapshot, 128 MiB per
table, 8 MiB per JSONL record, 2,000,000 records and 32 MiB per source file. Limits
apply to decoded bytes. When intake stops early, the reported overage is a lower
bound. The limits are fixed in the viewer. Index a narrower scope or open a
smaller input if a bundle exceeds them.

## Rust model

`gosanja-viewer-model` loads a snapshot and provides read-only queries in native Rust
and WebAssembly. It consumes only bytes supplied by the caller. Snapshot discovery,
source acquisition and running the indexing engine belong to the caller.

Start a `SnapshotBuilder` with `manifest.json` and limits, then call `read_table` with
each file in `Table::ALL` order. A table may be empty. The caller can release its
bytes after the call. `finish` checks references and returns an immutable model.

The loader requires the current snapshot version while the schema is at major zero.
It checks JSONL framing, table counts, discriminants, row identities, path and range
shapes, scope and target ownership where used, closed references and acyclic
containment. It ignores unknown fields. Full producer validation, including row
serialization order and claims about symbol derivation, belongs to `gosanja validate`.
The viewer's native tests compare shared malformed cases with that validator.

Query pages have explicit coverage. A recorded empty page reports an absence of
matching snapshot rows. Unavailable layers and gaps limit what can be concluded.
A completeness-affecting gap of unknown scope applies conservatively to every
plausible scope. Hiding tests removes recorded test rows and preserves navigation
ancestors and unmarked rows. Coverage reports missing test evidence where applicable.
Offset pages default to 50 rows and accept limits from 1 through 200.
`SnapshotModel::visible_unplaced_gap_count` counts gaps without a recorded file under the given test filter.

Attach source with `SnapshotModel::source`. Its size and SHA-256 must match the file
row before the viewer decodes it. Source coordinates preserve CRLF and expose UTF-8
byte columns, UTF-16 code-unit columns, Unicode scalar columns and absolute byte
offsets. A range that cannot be mapped retains its recorded coordinates and an
explicit failure status. Use `call_observations` for call evidence that establishes
only a line or a point. File listings retain paths outside the recorded scopes,
and `scope_of_file` identifies these paths for grouping.

## Snapshot structure queries

Call `SnapshotModel::structure` with `StructureOptions` to build a reusable view of recorded
file references. Start at the root with `StructureQuery::default()` and open a directory or
group with `Scope::Node(node.info.id)`. A group sits under the nearest directory that contains
all files matched by its `ModuleRule` entries. Files with no matching rule follow their
recorded directory paths. Node IDs remain stable across scope and test selections in the
same structure model.

Use `OwnedStructure` when a session retains the loaded snapshot and the same placement
rules across requests. It shares the snapshot through an `Arc` and reuses file placement
and reference indexes for both test selections. Rebuild it when the placement rules change.

Each child reports file counts, internal, incoming and outgoing references, and its component
and layout position. The parent view folds references within a group into its internal count.
Open the group to see its files, their directed edges and any strongly connected components.
An edge leaving the scope points to the nearest outside branch. Use `StructureModel::node`
to resolve the endpoint and `View::edge_sites` to page through recorded reference sites and
target definitions. The default counts the first site of each reference row and includes
tests. Select `SiteBasis::All` to count every site or `TestView::HideTests` to exclude marked
observations and see how many were excluded. Coverage reports external and unassigned
references both for the snapshot and for the scope.

Use `View::edge_reference_sites` for the same page with the original from and to keys,
optional roles and the relation row's raw `src`. Provenance can name the core without
identifying the layer or adapter that supplied a role. `Edge::role_counts` counts each
observation once per distinct recorded role, with a separate entry for observations
without a role. Those counts can overlap. The roleless entry comes first, followed by
roles in `RefRole` declaration order. `Edge::provenance_counts` counts each observation
once by its raw provenance, so the shown and hidden counts sum to the edge totals.
Both summaries use the same site basis and test selection as `Edge::references`.

`Edge::reference_kinds` and the browser's `reference_kinds` partition those reference
sites into type, constant, and other. The shown and hidden counts across the three
categories sum to `references` in Rust and `counts` in the browser. Each category
lists its distinct `recorded_kinds` across shown and hidden sites. These are the
indexer's kind names. For example, scip-typescript can record a `const` arrow
function as `typescript:constant`.

`independent_facts` counts each recorded `call` or `implements` relation row
once, separately from reference sites. A call with a matching reference
contributes to both measures. Use the first recorded site for a fact's source
placement, then the first evidence entry with a file and line, then the source
entity's recorded placement. The reference site basis governs only
`reference_kinds`.

`call_facts.status` is `complete` when all manifest scopes have a present calls
layer and the snapshot reports no call coverage gaps. It is `partial` when some
calls coverage or recorded call rows are available and coverage is incomplete.
It is `absent` when neither source contributed. The DTO supplies the syntax and
calls layer states for each manifest scope, the number of coverage limitations,
and `observed_call_rows` to distinguish evidence such as syntax-only call rows.

`internal_relation_facts` counts rows folded into one child of the current scope.
`unmapped_relation_directions.without_references` counts placed directions and
rows with no reference edge. `reference_edge_hidden` counts directions whose
reference edge is entirely hidden by the current test filter, plus the facts
for those directions.

`external_relation_facts` covers external targets from placed sources in the
scope. Page those targets with `StructureModel::external_relations` or the
browser's `external-relations` action. The page lists the exact key and package,
ordered by shown fact count and then key. `unplaced_relation_facts` separates
rows attributed to the scope through the known source, the known target, or the
root when neither endpoint can be placed. Attribution identifies what is known
about the row's placement.

Use `StructureModel::scope_dependencies` to page through outgoing targets by definition
key. Targets with the same display name have distinct rows, and the page counts outgoing
observations without an unambiguous definition separately. Read `View.coverage` for
external package references and unassigned references, including rows without sites.

Use `StructureModel::definition_neighbors` with a definition key and direction to query
incoming or outgoing references. References from or to members with a recorded owner
contribute to the owner's counts. When both endpoints roll up to the same definition,
it appears in its own neighbor list. Evidence retains the original from and to keys
and each recorded site. For source navigation, map the recorded ranges using bytes
verified by `SnapshotModel::source`.

Call `SnapshotModel::grouping_suggestions` to request optional suggestions based on
definition containment recorded in the snapshot. Each suggestion supplies the definition
locations that support it. Files need a unique recorded owner and members need concrete
definitions. When suggestions share files, the deepest eligible owner claims them first.
Every page reports the total number of suggestions held back for this reason in
`withheld_for_overlap`. The caller can use the recorded locations to decide whether to
add a group rule.

## Diff queries

Load both snapshots with the snapshot builder. Start a diff::DiffBuilder from the diff 0.12 manifest
and supply entities, externals, relations and candidates in DiffTable::ALL order. The tables can be
empty. Call finish with both snapshot handles and a DiffOptions reference. Finish checks single-scope
metadata, counts and the keys recorded on each side and returns an owned DiffModel. The two source
models can then be released. Diff 0.12 has no snapshot or Git revision fingerprint. The host establishes
that the three supplied bundles belong together.

The model retains all diff rows. By default queries include tests, small internal changes and every
rename candidate. An explicit TestView::HideTests removes rows whose existing sides all carry affirmative
test evidence and returns the full, matching and excluded counts with each page. Recorded test
containers also classify nested definitions through containment. Opt-in path conventions are tagged
separately. Candidate evidence records the engine's ranks and scores, next
recorded margin and competing rows. Candidates stay distinct from actual rekeys.

Use impact for the four review groups, raw_rows for the unprojected input, and modules, edges and
treemap_entities for graphs and drill-down. Reference counts use each recorded reference row once and
take its first site. Entity placement and reference targets use the same definition, declaration,
group and parent rules. Coverage counts references without an assignment and visible entity rows
without a module on either side. File groups default to recorded parent directories. Hosts can supply path grouping and
dependency rules for their own workspace. Module IDs and layer order are built from the union and
remain stable when tests are toggled. Treemap weights omit the parent rectangle for any entity with
children; the parent row and entities without body evidence stay accessible.

Both sides carry recorded visibility spelling. The visibility transition fact is present only when
the diff producer records a changed visibility property. The public surface includes additions,
removals and recorded visibility changes classified as public by the caller's heuristic profile.
Other entity rows remain in the internal review group. Rows with no public or non-public classification
are marked unclassified and counted separately. Lines- or outline-only changes carry their own tag.
Entity names and parent names are separate, leaving display conventions to the host. A nearby gap
(within two lines) describes proximity. File and layer failures have separate evidence, and the header retains the
diff manifest's comparison omissions. The score, visibility, test and coverage facts describe the
recorded index; the Git host owns any commit attribution. For Git or source navigation, entity anchors
carry the side's entity key, canonical path, recorded name and body ranges, file size and SHA-256.
The model never opens files or invokes Git.

## Commit evidence

To generate Git evidence for a comparison, use the repository's pinned Rust
toolchain and Git 2.45 or newer. Pass the exact comparison bundles and their
revisions. The native producer writes the optional attachment to standard output.

```sh
cargo run --release --locked --manifest-path viewer/Cargo.toml -p gosanja-commit-evidence -- \
  --old-snapshot OLD --new-snapshot NEW --diff DIFF --repo REPO \
  --old-rev OLD_RELEASE --new-rev NEW_RELEASE > commit-evidence.json
```

The producer follows the first-parent chain through New. It can attribute a New
endpoint merge against its first parent when a unique patch hunk qualifies.
An earlier merge with no Git range-trace hunk leaves the entry ambiguous.
See the [attachment format](docs/commit-evidence.md) for limits and missing evidence.
Sharing the attachment discloses commit subjects and paths.

## Verification

The root gate runs `viewer/check.sh`. It also runs on its own from any directory.
Install a [Node release from the gate requirements and verification record](../docs/CONVENTIONS.md#the-gate) with npm, `cargo-deny`, and the WASM target for the
pinned Rust toolchain. Put the matching `wasm-bindgen-cli` on PATH and prime the
npm cache once before running the offline web build.

The viewer checks its production dependencies for both targets. The repository's
root policy also covers the core validator used by viewer tests.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.132
npm --prefix viewer/web ci --ignore-scripts --no-audit --no-fund
viewer/check.sh
```

The viewer gate runs the locked Oxlint with only
`typescript/no-explicit-any` enabled in `viewer/web/src`. Run the cache
preparation command above with optional dependencies enabled on the target
OS and CPU, using the same C library on Linux. npm selects the matching
native binding from the lock. Keep that npm cache available when running
the offline gate.

The browser check needs the Chromium build pinned by the npm lock and its OS
libraries. Install it once, then run the live section from the repository root.

```sh
npm --prefix viewer/web exec -- playwright install chromium
scripts/check-live.sh viewer-browser
```

The browser runner chooses two free loopback ports. Set
`GOSANJA_CAPTURE_DIR` to an existing directory when you want test screenshots.
Set both `GOSANJA_APP_PORT` and `GOSANJA_FIXTURE_PORT` to override the ports.
The standalone fixture server accepts `GOSANJA_BENCHMARK` as the directory
for a snapshot served under `/snap/benchmark/`.

To exercise the map against real inputs, prepare a validated Gosanja 0.4.0 release
snapshot and a validated typescript-eslint v8.74.0 workspace snapshot with its locked
dependencies and generated AST declarations. Put each snapshot beside its exact indexed
source under a common directory. The browser tests read `rust/snapshot`, `rust/source`,
`typescript/snapshot`, and `typescript/source` within that directory.

```sh
GOSANJA_STRUCTURE_CORPUS=/path/to/paired-corpora scripts/check-live.sh viewer-browser
```

The npm license check reviews optional platform packages as well as the runtime
tree. The MPL-2.0 Lightning CSS packages belong to the build toolchain. The
static output collects the runtime npm and linked Rust license notices.

For a native measurement, supply a directory holding a validated snapshot to the
release example. To measure peak RSS on Linux, run the built binary as a fresh
process under `/usr/bin/time -f '%M KiB'`.

```sh
cargo build --manifest-path viewer/Cargo.toml --locked --release --example memory_probe
viewer/target/release/examples/memory_probe /path/to/snapshot
```

### Structure checks against the Gosanja 0.4.0 release

From the repository root, archive the release tag and use the tools built from that
tag to index and validate its source. The ignored integration test uses that snapshot
to check the file cycle and the original evidence for grouped definition references.

```sh
scratch=$(mktemp -d)
mkdir "$scratch/source"
git archive v0.4.0 | tar -x -C "$scratch/source"
(
  cd "$scratch/source"
  cargo build --release --locked --target-dir "$scratch/target" \
    -p gosanja -p gosanja-adapter-rust
  "$scratch/target/release/gosanja" index --root . \
    --adapter "$scratch/target/release/gosanja-adapter-rust" \
    --out "$scratch/snapshot" --layers base,syntax
  "$scratch/target/release/gosanja" validate "$scratch/snapshot" --root .
)
GOSANJA_STRUCTURE_BASELINE="$scratch/snapshot" \
  cargo test --locked --manifest-path viewer/Cargo.toml \
  --test structure_release -- --ignored --nocapture
```
