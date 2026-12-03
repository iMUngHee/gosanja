import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { geometry, layered, measure } from "./layout-metrics.mjs";
import { optimizeOrder } from "./order-layout.mjs";

const [directory, projection, elkModule, capture] = process.argv.slice(2);
const bindings = resolve(directory);
const { default: init, MapScene } = await import(
  pathToFileURL(resolve(bindings, "gosanja_map.js"))
);
await init({
  module_or_path: await readFile(resolve(bindings, "gosanja_map_bg.wasm")),
});
const input = JSON.parse(await readFile(projection, "utf8"));

const rustLayout = (nodes) =>
  geometry(() => MapScene.fixed_order({ ...input, nodes }));

const fixed = rustLayout(input.nodes);
const fixedScore = { ms: fixed.ms, ...measure(fixed.routes) };
const optimizeStart = performance.now();
const reordered = optimizeOrder(input, (nodes) =>
  measure(rustLayout(nodes).routes),
);
const optimizeMs = performance.now() - optimizeStart;
const improved = rustLayout(reordered.nodes);
const improvedScore = {
  ms: improved.ms,
  optimizeMs,
  trials: reordered.trials,
  ...measure(improved.routes),
};

const { default: ELK } = await import(pathToFileURL(resolve(elkModule)));
const elk = new ELK();
const { arranged, routes: elkRoutes, ms: elkMs } = await layered(elk, input);
const elkScore = { ms: elkMs, ...measure(elkRoutes) };
console.log(
  JSON.stringify({
    nodes: input.nodes.length,
    edges: input.edges.length,
    fixed: fixedScore,
    optimized: improvedScore,
    elk: elkScore,
    order: reordered.nodes.map(({ id, rank, ordinal }) => [id, rank, ordinal]),
  }),
);

if (capture) {
  const labels = new Map(
    input.nodes.map(({ id, label }) => [String(id), label]),
  );
  const escape = (value) =>
    value.replace(
      /[&<>"]/g,
      (char) =>
        ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[char],
    );
  const panels = [
    ["Fixed order", fixed.cards, fixed.routes, fixedScore],
    ["Barycenter and swaps", improved.cards, improved.routes, improvedScore],
    [
      "ELK layered",
      arranged.children.map((card) => ({
        ...card,
        label: labels.get(card.id),
      })),
      elkRoutes,
      elkScore,
    ],
  ];
  const section = ([title, cards, routes, score]) => {
    const points = routes.flat(2);
    const left = Math.min(0, ...points.map(([x]) => x)) - 20;
    const top = Math.min(0, ...points.map(([, y]) => y)) - 20;
    const right =
      Math.max(
        ...cards.map((card) => card.x + card.width),
        ...points.map(([x]) => x),
      ) + 20;
    const bottom =
      Math.max(
        ...cards.map((card) => card.y + card.height),
        ...points.map(([, y]) => y),
      ) + 20;
    const edges = routes
      .flat()
      .map(
        (path) =>
          `<polyline points="${path.map((point) => point.join(",")).join(" ")}" />`,
      )
      .join("");
    const boxes = cards
      .map(
        ({ label, x, y, width, height }) =>
          `<g><title>${escape(label)}</title><rect x="${x}" y="${y}" width="${width}" height="${height}" rx="3"/><text x="${x + 7}" y="${y + 17}">${escape(label.split("/").at(-1))}</text></g>`,
      )
      .join("");
    return `<section><h2>${title}</h2><p>${score.crossings.toLocaleString("en")} crossings · ${score.sharedLength.toFixed(1)} shared length</p><svg preserveAspectRatio="xMinYMin meet" viewBox="${left} ${top} ${right - left} ${bottom - top}" aria-label="${title}"><g class="edges">${edges}</g>${boxes}</svg></section>`;
  };
  await writeFile(
    capture,
    `<!doctype html><html lang="en"><meta charset="utf-8"><title>Gosanja layout comparison</title>
<style>
body{margin:0;padding:24px;background:#171924;color:#dce5ff;font:15px system-ui,sans-serif}
h1{font-size:24px;margin:0 0 5px} h2{font-size:17px;margin:0} p{margin:6px 0 14px;color:#aebce0}
main{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px}
section{background:#202437;padding:14px;border:1px solid #444f72;border-radius:6px}
svg{width:100%;height:260px;display:block;background:#1a1d2e} rect{fill:#283853;stroke:#6378a0}
text{fill:#e0e9ff;font:11px system-ui,sans-serif} .edges{fill:none;stroke:#87a7ef;stroke-opacity:.47;stroke-width:1.05}
</style><h1>Gosanja module layout</h1><p>${input.nodes.length} modules · ${input.edges.length} cross-module connections · the same source projection in every panel</p><main>${panels.map(section).join("")}</main></html>`,
  );
}
