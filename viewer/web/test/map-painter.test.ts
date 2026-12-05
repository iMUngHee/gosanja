import assert from "node:assert/strict";
import { test } from "node:test";
import {
  backingSize,
  cardBounds,
  cardsOutside,
  geometryBounds,
  measureCardWidths,
  paintMap,
  referenceInk,
  returningEdges,
  zoomMultiplier,
} from "../src/map/map-painter.ts";
import type { MapGeometry } from "../src/map/map-painter.ts";

test("route ink and return styles follow visible kinds and terminal direction", () => {
  const type = { kind: "type", counts: { shown: 1 } };
  const other = { kind: "other", counts: { shown: 2 } };
  assert.equal(referenceInk([type, other]), "mixed");
  assert.equal(
    referenceInk([type, { ...other, counts: { shown: 0 } }]),
    "type",
  );
  const edges = Uint32Array.of(5, 1, 2, 0, 2, 6, 2, 1, 2, 2);
  const points = Float64Array.of(20, 10, 20, 40, 40, 80, 40, 50);
  assert.deepEqual([...returningEdges(edges, points)], [6]);
  const right = Float64Array.of(10, 20, 40, 20, 80, 40, 50, 40);
  assert.deepEqual([...returningEdges(edges, right, "right")], [6]);
  assert.deepEqual([...returningEdges(edges, right)], []);
});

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
  const strokes: { points: unknown[][]; color: unknown; alpha: number }[] = [];
  let strokeStart = 0;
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
    beginPath() {
      strokeStart = vertices.length;
    },
    setLineDash: noop,
    fill: noop,
    stroke() {
      strokes.push({
        points: vertices.slice(strokeStart),
        color: this.strokeStyle,
        alpha: this.globalAlpha,
      });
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
        actualBoundingBoxLeft: value.length * 3.5,
        actualBoundingBoxRight: value.length * 3.5,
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
    mixed: "mediumseagreen",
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
  const shared: MapGeometry = {
    nodes: new Uint32Array(),
    cards: new Float64Array(),
    edges: Uint32Array.of(1, 10, 11, 0, 4, 2, 12, 11, 4, 4, 3, 13, 14, 8, 2),
    points: Float64Array.of(
      30,
      12,
      30,
      36,
      80,
      36,
      80,
      96,
      120,
      12,
      120,
      36,
      80,
      36,
      80,
      96,
      200,
      12,
      200,
      96,
    ),
    edge_label_positions: new Float64Array(6),
    node_labels: [],
    edge_labels: ["12", "34", ""],
    shared_corridors: true,
    linked_edge_labels: true,
    edge_colors: new Map([
      [1, "cyan"],
      [2, "plum"],
    ]),
  };
  const sharedCamera = { x: 0, y: 0, zoom: 1 };
  strokes.length = 0;
  assert.deepEqual(
    paintMap(context, size, size, shared, sharedCamera, colors),
    { drawn: 2, omitted: 0 },
  );
  const sharedArrival = () =>
    strokes.filter(
      ({ points }) =>
        points.length === 2 &&
        points[0][0] === 80 &&
        points[0][1] === 36 &&
        points[1][0] === 80 &&
        points[1][1] === 96,
    );
  assert.deepEqual(
    sharedArrival().map(({ color, alpha }) => [color, alpha]),
    [[colors.mixed, 1]],
  );
  strokes.length = 0;
  const unselected = { kind: "edge" as const, id: 3 };
  paintMap(context, size, size, shared, sharedCamera, colors, unselected);
  assert.deepEqual(
    sharedArrival().map(({ color, alpha }) => [color, alpha]),
    [[colors.mixed, 0.72]],
  );
  assert.deepEqual(
    paintMap(context, size, size, shared, sharedCamera, colors, {
      kind: "edge",
      id: 1,
    }),
    { drawn: 2, omitted: 0 },
  );
  const branchFromY = () =>
    strokes
      .filter(
        ({ points }) =>
          points.length === 2 &&
          points[0][0] === 80 &&
          points[0][1] === 36 &&
          points[1][0] === 120 &&
          points[1][1] === 36,
      )
      .map(({ color, alpha }) => [color, alpha]);
  strokes.length = 0;
  paintMap(context, size, size, shared, sharedCamera, colors);
  assert.deepEqual(branchFromY(), [["plum", 1]]);
  strokes.length = 0;
  paintMap(
    context,
    size,
    size,
    shared,
    sharedCamera,
    colors,
    { kind: "card", id: 10 },
    undefined,
    {
      card: 10,
      directions: new Set([1]),
      routeOpacity: 0.24,
      cardOpacity: 0.32,
    },
  );
  assert.deepEqual(
    sharedArrival().map(({ color, alpha }) => [color, alpha]),
    [[colors.active, 1]],
  );
  assert.deepEqual(branchFromY(), [["plum", 0.24]]);
  strokes.length = 0;
  paintMap(
    context,
    size,
    size,
    shared,
    sharedCamera,
    colors,
    undefined,
    undefined,
    { directions: new Set([1, 2]), routeOpacity: 0.24, cardOpacity: 0.32 },
  );
  assert.deepEqual(branchFromY(), [[colors.active, 1]]);
  assert(
    strokes.some(
      ({ points, color, alpha }) =>
        points.length === 2 &&
        points[0][0] === 200 &&
        color === routeColor &&
        alpha === 0.24,
    ),
  );

  const horizontalRoutes: MapGeometry = {
    ...shared,
    edges: Uint32Array.of(1, 10, 11, 0, 2, 2, 12, 13, 2, 2),
    points: Float64Array.of(22, 45, 146, 45, 158, 90, 38, 90),
    dashed_edges: new Set([2]),
    edge_label_positions: new Float64Array(4),
    edge_labels: ["12", "34"],
  };
  strokes.length = 0;
  assert.deepEqual(
    paintMap(context, size, size, horizontalRoutes, sharedCamera, colors),
    { drawn: 2, omitted: 0 },
  );
  for (const [tip, tail] of [
    [[146, 45], 141],
    [[38, 90], 43],
  ] as const) {
    const arrow = strokes.find(
      ({ points }) =>
        points.length === 3 &&
        points[1][0] === tip[0] &&
        points[1][1] === tip[1],
    );
    assert.equal(arrow?.points[0][0], tail);
    assert.equal(arrow?.points[2][0], tail);
  }

  for (const direction of ["down", "right"]) {
    const intoScene = (point: number[]) =>
      direction === "right" ? point.toReversed() : point;
    const filtered: MapGeometry = {
      ...shared,
      points:
        direction === "right"
          ? shared.points.map((_, index) => shared.points[index ^ 1])
          : shared.points,
      muted_edges: new Set([2, 3]),
      role_opacity: 0.72,
      edge_labels: ["12", "34", "56"],
    };
    const size = { width: 250, height: 250 };
    const segment = (from: number[], to: number[]) =>
      strokes
        .filter(
          ({ points }) =>
            points.length === 2 &&
            points[0].every(
              (value, index) => value === intoScene(from)[index],
            ) &&
            points[1].every((value, index) => value === intoScene(to)[index]),
        )
        .map(({ color, alpha }) => [color, alpha]);
    const roleBranch = () => segment([80, 36], [120, 36]);
    const trunk = () => segment([80, 36], [80, 96]);
    strokes.length = 0;
    labelOpacity.clear();
    paintMap(context, size, size, filtered, sharedCamera, colors);
    assert.deepEqual(trunk(), [[colors.mixed, 1]], direction);
    assert.deepEqual(roleBranch(), [["plum", 0.72]], direction);
    assert.equal(labelOpacity.get("34"), 0.72, direction);

    const matching = { kind: "edge" as const, id: 1 };
    for (const [roleOpacity, focusOpacity, expected] of [
      [0.72, 0.24, 0.24],
      [0.5, 0.8, 0.5],
    ]) {
      strokes.length = 0;
      labelOpacity.clear();
      paintMap(
        context,
        size,
        size,
        { ...filtered, role_opacity: roleOpacity },
        sharedCamera,
        colors,
        undefined,
        matching,
        {
          directions: new Set([matching.id]),
          routeOpacity: focusOpacity,
          cardOpacity: 0.32,
        },
      );
      assert.deepEqual(trunk(), [[colors.active, 1]], direction);
      assert.deepEqual(roleBranch(), [["plum", expected]], direction);
      assert.equal(labelOpacity.get("56"), expected, direction);
    }

    strokes.length = 0;
    labelOpacity.clear();
    const nonmatching = { kind: "edge" as const, id: 2 };
    paintMap(
      context,
      size,
      size,
      filtered,
      sharedCamera,
      colors,
      nonmatching,
      undefined,
      {
        directions: new Set([nonmatching.id]),
        routeOpacity: 0.24,
        cardOpacity: 0.32,
      },
    );
    assert.deepEqual(roleBranch(), [[colors.active, 1]], direction);
    assert.equal(labelOpacity.get("34"), 1, direction);
  }

  const neighbouringArrivals: MapGeometry = {
    ...shared,
    edges: Uint32Array.of(1, 10, 11, 0, 2, 2, 12, 13, 2, 2),
    points: Float64Array.of(80, 12, 80, 96, 83, 12, 83, 96),
    edge_label_positions: new Float64Array(4),
    edge_labels: ["12", "34"],
  };
  assert.deepEqual(
    paintMap(context, size, size, neighbouringArrivals, sharedCamera, colors),
    { drawn: 0, omitted: 2 },
  );
  const focusedLabel = paintMap(
    context,
    size,
    size,
    neighbouringArrivals,
    sharedCamera,
    colors,
    undefined,
    undefined,
    { directions: new Set([1]), routeOpacity: 0.24, cardOpacity: 0.32 },
  );
  assert.equal(focusedLabel.drawn, 1);
  assert.equal(labelOpacity.get("12"), 1);
  const coincidentArrivals = {
    ...neighbouringArrivals,
    points: Float64Array.of(80, 12, 80, 96, 80, 12, 80, 96),
  };
  assert.deepEqual(
    paintMap(context, size, size, coincidentArrivals, sharedCamera, colors),
    { drawn: 0, omitted: 2 },
  );
  const separatedArrivals = {
    ...neighbouringArrivals,
    points: Float64Array.of(80, 12, 80, 96, 88, 12, 88, 96),
  };
  assert.deepEqual(
    paintMap(context, size, size, separatedArrivals, sharedCamera, colors),
    { drawn: 2, omitted: 0 },
  );
  const compareLabels = {
    ...neighbouringArrivals,
    linked_edge_labels: false,
    edge_label_positions: Float64Array.of(50, 60, 210, 60),
  };
  assert.deepEqual(
    paintMap(context, size, size, compareLabels, sharedCamera, colors),
    { drawn: 0, omitted: 2 },
  );
  const distinctLabels = {
    ...compareLabels,
    points: Float64Array.of(80, 12, 80, 96, 180, 12, 180, 96),
  };
  captions.length = 0;
  assert.deepEqual(
    paintMap(context, size, size, distinctLabels, sharedCamera, colors),
    { drawn: 2, omitted: 0 },
  );
  assert.deepEqual(
    captions.map(([label, x]) => [label, x]),
    [
      ["12", 50],
      ["34", 210],
    ],
  );
  captions.length = 0;
  assert.deepEqual(
    paintMap(
      context,
      size,
      size,
      {
        ...distinctLabels,
        edge_label_positions: Float64Array.of(210, 60, 50, 60),
      },
      sharedCamera,
      colors,
    ),
    { drawn: 2, omitted: 0 },
  );
  assert.deepEqual(
    captions.map(([label, x]) => [label, x < 130]),
    [
      ["12", true],
      ["34", false],
    ],
  );

  const [widthForKorean] = measureCardWidths(
    context,
    ["x"],
    0.53,
    colors.mono,
    [["2 files", "파일 2개"]],
  );
  assert(widthForKorean >= context.measureText("2 files").width + 12 / 0.53);
  captions.length = 0;
  const cardLabels: MapGeometry = {
    ...geometry,
    cards: Float64Array.of(0, 0, 150, 49, 160, 0, 80, 49),
    node_labels: ["pretty", "diff"],
    node_details: ["1 file", "파일 1개"],
    edge_labels: [""],
  };
  paintMap(context, size, size, cardLabels, sharedCamera, colors);
  const nameRows = captions.filter(
    ([label]) => label === "pretty" || label === "diff",
  );
  assert.equal(nameRows.length, 2);
  assert.equal(nameRows[0][2], nameRows[1][2]);
  assert.equal(nameRows[0][1], Math.round((150 - "pretty".length * 7) / 2));
  assert(captions.some(([label]) => label === "파일 1개"));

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
