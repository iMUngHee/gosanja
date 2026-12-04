import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { basename, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { geometry, layered, measure } from "./layout-metrics.mjs";

const [directory, elkModule, ...inputs] = process.argv.slice(2);
const mapDir = resolve(directory);
const {
  default: init,
  MapSelection,
  MapScene,
  label_minimum_zoom,
  max_scope_cards,
  minimum_lane_pitch,
  scope_starts_grouped,
} = await import(pathToFileURL(resolve(mapDir, "gosanja_map.js")));
await init({
  module_or_path: await readFile(resolve(mapDir, "gosanja_map_bg.wasm")),
});
const { default: ELK } = await import(pathToFileURL(resolve(elkModule)));
const elk = new ELK();
const median = (samples) =>
  samples.toSorted((a, b) => a - b)[Math.floor(samples.length / 2)];

assert.equal(scope_starts_grouped(max_scope_cards()), false);
assert.equal(scope_starts_grouped(max_scope_cards() + 1), true);

function busiestCorridor(cards, routes) {
  const columns = new Map();
  for (const { x, width } of cards)
    columns.set(x, Math.max(columns.get(x) ?? x, x + width));
  const ordered = [...columns].sort(([a], [b]) => a - b);
  const limits = [
    [-Infinity, ordered[0]?.[0] ?? Infinity],
    ...ordered.map(([, right], i) => [right, ordered[i + 1]?.[0] ?? Infinity]),
  ];
  const vertical = routes.flatMap((paths) =>
    paths.flatMap((path) =>
      path.slice(1).flatMap(([x, y], i) => {
        const [left, top] = path[i];
        return x === left && y !== top ? [[x, Math.min(top, y), Math.max(top, y)]] : [];
      }),
    ),
  );
  let busiest = 0;
  for (const [left, right] of limits) {
    const inCorridor = vertical.filter(([x]) => left < x && x < right);
    const cuts = inCorridor.flatMap(([, top, bottom]) => [top, bottom]).sort((a,b) => a-b);
    for (let i = 1; i < cuts.length; i++) {
      const y = (cuts[i - 1] + cuts[i]) / 2;
      const tracks = new Set(inCorridor.filter(([, top, bottom]) => top < y && y < bottom).map(([x]) => x));
      busiest = Math.max(busiest, tracks.size);
    }
  }
  return busiest;
}

function bundledGeometry(input) {
  const map = new MapScene({ ...input, readable: true, bundled: true });
  const packed = map.take_packed();
  const zoom = label_minimum_zoom();
  map.zoom_at(0, 0, zoom);
  const membership = new Map();
  const trunks = new Map();
  const branches = [];
  const names = packed.node_labels.map((label) => label);
  const cards = names.map((label, index) => {
    const [x, y, width, height] = packed.cards.subarray(index * 4, index * 4 + 4);
    return { label, x, y, width, height };
  });
  for (let i = 0; i < packed.branches.length; i += 3)
    membership.set(packed.branches[i], [packed.branches[i + 1], packed.branches[i + 2]]);

  function pickAt(a, b, fraction) {
    map.pick(...a.map((coordinate, i) => zoom * (coordinate + fraction * (b[i] - coordinate))));
    const state = map.state();
    try {
      return state.selection === MapSelection.Edge ? [...map.picked_edges()] : [];
    } finally {
      state.free();
    }
  }
  for (let i = 0; i < packed.edges.length; i += 5) {
    const id = packed.edges[i];
    const first = packed.edges[i + 3] * 2;
    const points = Array.from({ length: packed.edges[i + 4] }, (_, point) => [
      packed.points[first + point * 2], packed.points[first + point * 2 + 1],
    ]);
    const member = membership.get(id);
    const branch = member ? (member[1] ? points.slice(0, -2) : points.slice(2)) : points;
    assert.ok(branch.slice(1).some((end, j) => [0.25, 0.5, 0.75].some((fraction) => {
      const matches = pickAt(branch[j], end, fraction);
      return matches.length === 1 && matches[0] === id;
    })), `No exclusive branch hit for direction ${id} in ${input.scope}`);
    branches.push([branch]);
    if (!member) continue;
    const [trunkId, atTarget] = member;
    const [port, spine, fork] = atTarget ? points.toReversed() : points;
    const trunk = trunks.get(trunkId);
    if (trunk) {
      trunk[1][0][1] = Math.min(trunk[1][0][1], fork[1]);
      trunk[1][1][1] = Math.max(trunk[1][1][1], fork[1]);
    } else trunks.set(trunkId, [
      [port, spine],
      [[spine[0], Math.min(spine[1], fork[1])], [spine[0], Math.max(spine[1], fork[1])]],
    ]);
  }
  for (const [id, [line]] of trunks) {
    const members = [...membership].filter(([, [group]]) => group === id).map(([edge]) => edge);
    const fraction = [0.25, 0.5, 0.75].find((value) => {
      const hits = pickAt(...line, value);
      return members.every((edge) => hits.includes(edge));
    });
    assert.notEqual(fraction, undefined, `No shared hit for trunk ${id}`);
    map.set_hidden_edges(Uint32Array.of(members[0]));
    assert.ok(!pickAt(...line, fraction).includes(members[0]));
    map.set_hidden_edges(new Uint32Array());
  }
  const routes = [...branches, ...trunks.values()];
  const result = {
    cards, routes, membership: [...membership],
    branches: branches.length, trunks: trunks.size,
    busiestCorridor: busiestCorridor(cards, routes),
  };
  packed.free();
  map.free();
  return result;
}

for (const file of inputs) {
  const snapshots = (await readFile(file, "utf8"))
    .trim()
    .split("\n")
    .map(JSON.parse);
  for (const input of snapshots) {
    const fixed = [],
      optimized = [],
      readable = [],
      reference = [];
    for (let i = 0; i < 6; i++) {
      fixed.push(geometry(() => MapScene.fixed_order(input)));
      optimized.push(geometry(() => new MapScene(input)));
      readable.push(geometry(() => new MapScene({ ...input, readable: true })));
      reference.push(await layered(elk, input));
    }
    const reversed = geometry(
      () =>
        new MapScene({
          ...input,
          nodes: input.nodes.toReversed(),
          edges: input.edges.toReversed(),
        }),
    );
    for (const sample of optimized) {
      assert.deepEqual(sample.cards, reversed.cards);
      assert.deepEqual(sample.routes, reversed.routes);
      assert.equal(sample.usesFixedOrder, reversed.usesFixedOrder);
    }
    const readableReversed = geometry(
      () =>
        new MapScene({
          ...input,
          readable: true,
          nodes: input.nodes.toReversed(),
          edges: input.edges.toReversed(),
        }),
    );
    for (const sample of readable) {
      assert.deepEqual(sample.cards, readableReversed.cards);
      assert.deepEqual(sample.routes, readableReversed.routes);
      assert.equal(sample.usesFixedOrder, readableReversed.usesFixedOrder);
    }
    const score = (samples) => ({
      ...measure(samples[0].routes),
      firstMs: samples[0].ms,
      warmMedianMs: median(samples.slice(1).map((sample) => sample.ms)),
      warmMaxMs: Math.max(...samples.slice(1).map((sample) => sample.ms)),
    });
    const fixedScore = score(fixed);
    const optimizedScore = score(optimized);
    const readableScore = score(readable);
    const bundled = bundledGeometry(input);
    assert.deepEqual(bundled, bundledGeometry({
      ...input,
      nodes: input.nodes.toReversed(),
      edges: input.edges.toReversed(),
    }));
    const bundledScore = measure(bundled.routes);
    assert.equal(bundled.branches, input.edges.length);
    assert.equal(bundledScore.sharedLength, 0);
    assert.ok(
      bundledScore.minimumParallelGap === null ||
        bundledScore.minimumParallelGap * label_minimum_zoom() >= minimum_lane_pitch(),
      `Parallel lane gap at readable Fit in ${input.scope}: ${bundledScore.minimumParallelGap}`,
    );
    for (const result of [fixedScore, optimizedScore, readableScore]) {
      assert.equal(result.routedEdges, input.edges.length);
      assert.equal(result.sharedLength, 0);
      assert.ok(
        result.minimumParallelGap === null ||
          result.minimumParallelGap >= minimum_lane_pitch() - 1e-6,
        `Parallel lane gap in ${input.scope}: ${result.minimumParallelGap}`,
      );
    }
    assert.ok(optimizedScore.crossings <= fixedScore.crossings);
    console.log(
      JSON.stringify({
        dataset: basename(file, ".jsonl"),
        scope: input.scope,
        cards: input.nodes.length,
        edges: input.edges.length,
        outsideEdges: input.outsideEdges,
        groupsInitially: scope_starts_grouped(input.nodes.length),
        usesFixedOrder: optimized[0].usesFixedOrder,
        fixed: fixedScore,
        optimized: optimizedScore,
        readable: readableScore,
        bundled: {
          ...bundledScore,
          branches: bundled.branches,
          trunks: bundled.trunks,
          membership: bundled.membership.length,
          busiestCorridor: bundled.busiestCorridor,
          unbundledCorridor: busiestCorridor(readable[0].cards, readable[0].routes),
        },
        elk: score(reference),
      }),
    );
  }
}
