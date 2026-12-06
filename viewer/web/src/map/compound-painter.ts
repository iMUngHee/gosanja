import type { PackedCompoundScene } from "../../bindings/gosanja_map.js";

export type Camera = { x: number; y: number; zoom: number };
export type MapItem = { kind: "card" | "edge"; id: number };
export type MapColors = {
  background: string;
  grid?: string;
  card: string;
  border: string;
  text: string;
  edge: string;
  mixed?: string;
  active: string;
  mono: string;
};

type Size = { width: number; height: number };
export function backingSize({ width, height }: Size, dpr: number): Size {
  return { width: Math.round(width * dpr), height: Math.round(height * dpr) };
}

const cardFont = (zoom: number) => Math.max(11 / zoom, 12);
const cardInset = (zoom: number, detailed: boolean) =>
  (detailed ? 6 : 2) / zoom;

export function measureCardWidths(
  context: Pick<CanvasRenderingContext2D, "font" | "measureText">,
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

type PaintBox = [number, number, number, number];
type CardPainter = (
  context: CanvasRenderingContext2D,
  box: PaintBox,
  item: { id: number; active: boolean; container: boolean },
) => void;

export type CompoundFrame = Pick<
  PackedCompoundScene,
  | "bounds"
  | "items"
  | "boxes"
  | "text"
  | "directions"
  | "strokes"
  | "curves"
  | "arrivals"
  | "triangles"
  | "members"
  | "labels"
  | "label_boxes"
>;

export function readCompoundFrame(packed: PackedCompoundScene): CompoundFrame {
  const {
    bounds,
    items,
    boxes,
    text,
    directions,
    strokes,
    curves,
    arrivals,
    triangles,
    members,
    labels,
    label_boxes,
  } = packed;
  return {
    bounds,
    items,
    boxes,
    text,
    directions,
    strokes,
    curves,
    arrivals,
    triangles,
    members,
    labels,
    label_boxes,
  };
}

const labelFontSize = (zoom: number) => Math.max(11 / zoom, 12);

export type PaintedRoutes = {
  directions: ReadonlySet<number>;
  single: boolean;
  shared: boolean;
  feedback: boolean;
};

export function readPaintedRoutes({
  strokes,
  members,
}: Pick<CompoundFrame, "strokes" | "members">): PaintedRoutes {
  const directions = new Set<number>();
  let single = false;
  let shared = false;
  let feedback = false;
  for (let i = 0; i < strokes.length; i += 4) {
    const first = strokes[i];
    const count = strokes[i + 1];
    for (let j = first; j < first + count; j++) directions.add(members[j]);
    single ||= count === 1;
    shared ||= count > 1;
    feedback ||= count > 0 && Boolean(strokes[i + 2] & 2);
  }
  return { directions, single, shared, feedback };
}

export function measureDirectionLabel(
  context: CanvasRenderingContext2D,
  label: string,
  minimumZoom: number,
  mono: string,
): [number, number] {
  const size = labelFontSize(minimumZoom);
  context.font = `${size}px ${mono}`;
  return [
    Math.ceil(context.measureText(label).width + 12),
    Math.ceil(size + 6),
  ];
}

export function paintCompound(
  context: CanvasRenderingContext2D,
  size: { width: number; height: number },
  backing: { width: number; height: number },
  frame: CompoundFrame,
  camera: Camera,
  colors: MapColors,
  {
    hidden,
    muted,
    selected,
    hovered,
    labelText,
    paintCard,
    directionInk,
    inlineLabels,
    paintBackground,
    paintForeground,
    onLabel,
    emphasis,
  }: {
    hidden: ReadonlySet<number>;
    muted: ReadonlySet<number>;
    selected?: MapItem;
    hovered?: number;
    labelText: readonly string[];
    paintCard?: CardPainter;
    directionInk?: ReadonlyMap<number, { color: string; priority: number }>;
    inlineLabels?: boolean;
    paintBackground?: (context: CanvasRenderingContext2D) => void;
    paintForeground?: (context: CanvasRenderingContext2D) => void;
    onLabel?: (id: number, box: PaintBox) => void;
    emphasis?: ReadonlySet<number>;
  },
): number {
  const { x, y, zoom } = camera;
  const leftEdge = (-x - 12) / zoom;
  const topEdge = (-y - 12) / zoom;
  const rightEdge = (size.width - x + 12) / zoom;
  const bottomEdge = (size.height - y + 12) / zoom;
  const visible = (left: number, top: number, right: number, bottom: number) =>
    right >= leftEdge &&
    bottom >= topEdge &&
    left <= rightEdge &&
    top <= bottomEdge;
  const visiblePath = (
    points: Float64Array,
    offset: number,
    middle: number,
  ) => {
    const x = points[offset],
      y = points[offset + 1];
    const endX = points[offset + 4],
      endY = points[offset + 5];
    const controlX = points[offset + middle],
      controlY = points[offset + middle + 1];
    return visible(
      Math.min(x, controlX, endX),
      Math.min(y, controlY, endY),
      Math.max(x, controlX, endX),
      Math.max(y, controlY, endY),
    );
  };
  const backingX = backing.width / size.width;
  const backingY = backing.height / size.height;
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.fillStyle = colors.background;
  context.fillRect(0, 0, backing.width, backing.height);
  if (colors.grid) {
    const pitch = 20 * Math.max(0.75, Math.min(zoom, 1.5));
    context.setTransform(backingX, 0, 0, backingY, 0, 0);
    context.fillStyle = colors.grid;
    context.beginPath();
    for (let column = x % pitch; column < size.width; column += pitch)
      for (let row = y % pitch; row < size.height; row += pitch)
        context.rect(column, row, 1, 1);
    context.fill();
  }
  context.setTransform(
    backingX * zoom,
    0,
    0,
    backingY * zoom,
    backingX * x,
    backingY * y,
  );
  context.lineCap = "round";
  context.lineJoin = "round";
  paintBackground?.(context);

  const focus = new Set<number>();
  const activeCards = new Set<number>();
  if (selected?.kind === "card") activeCards.add(selected.id);
  for (let i = 0; i < frame.directions.length; i += 9) {
    const id = frame.directions[i];
    if (hidden.has(id)) continue;
    const from = frame.directions[i + 1];
    const to = frame.directions[i + 2];
    if (
      emphasis
        ? emphasis.has(id)
        : id === hovered ||
          (selected?.kind === "edge" && selected.id === id) ||
          (selected?.kind === "card" &&
            (selected.id === from || selected.id === to))
    ) {
      focus.add(id);
      activeCards.add(from);
      activeCards.add(to);
    }
  }

  function edgeInk(first: number, count: number): string | undefined {
    let visible = false;
    let emphasized = false;
    let changed = false;
    let ink: { color: string; priority: number } | undefined;
    for (let i = first; i < first + count; i++) {
      const id = frame.members[i];
      if (hidden.has(id)) continue;
      visible = true;
      emphasized ||= focus.has(id);
      changed ||= !muted.has(id);
      const styled = directionInk?.get(id);
      if (styled && (!ink || styled.priority > ink.priority)) ink = styled;
    }
    context.globalAlpha = emphasized
      ? 1
      : changed
        ? focus.size
          ? 0.48
          : 0.9
        : 0.62;
    context.lineWidth =
      (emphasized ? 2.1 : directionInk ? (count > 1 ? 1.75 : 1.1) : 1.45) /
      zoom;
    return visible
      ? (ink?.color ?? (emphasized ? colors.active : colors.edge))
      : undefined;
  }

  if (paintCard) {
    for (let index = 0; index < frame.items.length / 8; index++) {
      if (!(frame.items[index * 8 + 2] & 1)) continue;
      const at = index * 4;
      const id = frame.items[index * 8];
      const [left, top, width, height] = frame.boxes.subarray(at, at + 4);
      if (!visible(left, top, left + width, top + height)) continue;
      paintCard(context, [left, top, width, height], {
        id,
        active: activeCards.has(id),
        container: true,
      });
    }
  }
  for (let i = 0; i < frame.strokes.length; i += 4) {
    const offset = (i / 4) * 6;
    const flags = frame.strokes[i + 2];
    if (!visiblePath(frame.curves, offset, flags & 1 ? 2 : 4)) continue;
    const ink = edgeInk(frame.strokes[i], frame.strokes[i + 1]);
    if (!ink) continue;
    context.strokeStyle = ink;
    context.setLineDash(flags & 2 ? [4 / zoom, 3 / zoom] : []);
    context.beginPath();
    context.moveTo(frame.curves[offset], frame.curves[offset + 1]);
    if (flags & 1) {
      context.quadraticCurveTo(
        frame.curves[offset + 2],
        frame.curves[offset + 3],
        frame.curves[offset + 4],
        frame.curves[offset + 5],
      );
    } else {
      context.lineTo(frame.curves[offset + 4], frame.curves[offset + 5]);
    }
    context.stroke();
  }
  context.setLineDash([]);
  for (let i = 0; i < frame.arrivals.length; i += 5) {
    const offset = (i / 5) * 6;
    if (!visiblePath(frame.triangles, offset, 2)) continue;
    const ink = edgeInk(frame.arrivals[i], frame.arrivals[i + 1]);
    if (!ink) continue;
    context.fillStyle = ink;
    context.beginPath();
    context.moveTo(frame.triangles[offset], frame.triangles[offset + 1]);
    context.lineTo(frame.triangles[offset + 2], frame.triangles[offset + 3]);
    context.lineTo(frame.triangles[offset + 4], frame.triangles[offset + 5]);
    context.closePath();
    context.fill();
  }

  context.globalAlpha = 1;
  context.font = `${labelFontSize(zoom)}px ${colors.mono}`;
  context.textBaseline = "middle";
  context.textAlign = "left";
  for (let index = 0; index < frame.items.length / 8; index++) {
    if (frame.items[index * 8 + 2] & 1) continue;
    const id = frame.items[index * 8];
    const [left, top, width, height] = frame.boxes.subarray(
      index * 4,
      index * 4 + 4,
    );
    if (!visible(left, top, left + width, top + height)) continue;
    const active = activeCards.has(id);
    if (paintCard) {
      paintCard(context, [left, top, width, height], {
        id,
        active,
        container: false,
      });
      continue;
    }
    context.lineWidth = (active ? 1.7 : 1) / zoom;
    context.fillStyle = colors.card;
    context.strokeStyle = active ? colors.active : colors.border;
    context.beginPath();
    context.roundRect(left, top, width, height, 5);
    context.fill();
    context.stroke();
    context.fillStyle = colors.text;
    context.fillText(
      frame.text[index * 3],
      left + 7,
      top + height / 2,
      width - 14,
    );
  }

  let shown = 0;
  context.textAlign = "center";
  context.lineWidth = 1 / zoom;
  for (const [index, id] of frame.labels.entries()) {
    if (hidden.has(id) || !labelText[id]) continue;
    const [gapLeft, gapTop, gapWidth, gapHeight, attachX, attachY] =
      frame.label_boxes.subarray(index * 6, index * 6 + 6);
    const centerX = gapLeft + gapWidth / 2;
    const centerY = gapTop + gapHeight / 2;
    const width = Math.min(
      gapWidth,
      Math.ceil(context.measureText(labelText[id]).width + 12),
    );
    const height = Math.min(gapHeight, Math.ceil(labelFontSize(zoom) + 6));
    const left = centerX - width / 2;
    const top = centerY - height / 2;
    if (
      !visible(
        inlineLabels ? left : Math.min(left, attachX),
        inlineLabels ? top : Math.min(top, attachY),
        inlineLabels ? left + width : Math.max(left + width, attachX),
        inlineLabels ? top + height : Math.max(top + height, attachY),
      )
    ) {
      shown++;
      continue;
    }
    context.strokeStyle = focus.has(id) ? colors.active : colors.border;
    if (!inlineLabels) {
      context.beginPath();
      context.moveTo(attachX, attachY);
      context.lineTo(centerX, centerY);
      context.stroke();
    }
    context.fillStyle = colors.background;
    context.beginPath();
    context.roundRect(left, top, width, height, 4);
    context.fill();
    context.stroke();
    context.fillStyle = colors.text;
    context.fillText(labelText[id], centerX, centerY, width - 8);
    onLabel?.(id, [
      x + left * zoom,
      y + top * zoom,
      width * zoom,
      height * zoom,
    ]);
    shown++;
  }
  paintForeground?.(context);
  return (
    labelText.reduce(
      (count, label, id) => count + Number(Boolean(label) && !hidden.has(id)),
      0,
    ) - shown
  );
}
