import assert from "node:assert/strict";
import { test } from "node:test";
import {
  backingSize,
  cardBounds,
  cardsOutside,
  geometryBounds,
  measureCardWidths,
  paintMap,
  zoomMultiplier,
} from "../src/map-painter.ts";
import type { MapGeometry } from "../src/map-painter.ts";

test("the painter uses packed card bounds and applies backing scale once", () => {
  const geometry: MapGeometry = {
    nodes: Uint32Array.of(1, 0, 0, 2, 0, 1),
    cards: Float64Array.of(10, 20, 91, 36, 120, 20, 50, 63),
    edges: Uint32Array.of(3, 1, 2, 0, 4),
    points: Float64Array.of(20, 80, 20, 90, 100, 90, 100, 90),
    edge_label_positions: Float64Array.of(60, 90),
    node_labels: ["with ports", "isolated"],
    edge_labels: ["7"],
  };
  const cards: unknown[][] = [];
  const fills: unknown[][] = [];
  const transforms: unknown[][] = [];
  const vertices: unknown[][] = [];
  const routeOpacity: number[] = [];
  const labelOpacity = new Map<string, number>();
  const captions: [string, number, number, number | undefined][] = [];
  const noop = () => {};
  const routeColor = "#7aa2f7";
  const context: Parameters<typeof paintMap>[0] = {
    setTransform: (...args: unknown[]) => {
      transforms.push(args);
    },
    fillRect: (...args: unknown[]) => {
      fills.push(args);
    },
    roundRect: (...args: unknown[]) => {
      cards.push(args);
    },
    moveTo: (...args: unknown[]) => {
      vertices.push(args);
    },
    lineTo: (...args: unknown[]) => {
      vertices.push(args);
    },
    beginPath: noop,
    setLineDash: noop,
    fill: noop,
    stroke() {
      if (this.strokeStyle === routeColor) routeOpacity.push(this.globalAlpha);
    },
    strokeText: noop,
    fillText(label, x, y, maxWidth) {
      captions.push([label, x, y, maxWidth]);
      labelOpacity.set(label, this.globalAlpha);
    },
    measureText(value) {
      const font = Number.parseFloat(this.font);
      return {
        width: value.length * 7,
        actualBoundingBoxAscent: font * 0.55,
        actualBoundingBoxDescent: font * 0.3,
      } as TextMetrics;
    },
    fillStyle: "",
    strokeStyle: "",
    font: "",
    textBaseline: "top",
    lineJoin: "round",
    lineWidth: 0,
    textAlign: "start",
    globalAlpha: 1,
  };
  const size = { width: 250, height: 125 };
  const colors = {
    background: "black",
    card: "gray",
    border: "white",
    text: "white",
    edge: routeColor,
    active: "yellow",
    mono: "monospace",
  };
  for (const dpr of [1, 2]) {
    cards.length =
      fills.length =
      transforms.length =
      vertices.length =
      captions.length =
        0;
    const coverage = paintMap(
      context,
      size,
      backingSize(size, dpr),
      geometry,
      { x: 4, y: 8, zoom: 0.75 },
      colors,
    );
    assert.deepEqual(coverage, { drawn: 1, omitted: 0 });
    assert.deepEqual(cards, [
      [10, 20, 91, 36, 5],
      [120, 20, 50, 63, 5],
    ]);
    assert.deepEqual(fills, [[0, 0, 250 * dpr, 125 * dpr]]);
    assert.deepEqual(transforms, [
      [1, 0, 0, 1, 0, 0],
      [0.75 * dpr, 0, 0, 0.75 * dpr, 4 * dpr, 8 * dpr],
    ]);
    assert.deepEqual(vertices.at(-2), [100, 90]);
    assert((vertices.at(-1)?.[0] as number) < 100);
    assert(captions.some(([label]) => label.includes("…")));
    assert(captions.every(([, , , maxWidth]) => maxWidth === undefined));
    const count = captions.find(([label]) => label === "7");
    assert(count);
    assert(count[2] < 82);
  }
  routeOpacity.length = 0;
  paintMap(
    context,
    size,
    size,
    { ...geometry, muted_edges: new Set([3]) },
    { x: 4, y: 8, zoom: 0.75 },
    colors,
  );
  assert.ok(routeOpacity.length > 0);
  // The viewer palettes exceed 3:1 for routes painted at this opacity.
  assert.ok(routeOpacity.every((opacity) => opacity === 0.72));
  const longName = "rule-schema-to-typescript-types";
  const [measured] = measureCardWidths(context, [longName], 0.53, colors.mono);
  captions.length = 0;
  paintMap(
    context,
    size,
    size,
    {
      ...geometry,
      cards: Float64Array.of(10, 20, measured, 36, 220, 20, 50, 63),
      node_labels: [longName, "isolated"],
    },
    { x: 0, y: 0, zoom: 0.53 },
    colors,
  );
  assert(captions.some(([label]) => label === longName));

  captions.length = 0;
  const routedLabel: MapGeometry = {
    nodes: new Uint32Array(),
    cards: new Float64Array(),
    node_labels: [],
    edges: Uint32Array.of(1, 10, 11, 0, 2, 2, 12, 13, 2, 2),
    points: Float64Array.of(20, 87, 150, 87, 0, 75, 120, 75),
    edge_label_positions: Float64Array.of(60, 87, 60, 75),
    edge_labels: ["777", ""],
  };
  const unzoomed = { x: 0, y: 0, zoom: 1 };
  assert.equal(
    paintMap(context, size, size, routedLabel, unzoomed, colors).drawn,
    1,
  );
  routeOpacity.length = 0;
  paintMap(context, size, size, routedLabel, unzoomed, colors, {
    kind: "edge",
    id: 2,
  });
  assert.ok(routeOpacity.length > 0);
  assert.ok(routeOpacity.every((opacity) => opacity === 0.72));
  assert.equal(labelOpacity.get("777"), 0.72);
  const label = captions.find(([text]) => text === "777");
  assert(label && Math.abs(label[2] - 75) > 6);
  const relocated = {
    ...routedLabel,
    edge_label_positions: Float64Array.of(1000, 1000, 60, 75),
  };
  assert.equal(
    paintMap(context, size, size, relocated, unzoomed, colors).drawn,
    1,
  );
  assert.equal(
    paintMap(
      context,
      size,
      size,
      {
        ...geometry,
        cards: Float64Array.of(10, 20, 91, 36, 120, 20, 80, 63),
        node_details: ["파일 1개", "파일 2개"],
      },
      { x: 0, y: 0, zoom: 0.53 },
      colors,
    ).fileCountsOmitted,
    1,
  );
  const name = captions.findLast(([text]) => text.startsWith("isola"));
  const count = captions.findLast(([text]) => text === "파일 2개");
  assert(name && count);
  assert.ok(
    count[2] - (9 / 0.53) * 0.55 >=
      name[2] + (11 / 0.53) * 0.3 + 2 / 0.53 - 1e-6,
  );

  const crowdedLabels = Array.from(
    { length: 20 },
    (_, index) => `10 → ${10 + index}`,
  );
  const crowded: MapGeometry = {
    ...geometry,
    edges: Uint32Array.from([
      ...crowdedLabels.flatMap((_, index) => [index, 1, 2, 0, 4]),
      crowdedLabels.length,
      1,
      2,
      4,
      2,
    ]),
    points: Float64Array.of(...geometry.points, 700, 800, 900, 800),
    edge_label_positions: Float64Array.from([
      ...crowdedLabels.flatMap(() => [60, 90]),
      800,
      800,
    ]),
    edge_labels: [...crowdedLabels, "outside"],
  };
  captions.length = 0;
  const crowdedCoverage = paintMap(
    context,
    size,
    size,
    crowded,
    { x: 0, y: 0, zoom: 1 },
    colors,
  );
  assert(crowdedCoverage.omitted > 0);
  assert.equal(
    crowdedCoverage.drawn + crowdedCoverage.omitted,
    crowdedLabels.length,
  );
  assert.equal(
    crowdedCoverage.drawn,
    captions.filter(([label]) => crowdedLabels.includes(label)).length,
  );
  assert.deepEqual(geometryBounds(geometry), {
    left: 10,
    top: 20,
    right: 170,
    bottom: 90,
  });
  const minimum = 0.53;
  const limited = zoomMultiplier(1.5, 0.01, minimum) * 1.5;
  assert.equal(limited, minimum);
  assert(limited * 4 >= 2);
  assert.deepEqual(cardBounds(geometry, 2), {
    left: 120,
    top: 20,
    right: 170,
    bottom: 83,
  });
  assert.equal(
    cardsOutside(geometry, { x: 0, y: 0, zoom: 1 }, { width: 140, height: 97 }),
    1,
  );
});
