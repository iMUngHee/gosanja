export type MapGeometry = {
  nodes: Uint32Array;
  cards: Float64Array;
  edges: Uint32Array;
  points: Float64Array;
  edge_label_positions: Float64Array;
  node_labels: readonly string[];
  edge_labels: readonly string[];
};

export type Camera = { x: number; y: number; zoom: number };
export type MapItem = { kind: "card" | "edge"; id: number };
export type MapColors = {
  background: string;
  card: string;
  border: string;
  text: string;
  edge: string;
  active: string;
  mono: string;
};

type Size = { width: number; height: number };
type Bounds = { left: number; top: number; right: number; bottom: number };
type PaintContext = Pick<
  CanvasRenderingContext2D,
  | "setTransform"
  | "fillStyle"
  | "fillRect"
  | "font"
  | "textBaseline"
  | "lineJoin"
  | "beginPath"
  | "roundRect"
  | "fill"
  | "strokeStyle"
  | "lineWidth"
  | "stroke"
  | "fillText"
  | "moveTo"
  | "lineTo"
  | "textAlign"
  | "strokeText"
>;

export function backingSize({ width, height }: Size, dpr: number): Size {
  return { width: Math.round(width * dpr), height: Math.round(height * dpr) };
}

export function zoomMultiplier(
  current: number,
  requested: number,
  minimum: number,
): number {
  return Math.max(minimum / current, requested);
}

export function geometryBounds(geometry: MapGeometry): Bounds | undefined {
  if (!geometry.cards.length) return;
  const bounds = {
    left: Infinity,
    top: Infinity,
    right: -Infinity,
    bottom: -Infinity,
  };
  for (let i = 0; i < geometry.cards.length; i += 4) {
    const x = geometry.cards[i];
    const y = geometry.cards[i + 1];
    bounds.left = Math.min(bounds.left, x);
    bounds.top = Math.min(bounds.top, y);
    bounds.right = Math.max(bounds.right, x + geometry.cards[i + 2]);
    bounds.bottom = Math.max(bounds.bottom, y + geometry.cards[i + 3]);
  }
  for (let i = 0; i < geometry.points.length; i += 2) {
    const x = geometry.points[i];
    const y = geometry.points[i + 1];
    bounds.left = Math.min(bounds.left, x);
    bounds.top = Math.min(bounds.top, y);
    bounds.right = Math.max(bounds.right, x);
    bounds.bottom = Math.max(bounds.bottom, y);
  }
  return bounds;
}

export function paintMap(
  context: PaintContext,
  size: Size,
  backing: Size,
  geometry: MapGeometry,
  camera: Camera,
  colors: MapColors,
  selected?: MapItem,
) {
  const { x, y, zoom } = camera;
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.fillStyle = colors.background;
  context.fillRect(0, 0, backing.width, backing.height);
  context.setTransform(
    (backing.width / size.width) * zoom,
    0,
    0,
    (backing.height / size.height) * zoom,
    (backing.width / size.width) * x,
    (backing.height / size.height) * y,
  );
  context.font = Math.max(11 / zoom, 12) + "px " + colors.mono;
  context.textBaseline = "middle";
  context.lineJoin = "round";
  paintEdges(context, geometry, zoom, colors, selected);
  const { cards, nodes, node_labels: labels } = geometry;
  const left = -x / zoom;
  const top = -y / zoom;
  const right = left + size.width / zoom;
  const bottom = top + size.height / zoom;
  for (let i = 0; i < cards.length; i += 4) {
    const cardX = cards[i];
    const cardY = cards[i + 1];
    const width = cards[i + 2];
    const height = cards[i + 3];
    if (
      cardX > right ||
      cardY > bottom ||
      cardX + width < left ||
      cardY + height < top
    )
      continue;
    const index = i / 4;
    const active =
      selected?.kind === "card" && selected.id === nodes[index * 3];
    context.beginPath();
    context.roundRect(cardX, cardY, width, height, 5);
    context.fillStyle = colors.card;
    context.fill();
    context.strokeStyle = active ? colors.active : colors.border;
    context.lineWidth = (active ? 2.5 : 1) / zoom;
    context.stroke();
    context.fillStyle = colors.text;
    context.fillText(labels[index], cardX + 8, cardY + height / 2, width - 16);
  }
}

function paintEdges(
  context: PaintContext,
  geometry: MapGeometry,
  zoom: number,
  colors: MapColors,
  selected?: MapItem,
) {
  const {
    edges,
    points,
    edge_labels: labels,
    edge_label_positions: positions,
  } = geometry;
  for (let i = 0; i < edges.length; i += 5) {
    const id = edges[i];
    const start = edges[i + 3] * 2;
    const end = start + edges[i + 4] * 2;
    const active = selected?.kind === "edge" && selected.id === id;
    context.lineWidth = (active ? 2.5 : 1.25) / zoom;
    context.strokeStyle = active ? colors.active : colors.edge;
    context.beginPath();
    context.moveTo(points[start], points[start + 1]);
    for (let p = start + 2; p < end; p += 2)
      context.lineTo(points[p], points[p + 1]);
    context.stroke();
    const x = points[end - 2];
    const y = points[end - 1];
    let previous = end - 4;
    while (
      previous >= start &&
      points[previous] === x &&
      points[previous + 1] === y
    )
      previous -= 2;
    if (previous >= start) {
      const dx = x - points[previous];
      const dy = y - points[previous + 1];
      const scale = 5 / (zoom * Math.hypot(dx, dy));
      context.beginPath();
      context.moveTo(
        x - dx * scale - (dy * scale) / 2,
        y - dy * scale + (dx * scale) / 2,
      );
      context.lineTo(x, y);
      context.lineTo(
        x - dx * scale + (dy * scale) / 2,
        y - dy * scale - (dx * scale) / 2,
      );
      context.stroke();
    }
  }
  context.textAlign = "center";
  for (let index = 0; index < labels.length; index++) {
    const x = positions[index * 2];
    const y = positions[index * 2 + 1];
    context.strokeStyle = colors.background;
    context.lineWidth = 3 / zoom;
    context.strokeText(labels[index], x, y);
    context.fillStyle = colors.text;
    context.fillText(labels[index], x, y);
  }
  context.textAlign = "start";
}
