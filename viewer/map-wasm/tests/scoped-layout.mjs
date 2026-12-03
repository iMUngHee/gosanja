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
      reference = [];
    for (let i = 0; i < 5; i++) {
      fixed.push(geometry(() => MapScene.fixed_order(input)));
      optimized.push(geometry(() => new MapScene(input)));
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
    }
    const score = (samples) => ({
      ...measure(samples[0].routes),
      medianMs: median(samples.map((sample) => sample.ms)),
      maxMs: Math.max(...samples.map((sample) => sample.ms)),
    });
    assert.ok(score(optimized).crossings <= score(fixed).crossings);
    console.log(
      JSON.stringify({
        dataset: basename(file, ".jsonl"),
        scope: input.scope,
        cards: input.nodes.length,
        edges: input.edges.length,
        outsideEdges: input.outsideEdges,
        groupsInitially: scope_starts_grouped(input.nodes.length),
        fixed: score(fixed),
        optimized: score(optimized),
        elk: score(reference),
      }),
    );
  }
}
