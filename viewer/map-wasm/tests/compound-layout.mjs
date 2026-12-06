import assert from "node:assert/strict";

const item = (id, parent, container = false) => ({
  id,
  parent,
  container,
  ordinal: id,
  label: `module_${id}`,
  kind: container ? "directory" : "module",
  language: container ? undefined : "rust",
  files: 1,
  definitions: 7,
});

const edge = (id, from, to) => ({ id, from, to, count: id });

const arrayStrides = {
  bounds: 4,
  items: 8,
  boxes: 4,
  text: 3,
  directions: 9,
  path: 1,
  strokes: 4,
  curves: 6,
  arrivals: 5,
  triangles: 6,
  members: 1,
  borders: 2,
  border_points: 2,
  labels: 1,
  label_boxes: 6,
};

function row(values, stride, index) {
  return [...values.slice(stride * index, stride * (index + 1))];
}

export function checkCompound({ CompoundMapScene, MapSelection }) {
  const input = {
    revision: 42,
    items: [
      item(1, undefined, true),
      item(2, 1),
      item(3, 1),
      item(4, undefined, true),
      item(5, 4),
      item(6, 4),
    ],
    directions: [edge(10, 2, 5), edge(11, 3, 5), edge(12, 5, 6)],
  };
  const scene = new CompoundMapScene(input);
  const reverse = new CompoundMapScene({
    ...input,
    items: input.items.toReversed(),
    directions: input.directions.toReversed(),
  });
  const packed = scene.take_packed();
  const permutation = reverse.take_packed();
  for (const [key, stride] of Object.entries(arrayStrides)) {
    assert.equal(packed[key].length % stride, 0, key);
    assert.deepEqual(packed[key], permutation[key], key);
  }
  assert.equal(packed.revision, 42);
  assert.equal(scene.take_packed(), undefined);
  assert.deepEqual([...packed.borders], [10, 1, 10, 4, 11, 1, 11, 4]);
  assert.deepEqual([...packed.labels], [10, 11, 12]);
  const requested = scene.requested_labels(Uint32Array.of(10, 12));
  assert.deepEqual([...requested.labels], [10, 12]);
  assert.equal(requested.label_boxes.length, 12);
  requested.free();
  assert.deepEqual(row(packed.items, 8, 4).slice(0, 4), [5, 4, 0, 1]);
  assert.deepEqual(row(packed.boxes, 4, 4).slice(2), [156, 54]);
  assert.deepEqual(row(packed.text, 3, 0), ["module_1", "directory", ""]);
  assert.deepEqual(row(packed.text, 3, 4), ["module_5", "module", "rust"]);

  const [start, length, arrival] = row(packed.directions, 9, 0).slice(6);
  assert.ok(length > 1);
  assert.ok(
    packed.path
      .slice(start, start + length)
      .every((index) => index < packed.strokes.length / 4),
  );
  const [first, count, target] = row(packed.arrivals, 5, arrival);
  assert.equal(target, 5);
  assert.deepEqual([...packed.members.slice(first, first + count)], [10, 11]);

  assert.equal(scene.fit(800, 900), true);
  const state = scene.view_state();
  assert.equal(state.zoom, 1);
  const [x, y, width, height] = row(packed.boxes, 4, 4);
  const picked = scene.pick(state.x + x + width / 2, state.y + y + height / 2);
  assert.deepEqual([picked.kind, picked.id], [MapSelection.Card, 5]);
  const focus = scene.focus();
  assert.deepEqual([...focus.items], [0, 2, 2, 0, 1, 2]);
  assert.deepEqual([...focus.directions], [1, 1, 2]);
  const [, , headX, headY, otherX, otherY] = row(packed.triangles, 6, arrival);
  const head = [(headX + otherX) / 2 + state.x, (headY + otherY) / 2 + state.y];
  const ambiguous = scene.hit(...head);
  assert.deepEqual(
    [ambiguous.kind, ...ambiguous.candidates],
    [MapSelection.Edge, 10, 11],
  );
  scene.set_hidden_edges(Uint32Array.of(10));
  const visible = scene.hit(...head);
  assert.deepEqual([...visible.candidates], [11]);
  assert.equal(visible.hidden_count, 1);
  const filtered = scene.focus();
  assert.deepEqual([...filtered.directions], [5, 1, 2]);
  const fitted = scene.minimap(800, 900, 160, 112);
  assert.equal(fitted.show, false);
  scene.zoom_at(400, 450, 3);
  const overview = scene.minimap(800, 900, 160, 112);
  assert.equal(overview.show, true);
  scene.pan(32, 24);
  const panned = scene.minimap(800, 900, 160, 112);
  assert.equal(panned.scale, overview.scale);
  assert.notDeepEqual(panned.viewport, overview.viewport);

  const origin = row(packed.boxes, 4, 5).slice(0, 2);
  const pins = [
    { id: 5, origin },
    { id: 6, origin },
  ];
  assert.throws(() => new CompoundMapScene({ ...input, pins }), /pin|fixed/i);
  const drop = [...scene.nearest_pin(5, ...origin)];
  assert.notDeepEqual(drop, origin);
  const moved = new CompoundMapScene({
    ...input,
    revision: 43,
    pins: [{ id: 5, origin: drop }],
  });
  const fixed = moved.take_packed();
  assert.equal(fixed.revision, 43);
  assert.deepEqual(row(fixed.boxes, 4, 4).slice(0, 2), drop);
  assert.equal(row(fixed.items, 8, 4)[2], 2);
  const reset = new CompoundMapScene({ ...input, revision: 44 });
  const restored = reset.take_packed();
  assert.deepEqual(restored.curves, packed.curves);
  assert.deepEqual(restored.boxes, packed.boxes);

  for (const value of [
    packed,
    permutation,
    state,
    picked,
    focus,
    ambiguous,
    visible,
    filtered,
    fitted,
    overview,
    panned,
    fixed,
    restored,
    scene,
    reverse,
    moved,
    reset,
  ])
    value.free();
  console.log(
    "compound map WASM: packed geometry, borders, focus, shared hits, pins and minimap passed",
  );
}
