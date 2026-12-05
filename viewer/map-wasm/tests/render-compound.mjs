import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [bindingDir, inputPath, outputDir, webDir, iconDir] =
  process.argv.slice(2);
assert.ok(
  bindingDir && inputPath && outputDir,
  "usage: render-compound.mjs <bindings> <input JSON> <output> [viewer web directory] [icon directory]",
);
const webPackage = webDir
  ? pathToFileURL(resolve(webDir, "package.json"))
  : new URL("../../web/package.json", import.meta.url);
const { chromium } = createRequire(webPackage)("playwright");
const inputBytes = await readFile(inputPath);
const inputs = JSON.parse(inputBytes);
await mkdir(outputDir, { recursive: true });
const assets = new Map([
  [
    "/",
    [
      "text/html",
      "<!doctype html><meta charset=utf-8><style>body{margin:0}canvas{display:block}</style><canvas></canvas>",
    ],
  ],
  [
    "/gosanja_map.js",
    ["text/javascript", await readFile(join(bindingDir, "gosanja_map.js"))],
  ],
  [
    "/gosanja_map_bg.wasm",
    [
      "application/wasm",
      await readFile(join(bindingDir, "gosanja_map_bg.wasm")),
    ],
  ],
]);
if (iconDir)
  assets.set("/rust.svg", [
    "image/svg+xml",
    await readFile(join(iconDir, "rust.svg")),
  ]);
const server = createServer((request, response) => {
  const asset = assets.get(request.url);
  if (!asset) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "Content-Type": asset[0] }).end(asset[1]);
});
await new Promise((accept) => server.listen(0, "127.0.0.1", accept));

const viewport = { width: 800, height: 900 };
const pinByScope = {
  "adapters/rust/src": ["base.rs", [72, 56]],
  "crates/core/src": ["graph.rs", [96, 32]],
  "root-policy": ["gosanja-schema", [-36, 42]],
};
const manifest = {
  inputSha256: createHash("sha256").update(inputBytes).digest("hex"),
  viewport,
  browser: undefined,
  captures: {},
};

try {
  const browser = await chromium.launch({ headless: true });
  try {
    manifest.browser = browser.version();
    for (const dpr of [1, 2]) {
      const page = await browser.newPage({ viewport, deviceScaleFactor: dpr });
      await page.goto(`http://127.0.0.1:${server.address().port}`);
      await page.evaluate(preparePainter, Boolean(iconDir));
      for (const input of inputs) {
        if (dpr === 2 && input.scope !== "root-policy") continue;
        const pin = pinByScope[input.scope] ?? null;
        const scenarios =
          dpr === 2
            ? ["fit"]
            : pin
              ? [
                  "before",
                  "default",
                  "pin",
                  "reset",
                  "fit",
                  "focus",
                  "overview",
                ]
              : input.scope.endsWith("/expanded")
                ? ["before", "default", "right", "overview"]
                : ["default", "right", "overview"];
        for (const scenario of scenarios) {
          const name = `${input.scope.replaceAll("/", "-")}-${scenario}${dpr === 2 ? "-2x" : ""}`;
          const data = await page.evaluate(
            ([input, scenario, pin]) => paint(input, scenario, pin),
            [input, scenario, pin],
          );
          if (input.directions.length <= 12 && scenario !== "before") {
            assert.equal(data.labelsDrawn, input.directions.length, name);
            assert.deepEqual(data.labelObstructions, [], name);
          }
          if (scenario !== "before") {
            assert.equal(
              data.labelsDrawn + data.unplacedLabels.length,
              data.visibleCounts,
              name,
            );
          }
          assert.ok(data.camera.zoom <= 1 || scenario === "overview", name);
          if (scenario !== "before" && data.cardClearance !== null)
            assert.ok(
              data.cardClearance >= 8 - 1e-7,
              `${name}: ${data.cardClearance}`,
            );
          if (scenario === "overview")
            assert.equal(data.minimap.show, true, name);
          await page.screenshot({ path: join(outputDir, `${name}.png`) });
          if (name === "root-policy-fit") {
            const [x, y, width, height] = data.content;
            await page.screenshot({
              path: join(outputDir, "root-policy-crossings.png"),
              clip: {
                x: Math.floor(x) - 3,
                y: Math.floor(y) - 3,
                width: Math.ceil(width) + 6,
                height: Math.ceil(height) + 6,
              },
            });
          }
          manifest.captures[name] = { dpr, ...data };
        }
      }
      await page.close();
    }
  } finally {
    await browser.close();
  }
  await writeFile(
    join(outputDir, "measurements.json"),
    `${JSON.stringify(manifest, null, 2)}\n`,
  );
  console.log(
    `compound map Chromium ${manifest.browser}: ${Object.keys(manifest.captures).length} captures`,
  );
} finally {
  await new Promise((accept) => server.close(accept));
}

async function preparePainter(useIcon) {
  const {
    default: init,
    CompoundMapScene,
    MapScene,
    MapSelection,
  } = await import("/gosanja_map.js");
  await init();
  const icon = new Image();
  if (useIcon) {
    icon.src = "/rust.svg";
    await icon.decode();
  }
  const canvas = document.querySelector("canvas");
  const context = canvas.getContext("2d");
  const viewport = [innerWidth, innerHeight];
  canvas.style.width = `${viewport[0]}px`;
  canvas.style.height = `${viewport[1]}px`;
  canvas.width = viewport[0] * devicePixelRatio;
  canvas.height = viewport[1] * devicePixelRatio;
  const palette = {
    background: "#15161e",
    dot: "#2d3552",
    panel: "#1a1b26",
    item: "#202438",
    neighbour: "#252e45",
    border: "#424b68",
    label: "#c0caf5",
    muted: "#a9b1d6",
    file: "#73daca",
    directory: "#7aa2f7",
    module: "#bb9af7",
    pin: "#e0af68",
    neutral: "#909bbd",
    test: "#c19bdf",
    dim: "#515976",
    in: "#ff9e64",
    out: "#7aa2f7",
    both: "#bb9af7",
  };
  const records = (array, stride) =>
    Array.from({ length: array.length / stride }, (_, i) => [
      ...array.slice(i * stride, (i + 1) * stride),
    ]);
  const serialise = (scene) => {
    const packed = scene.take_packed();
    const data = {
      bounds: [...packed.bounds],
      items: records(packed.items, 8),
      boxes: records(packed.boxes, 4),
      text: records(packed.text, 3),
      directions: records(packed.directions, 9),
      curves: records(packed.curves, 6),
      strokes: records(packed.strokes, 4),
      triangles: records(packed.triangles, 6),
      arrivals: records(packed.arrivals, 5),
      labels: [...packed.labels],
      labelBoxes: records(packed.label_boxes, 6),
      members: [...packed.members],
      borders: records(packed.borders, 2),
    };
    packed.free();
    return data;
  };
  function base() {
    context.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
    context.fillStyle = palette.background;
    context.fillRect(0, 0, ...viewport);
    context.fillStyle = palette.dot;
    for (let y = 10; y < viewport[1]; y += 18) {
      for (let x = 10; x < viewport[0]; x += 18)
        context.fillRect(x, y, 1.2, 1.2);
    }
  }
  function text(
    value,
    x,
    y,
    colour,
    size = 12,
    align = "left",
    monospace = false,
  ) {
    context.fillStyle = colour;
    context.font = `${size}px ${monospace ? "'JetBrainsMono Nerd Font', monospace" : "system-ui, sans-serif"}`;
    context.textAlign = align;
    context.textBaseline = "middle";
    context.fillText(value, x, y);
  }
  function box(bounds, radius, fill, border, width = 1) {
    context.beginPath();
    context.roundRect(...bounds, radius);
    context.fillStyle = fill;
    context.fill();
    if (border) {
      context.strokeStyle = border;
      context.lineWidth = width;
      context.stroke();
    }
  }
  function fit([left, top, width, height]) {
    const zoom = Math.min(
      1,
      (viewport[0] - 28) / width,
      (viewport[1] - 28) / height,
    );
    return {
      x: viewport[0] / 2 - (left + width / 2) * zoom,
      y: viewport[1] / 2 - (top + height / 2) * zoom,
      zoom,
    };
  }
  function union([ax, ay, aw, ah], [bx, by, bw, bh]) {
    const x = Math.min(ax, bx);
    const y = Math.min(ay, by);
    return [
      x,
      y,
      Math.max(ax + aw, bx + bw) - x,
      Math.max(ay + ah, by + bh) - y,
    ];
  }
  function captionMetrics(name, kind, files = 0, definitions = 0) {
    const counts = [
      [kind === "file" ? 0 : files, "file"],
      [definitions, "def"],
    ]
      .filter(([value]) => value > 0)
      .map(([value, unit]) => `${value} ${unit}${value === 1 ? "" : "s"}`)
      .join(" · ");
    const nameSize = kind === "module" ? 11 : 12;
    const countSize = kind === "module" ? 8 : 9;
    const nameFont = `${nameSize}px 'JetBrainsMono Nerd Font', monospace`;
    context.font = nameFont;
    const nameWidth = context.measureText(name).width;
    context.font = `${countSize}px system-ui, sans-serif`;
    const countWidth = counts ? context.measureText(counts).width + 5 : 0;
    return { counts, nameSize, countSize, nameFont, nameWidth, countWidth };
  }

  function measuredItems(items) {
    return items.map((item) => {
      if (item.container) return item;
      const { nameWidth, countWidth } = captionMetrics(
        item.label,
        item.kind,
        item.files,
        item.definitions,
      );
      const width = Math.min(
        304,
        Math.max(156, Math.ceil(19 + nameWidth + countWidth)),
      );
      return { ...item, width };
    });
  }

  function card(
    bounds,
    [name, kind, language],
    [, , flags, , , , files, definitions],
    focus,
  ) {
    const [x, y, width, height] = bounds;
    const tone = palette[kind] ?? palette.module;
    const selected = focus === 1;
    if (kind === "directory")
      box([x + 3, y + 3, width, height], 6, palette.panel, tone + "70", 0.8);
    if (selected)
      box(
        [x - 2, y - 2, width + 4, height + 4],
        7,
        palette.out + "38",
        palette.out + "62",
        2,
      );
    box(
      bounds,
      6,
      focus === 2 ? palette.neighbour : palette.item,
      selected ? palette.out : tone + "8c",
      0.8,
    );
    box([x + 1, y + 5, 3, height - 10], 1, tone);
    context.strokeStyle = tone;
    context.lineWidth = 1;
    context.strokeRect(x + 11, y + 13, 7, kind === "directory" ? 6 : 8);
    text(
      kind === "directory" ? "DIR" : kind.toUpperCase(),
      x + 24,
      y + 17,
      tone,
      10,
      "left",
      true,
    );
    if (language === "rust" && useIcon) {
      box([x + width - 24, y + 9, 16, 16], 4, palette.pin + "20");
      context.drawImage(icon, x + width - 23, y + 10, 14, 14);
    }
    const countX = x + width - 9;
    const rowY = y + height - 16;
    const { counts, nameSize, countSize, nameFont, nameWidth, countWidth } =
      captionMetrics(name, kind, files, definitions);
    const nameLimit = width - 19 - countWidth;
    context.font = nameFont;
    let short = name;
    if (nameWidth > nameLimit) {
      const chars = Array.from(name);
      do {
        chars.pop();
      } while (
        chars.length &&
        context.measureText(chars.join("") + "…").width > nameLimit
      );
      short = chars.join("") + "…";
    }
    text(counts, countX, rowY, palette.muted, countSize, "right");
    text(short, x + 10, rowY, palette.label, nameSize, "left", true);
    if (flags & 2) text("●", x + width - 29, y + 17, palette.pin, 9, "right");
  }
  function segment(points, curved, colour, feedback, lineWidth) {
    const [x, y, cx, cy, dx, dy] = points;
    context.strokeStyle = colour;
    context.lineWidth = lineWidth;
    context.setLineDash(feedback ? [4, 3] : []);
    context.beginPath();
    context.moveTo(x, y);
    if (curved) context.quadraticCurveTo(cx, cy, dx, dy);
    else context.lineTo(dx, dy);
    context.stroke();
    context.setLineDash([]);
  }
  function drawLegacy(input) {
    const endpoints = new Set(
      input.directions.flatMap(({ from, to }) => [from, to]),
    );
    const scene = new MapScene({
      revision: 1,
      top_down: true,
      top_down_layout: "layered",
      bundled: true,
      readable: true,
      nodes: input.items
        .filter((i) => !i.container || endpoints.has(i.id))
        .map((i, ordinal) => ({
          id: i.id,
          label: i.label,
          rank: i.rank ?? 0,
          ordinal,
          width: i.width,
        })),
      edges: input.directions.map((d) => ({
        id: d.id,
        source: d.from,
        target: d.to,
        label: String(d.count),
      })),
    });
    const data = scene.take_packed();
    const boxes = records(data.cards, 4);
    const points = records(data.points, 2);
    const lines = [];
    const bounds = boxes.reduce(union);
    const camera = fit(bounds);
    context.translate(camera.x, camera.y);
    context.scale(camera.zoom, camera.zoom);
    for (const [, , , start, length] of records(data.edges, 5)) {
      context.beginPath();
      context.moveTo(...points[start]);
      for (let i = start + 1; i < start + length; i++) {
        context.lineTo(...points[i]);
        lines.push([...points[i - 1], ...points[i]]);
      }
      context.strokeStyle = palette.neutral;
      context.lineWidth = 0.8;
      context.stroke();
    }
    for (const [i, bounds] of boxes.entries()) {
      box(bounds, 5, palette.item, palette.border);
      text(
        data.node_labels[i],
        bounds[0] + 8,
        bounds[1] + bounds[3] / 2,
        palette.label,
      );
    }
    data.free();
    scene.free();
    return { camera, bounds, corridors: measureCorridors(lines) };
  }

  function measureCorridors(lines) {
    const corridors = [];
    for (const along of [0, 1]) {
      const across = 1 - along;
      const segments = lines
        .filter((line) => line[across] === line[across + 2])
        .map((line) => ({
          at: line[across],
          start: Math.min(line[along], line[along + 2]),
          end: Math.max(line[along], line[along + 2]),
        }));
      const samples = [
        ...new Set(segments.flatMap(({ start, end }) => [start, end])),
      ].sort((a, b) => a - b);
      const latest = new Map();
      for (let i = 1; i < samples.length; i++) {
        const start = samples[i - 1];
        const end = samples[i];
        const tracks = [
          ...new Set(
            segments
              .filter((s) => s.start <= start && end <= s.end)
              .map((s) => s.at),
          ),
        ].sort((a, b) => a - b);
        for (let first = 0; first < tracks.length;) {
          let next = first + 1;
          while (next < tracks.length && tracks[next] - tracks[next - 1] <= 24)
            next++;
          if (next - first > 1) {
            const at = tracks.slice(first, next);
            const key = at.join(",");
            const previous = latest.get(key);
            if (previous && previous.end === start) previous.end = end;
            else {
              const minimumGap = Math.min(
                ...at.slice(1).map((value, i) => value - at[i]),
              );
              const corridor = {
                axis: along === 0 ? "horizontal" : "vertical",
                start,
                end,
                at,
                minimumGap,
              };
              latest.set(key, corridor);
              corridors.push(corridor);
            }
          }
          first = next;
        }
      }
    }
    return corridors.filter(({ start, end }) => end - start >= 8);
  }

  function measureCardClearance(data) {
    let closest = Infinity;
    const endpointByDirection = new Map(
      data.directions.map(([id, from, to]) => [id, [from, to]]),
    );
    for (const [i, [x, y, cx, cy, dx, dy]] of data.curves.entries()) {
      const [offset, count, flags] = data.strokes[i];
      const endpoints = new Set(
        data.members
          .slice(offset, offset + count)
          .flatMap((id) => endpointByDirection.get(id)),
      );
      const left = Math.min(x, dx, flags & 1 ? cx : x);
      const right = Math.max(x, dx, flags & 1 ? cx : x);
      const top = Math.min(y, dy, flags & 1 ? cy : y);
      const bottom = Math.max(y, dy, flags & 1 ? cy : y);
      for (const [j, [bx, by, width, height]] of data.boxes.entries()) {
        const [id, , itemFlags] = data.items[j];
        if (itemFlags & 1 || endpoints.has(id)) continue;
        const lower = Math.hypot(
          Math.max(bx - right, left - bx - width, 0),
          Math.max(by - bottom, top - by - height, 0),
        );
        if (lower >= closest) continue;
        if (!(flags & 1)) {
          closest = lower;
          continue;
        }
        for (let step = 0; step <= 24; step++) {
          const t = step / 24;
          const u = 1 - t;
          const px = u * u * x + 2 * u * t * cx + t * t * dx;
          const py = u * u * y + 2 * u * t * cy + t * t * dy;
          closest = Math.min(
            closest,
            Math.hypot(
              Math.max(bx - px, px - bx - width, 0),
              Math.max(by - py, py - by - height, 0),
            ),
          );
        }
      }
    }
    return Number.isFinite(closest) ? closest : null;
  }

  function measureLabels(data) {
    const blocked = [];
    for (const [i, [left, top, width, height]] of data.labelBoxes.entries()) {
      const id = data.labels[i];
      const intersects = ([x, y, w, h]) =>
        Math.min(left + width, x + w) - Math.max(left, x) > 0.01 &&
        Math.min(top + height, y + h) - Math.max(top, y) > 0.01;
      const inside = (x, y) =>
        x > left + 0.01 &&
        x < left + width - 0.01 &&
        y > top + 0.01 &&
        y < top + height - 0.01;
      for (const [index, bounds] of data.boxes.entries()) {
        const [x, y, w, h] = bounds;
        if (intersects([x, y, w, data.items[index][2] & 1 ? 24 : h])) {
          blocked.push({ id, item: data.items[index][0] });
        }
      }
      if (data.labelBoxes.slice(0, i).some(intersects))
        blocked.push({ id, label: true });
      for (const [index, [start, count, flags]] of data.strokes.entries()) {
        if (
          data.members
            .slice(start, start + count)
            .every((member) => member === id)
        )
          continue;
        const [x, y, cx, cy, dx, dy] = data.curves[index];
        const samples = Math.ceil(Math.hypot(dx - x, dy - y)) || 1;
        for (let step = 0; step <= samples; step++) {
          const t = step / samples;
          const u = 1 - t;
          const point =
            flags & 1
              ? [
                  u * u * x + 2 * u * t * cx + t * t * dx,
                  u * u * y + 2 * u * t * cy + t * t * dy,
                ]
              : [u * x + t * dx, u * y + t * dy];
          if (inside(...point)) {
            blocked.push({ id, stroke: index });
            break;
          }
        }
      }
    }
    return blocked;
  }
  function overviewPanel(data, overview) {
    if (!overview.show) return;
    const x = viewport[0] - 180;
    const y = viewport[1] - 131;
    box([x, y, 160, 112], 6, palette.panel, palette.border);
    context.save();
    context.translate(x + overview.x, y + overview.y);
    context.scale(overview.scale, overview.scale);
    for (const [i, bounds] of data.boxes.entries()) {
      if (data.items[i][2] & 1) box(bounds, 1, palette.item, palette.border, 3);
    }
    for (const [i, curve] of data.curves.entries()) {
      segment(curve, data.strokes[i][2] & 1, palette.dim, false, 2);
    }
    for (const [i, bounds] of data.boxes.entries()) {
      if (!(data.items[i][2] & 1)) box(bounds, 1, palette.neutral);
    }
    context.restore();
    if (overview.viewport.length) {
      const [left, top, width, height] = overview.viewport;
      box([x + left, y + top, width, height], 2, "#7aa2f72b", palette.out);
    }
  }
  function drawCompound(data, camera, focus, overview) {
    const selected = focus.items.includes(1);
    const tags = new Map(
      data.directions.map(([id], i) => [id, focus.directions[i]]),
    );
    const colours = [
      selected ? palette.dim : palette.neutral,
      palette.in,
      palette.out,
      palette.both,
      palette.out,
    ];
    const emphasis = (start, count) => {
      const visible = data.members
        .slice(start, start + count)
        .map((id) => tags.get(id))
        .filter((tag) => tag !== 5);
      if (!visible.length) return 5;
      if (visible.includes(1) && visible.includes(2)) return 3;
      return Math.max(...visible);
    };
    context.save();
    context.translate(camera.x, camera.y);
    context.scale(camera.zoom, camera.zoom);
    for (const [i, bounds] of data.boxes.entries()) {
      if (!(data.items[i][2] & 1)) continue;
      const [x, y] = bounds;
      box(
        bounds,
        7,
        palette.panel,
        focus.items[i] === 1 ? palette.out : palette.border,
      );
      text(data.text[i][0], x + 11, y + 15, palette.muted);
    }
    const levels = data.strokes.map(([start, count]) => emphasis(start, count));
    const routeColour = (level, style) =>
      level === 0 && style === 1 && !selected ? palette.test : colours[level];
    for (const highlighted of [false, true]) {
      for (const [i, curve] of data.curves.entries()) {
        const level = levels[i];
        if (level === 5 || Boolean(level) !== highlighted) continue;
        const [, , flags, style] = data.strokes[i];
        segment(
          curve,
          flags & 1,
          routeColour(level, style),
          flags & 2,
          level ? 1.65 : 0.85,
        );
      }
    }
    for (const [i, bounds] of data.boxes.entries()) {
      if (!(data.items[i][2] & 1))
        card(bounds, data.text[i], data.items[i], focus.items[i]);
    }
    for (const [i, [x, y, bx, by, cx, cy]] of data.triangles.entries()) {
      const [start, count, , style] = data.arrivals[i];
      const level = emphasis(start, count);
      if (level === 5) continue;
      context.beginPath();
      context.moveTo(x, y);
      context.lineTo(bx, by);
      context.lineTo(cx, cy);
      context.closePath();
      context.fillStyle = routeColour(level, style);
      context.fill();
    }
    const counts = new Map(
      data.directions.map(([id, , , count, style]) => [id, [count, style]]),
    );
    let labelsDrawn = 0;
    for (const [
      i,
      [x, y, width, height, ax, ay],
    ] of data.labelBoxes.entries()) {
      const id = data.labels[i];
      const tag = tags.get(id);
      if (tag === 5 || (data.directions.length > 12 && !tag)) continue;
      const centre = [x + width / 2, y + height / 2];
      const [count, style] = counts.get(id);
      const ink = routeColour(tag, style);
      const detached = Math.hypot(ax - centre[0], ay - centre[1]) > 110;
      segment([ax, ay, 0, 0, ...centre], false, ink, detached, 0.75);
      box([x, y, width, height], 4, palette.item, ink, 0.65);
      text(String(count), ...centre, palette.label, 10, "center");
      labelsDrawn++;
    }
    context.restore();
    if (overview) overviewPanel(data, overview);
    return labelsDrawn;
  }

  function drawUnplacedLabels(data, focus) {
    const ids = [...focus.unplaced_labels];
    if (!ids.length) return [];
    const names = new Map(data.items.map(([id], i) => [id, data.text[i][0]]));
    const emphasis = focus.directions;
    const byId = new Map(
      data.directions.map(([id, from, to, count], i) => [
        id,
        {
          id,
          from: names.get(from),
          to: names.get(to),
          count,
          tag: emphasis[i],
        },
      ]),
    );
    const captions = ids.map((id) => byId.get(id));
    box(
      [14, 33, 205, 22 + captions.length * 17],
      5,
      palette.panel,
      palette.border,
    );
    text("Counts without a line label", 23, 44, palette.label, 11);
    const colours = [
      palette.neutral,
      palette.in,
      palette.out,
      palette.both,
      palette.out,
    ];
    for (const [i, { from, to, count, tag }] of captions.entries()) {
      const y = 61 + i * 17;
      text(`${from} → ${to}`, 23, y, colours[tag], 10);
      text(String(count), 208, y, colours[tag], 10, "right");
    }
    return captions;
  }

  globalThis.paint = (input, scenario, pinSpec) => {
    base();
    if (input.scope !== "density-20")
      input = { ...input, items: measuredItems(input.items) };
    if (scenario === "before") return drawLegacy(input);
    const plain = {
      ...input,
      revision: 1,
      flow: scenario === "right" ? "right" : "down",
    };
    const original = new CompoundMapScene(plain);
    const initial = serialise(original);
    const chosen = pinSpec
      ? input.items.find((i) => i.label === pinSpec[0])?.id
      : undefined;
    let held;
    let pinned;
    let pin;
    if (
      chosen !== undefined &&
      ["default", "pin", "reset"].includes(scenario)
    ) {
      const origin = initial.boxes[
        initial.items.findIndex(([id]) => id === chosen)
      ].slice(0, 2);
      const requested = origin.map((value, axis) => value + pinSpec[1][axis]);
      held = new CompoundMapScene({
        ...plain,
        revision: 2,
        pins: [{ id: chosen, origin: requested }],
      });
      pinned = serialise(held);
      const placed = pinned.boxes[
        pinned.items.findIndex(([id]) => id === chosen)
      ].slice(0, 2);
      if (placed.some((value, axis) => value !== requested[axis]))
        throw Error("Fixed origin moved");
      pin = { id: chosen, before: origin, after: placed };
    }
    const reset =
      scenario === "reset"
        ? new CompoundMapScene({ ...plain, revision: 3, pins: [] })
        : undefined;
    const scene = scenario === "pin" ? held : (reset ?? original);
    const data =
      scenario === "pin" ? pinned : reset ? serialise(reset) : initial;
    if (reset && JSON.stringify(initial) !== JSON.stringify(data))
      throw Error("Reset changed packed geometry");
    if (!scene.fit(...viewport)) throw Error("Fit rejected the viewport");
    const selectedId = chosen ?? data.items.find((row) => !(row[2] & 1))[0];
    if (["focus", "overview"].includes(scenario))
      scene.select(MapSelection.Card, selectedId);
    if (scenario === "overview")
      scene.zoom_at(viewport[0] / 2, viewport[1] / 2, 1.9);
    const current = scene.view_state();
    const camera = pinned
      ? fit(union(initial.bounds, pinned.bounds))
      : { x: current.x, y: current.y, zoom: current.zoom };
    const focus = scene.focus();
    const small = scene.minimap(...viewport, 160, 112);
    const minimap = {
      x: small.x,
      y: small.y,
      scale: small.scale,
      show: small.show,
      viewport: [...small.viewport],
    };
    const labelsDrawn = drawCompound(
      data,
      camera,
      focus,
      scenario === "overview" ? minimap : null,
    );
    if (scenario === "focus" && data.directions.length > 12) {
      text("Outgoing", 18, 20, palette.out, 12);
      text("Incoming", 90, 20, palette.in, 12);
    }
    const unplacedLabels = drawUnplacedLabels(data, focus);
    const visibleCounts = [...focus.directions].filter(
      (tag) => tag !== 5 && (tag !== 0 || data.directions.length <= 12),
    ).length;
    const [x, y, width, height] = data.bounds;
    const result = {
      camera,
      bounds: data.bounds,
      pin,
      minimap,
      labelsDrawn,
      unplacedLabels,
      visibleCounts,
      content: [
        x * camera.zoom + camera.x,
        y * camera.zoom + camera.y,
        width * camera.zoom,
        height * camera.zoom,
      ],
      items: data.items.length,
      directions: data.directions.length,
      rounded: data.strokes.filter((stroke) => stroke[2] & 1).length,
      arrivals: data.arrivals.length,
      borders: data.borders,
      incoming: [...focus.directions].filter((tag) => tag === 1).length,
      outgoing: [...focus.directions].filter((tag) => tag === 2).length,
      labelObstructions:
        data.directions.length <= 12 ? measureLabels(data) : [],
      cardClearance: measureCardClearance(data),
      corridors: measureCorridors(
        data.curves.flatMap(([x, y, , , dx, dy], i) =>
          data.strokes[i][2] & 1 ? [] : [[x, y, dx, dy]],
        ),
      ),
    };
    for (const value of [focus, small, current, original, held, reset])
      value?.free();
    return result;
  };
}
