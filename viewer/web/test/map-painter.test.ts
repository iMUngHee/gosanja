import assert from "node:assert/strict";
import { test } from "node:test";
import {
  backingSize,
  cardBounds,
  cardsOutside,
  geometryBounds,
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
  const captions: [string, number, number, number | undefined][] = [];
  const noop = () => {};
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
    fill: noop,
    stroke: noop,
    strokeText: noop,
    fillText: (label, x, y, maxWidth) => {
      captions.push([label, x, y, maxWidth]);
    },
    measureText: (value) => ({ width: value.length * 7 }) as TextMetrics,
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
  for (const dpr of [1, 2]) {
    cards.length =
      fills.length =
      transforms.length =
      vertices.length =
      captions.length =
        0;
    paintMap(
      context,
      size,
      backingSize(size, dpr),
      geometry,
      { x: 4, y: 8, zoom: 0.75 },
      {
        background: "black",
        card: "gray",
        border: "white",
        text: "white",
        edge: "blue",
        active: "yellow",
        mono: "monospace",
      },
    );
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
    assert(captions.some(([label]) => label.endsWith("…")));
    assert(captions.every(([, , , maxWidth]) => maxWidth === undefined));
    const count = captions.find(([label]) => label === "7");
    assert(count);
    assert(count[2] < 82);
  }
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
