import type { MapDirection } from "../data/navigation.js";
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
  role_opacity?: number;
  dashed_edges?: ReadonlySet<number>;
  linked_edge_labels?: boolean;
  shared_corridors?: boolean;
  edge_colors?: ReadonlyMap<number, string>;
};

export type Camera = { x: number; y: number; zoom: number };
export type MapItem = { kind: "card" | "edge"; id: number };
export type MapColors = {
  background: string;
  card: string;
  border: string;
  text: string;
  edge: string;
  mixed?: string;
  active: string;
  mono: string;
};

type Size = { width: number; height: number };
// Keep filtered comparison routes legible when they are muted.
const mutedRouteOpacity = 0.72;
export type Bounds = {
  left: number;
  top: number;
  right: number;
  bottom: number;
};
type PaintBlocker = Bounds & {
  segment?: number;
  dimmed?: boolean;
  route?: Bounds & { segment?: number; direction?: number };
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
  | "setLineDash"
>;

export function referenceInk<Kind extends string>(
  kinds: readonly { kind: Kind; counts: { shown: number } }[],
): Kind | "other" | "mixed" {
  const visible = kinds.filter(({ counts }) => counts.shown > 0);
  return visible.length > 1 ? "mixed" : (visible[0]?.kind ?? "other");
}

export function returningEdges(
  edges: Uint32Array,
  points: Float64Array,
  direction: MapDirection = "down",
): Set<number> {
  const axis = direction === "right" ? 0 : 1;
  const returning = new Set<number>();
  for (let i = 0; i < edges.length; i += 5) {
    const final = (edges[i + 3] + edges[i + 4] - 1) * 2;
    if (points[final + axis] < points[final + axis - 2])
      returning.add(edges[i]);
  }
  return returning;
}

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
const cardInset = (zoom: number, detailed: boolean) =>
  (detailed ? 6 : 2) / zoom;

export function measureCardWidths(
  context: Pick<PaintContext, "font" | "measureText">,
  names: string[],
  zoom: number,
  mono: string,
  details: readonly (readonly string[])[] = [],
) {
  context.font = cardFont(zoom) + "px " + mono;
  const widths = names.map((name) => context.measureText(name).width);
  context.font = 9 / zoom + "px " + mono;
  for (const [i, variants] of details.entries()) {
    for (const caption of variants)
      widths[i] = Math.max(widths[i], context.measureText(caption).width);
  }
  return widths.map((width) =>
    Math.ceil(width + 2 * cardInset(zoom, details.length > 0)),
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
  emphasis?: {
    card?: number;
    directions: ReadonlySet<number>;
    routeOpacity: number;
    cardOpacity: number;
  },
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
  const backingX = backing.width / size.width;
  const backingY = backing.height / size.height;
  context.font = labelFont + "px " + colors.mono;
  context.textBaseline = "alphabetic";
  context.textAlign = "start";
  context.lineJoin = "round";
  const focus = hovered?.kind === "edge" ? hovered : selected;
  const focusedEdge =
    focus?.kind === "edge" && !geometry.hidden_edges?.has(focus.id)
      ? focus.id
      : undefined;
  const requestedDirections =
    emphasis?.directions ??
    (focusedEdge === undefined ? undefined : new Set([focusedEdge]));
  const visibleDirections =
    requestedDirections && geometry.hidden_edges
      ? new Set(
          [...requestedDirections].filter(
            (id) => !geometry.hidden_edges?.has(id),
          ),
        )
      : requestedDirections;
  const activeDirections =
    visibleDirections?.size || emphasis?.card !== undefined
      ? visibleDirections
      : undefined;
  const backgroundOpacity = emphasis?.routeOpacity ?? mutedRouteOpacity;
  const endpoints = new Set<number>();
  if (emphasis?.card !== undefined) endpoints.add(emphasis.card);
  if (activeDirections) {
    for (let index = 0; index < geometry.edges.length; index += 5) {
      if (!activeDirections.has(geometry.edges[index])) continue;
      endpoints.add(geometry.edges[index + 1]);
      endpoints.add(geometry.edges[index + 2]);
    }
  }
  const visible = visibleWorld(camera, size);
  const routes = geometry.shared_corridors
    ? paintCorridors(
        context,
        geometry,
        zoom,
        colors,
        activeDirections,
        backgroundOpacity,
        emphasis !== undefined,
      )
    : paintEdges(context, geometry, zoom, colors, focusedEdge);
  const blockers = routes.filter((box) => overlaps(box, visible));
  const { cards, nodes, node_labels: labels, node_details: details } = geometry;
  const nameFont = labelFont + "px " + colors.mono;
  const detailFont = 9 / zoom + "px " + colors.mono;
  const inset = cardInset(zoom, details !== undefined);
  const measured = details?.map((detail, index) => {
    const width = cards[index * 4 + 2] - 2 * inset;
    context.font = nameFont;
    const name = shorten(context, labels[index], width);
    const nameMetrics = context.measureText(name);
    context.font = detailFont;
    const detailMetrics = context.measureText(detail);
    return {
      name,
      nameMetrics,
      detail,
      detailMetrics,
      detailFits: detailMetrics.width <= width,
    };
  });
  let nameAscent = 0;
  let nameDescent = 0;
  let detailAscent = 0;
  let detailDescent = 0;
  for (const caption of measured ?? []) {
    nameAscent = Math.max(
      nameAscent,
      caption.nameMetrics.actualBoundingBoxAscent,
    );
    nameDescent = Math.max(
      nameDescent,
      caption.nameMetrics.actualBoundingBoxDescent,
    );
    if (caption.detailFits) {
      detailAscent = Math.max(
        detailAscent,
        caption.detailMetrics.actualBoundingBoxAscent,
      );
      detailDescent = Math.max(
        detailDescent,
        caption.detailMetrics.actualBoundingBoxDescent,
      );
    }
  }
  const nameSpan = nameAscent + nameDescent;
  const detailSpan = detailAscent + detailDescent;
  const snapX = (position: number) =>
    (Math.round((position * zoom + x) * backingX) / backingX - x) / zoom;
  const snapY = (position: number) =>
    (Math.round((position * zoom + y) * backingY) / backingY - y) / zoom;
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

    const index = i / 4;
    const id = nodes[index * 3];
    const active =
      endpoints.has(id) ||
      (!emphasis && selected?.kind === "card" && selected.id === id);
    context.beginPath();
    context.roundRect(cardX, cardY, width, height, 5);
    context.globalAlpha =
      emphasis && activeDirections && !active ? emphasis.cardOpacity : 1;
    context.fillStyle = colors.card;
    context.fill();
    context.strokeStyle = active ? colors.active : colors.border;
    context.lineWidth = (active ? 2.5 : 1) / zoom;
    const outline = context.lineWidth / 2;
    blockers.push(
      lineBounds([box.left, box.top], [box.right, box.bottom], outline),
    );
    context.stroke();
    context.globalAlpha = 1;
    context.fillStyle = colors.text;
    const caption = measured?.[index];
    if (caption) {
      const gap = Math.min(3 / zoom, height - 3 / zoom - nameSpan - detailSpan);
      const twoLines = gap >= 1.5 / zoom && detailSpan > 0;
      const span = twoLines ? nameSpan + gap + detailSpan : nameSpan;
      const nameY = snapY(cardY + (height - span) / 2 + nameAscent);
      context.font = nameFont;
      context.fillText(
        caption.name,
        snapX(cardX + (width - caption.nameMetrics.width) / 2),
        nameY,
      );
      if (twoLines && caption.detailFits) {
        context.font = detailFont;
        context.fillText(
          caption.detail,
          snapX(cardX + (width - caption.detailMetrics.width) / 2),
          nameY + nameDescent + gap + detailAscent,
        );
      } else if (caption.detail) fileCountsOmitted++;
    } else {
      context.font = nameFont;
      const name = shorten(context, labels[index], width - 2 * inset);
      const metrics = context.measureText(name);
      context.fillText(
        name,
        snapX(cardX + inset),
        snapY(
          cardY +
            (height +
              metrics.actualBoundingBoxAscent -
              metrics.actualBoundingBoxDescent) /
              2,
        ),
      );
    }
  }
  context.font = labelFont + "px " + colors.mono;
  context.textBaseline = "middle";
  const labelsPainted = paintEdgeLabels(
    context,
    geometry,
    visible,
    blockers,
    zoom,
    colors,
    activeDirections,
    backgroundOpacity,
    emphasis !== undefined,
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
  const { edges, points, muted_edges, dashed_edges } = geometry;
  const obstacles: PaintBlocker[] = [];
  const dash = [4 / zoom, 3 / zoom];
  const trunks = new Map<
    number,
    {
      port: [number, number];
      spine: [number, number];
      along: 0 | 1;
      low: number;
      high: number;
      muted: boolean;
      dashed: boolean;
      color: string;
    }
  >();
  for (let i = 0; i < edges.length; i += 5) {
    const id = edges[i];
    const branch = geometry.branches?.get(id);
    if (!branch || geometry.hidden_edges?.has(id)) continue;
    const first = edges[i + 3] * 2;
    const at = branch.atTarget ? first + (edges[i + 4] - 1) * 2 : first;
    const step = branch.atTarget ? -2 : 2;
    const port: [number, number] = [points[at], points[at + 1]];
    const spine: [number, number] = [points[at + step], points[at + step + 1]];
    const along = port[0] === spine[0] ? 0 : 1;
    const fork = points[at + 2 * step + along];
    const muted = muted_edges?.has(id) ?? false;
    const dashed = dashed_edges?.has(id) ?? false;
    const color = geometry.edge_colors?.get(id) ?? colors.edge;
    const trunk = trunks.get(branch.trunk);
    if (trunk) {
      trunk.low = Math.min(trunk.low, fork);
      trunk.high = Math.max(trunk.high, fork);
      trunk.muted &&= muted;
      trunk.dashed &&= dashed;
      if (trunk.color !== color) trunk.color = colors.edge;
    } else {
      trunks.set(branch.trunk, {
        port,
        spine,
        along,
        low: Math.min(spine[along], fork),
        high: Math.max(spine[along], fork),
        muted,
        dashed,
        color,
      });
    }
  }
  const clearance = (geometry.linked_edge_labels ? 1.2 : 0.75) / zoom;
  for (const {
    port,
    spine,
    along,
    low,
    high,
    muted,
    dashed,
    color,
  } of trunks.values()) {
    const start: [number, number] = [...spine];
    const end: [number, number] = [...spine];
    start[along] = low;
    end[along] = high;
    context.globalAlpha =
      muted || focusedEdge !== undefined ? mutedRouteOpacity : 1;
    context.strokeStyle = color;
    context.lineWidth = 2 * clearance;
    context.setLineDash(dashed ? dash : []);
    context.beginPath();
    context.moveTo(...port);
    context.lineTo(...spine);
    context.moveTo(...start);
    context.lineTo(...end);
    context.stroke();
    obstacles.push(
      lineBounds(port, spine, clearance),
      lineBounds(start, end, clearance),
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
    context.strokeStyle = active
      ? colors.active
      : (geometry.edge_colors?.get(id) ?? colors.edge);
    context.setLineDash(dashed_edges?.has(id) ? dash : []);
    context.beginPath();
    context.moveTo(points[drawStart], points[drawStart + 1]);
    const clearance = (active ? 3 : 1.25) / zoom / 2;
    for (let p = drawStart + 2; p < drawEnd; p += 2) {
      obstacles.push({ ...segmentBounds(points, p, clearance), segment: p });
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
    if (previous >= start)
      paintArrow(
        context,
        obstacles,
        x,
        y,
        x - points[previous],
        y - points[previous + 1],
        zoom,
        active,
      );
  };
  let activeOffset: number | undefined;
  for (let i = 0; i < edges.length; i += 5) {
    if (edges[i] === focusedEdge) activeOffset = i;
    else draw(i);
  }
  if (activeOffset !== undefined) draw(activeOffset);
  context.globalAlpha = 1;
  context.setLineDash([]);
  return obstacles;
}

function paintArrow(
  context: PaintContext,
  obstacles: PaintBlocker[],
  x: number,
  y: number,
  dx: number,
  dy: number,
  zoom: number,
  active: boolean,
  dimmed = false,
) {
  const scale = (active ? 7 : 5) / (zoom * Math.hypot(dx, dy));
  const begin: [number, number] = [
    x - dx * scale - (dy * scale) / 2,
    y - dy * scale + (dx * scale) / 2,
  ];
  const end: [number, number] = [
    x - dx * scale + (dy * scale) / 2,
    y - dy * scale - (dx * scale) / 2,
  ];
  obstacles.push(
    { ...lineBounds(begin, [x, y], context.lineWidth / 2), dimmed },
    { ...lineBounds([x, y], end, context.lineWidth / 2), dimmed },
  );
  context.setLineDash([]);
  context.beginPath();
  context.moveTo(...begin);
  context.lineTo(x, y);
  context.lineTo(...end);
  context.stroke();
}

function paintCorridors(
  context: PaintContext,
  geometry: MapGeometry,
  zoom: number,
  colors: MapColors,
  focused: ReadonlySet<number> | undefined,
  backgroundOpacity: number,
  focusCounts: boolean,
) {
  const { edges, points, hidden_edges, muted_edges, dashed_edges } = geometry;
  const obstacles: PaintBlocker[] = [];
  type Part = {
    id: number;
    point: number;
    terminal: boolean;
    color: string;
    muted: boolean;
  };
  type Event = { at: number; part: Part; start: boolean };
  const axes = [new Map<number, Event[]>(), new Map<number, Event[]>()];
  const arrows = new Map<
    string,
    { x: number; y: number; dx: number; dy: number; parts: Part[] }
  >();
  for (let i = 0; i < edges.length; i += 5) {
    const id = edges[i];
    if (hidden_edges?.has(id)) continue;
    const first = edges[i + 3] * 2;
    const last = first + (edges[i + 4] - 1) * 2;
    const color = geometry.edge_colors?.get(id) ?? colors.edge;
    const muted = muted_edges?.has(id) ?? false;
    for (let point = first + 2; point <= last; point += 2) {
      const vertical = points[point - 2] === points[point];
      const along = vertical ? 1 : 0;
      const fixed = points[point + 1 - along];
      const from = points[point + along - 2];
      const to = points[point + along];
      if (from === to) continue;
      const part = { id, point, terminal: point === last, color, muted };
      const axis = axes[along];
      const events = axis.get(fixed) ?? [];
      events.push({ at: Math.min(from, to), part, start: true });
      events.push({ at: Math.max(from, to), part, start: false });
      axis.set(fixed, events);
      if (part.terminal) {
        const x = points[point];
        const y = points[point + 1];
        const step = Math.sign(to - from);
        const dx = vertical ? 0 : step;
        const dy = vertical ? step : 0;
        const port = [x, y, dx, dy].join(",");
        const arrow = arrows.get(port);
        if (arrow) arrow.parts.push(part);
        else arrows.set(port, { x, y, dx, dy, parts: [part] });
      }
    }
  }

  function style(parts: Part[]) {
    const active = parts.find((part) => focused?.has(part.id));
    const color = parts[0].color;
    context.strokeStyle = active
      ? colors.active
      : parts.every((part) => part.color === color)
        ? color
        : (colors.mixed ?? colors.edge);
    const roleOpacity = parts.every((part) => part.muted)
      ? (geometry.role_opacity ?? backgroundOpacity)
      : 1;
    context.globalAlpha = active
      ? 1
      : Math.min(roleOpacity, focused ? backgroundOpacity : 1);
    context.lineWidth = (active ? 3 : parts.length > 1 ? 2.4 : 1.25) / zoom;
    return active;
  }

  // Each interval between two endpoints is painted once, even when its
  // membership changes partway down a bus or a vertical stem.
  for (const [along, axis] of axes.entries()) {
    for (const [fixed, events] of axis) {
      events.sort((a, b) => a.at - b.at);
      const members = new Set<Part>();
      let previous = events[0].at;
      for (const { at, part, start } of events) {
        if (at > previous && members.size) {
          const parts = [...members];
          const active = style(parts);
          const from: [number, number] = along
            ? [fixed, previous]
            : [previous, fixed];
          const to: [number, number] = along ? [fixed, at] : [at, fixed];
          const dashed = parts.every(
            (p) => p.terminal && dashed_edges?.has(p.id),
          );
          context.setLineDash(dashed ? [4 / zoom, 3 / zoom] : []);
          context.beginPath();
          context.moveTo(...from);
          context.lineTo(...to);
          context.stroke();
          const labelParts =
            focusCounts &&
            focused &&
            (active || geometry.role_opacity === undefined)
              ? parts.filter((part) => focused.has(part.id))
              : parts;
          obstacles.push({
            dimmed: focusCounts && focused !== undefined && !active,
            ...lineBounds(from, to, context.lineWidth / 2),
            segment: (active ?? parts[0]).point,
            route: {
              ...lineBounds(from, to, 0),
              segment:
                labelParts.length === 1 ? labelParts[0].point : undefined,
              direction: labelParts.length === 1 ? labelParts[0].id : undefined,
            },
          });
        }
        if (start) members.add(part);
        else members.delete(part);
        previous = at;
      }
    }
  }
  for (const { x, y, dx, dy, parts } of arrows.values()) {
    const active = style(parts);
    paintArrow(
      context,
      obstacles,
      x,
      y,
      dx,
      dy,
      zoom,
      !!active,
      focusCounts && focused !== undefined && !active,
    );
  }
  context.globalAlpha = 1;
  context.setLineDash([]);
  return obstacles;
}

function segmentBounds(points: Float64Array, end: number, inset = 0): Bounds {
  return lineBounds(
    [points[end - 2], points[end - 1]],
    [points[end], points[end + 1]],
    inset,
  );
}

function lineBounds(
  [x, y]: [number, number],
  [u, v]: [number, number],
  inset: number,
): Bounds {
  return {
    left: Math.min(x, u) - inset,
    right: Math.max(x, u) + inset,
    top: Math.min(y, v) - inset,
    bottom: Math.max(y, v) + inset,
  };
}

function distanceToBounds(x: number, y: number, box: Bounds): number {
  return Math.hypot(
    Math.max(box.left - x, 0, x - box.right),
    Math.max(box.top - y, 0, y - box.bottom),
  );
}

function paintEdgeLabels(
  context: PaintContext,
  geometry: MapGeometry,
  visible: Bounds,
  blockers: PaintBlocker[],
  zoom: number,
  colors: MapColors,
  focused: ReadonlySet<number> | undefined,
  backgroundOpacity: number,
  focusCounts: boolean,
) {
  const {
    edges,
    points,
    edge_labels: labels,
    edge_label_positions: positions,
  } = geometry;
  const padding =
    (geometry.linked_edge_labels && geometry.shared_corridors ? 3 : 2) / zoom;
  const stripHeight = 64 / zoom;
  const strips: PaintBlocker[][] = Array.from(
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
  const block = (box: PaintBlocker) => {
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
    const metrics = context.measureText(subject);
    const halfWidth =
      Math.max(
        metrics.width / 2,
        metrics.actualBoundingBoxLeft,
        metrics.actualBoundingBoxRight,
      ) + padding;
    const halfHeight = Math.max(
      6 / zoom,
      metrics.actualBoundingBoxAscent + padding,
      metrics.actualBoundingBoxDescent + padding,
    );
    const width = halfWidth * 2;
    const height = halfHeight * 2;
    const active = focused?.has(id);
    const roleOpacity = geometry.muted_edges?.has(id)
      ? (geometry.role_opacity ?? 1)
      : 1;
    const opacity = active
      ? 1
      : Math.min(roleOpacity, focused ? backgroundOpacity : 1);
    const ignoreDimmed = focusCounts && active;
    const blocksLabel = (blocker: PaintBlocker) =>
      !(ignoreDimmed && blocker.dimmed);
    const edgeOffset = index * 5;
    const first = edges[edgeOffset + 3] * 2;
    const end = first + edges[edgeOffset + 4] * 2;
    const branch = geometry.branches?.get(id);
    const from = branch?.atTarget === false ? first + 4 : first;
    const to = branch?.atTarget ? end - 4 : end;
    const anchors: {
      x: number;
      y: number;
      link?: { x: number; y: number; segment: number };
    }[] = geometry.linked_edge_labels
      ? []
      : offsets.map(([dx, dy]) => ({
          x: positions[index * 2] + dx * width,
          y: positions[index * 2 + 1] + dy * height,
        }));
    const segments: {
      x: number;
      y: number;
      dx: number;
      dy: number;
      point: number;
    }[] = [];
    for (let point = from + 2; point < to; point += 2) {
      if (!overlaps(segmentBounds(points, point, padding), visible)) continue;
      const x = points[point - 2];
      const y = points[point - 1];
      segments.push({
        x,
        y,
        dx: points[point] - x,
        dy: points[point + 1] - y,
        point,
      });
    }
    if (!segments.length) return;
    segments.sort(
      (a, b) =>
        (geometry.shared_corridors
          ? Number(b.point === to - 2) - Number(a.point === to - 2)
          : 0) || Math.hypot(b.dx, b.dy) - Math.hypot(a.dx, a.dy),
    );
    const labelSegments = segments.slice(0, ignoreDimmed ? 12 : 4);
    const fractions = ignoreDimmed
      ? [0.5, 0.25, 0.75, 0.125, 0.875]
      : [0.5, 0.25, 0.75];
    for (const { x, y, dx, dy, point } of labelSegments) {
      const acrossX =
        dx === 0
          ? width / 2 + (geometry.shared_corridors ? 5 / zoom : padding)
          : 0;
      const acrossY = dy === 0 ? halfHeight + padding : 0;
      // A side leader attaches below the digits so it cannot read as a minus sign.
      const lift =
        geometry.shared_corridors && geometry.linked_edge_labels && dx === 0
          ? halfHeight
          : 0;
      for (const along of fractions) {
        for (const side of [-1, 1]) {
          const from = { x: x + along * dx, y: y + along * dy, segment: point };
          anchors.push({
            x: from.x + side * acrossX,
            y: from.y + side * acrossY - lift,
            link: geometry.linked_edge_labels ? from : undefined,
          });
        }
      }
    }
    for (const { x, y, link } of anchors) {
      const box = {
        left: x - halfWidth,
        top: y - halfHeight,
        right: x + halfWidth,
        bottom: y + halfHeight,
      };
      if (
        box.left < visible.left ||
        box.right > visible.right ||
        box.top < visible.top ||
        box.bottom > visible.bottom ||
        stripsFor(box).some((strip) =>
          strip.some((other) => blocksLabel(other) && overlaps(box, other)),
        )
      )
        continue;
      if (geometry.shared_corridors) {
        const midY =
          y +
          (metrics.actualBoundingBoxDescent - metrics.actualBoundingBoxAscent) /
            2;
        const gap = 4 / zoom;
        let distanceToEdge = link
          ? Math.hypot(x - link.x, midY - link.y)
          : Infinity;
        if (!link) {
          for (const { point } of segments)
            distanceToEdge = Math.min(
              distanceToEdge,
              distanceToBounds(x, midY, segmentBounds(points, point)),
            );
        }
        const reach = distanceToEdge + gap;
        const nearby = new Set(
          stripsFor({
            left: x - reach,
            right: x + reach,
            top: midY - reach,
            bottom: midY + reach,
          }).flat(),
        );
        let nearest = Infinity;
        let secondNearest = Infinity;
        let owner: number | undefined;
        for (const blocker of nearby) {
          const { route } = blocker;
          if (!route || !blocksLabel(blocker)) continue;
          const distance = distanceToBounds(x, midY, route);
          if (distance < nearest) {
            secondNearest = nearest;
            nearest = distance;
            owner = route.segment;
          } else {
            secondNearest = Math.min(secondNearest, distance);
          }
        }
        const ownsLabel =
          owner !== undefined &&
          (link ? owner === link.segment : owner > from && owner < to);
        if (ignoreDimmed && link) {
          // The leader ties this count to a unique focused stroke even when
          // the digits are nearer another part of a route.
          const atLeader = [...nearby].filter(
            ({ route, dimmed }) =>
              route &&
              !dimmed &&
              distanceToBounds(link.x, link.y, route) < 1e-6,
          );
          if (
            !atLeader.length ||
            atLeader.some(({ route }) => route?.direction !== id)
          )
            continue;
        } else if (!ownsLabel || secondNearest - nearest < gap) continue;
      }
      if (link) {
        const end: [number, number] = [
          Math.max(box.left, Math.min(link.x, box.right)),
          Math.max(box.top, Math.min(link.y, box.bottom)),
        ];
        const lead = lineBounds([link.x, link.y], end, 0.5 / zoom);
        if (
          stripsFor(lead).some((strip) =>
            strip.some(
              (other) =>
                blocksLabel(other) &&
                other.segment !== link.segment &&
                overlaps(lead, other),
            ),
          )
        )
          continue;
        block(lead);
        context.globalAlpha = opacity;
        context.fillStyle = active
          ? colors.active
          : (geometry.edge_colors?.get(id) ?? colors.edge);
        context.fillRect(
          lead.left,
          lead.top,
          lead.right - lead.left,
          lead.bottom - lead.top,
        );
      }
      if (ignoreDimmed) {
        context.globalAlpha = 1;
        context.fillStyle = colors.background;
        context.fillRect(box.left, box.top, width, height);
      }
      block(box);
      context.globalAlpha = opacity;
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
  if (focused) {
    for (let index = 0; index < labels.length; index++) {
      if (focused.has(edges[index * 5])) draw(index);
    }
  }
  for (let index = 0; index < labels.length; index++) {
    if (!focused?.has(edges[index * 5])) draw(index);
  }
  context.globalAlpha = 1;
  context.textAlign = "start";
  return counts;
}
