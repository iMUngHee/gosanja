# Compound map scene

`gosanja-viewer-map-scene` turns one visible scope into an immutable
`CompoundScene`. The caller supplies stable item IDs, parent IDs for expanded
groups, order hints, kind and language, measured widths, and file and definition
counts. A collapsed directory is a card. An expanded directory is a container
with a selectable 24-unit header and explicit children. Cards are 54 units high
and at least 156 units wide in both flows. Measure the two rows with the active
font and locale when deciding the width. A missing language produces empty
display metadata.

Supply a unique ID, actual source and target item IDs, and reference count for
each visible direction. Keep the evidence handle associated with that ID in
the caller. Use the same `style_group` for compatible lines and different
groups for semantic styles that must stay distinct, such as production and
test-only relationships. The scene orders siblings deterministically from
their local dependency graph and hints. It routes through the borders between
the actual endpoints. Ports on enclosing groups align with the descendant
they serve. The router compares distance and bends so an inner corridor
can win over an exterior detour. Strokes may share a lane when they have
matching style and travel direction. Each shared border port collects
directions crossing the same group face in the same direction and style.
Return dependencies use a separate entry or exit when the geometry
allows it. Parallel corridors that cannot share a track keep at least
eight units between tracks. An unrelated card also has eight units
of route clearance. The scene can widen its routing space
when the initial placement cannot supply this clearance. A shared
stroke or arrival names only its real members. An individual direction
keeps its own ordered stroke indices.

For larger routing grids, a valid short-bend route can avoid searching the
grid. When a search is necessary, start with card boundaries, clearance
lanes, and ports. Try the finer coordinates if those choices cannot route
the direction. Large grids store visited states on demand and use a fixed
search-state budget.

In horizontal flow, connected root containers use dependency ranks so a
forward direction can cross between the facing group boundaries. Where
rank spacing reserves room for counts, it uses the label extent along the
flow and leaves room for the bends where routes join or split.

A pin is an exact world origin for an item or container. Recreate the scene
with that pin to accept a move. Recreate it with empty pins to reset. A
conflict rejects the revision as a whole. `nearest_pin(id, x, y)` proposes a
nearby free origin against the visible siblings and an anchored parent's
minimum interior. The caller can choose the exact drop or offer the
proposal. Keep the current revision until the new one is admitted.

## Browser interface

Use `new CompoundMapScene({ revision, items, directions, pins, flow })` from
the generated `gosanja_map` bindings. Flow is `down` by default, with
`right` available. Take the packed arrays once using `take_packed()`.
Keep the JavaScript arrays and release the wrapper. The tables sort items
and directions by their respective IDs. All indices and offsets are in
records or elements of the named table. World boxes use left, top, width,
height. CSS pixels belong to the view API.

The browser can build the first layout on the canvas thread when it has at
most 12 items and 16 directions and needs neither historical geometry nor
both flow directions. A dedicated worker builds the other layouts and
transfers the immutable result to the interactive canvas. `layout_bytes()` and
`CompoundMapScene.from_layout(bytes, revision)` are private to two instances
of the same viewer build. Keep the camera, hit testing, and focus with the
displayed scene. Publish new geometry and a successful pin change together.
While a replacement is pending, the displayed scene remains available for
panning and zooming. A cancelled or rejected replacement cannot alter the
displayed geometry or persisted pins. When Structure returns to an earlier
scope after a rejected layout, its breadcrumb identifies the displayed scope
and its notice names the scope that failed and retains the layout diagnostic.

Compare sets `ordered_root` for captioned groups. Each root item gets
a separate band along the flow, ordered by rank, ordinal and ID.
Use the packed container box for the caption and the legend's scroll
destination. Inside a band the scene places cards and routes normally.
Each direction can supply `label: { kind: "measured", size: [width, height] }`
for localized text, or `label: { kind: "omit" }` when it draws no label.
The size includes padding in world units. A missing override uses the
scene's numeric count size.
The placement keeps count boxes clear of card bodies, container headers and
container borders, including counts requested after the scene is built.

| Field | Element type | Stride and fields |
| --- | --- | --- |
| `revision` | number | Caller-supplied unsigned ID |
| `bounds` | Float64 | 4, scene box |
| `items` | Uint32 | 8, ID, parent row plus one (zero for root items), flags, depth, computed rank, computed ordinal, files, definitions |
| `boxes` | Float64 | 4, box in item order |
| `text` | String | 3, label, kind, language in item order |
| `directions` | Uint32 | 9, ID, source ID, target ID, references, style group, feedback flag, offset in `path`, path length, arrival row |
| `path` | Uint32 | 1, stroke row in path order |
| `strokes` | Uint32 | 4, offset in `members`, member count, flags, style group |
| `curves` | Float64 | 6, start, quadratic control and end point, in stroke order |
| `arrivals` | Uint32 | 5, offset in `members`, member count, target ID, style group, feedback flag |
| `triangles` | Float64 | 6, filled head tip and two base corners, in arrival order |
| `members` | Uint32 | 1, sorted direction IDs within each referenced run |
| `borders` | Uint32 | 2, direction ID and crossed container ID, in travel order for each direction |
| `border_points` | Float64 | 2, crossing point in border order |
| `labels` | Uint32 | 1, direction ID per available anchor |
| `label_boxes` | Float64 | 6, label box and leader attachment point, in label order |

Item flag bits 0 and 1 indicate container and pinned. Stroke flag bits 0
and 1 indicate quadratic and feedback. Draw a straight line when bit 0 is
clear, ignoring its control point. Paint each shared stroke and filled head
once, using the strongest visible emphasis among its members. When drawing
a count away from the line, join its box to the leader attachment point.
Keep the counts visible in scopes with at most 12 dependencies. The Map
supplies `inline_labels: true`. This puts counts on their routes in both
flows, preferring an unshared segment when the box fits, and leaves counts
that cannot be placed in the panel. Hovering or focusing the count
highlights that direction and its endpoints. Activating it opens the
dependency's evidence. Existing callers can omit the option to keep the
margin annotations. For denser scopes use selection, hover and the counts
setting.

`fit(width, height)` centers the whole scene with a scale ceiling of 1.
`fit_initial(width, height)` uses the same ceiling and a 0.7 floor. If
raising the scale to the floor prevents the whole scene from fitting, it
aligns the leading edge along the flow. Across the flow it centers a
scene that fits within the insets and aligns the leading edge otherwise.
Use it when opening a scope or switching direction.
Top-to-bottom placement wraps a sibling layer when adding another card
would exceed 1,040 world units. A single wider group keeps its width.
The scene assigns the resulting row order before routing its directions.
`pan(dx, dy)`, `zoom_at(x, y, multiplier)` and `view_state()` share a
CSS-pixel camera. Convert pointer coordinates through that camera to
propose a pin. `hit(x, y)` reports an item ID or visible real direction IDs.
`pick(x, y)` additionally selects a unique hit. An ambiguous hit is a
candidate list for the caller. `hidden_count` counts hidden members of
the selected stroke or arrival. Fully hidden geometry cannot win a hit.
When two visible strokes have the same distance, the packed order
chooses the winner. `select(kind, id)` supports explicit choices
including groups and directions. `set_hidden_edges(ids)` updates focus and
picking without replacing geometry.

For a definition map, `reveal_item(id, width, height)` pans only far
enough to show the card's label or group header. Use `item_anchor(id)`
and `align_item(id, x, y)` to retain the selected label's CSS position
across the Whole file and Selected definition layouts. Both operations
preserve the current zoom. `offscreen_items(ids, width, height)` returns
edge and item ID pairs for the caller's reveal controls.

`focus()` returns one item code per packed item and one direction code
per packed direction. Item codes are 0 other, 1 selected, 2 neighbour.
Direction codes are 0 other, 1 incoming, 2 outgoing, 3 both, 4 selected,
5 hidden. Retain blue for outgoing and orange for incoming. `minimap(width,
height, miniWidth, miniHeight)` returns an aspect-preserving transform for
the same geometry, a visibility flag and the clipped viewport box in
minimap pixels. Draw the overview with the retained boxes and strokes.

`focus().unplaced_labels` lists the visible direction IDs whose counts
would be shown for the current selection and scope size but have no
line anchor. Display their endpoint names and counts in the direction
list. The direction table supplies the count and both endpoint IDs.

## Structure and Compare integration

The Structure view supplies stable scope and file identities. For
expanded groups, load each child view for its internal dependencies and
use the owning view's reference sites for cross-border endpoints. An
outside endpoint moves to a displayed descendant only when its recorded
source or target file identifies that descendant. Keep the aggregate
group endpoint for remaining sites. Reconcile the split counts to the
owning aggregate before routing. In Compare, retain evidence and pin
state per snapshot and scope. Theme, locale, source navigation, pin
persistence, the drag threshold, and the accessible item and direction
list belong to the application.

The [Map canvas](../web/src/map/compound-map.tsx) and [Compare canvas](../web/src/map/compare-map.tsx)
paint packed scene records through the [shared painter](../web/src/map/compound-painter.ts).
Both use scene hit testing and camera transforms. The binding smoke check
guards the public exports after retirement of the flat geometry interface.

For an overview with at most 12 dependencies, the packed scene includes
their count labels. A dense view can ask `requested_labels(ids)` to attempt
placement for its visible counts, including a single hover, selected
dependencies or all counts when the setting is on. This returns aligned
ID and box arrays in the packed label format without rebuilding routes.
The Map panel lists counts for requested IDs with no resulting box.

The standalone Iced proof draws only compound primitives. In a
graphical Linux session, run:

```sh
cargo run --locked --offline --manifest-path viewer/map-scene/proof/iced/Cargo.toml
```

The first-frame log reports the containers, cards, shared strokes and
arrival heads drawn by the native canvas.

## Render a reference

The browser proof accepts a JSON array. Each record has a unique
`scope` name and the `items` and `directions` arrays accepted by the
generated interface. For the Gosanja reference, index the repository at
`be405151da629eca14a631ed33ee43f55f724906` with Gosanja 0.6.0, Rust 1.99.1,
and base and syntax layers, then validate the resulting snapshot. Keep the
Rust toolchain and indexer fixed for comparisons.

```sh
gosanja index --root "$reference_checkout" --out "$reference" --layers base,syntax
gosanja validate "$reference" --root "$reference_checkout"
```

Load the validated tables using `SnapshotBuilder` and query the
`StructureModel` physical views at `adapters/rust/src` and `crates/core/src`.
Use the immediate children and their Child-to-Child directions. For expanded
references, open `base` in the adapter and `diff` in core. Page each owning
boundary `edge_reference_sites` handle, retain unresolved endpoints, and add
the expanded directory's internal directions from its child view. Those
scenes have 19 items and 63 directions, and 24 items and 78 directions,
respectively. Project the
five Rust ownership modules from the root structure policy into the
`adapters` and `crates` containers under `root-policy`. Retain the seven
observed directed module pairs, with production and test counts in their
evidence. Use the path in each definition to obtain card counts under that
physical path. The reference has 14 items and 45 directions in the
adapter, 17 items and 56 in flat core, and five module cards across two
containers with seven directions at the root.

With the generated web bindings and the viewer's locked Playwright
installation, run the proof from the repository root. The optional final
directory supplies the approved `rust.svg`. If the locked Playwright
installation is in another checkout, pass that checkout's `viewer/web`
directory in the fourth positional argument.

```sh
node viewer/map-wasm/tests/render-compound.mjs "$bindings" "$inputs" "$captures" \
  viewer/web "$icons"
```

The proof measures the name and counts together in Chromium for each
reference card and applies the same measured width to all captures.
The 304-unit proof width limit determines when a name gets an ellipsis.
The fixed-density control retains its supplied 156-unit card widths.
The 800 × 900 captures include matched default, pinned and reset views,
separate Fit, direction focus and zoomed minimap views, and a DPR 2 root
sample. `measurements.json` records the input digest, Chromium version,
camera, exact pin offsets, reference label obstruction checks and geometry
counts. It lists each span of at least eight world units occupied by
multiple parallel tracks within 24 units of their neighbours, with
their coordinates and minimum spacing. The input can also include
the 20-card control to capture both
flows. The generated binding smoke exercises the same API without Chromium.

### Removed items and directions

Compare supplies the same current items, measured labels, directions, and pins
as Map. The optional `historical` input supplies removed items and directions.
`CompoundScene::layout_with_history` finishes the current scene first, then
places removed items. Current cards, direction routes, and border ports keep
their coordinates in both flows.

A removed child uses an empty position inside its current group when one is
available. Otherwise the scene tries a rectangular extension that preserves
current paths and boxes. If the extension is blocked, the scene puts the child
in the closest available attached area. The browser names the area after the
group, shows its removed-item count, and draws a dashed connector when the
borders are separated. The new area participates in Fit and minimap bounds.
Selection uses the same item coordinates as the canvas.

`historical_areas()` provides attached area bounds and child IDs to the
browser. `measured_labels(ids, sizes)` places the wider previous/current
count labels against the existing geometry, preferring an exclusive part of the
direction where available. It returns the anchors for painting and leaves the
packed scene intact. The native tests compare current boxes and directed routes
in both flows and cover both outward extension and attached placement.
