# Map scene bindings

`CompoundMapScene` supplies nested containers, exact pin revisions, shared
strokes, capped Fit and minimap geometry. See the
[compound scene input, packed arrays and browser proof](../docs/map-scene.md).
The flat `MapScene` below serves the Structure and Compare viewers until
they migrate.

`gosanja-viewer-map-scene` lays out cards and routes edges from the supplied
ranks, ordinals and IDs. `gosanja-viewer-map-wasm` exposes the same layout,
camera and selection to browser callers. The model or caller owns the IDs and
the meaning of related evidence. It filters which nodes and relationships are
eligible for the map before creating the scene.

Create a `MapScene` for each geometry revision and call `take_packed()` once.
Keep the returned arrays and labels for painting, and use `state()` for changes
to camera and selection. A theme change uses the same retained geometry. The
generated declarations describe the packed arrays and their record strides.
Free the WASM wrappers once the JavaScript references have been read.
Pass pointer positions, viewport dimensions and pan deltas in CSS pixels.
`uses_fixed_order` reports whether the geometry follows the supplied order.

The scene widens corridors and rows where parallel paths need space. Their
minimum pitch is four world units, equivalent to 2.12 CSS pixels at the 0.53
label threshold. Zooming below that threshold reduces the on-screen spacing.
Distinct edge IDs remain individually selectable and retain their own paths.

For an initial scope view, `scope_starts_grouped(childCount)` is true above
24 children and rejects invalid unsigned 32-bit counts. The scene keeps every
node supplied by the caller, so the view can show all children when the user
opens a group. For up to 24 cards and 96 edges,
Rust can adjust the order inside each rank. Long edges pass through intermediate
occupied ranks during ordering. Two series of up to 12 sweeps, adjacent swaps
and moving same-rank arcs across cards share a cap of 144 candidate scenes.
The 72 million operation budget accounts for the initial score, crossing
measurements, lane ordering and rebuilding the scene. The budget uses
estimates so the output stays independent of machine speed. Extra-dense or
expanded scopes use the supplied order and allocate distinct aisles to long
edges in each row.
The supplied ranks and available ordinal slots stay fixed.

## Reproduce the checks

The viewer gate runs the native layout tests and generated WASM binding smoke.
To run the Canvas benchmark with Chromium and Firefox, use the web viewer's
locked Playwright package and installed browsers.

```sh
cargo build --manifest-path viewer/Cargo.toml --offline --locked --release \
  --target wasm32-unknown-unknown -p gosanja-viewer-map-wasm
bindings=$(mktemp -d)
wasm-bindgen --target web --out-dir "$bindings" --out-name gosanja_map \
  viewer/target/wasm32-unknown-unknown/release/gosanja_viewer_map_wasm.wasm
npm --prefix viewer/web exec -- playwright install chromium firefox
node viewer/map-wasm/tests/benchmark.mjs "$bindings"
```

For the native proof on Linux, run the separate Iced manifest. The proof uses
the same Rust scene API. Its locked graphics dependencies are outside the
viewer workspace and its gate.

```sh
GOSANJA_MAP_THEME=dracula cargo run --locked --release \
  --manifest-path viewer/map-scene/proof/iced/Cargo.toml
```

The optional layout comparison takes a JSON map input and an independently
installed `elkjs/lib/elk.bundled.js` path. It counts centerline crossings between
segment interiors and projected overlap between parallel segments less than
one world unit apart. It also reports the minimum spacing over overlapping
parallel spans. The Rust comparisons use the same router with the original order and with an
experimental within-rank order. The optional last argument writes all three
layouts to a standalone HTML capture.

```sh
node viewer/map-wasm/tests/compare-layout.mjs "$bindings" map.json /path/to/elk.bundled.js comparison.html
```

To compare the current bounded search across scope projections, supply JSONL
files with one map input per line, with `scope` and `outsideEdges` recorded for
each projection. The script checks deterministic geometry, edge coverage and
lane spacing, and prints fixed order, bounded order and ELK measurements. It
reports the first timing separately from the five warm samples.

```sh
node viewer/map-wasm/tests/scoped-layout.mjs "$bindings" /path/to/elk.bundled.js scopes.jsonl
```
