import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

const bindings = await import(pathToFileURL(process.argv[2]));
const {
  default: init,
  MapScene,
  MapSelection,
  MapTheme,
  palette,
  max_scope_cards,
  scope_starts_grouped,
} = bindings;
const { readFile } = await import("node:fs/promises");
await init({ module_or_path: await readFile(process.argv[3]) });

const nodes = [
  { id: 90, rank: 1, ordinal: 0, label: "outer" },
  { id: 71, rank: 0, ordinal: 0, label: "모듈" },
];
const edges = [
  { id: 7, source: 71, target: 90, label: "second" },
  { id: 5, source: 71, target: 90, label: "first" },
];

const map = new MapScene({ revision: 8, nodes, edges });
const reversed = new MapScene({
  revision: 9,
  nodes: nodes.toReversed(),
  edges: edges.toReversed(),
});
const packed = map.take_packed();
const other = reversed.take_packed();
assert.equal(packed.revision, 8);
assert.equal(other.revision, 9);
assert.deepEqual([...packed.nodes], [71, 0, 0, 90, 1, 0]);
assert.deepEqual([...packed.cards], [14, 16, 132, 27, 190, 16, 132, 27]);
assert.deepEqual([...packed.node_labels], ["모듈", "outer"]);
assert.deepEqual([...packed.edges], [5, 71, 90, 0, 4, 7, 71, 90, 4, 4]);
assert.deepEqual([...packed.edge_labels], ["first", "second"]);
for (const key of [
  "nodes",
  "cards",
  "node_labels",
  "edges",
  "points",
  "edge_label_positions",
  "edge_labels",
]) {
  assert.deepEqual(other[key], packed[key], key);
}
assert.equal(map.take_packed(), undefined);
assert.equal(max_scope_cards(), 24);
assert.equal(scope_starts_grouped(24), false);
assert.equal(scope_starts_grouped(25), true);
const points = packed.points;
map.zoom_at(50, 25, 2);
map.pan(47, 12);
map.pick(97, 37);
const card = map.state();
assert.deepEqual(
  [card.x, card.y, card.zoom, card.selection, card.id],
  [-3, -13, 2, MapSelection.Card, 71],
);
card.free();
const portX = (points[8] + points[10]) / 2;
map.pick(portX * 2 - 3, points[9] * 2 - 13);
const edge = map.state();
assert.deepEqual([edge.selection, edge.id], [MapSelection.Edge, 7]);
edge.free();
assert.equal(map.select(MapSelection.Edge, 900), false);
assert.equal(map.select(MapSelection.Card, 90), true);
assert.equal(map.center_card(90, 600, 350), true);
map.pick(300, 175);
const centered = map.state();
assert.deepEqual([centered.selection, centered.id], [MapSelection.Card, 90]);
centered.free();
assert.deepEqual([...palette(MapTheme.Dracula).slice(0, 4)], [40, 42, 54, 255]);
assert.equal(map.take_packed(), undefined);
assert.throws(
  () =>
    new MapScene({
      revision: 10,
      nodes,
      edges: [{ id: 7, source: 5, target: 90, label: "" }],
    }),
  /missing node 5/,
);
packed.free();
other.free();
map.free();
reversed.free();
console.log(
  "map WASM: deterministic packed geometry, one transfer, camera, theme and native hit fixtures passed",
);
