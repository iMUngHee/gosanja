import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { basename, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { geometry, layered, measure } from "./layout-metrics.mjs";

const [directory, elkModule, ...inputs] = process.argv.slice(2);
const mapDir = resolve(directory);
const {
  default: init,
  MapScene,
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
        elk: score(reference),
      }),
    );
  }
}
