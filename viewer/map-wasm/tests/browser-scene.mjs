import init, { CompoundMapScene, MapSelection } from "./gosanja_map.js";

await init();
const canvas = document.querySelector("canvas");
const width = 1180;
const height = 720;
const dpr = devicePixelRatio;
canvas.width = width * dpr;
canvas.height = height * dpr;
const context = canvas.getContext("2d", { alpha: false });

function fixture(size, edgeCount) {
  const items = [];
  const directions = [];
  const groupSize = 10;
  for (let id = 0; id < size; id++) {
    const group = Math.floor(id / groupSize);
    if (id % groupSize === 0)
      items.push({
        id: size + group,
        container: true,
        label: "package " + group,
        kind: "folder",
      });
    items.push({
      id,
      parent: size + group,
      label: (id % 4 ? "file_" : "모듈_") + id,
      kind: "file",
    });
  }
  for (let id = 0; id < edgeCount; id++) {
    const group = id % (size / groupSize);
    const withinGroup = Math.floor(id / (size / groupSize));
    const source = withinGroup % 5;
    const target = (source + Math.floor(withinGroup / 5)) % 5;
    directions.push({
      id,
      from: group * groupSize + source,
      to: group * groupSize + 5 + target,
      count: 1,
    });
  }
  return { revision: size, items, directions };
}

function load(input) {
  const start = performance.now();
  const map = new CompoundMapScene(input);
  const layoutMs = performance.now() - start;
  map.fit(width, height);
  const beforePack = performance.now();
  const packed = map.take_packed();
  const {
    boxes,
    curves,
    triangles,
    text,
    items,
    strokes,
    directions,
    arrivals,
    members,
  } = packed;
  packed.free();
  const packMs = performance.now() - beforePack;
  const bytes = [
    boxes,
    curves,
    triangles,
    items,
    strokes,
    directions,
    arrivals,
    members,
  ].reduce((total, values) => total + values.byteLength, 0);
  return {
    map,
    frame: { boxes, curves, triangles, text, items },
    layoutMs,
    packMs,
    bytes,
  };
}

function paint({ boxes, curves, triangles, text, items }, camera, alternate) {
  const { x, y, zoom, selection, id } = camera;
  context.setTransform(dpr, 0, 0, dpr, 0, 0);
  context.fillStyle = alternate ? "#282a36" : "#13141c";
  context.fillRect(0, 0, width, height);
  context.translate(x, y);
  context.scale(zoom, zoom);
  context.lineWidth = 1 / zoom;
  context.strokeStyle = "#7aa2f7";
  context.fillStyle = context.strokeStyle;
  for (let index = 0; index < curves.length; index += 6) {
    const [ax, ay, bx, by, cx, cy] = curves.subarray(index, index + 6);
    context.beginPath();
    context.moveTo(ax, ay);
    context.quadraticCurveTo(bx, by, cx, cy);
    context.stroke();
  }
  for (let index = 0; index < triangles.length; index += 6) {
    const [ax, ay, bx, by, cx, cy] = triangles.subarray(index, index + 6);
    context.beginPath();
    context.moveTo(ax, ay);
    context.lineTo(bx, by);
    context.lineTo(cx, cy);
    context.fill();
  }
  context.font = "12px monospace";
  for (let index = 0; index < boxes.length; index += 4) {
    const [left, top, cardWidth, cardHeight] = boxes.subarray(index, index + 4);
    const card = index / 4;
    const selected = selection === MapSelection.Card && items[card * 8] === id;
    context.fillStyle = selected ? "#7aa2f7" : "#252838";
    context.fillRect(
      left,
      top,
      cardWidth,
      items[card * 8 + 2] & 1 ? 22 : cardHeight,
    );
    context.fillStyle = selected ? "#13141c" : "#c0caf5";
    context.fillText(text[card * 3], left + 8, top + 16, cardWidth - 16);
  }
}

globalThis.benchmark = async (size, edges) => {
  const { map, frame, layoutMs, packMs, bytes } = load(fixture(size, edges));
  const paintTimes = [];
  const frames = [];
  let previous = 0;
  for (let step = 0; step < 100; step++) {
    const now = await new Promise(requestAnimationFrame);
    const start = performance.now();
    map.pan(step % 50 < 25 ? 4 : -4, step % 24 < 12 ? 2 : -2);
    if (step % 10 === 0)
      map.zoom_at(width / 2, height / 2, step % 20 ? 1 / 1.1 : 1.1);
    if (step % 12 === 0) map.select(MapSelection.Card, step % size);
    const state = map.view_state();
    paint(frame, state, step >= 50);
    state.free();
    if (step >= 15) {
      paintTimes.push(performance.now() - start);
      frames.push(now - previous);
    }
    previous = now;
  }
  const transferredDuringInteraction = Number(map.take_packed() !== undefined);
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
