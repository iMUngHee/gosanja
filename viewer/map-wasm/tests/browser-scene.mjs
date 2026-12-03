import init, {
  label_minimum_zoom,
  MapScene,
  MapSelection,
  MapTheme,
  palette,
} from "./gosanja_map.js";

await init();
const canvas = document.querySelector("canvas");
const dpr = devicePixelRatio;
const width = 1180;
const height = 720;
canvas.width = width * dpr;
canvas.height = height * dpr;
canvas.style.width = width + "px";
canvas.style.height = height + "px";
const context = canvas.getContext("2d", { alpha: false });
const minimumLabelZoom = label_minimum_zoom();
const colors = (theme) => {
  const bytes = palette(theme);
  return Array.from({ length: 6 }, (_, i) => {
    const [r, g, b, a] = bytes.slice(i * 4, i * 4 + 4);
    return `rgba(${r},${g},${b},${a / 255})`;
  });
};

function fixture(size, edgeCount) {
  const ranks = size <= 200 ? 10 : 25;
  const perRank = size / ranks;
  const nodes = Array.from({ length: size }, (_, id) => ({
    id,
    rank: id % ranks,
    ordinal: Math.floor(id / ranks),
    label: id % 4 ? "pkg/" + id : "모듈/" + id,
  }));
  const edges = Array.from({ length: edgeCount }, (_, id) => {
    const rank = id % (ranks - 1);
    const from = (Math.floor(id / (ranks - 1)) % perRank) * ranks + rank;
    const to =
      ((Math.floor(from / ranks) * 3 + Math.floor(id / size) * 11 + rank) %
        perRank) *
        ranks +
      rank +
      1;
    return { id, source: from, target: to, label: "" };
  });
  return { revision: size, nodes, edges };
}

function paint(buffer, camera, colors) {
  const [bg, edge, card, border, text, selection] = colors;
  const { x, y, zoom } = camera;
  const left = -x / zoom;
  const top = -y / zoom;
  const right = (width - x) / zoom;
  const bottom = (height - y) / zoom;
  const { cards, nodes, edges, points, labels, bounds } = buffer;
  context.setTransform(dpr, 0, 0, dpr, 0, 0);
  context.fillStyle = bg;
  context.fillRect(0, 0, width, height);
  context.translate(x, y);
  context.scale(zoom, zoom);

  context.lineWidth = 1 / zoom;
  context.strokeStyle = edge;
  context.beginPath();
  let selectedEdge;
  for (let i = 0; i < edges.length; i += 5) {
    const bound = (i / 5) * 4;
    if (
      bounds[bound] > right ||
      bounds[bound + 1] > bottom ||
      bounds[bound + 2] < left ||
      bounds[bound + 3] < top
    )
      continue;
    const start = edges[i + 3] * 2;
    const stop = start + edges[i + 4] * 2;
    if (camera.selection === MapSelection.Edge && camera.id === edges[i])
      selectedEdge = [start, stop];
    else trace(points, start, stop);
  }
  context.stroke();
  if (selectedEdge) {
    context.beginPath();
    context.lineWidth = 2 / zoom;
    context.strokeStyle = selection;
    trace(points, ...selectedEdge, true);
    context.stroke();
  }

  context.font = "11px system-ui";
  for (let i = 0; i < cards.length; i += 4) {
    const leftX = cards[i];
    const topY = cards[i + 1];
    const w = cards[i + 2];
    const h = cards[i + 3];
    if (leftX > right || topY > bottom || leftX + w < left || topY + h < top)
      continue;
    const index = i / 4;
    context.fillStyle = card;
    context.fillRect(leftX, topY, w, h);
    context.strokeStyle =
      camera.selection === MapSelection.Card && camera.id === nodes[index * 3]
        ? selection
        : border;
    context.strokeRect(leftX, topY, w, h);
    if (zoom >= minimumLabelZoom) {
      context.fillStyle = text;
      context.fillText(labels[index], leftX + 7, topY + 17, w - 14);
    }
  }
}

function trace(points, start, stop, arrow = false) {
  context.moveTo(points[start], points[start + 1]);
  for (let p = start + 2; p < stop; p += 2)
    context.lineTo(points[p], points[p + 1]);
  if (!arrow) return;
  const x = points[stop - 2];
  const y = points[stop - 1];
  const dx = Math.sign(x - points[stop - 4]);
  const dy = Math.sign(y - points[stop - 3]);
  context.moveTo(x - dx * 5 - dy * 3, y - dy * 5 + dx * 3);
  context.lineTo(x, y);
  context.lineTo(x - dx * 5 + dy * 3, y - dy * 5 - dx * 3);
}

function load(data) {
  const start = performance.now();
  const map = new MapScene(data);
  const layoutMs = performance.now() - start;
  const packed = map.take_packed();
  const buffer = {
    cards: packed.cards,
    nodes: packed.nodes,
    edges: packed.edges,
    points: packed.points,
    labels: packed.node_labels,
  };
  const bytes =
    buffer.cards.byteLength +
    buffer.nodes.byteLength +
    buffer.edges.byteLength +
    buffer.points.byteLength +
    packed.edge_label_positions.byteLength +
    new TextEncoder().encode(
      buffer.labels.join("") + packed.edge_labels.join(""),
    ).byteLength;
  packed.free();
  const packMs = performance.now() - start - layoutMs;
  buffer.bounds = new Float64Array(data.edges.length * 4);
  for (let e = 0; e < data.edges.length; e++) {
    const from = buffer.edges[e * 5 + 3] * 2;
    const to = from + buffer.edges[e * 5 + 4] * 2;
    let minX = Infinity,
      minY = Infinity,
      maxX = -Infinity,
      maxY = -Infinity;
    for (let i = from; i < to; i += 2) {
      const x = buffer.points[i],
        y = buffer.points[i + 1];
      minX = Math.min(minX, x);
      minY = Math.min(minY, y);
      maxX = Math.max(maxX, x);
      maxY = Math.max(maxY, y);
    }
    buffer.bounds.set([minX, minY, maxX, maxY], e * 4);
  }
  return { map, buffer, layoutMs, packMs, bytes };
}

const demo = load({
  revision: 1,
  nodes: [
    { id: 71, rank: 0, ordinal: 0, label: "Origin" },
    { id: 90, rank: 1, ordinal: 0, label: "Destination" },
  ],
  edges: [{ id: 7, source: 71, target: 90, label: "Call site" }],
});
const choice = document.querySelector("select");
const evidence = document.querySelector("output");
const demoColors = colors(MapTheme.TokyoNight);
const descriptions = {
  "": "Select an item",
  "1:71": "Origin",
  "1:90": "Destination",
  "2:7": "Call at demo.rs:12",
};

function showSelection(push) {
  const state = demo.map.state();
  const value = state.selection ? state.selection + ":" + state.id : "";
  if (push) history.pushState(value, "");
  choice.value = value;
  evidence.value = descriptions[value];
  paint(demo.buffer, state, demoColors);
  state.free();
}

function select(value, push) {
  const [kind, id] = value.split(":").map(Number);
  demo.map.select(kind, id || 0);
  showSelection(push);
}

choice.addEventListener("change", () => select(choice.value, true));
canvas.addEventListener("click", (event) => {
  demo.map.pick(event.offsetX, event.offsetY);
  showSelection(true);
});
addEventListener("popstate", (event) => select(event.state ?? "", false));
showSelection(false);

globalThis.benchmark = async (size, edges) => {
  const { map, buffer, layoutMs, packMs, bytes } = load(fixture(size, edges));
  const paintTimes = [],
    frames = [];
  let previous;
  let theme = colors(MapTheme.TokyoNight);
  for (let frame = 0; frame < 100; frame++) {
    const now = await new Promise(requestAnimationFrame);
    const start = performance.now();
    map.pan(frame % 50 < 25 ? 4 : -4, frame % 24 < 12 ? 2 : -2);
    if (frame % 10 === 0)
      map.zoom_at(width / 2, height / 2, frame % 20 ? 1 / 1.1 : 1.1);
    if (frame % 12 === 0) map.select(MapSelection.Card, frame % size);
    if (frame === 50) theme = colors(MapTheme.Dracula);
    const state = map.state();
    paint(buffer, state, theme);
    state.free();
    if (frame >= 15) {
      paintTimes.push(performance.now() - start);
      frames.push(now - previous);
    }
    previous = now;
  }
  const transferredDuringInteraction = map.take_packed() === undefined ? 0 : 1;
  map.free();
  return {
    layoutMs,
    packMs,
    bytes,
    paintTimes,
    frames,
    transferredDuringInteraction,
  };
};
