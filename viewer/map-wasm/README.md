# Map scene bindings

`CompoundMapScene` supplies nested containers, exact pin revisions, shared
strokes, capped Fit and minimap geometry. See the
[compound scene input, packed arrays and browser proof](../docs/map-scene.md).
The model owns eligibility, identifiers and the source evidence belonging to
each dependency. The scene places the admitted items and routes the admitted
directions.

Create a `CompoundMapScene` for each geometry revision and call
`take_packed()` once. Retain the arrays for painting and use `view_state()`
for changes to the camera and selection. Pass pointer positions, viewport
dimensions and pan deltas in CSS pixels. Free WASM wrappers after reading
their JavaScript values.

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
