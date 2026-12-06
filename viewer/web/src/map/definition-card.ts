import type { MapDefinition } from "../../bindings/gosanja_web.js";

export type DefinitionCard = Pick<
  MapDefinition,
  "name" | "raw_kind" | "location" | "hidden_members"
> & {
  outside: boolean;
  fileLabel?: string;
};

export type DefinitionCardAnchor = { position: [number, number]; zoom: number };
export type DefinitionCameraControl = {
  anchor: (id: number) => DefinitionCardAnchor | undefined;
};
export type DefinitionFocus = {
  id: number;
  opening?: DefinitionCardAnchor;
  peers: number[];
  revealLabel: (count: number, name: string) => string;
  returnLabel: string;
};

export type CssBox = {
  left: number;
  top: number;
  width: number;
  height: number;
};

export function placePeerCue(
  side: number,
  width: number,
  viewport: { width: number; height: number },
  occupied: readonly CssBox[],
): CssBox | undefined {
  const height = 24;
  const margin = 8;
  const vertical = side < 2;
  const limit =
    (vertical ? viewport.height - height : viewport.width - width) - margin;
  if (
    limit < margin ||
    viewport.width < width + 2 * margin ||
    viewport.height < height + 2 * margin
  )
    return undefined;
  const preferred = vertical
    ? viewport.height * 0.74
    : (viewport.width - width) / 2;
  const start = Math.max(margin, Math.min(limit, preferred));
  const at = (offset: number) => ({
    left: vertical
      ? side === 0
        ? margin
        : viewport.width - width - margin
      : offset,
    top: vertical
      ? offset
      : side === 2
        ? margin
        : viewport.height - height - margin,
    width,
    height,
  });
  const fits = (box: CssBox) =>
    occupied.every(
      (other) =>
        box.left + width + 3 <= other.left ||
        box.left >= other.left + other.width + 3 ||
        box.top + height + 3 <= other.top ||
        box.top >= other.top + other.height + 3,
    );
  for (let distance = 0; distance <= limit; distance += 4) {
    const before = start - distance;
    const after = start + distance;
    if (before >= margin && fits(at(before))) return at(before);
    if (after <= limit && fits(at(after))) return at(after);
  }
  return undefined;
}

function kindColor(kind: string | undefined, fallback: string) {
  switch (kind) {
    case "function":
    case "method":
    case "static-method":
    case "constructor":
      return "#e0af68";
    case "struct":
    case "enum":
    case "union":
    case "class":
    case "interface":
    case "trait":
    case "type":
    case "type-alias":
      return "#bb9af7";
    case "constant":
    case "const":
      return "#ff9e64";
    default:
      return fallback;
  }
}

type PaintOptions = {
  zoom: number;
  mono: string;
  label: string;
  muted: string;
  base: string;
  border: string;
  edge: string;
  selected: boolean;
  connected: boolean;
  group: boolean;
  viewport: [left: number, right: number];
  formatNumber: (value: number) => string;
};

export function paintDefinitionCard(
  context: CanvasRenderingContext2D,
  [x, y, width, height]: [number, number, number, number],
  item: DefinitionCard,
  options: PaintOptions,
) {
  const tint = kindColor(item.raw_kind, options.edge);
  context.save();
  context.lineWidth = (options.selected ? 2 : 1) / options.zoom;
  context.fillStyle = options.base;
  context.strokeStyle = options.selected ? options.border : tint;
  if (options.group || item.outside) context.setLineDash([4, 4]);
  context.beginPath();
  context.roundRect(x, y, width, height, 6);
  context.fill();
  if (!options.group) {
    context.fillStyle = tint;
    context.globalAlpha = options.selected
      ? 0.24
      : options.connected
        ? 0.16
        : 0.07;
    context.fill();
  }
  context.globalAlpha = options.selected || options.connected ? 1 : 0.72;
  context.stroke();
  context.globalAlpha = 1;
  context.setLineDash([]);
  if (!options.group) {
    context.fillStyle = tint;
    context.fillRect(x + 1, y + 5, 2.5, height - 10);
  }

  const size = Math.min(17, Math.max(12, 11 / options.zoom));
  const start = options.group
    ? Math.max(x + 10, options.viewport[0] + 8)
    : x + 10;
  const end = options.group
    ? Math.min(x + width - 10, options.viewport[1] - 8)
    : x + width - 10;
  const caption = item.raw_kind ?? "";
  const badge = item.hidden_members
    ? "▸ " + options.formatNumber(item.hidden_members)
    : "";
  context.textAlign = "left";
  context.textBaseline = "middle";
  context.font = `${size * 0.82}px ${options.mono}`;
  context.fillStyle = tint;
  const kind = item.outside ? "▱ " + caption : caption;
  const kindWidth = context.measureText(kind).width;
  const badgeWidth = context.measureText(badge).width;
  function textWithin(
    value: string,
    left: number,
    top: number,
    available: number,
  ) {
    if (available <= 0) return;
    if (context.measureText(value).width <= available) {
      context.fillText(value, left, top);
      return;
    }
    const text = Array.from(value);
    let room = context.measureText(value + "…").width;
    while (text.length && room > available) {
      text.pop();
      room = context.measureText(text.join("") + "…").width;
    }
    if (text.length) context.fillText(text.join("") + "…", left, top);
  }
  textWithin(kind, start, y + 13, end - start - badgeWidth);
  if (badge) {
    context.fillStyle = options.muted;
    context.fillText(badge, end - badgeWidth, y + 13);
  }
  context.fillStyle = options.label;
  context.font = `${size}px ${options.mono}`;
  const nameStart = options.group && kind ? start + kindWidth + 10 : start;
  textWithin(
    item.name,
    nameStart,
    y + (options.group ? 13 : item.outside ? 29 : 35),
    end - nameStart,
  );
  if (item.outside) {
    context.font = `${size * 0.74}px ${options.mono}`;
    context.fillStyle = options.muted;
    const path = item.fileLabel ?? item.location.file;
    textWithin(
      path + ":" + (item.location.line + 1),
      start,
      y + 44,
      end - start,
    );
  }
  context.restore();
}
