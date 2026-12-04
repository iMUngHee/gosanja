export type MapGeometry = {
  nodes: Uint32Array;
  cards: Float64Array;
  edges: Uint32Array;
  points: Float64Array;
  edge_label_positions: Float64Array;
  node_labels: readonly string[];
  node_details?: readonly string[];
  edge_labels: readonly string[];
  branches?: ReadonlyMap<number, { trunk: number; atTarget: boolean }>;
  hidden_edges?: ReadonlySet<number>;
  muted_edges?: ReadonlySet<number>;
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
// Preserve at least 3:1 against the canvas when de-emphasizing a direction.
const mutedRouteOpacity = 0.72;
export type Bounds = {
  left: number;
  top: number;
  right: number;
  bottom: number;
};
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
  | "measureText"
  | "moveTo"
  | "lineTo"
  | "textAlign"
  | "strokeText"
  | "globalAlpha"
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

export function cardBounds(
  geometry: MapGeometry,
  id: number,
): Bounds | undefined {
  for (let record = 0; record < geometry.nodes.length; record += 3) {
    if (geometry.nodes[record] !== id) continue;
    const i = (record / 3) * 4;
    const [left, top, width, height] = geometry.cards.subarray(i, i + 4);
    return { left, top, right: left + width, bottom: top + height };
  }
}

export function cardsOutside(
  geometry: MapGeometry,
  camera: Camera,
  size: Size,
) {
  const { cards } = geometry;
  const viewport = visibleWorld(camera, size);
  let outside = 0;
  for (let i = 0; i < cards.length; i += 4) {
    if (
      cards[i] < viewport.left ||
      cards[i + 1] < viewport.top ||
      cards[i] + cards[i + 2] > viewport.right ||
      cards[i + 1] + cards[i + 3] > viewport.bottom
    )
      outside++;
  }
  return outside;
}

function visibleWorld({ x, y, zoom }: Camera, size: Size): Bounds {
  return {
    left: -x / zoom,
    top: -y / zoom,
    right: (size.width - x) / zoom,
    bottom: (size.height - y) / zoom,
  };
}

function overlaps(a: Bounds, b: Bounds) {
  return (
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
  );
}

function shorten(context: PaintContext, text: string, limit: number) {
  if (context.measureText(text).width <= limit) return text;
  if (context.measureText("…").width > limit) return "";
  const chars = Array.from(text);
  const shortened = (length: number) => {
    const first = Math.ceil(length / 2);
    const last = Math.floor(length / 2);
    return (
      chars.slice(0, first).join("") +
      "…" +
      (last ? chars.slice(-last).join("") : "")
    );
  };
  let left = 0;
  let right = chars.length;
  while (left < right) {
    const length = Math.ceil((left + right) / 2);
    if (context.measureText(shortened(length)).width <= limit) left = length;
    else right = length - 1;
  }
  return shortened(left);
}

const cardFont = (zoom: number) => Math.max(11 / zoom, 12);
const cardInset = (zoom: number) => 2 / zoom;

export function measureCardWidths(
  context: Pick<PaintContext, "font" | "measureText">,
  names: string[],
  zoom: number,
  mono: string,
) {
  context.font = cardFont(zoom) + "px " + mono;
  return names.map((name) =>
    Math.ceil(context.measureText(name).width + 2 * cardInset(zoom)),
  );
}

export function paintMap(
  context: PaintContext,
  size: Size,
  backing: Size,
  geometry: MapGeometry,
  camera: Camera,
  colors: MapColors,
  selected?: MapItem,
  hovered?: MapItem,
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
  const labelFont = cardFont(zoom);
  context.font = labelFont + "px " + colors.mono;
  context.textBaseline = "middle";
  context.lineJoin = "round";
  const focus = hovered?.kind === "edge" ? hovered : selected;
  const focusedEdge = focus?.kind === "edge" ? focus.id : undefined;
  const endpoints = new Set<number>();
  if (focusedEdge !== undefined) {
    const start = geometry.edges.findIndex(
      (id, index) => index % 5 === 0 && id === focusedEdge,
    );
    if (start >= 0) {
      endpoints.add(geometry.edges[start + 1]);
      endpoints.add(geometry.edges[start + 2]);
    }
  }
  const visible = visibleWorld(camera, size);
  const blockers = paintEdges(
    context,
    geometry,
    zoom,
    colors,
    focusedEdge,
  ).filter((box) => overlaps(box, visible));
  const { cards, nodes, node_labels: labels, node_details: details } = geometry;
  let fileCountsOmitted = 0;
  for (let i = 0; i < cards.length; i += 4) {
    const cardX = cards[i];
    const cardY = cards[i + 1];
    const width = cards[i + 2];
    const height = cards[i + 3];
    const box = {
      left: cardX,
      top: cardY,
      right: cardX + width,
      bottom: cardY + height,
    };
    if (!overlaps(box, visible)) continue;
    blockers.push(box);
    const index = i / 4;
    const id = nodes[index * 3];
    const active =
      endpoints.has(id) || (selected?.kind === "card" && selected.id === id);
    context.beginPath();
    context.roundRect(cardX, cardY, width, height, 5);
    context.fillStyle = colors.card;
    context.fill();
    context.strokeStyle = active ? colors.active : colors.border;
    context.lineWidth = (active ? 2.5 : 1) / zoom;
    context.stroke();
    context.fillStyle = colors.text;
    const inset = cardInset(zoom);
    const detail = details?.[index] ?? "";
    const nameFont = labelFont + "px " + colors.mono;
    context.font = nameFont;
    const innerWidth = width - 2 * inset;
    const name = shorten(context, labels[index], innerWidth);
    const nameMetrics = context.measureText(name);
    const nameHeight =
      nameMetrics.actualBoundingBoxAscent +
      nameMetrics.actualBoundingBoxDescent;
    let textHeight = nameHeight;
    let detailBaseline: number | undefined;
    if (detail) {
      context.font = 9 / zoom + "px " + colors.mono;
      const metrics = context.measureText(detail);
      const gap = 2 / zoom;
      const combinedHeight =
        nameHeight +
        gap +
        metrics.actualBoundingBoxAscent +
        metrics.actualBoundingBoxDescent;
      if (metrics.width <= innerWidth && combinedHeight <= height - 2 * inset) {
        textHeight = combinedHeight;
        detailBaseline = nameHeight + gap + metrics.actualBoundingBoxAscent;
      } else fileCountsOmitted++;
    }
    const textTop = cardY + (height - textHeight) / 2;
    if (detailBaseline !== undefined)
      context.fillText(detail, cardX + inset, textTop + detailBaseline);
    context.font = nameFont;
    context.fillText(
      name,
      cardX + inset,
      textTop + nameMetrics.actualBoundingBoxAscent,
    );
  }
  const labelsPainted = paintEdgeLabels(
    context,
    geometry,
    visible,
    blockers,
    zoom,
    colors,
    focusedEdge,
  );
  return {
    ...labelsPainted,
    ...(fileCountsOmitted ? { fileCountsOmitted } : {}),
  };
}

function paintEdges(
  context: PaintContext,
  geometry: MapGeometry,
  zoom: number,
  colors: MapColors,
  focusedEdge?: number,
) {
  const { edges, points, muted_edges } = geometry;
  const obstacles: Bounds[] = [];
  const span = 8 / zoom;
  const trunks = new Map<
    number,
    {
      x: number;
      y: number;
      spine: number;
      top: number;
      bottom: number;
      muted: boolean;
    }
  >();
  for (let i = 0; i < edges.length; i += 5) {
    const id = edges[i];
    const branch = geometry.branches?.get(id);
    if (!branch || geometry.hidden_edges?.has(id)) continue;
    const first = edges[i + 3] * 2;
    const port = branch.atTarget ? first + (edges[i + 4] - 1) * 2 : first;
    const step = branch.atTarget ? -2 : 2;
    const [x, y] = [points[port], points[port + 1]];
    const spine = points[port + step];
    const fork = points[port + 2 * step + 1];
    const muted = muted_edges?.has(id) ?? false;
    const trunk = trunks.get(branch.trunk);
    if (trunk) {
      trunk.top = Math.min(trunk.top, fork);
      trunk.bottom = Math.max(trunk.bottom, fork);
      trunk.muted &&= muted;
    } else {
      trunks.set(branch.trunk, {
        x,
        y,
        spine,
        top: Math.min(y, fork),
        bottom: Math.max(y, fork),
        muted,
      });
    }
  }
  const clearance = 0.75 / zoom;
  for (const { x, y, spine, top, bottom, muted } of trunks.values()) {
    context.globalAlpha =
      muted || focusedEdge !== undefined ? mutedRouteOpacity : 1;
    context.strokeStyle = colors.edge;
    context.lineWidth = 2 * clearance;
    context.beginPath();
    context.moveTo(x, y);
    context.lineTo(spine, y);
    context.moveTo(spine, top);
    context.lineTo(spine, bottom);
    context.stroke();
    obstacles.push(
      {
        left: Math.min(x, spine) - clearance,
        right: Math.max(x, spine) + clearance,
        top: y - clearance,
        bottom: y + clearance,
      },
      {
        left: spine - clearance,
        right: spine + clearance,
        top: top - clearance,
        bottom: bottom + clearance,
      },
    );
  }
  const arrows = new Set<number>();
  const draw = (i: number) => {
    const id = edges[i];
    if (geometry.hidden_edges?.has(id)) return;
    const start = edges[i + 3] * 2;
    const end = start + edges[i + 4] * 2;
    const active = id === focusedEdge;
    const branch = geometry.branches?.get(id);
    const drawStart = !active && branch?.atTarget === false ? start + 4 : start;
    const drawEnd = !active && branch?.atTarget ? end - 4 : end;
    const muted =
      !active && (focusedEdge !== undefined || muted_edges?.has(id));
    context.globalAlpha = muted ? mutedRouteOpacity : 1;
    context.lineWidth = (active ? 3 : 1.25) / zoom;
    context.strokeStyle = active ? colors.active : colors.edge;
    context.beginPath();
    context.moveTo(points[drawStart], points[drawStart + 1]);
    const clearance = (active ? 3 : 1.25) / zoom / 2;
    for (let p = drawStart + 2; p < drawEnd; p += 2) {
      obstacles.push(segmentBounds(points, p, clearance));
      context.lineTo(points[p], points[p + 1]);
    }
    context.stroke();
    if (branch?.atTarget && !active) {
      if (arrows.has(branch.trunk)) return;
      arrows.add(branch.trunk);
    }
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
      const scale = (active ? 7 : 5) / (zoom * Math.hypot(dx, dy));
      obstacles.push({
        left: x - span,
        top: y - span,
        right: x + span,
        bottom: y + span,
      });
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
  };
  let activeOffset: number | undefined;
  for (let i = 0; i < edges.length; i += 5) {
    if (edges[i] === focusedEdge) activeOffset = i;
    else draw(i);
  }
  if (activeOffset !== undefined) draw(activeOffset);
  context.globalAlpha = 1;
  return obstacles;
}

function segmentBounds(points: Float64Array, end: number, inset = 0): Bounds {
  return {
    left: Math.min(points[end - 2], points[end]) - inset,
    right: Math.max(points[end - 2], points[end]) + inset,
    top: Math.min(points[end - 1], points[end + 1]) - inset,
    bottom: Math.max(points[end - 1], points[end + 1]) + inset,
  };
}

function paintEdgeLabels(
  context: PaintContext,
  geometry: MapGeometry,
  visible: Bounds,
  blockers: Bounds[],
  zoom: number,
  colors: MapColors,
  focusedEdge?: number,
) {
  const {
    edges,
    points,
    edge_labels: labels,
    edge_label_positions: positions,
  } = geometry;
  const height = 12 / zoom;
  const padding = 2 / zoom;
  const stripHeight = 64 / zoom;
  const strips: Bounds[][] = Array.from(
    {
      length: Math.max(
        1,
        Math.ceil((visible.bottom - visible.top) / stripHeight),
      ),
    },
    () => [],
  );
  const stripsFor = (box: Bounds) => {
    const first = Math.max(
      0,
      Math.floor((box.top - visible.top) / stripHeight),
    );
    const last = Math.min(
      strips.length - 1,
      Math.floor((box.bottom - visible.top) / stripHeight),
    );
    return strips.slice(first, last + 1);
  };
  const block = (box: Bounds) => {
    for (const strip of stripsFor(box)) strip.push(box);
  };
  for (const box of blockers) block(box);
  const offsets = [
    [0, -1],
    [0, 1],
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
    [0, -2],
    [0, 2],
  ];
  const counts = { drawn: 0, omitted: 0 };
  context.textAlign = "center";
  const draw = (index: number) => {
    const subject = labels[index];
    const id = edges[index * 5];
    if (!subject || geometry.hidden_edges?.has(id)) return;
    const width = context.measureText(subject).width + 2 * padding;
    const active = id === focusedEdge;
    const edgeOffset = index * 5;
    const first = edges[edgeOffset + 3] * 2;
    const end = first + edges[edgeOffset + 4] * 2;
    const branch = geometry.branches?.get(id);
    const from = branch?.atTarget === false ? first + 4 : first;
    const to = branch?.atTarget ? end - 4 : end;
    const anchors: [number, number][] = offsets.map(([dx, dy]) => [
      positions[index * 2] + dx * width,
      positions[index * 2 + 1] + dy * height,
    ]);
    const segments: { x: number; y: number; dx: number; dy: number }[] = [];
    for (let point = from + 2; point < to; point += 2) {
      if (!overlaps(segmentBounds(points, point, padding), visible)) continue;
      const x = points[point - 2];
      const y = points[point - 1];
      segments.push({ x, y, dx: points[point] - x, dy: points[point + 1] - y });
    }
    if (!segments.length) return;
    segments.sort((a, b) => Math.hypot(b.dx, b.dy) - Math.hypot(a.dx, a.dy));
    for (const { x, y, dx, dy } of segments.slice(0, 4)) {
      const acrossX = dx === 0 ? width / 2 + padding : 0;
      const acrossY = dy === 0 ? height / 2 + padding : 0;
      for (const along of [0.5, 0.25, 0.75]) {
        for (const side of [-1, 1]) {
          anchors.push([
            x + along * dx + side * acrossX,
            y + along * dy + side * acrossY,
          ]);
        }
      }
    }
    for (const [x, y] of anchors) {
      const box = {
        left: x - width / 2,
        top: y - height / 2,
        right: x + width / 2,
        bottom: y + height / 2,
      };
      if (
        box.left < visible.left ||
        box.right > visible.right ||
        box.top < visible.top ||
        box.bottom > visible.bottom ||
        stripsFor(box).some((strip) =>
          strip.some((other) => overlaps(box, other)),
        )
      )
        continue;
      block(box);
      context.globalAlpha = active || focusedEdge === undefined ? 1 : 0.33;
      context.strokeStyle = colors.background;
      context.lineWidth = 3 / zoom;
      context.strokeText(subject, x, y);
      context.fillStyle = active ? colors.active : colors.text;
      context.fillText(subject, x, y);
      counts.drawn++;
      return;
    }
    counts.omitted++;
  };
  const focusedOffset =
    focusedEdge === undefined
      ? -1
      : edges.findIndex((id, i) => i % 5 === 0 && id === focusedEdge);
  if (focusedOffset !== -1) draw(focusedOffset / 5);
  for (let index = 0; index < labels.length; index++) {
    if (index * 5 !== focusedOffset) draw(index);
  }
  context.globalAlpha = 1;
  context.textAlign = "start";
  return counts;
}
