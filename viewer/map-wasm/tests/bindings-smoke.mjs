import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
import { checkCompound } from "./compound-layout.mjs";

const bindings = await import(pathToFileURL(process.argv[2]));
const {
  default: init,
  MapScene,
  MapSelection,
  MapTheme,
  minimum_lane_pitch,
  palette,
  max_scope_cards,
  scope_starts_grouped,
} = bindings;
const { readFile } = await import("node:fs/promises");
await init({ module_or_path: await readFile(process.argv[3]) });
checkCompound(bindings);

const nodes = [
  { id: 90, rank: 1, ordinal: 0, label: "outer" },
  { id: 71, rank: 0, ordinal: 0, label: "모듈" },
];
const edges = [
  { id: 7, source: 71, target: 90, label: "second" },
  { id: 5, source: 71, target: 90, label: "first" },
];

const topDown = {
  revision: 1,
  nodes: [0, 1, 2].map((id) => ({ id, rank: 0, ordinal: id, label: String(id) })),
  edges: [0, 1].map((id) => ({ id, source: id, target: id + 1, label: "1" })),
  readable: true,
  bundled: true,
  top_down: true,
};
const rankedMap = new MapScene(topDown);
const layeredMap = new MapScene({ ...topDown, top_down_layout: "layered" });
const rankedPacked = rankedMap.take_packed();
const layeredPacked = layeredMap.take_packed();
assert.equal(rankedPacked.cards[1], rankedPacked.cards[5]);
assert.deepEqual([1, 5, 9].map((i) => layeredPacked.cards[i]), [16, 93, 170]);
const layered = { ...topDown, top_down_layout: "layered" };
const explicitDown = new MapScene({ ...layered, layer_direction: "down" });
const downPacked = explicitDown.take_packed();
for (const key of ["nodes", "cards", "edges", "points", "edge_label_positions", "branches"]) {
  assert.deepEqual(downPacked[key], layeredPacked[key], key);
}
downPacked.free();
explicitDown.free();

const rightInput = { ...layered, layer_direction: "right" };
const rightMap = new MapScene(rightInput);
const right = rightMap.take_packed();
assert.equal(right.shared_corridors, true);
assert.ok([5, 9].every((i) => right.cards[i] === right.cards[1]));
assert.deepEqual([right.cards[0], right.cards[4], right.cards[8]], [16, 176, 336]);
const first = right.edges[3] * 2;
const next = first + 2;
rightMap.pick((right.points[first] + right.points[next]) / 2, right.points[first + 1]);
const rightHit = rightMap.state();
assert.deepEqual([rightHit.selection, rightHit.id], [MapSelection.Edge, 0]);
rightHit.free();
right.free();
rightMap.free();
for (const change of [{ top_down_layout: "ranks" }, { readable: false }, { bundled: false }, { top_down: false }]) {
  assert.throws(() => new MapScene({ ...rightInput, ...change }), /layered shared-corridor/);
}
assert.throws(() => MapScene.fixed_order(rightInput), /layered shared-corridor/);
assert.throws(() => new MapScene({ ...rightInput, layer_direction: "left" }), /unknown variant/);

rankedPacked.free();
layeredPacked.free();
rankedMap.free();
layeredMap.free();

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
assert.deepEqual([...packed.edges], [5, 71, 90, 0, 2, 7, 71, 90, 2, 2]);
assert.deepEqual([...packed.edge_labels], ["first", "second"]);
for (const key of [
  "nodes",
  "cards",
  "node_labels",
  "edges",
  "points",
  "edge_label_positions",
  "edge_labels",
  "uses_fixed_order",
]) {
  assert.deepEqual(other[key], packed[key], key);
}
assert.equal(map.take_packed(), undefined);
assert.equal(max_scope_cards(), 24);
assert.equal(scope_starts_grouped(24), false);
assert.equal(scope_starts_grouped(25), true);
for (const invalid of [-1, 2.5, NaN, Infinity, 2 ** 32]) {
  assert.throws(() => scope_starts_grouped(invalid), /unsigned 32-bit/);
}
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
const portX = (points[4] + points[6]) / 2;
map.pick(portX * 2 - 3, points[5] * 2 - 13);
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

const parallel = new MapScene({
  revision: 10,
  nodes,
  edges: Array.from({ length: 12 }, (_, id) => ({
    id, source: 71, target: 90, label: String(id),
  })),
});
const lanes = parallel.take_packed();
assert.equal(lanes.edges.length / 5, 12);
const ordinates = Array.from({ length: 12 }, (_, i) =>
  lanes.points[2 * lanes.edges[5 * i + 3] + 1],
).toSorted((a, b) => a - b);
for (let i = 1; i < ordinates.length; i++) {
  assert.ok(ordinates[i] - ordinates[i - 1] >= minimum_lane_pitch() - 1e-6);
}
lanes.free();
parallel.free();

const stress = {
  revision: 11,
  nodes: Array.from({ length: 24 }, (_, id) => ({ id, rank: id, ordinal: 0, label: "" })),
  edges: Array.from({ length: 96 }, (_, id) => ({
    id,
    source: id % 2 === 0 ? 0 : 23,
    target: id % 2 === 0 ? 23 : 0,
    label: "",
  })),
};
const overBudget = new MapScene(stress);
const supplied = MapScene.fixed_order(stress);
const fallback = overBudget.take_packed();
const fixed = supplied.take_packed();
assert.equal(fallback.uses_fixed_order, true);
assert.deepEqual(fallback.points, fixed.points);
assert.equal(fallback.edges.length / 5, 96);
fallback.free();
fixed.free();
overBudget.free();
supplied.free();

packed.free();
other.free();
map.free();
reversed.free();
console.log(
  "map WASM: deterministic packed geometry, one transfer, camera, theme and native hit fixtures passed",
);
