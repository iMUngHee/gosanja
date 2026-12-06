import type { PackedCompoundScene } from "../../bindings/gosanja_map.js";
import type { Camera, MapColors, MapItem } from "./map-painter.ts";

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
  }: {
    hidden: ReadonlySet<number>;
    muted: ReadonlySet<number>;
    selected?: MapItem;
    hovered?: number;
    labelText: readonly string[];
  },
): number {
  const { x, y, zoom } = camera;
  const backingX = backing.width / size.width;
  const backingY = backing.height / size.height;
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.fillStyle = colors.background;
  context.fillRect(0, 0, backing.width, backing.height);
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

  const focus = new Set<number>();
  const activeCards = new Set<number>();
  if (selected?.kind === "card") activeCards.add(selected.id);
  for (let i = 0; i < frame.directions.length; i += 9) {
    const id = frame.directions[i];
    if (hidden.has(id)) continue;
    const from = frame.directions[i + 1];
    const to = frame.directions[i + 2];
    if (
      id === hovered ||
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
    for (let i = first; i < first + count; i++) {
      const id = frame.members[i];
      if (hidden.has(id)) continue;
      visible = true;
      emphasized ||= focus.has(id);
      changed ||= !muted.has(id);
    }
    context.globalAlpha = emphasized
      ? 1
      : changed
        ? focus.size
          ? 0.48
          : 0.9
        : 0.62;
    context.lineWidth = (emphasized ? 2.1 : 1.45) / zoom;
    return visible ? (emphasized ? colors.active : colors.edge) : undefined;
  }

  for (let i = 0; i < frame.strokes.length; i += 4) {
    const offset = (i / 4) * 6;
    const ink = edgeInk(frame.strokes[i], frame.strokes[i + 1]);
    if (!ink) continue;
    const flags = frame.strokes[i + 2];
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
    const active = activeCards.has(id);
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
    context.strokeStyle = focus.has(id) ? colors.active : colors.border;
    context.beginPath();
    context.moveTo(attachX, attachY);
    context.lineTo(centerX, centerY);
    context.stroke();
    context.fillStyle = colors.background;
    context.beginPath();
    context.roundRect(left, top, width, height, 4);
    context.fill();
    context.stroke();
    context.fillStyle = colors.text;
    context.fillText(labelText[id], centerX, centerY, width - 8);
    shown++;
  }
  return (
    labelText.reduce(
      (count, label, id) => count + Number(Boolean(label) && !hidden.has(id)),
      0,
    ) - shown
  );
}
