import { themes, type Theme } from "./schemes.ts";

export type Colour = `#${string}`;
type Triple = readonly [Colour, Colour, Colour];

export const tokens = {
  bg: ["--paper", "#1a1b26", "#1e1e2e", "#282a36"],
  fg: ["--text", "#c0caf5", "#cdd6f4", "#f8f8f2"],
  accent: ["--indigo", "#7aa2f7", "#89dceb", "#8be9fd"],
  "kind.dir": ["--map-kind-directory", "#7aa2f7", "#89b4fa", "#bd93f9"],
  "kind.file": ["--map-kind-file", "#73daca", "#94e2d5", "#8be9fd"],
  "code.keyword": ["--source-keyword", "#bb9af7", "#cba6f7", "#ff79c6"],
  bar: ["--chrome", "#16161e", "#181825", "#21222c"],
  canvas: ["--canvas", "#13141c", "#11111b", "#21222c"],
  grid: ["--canvas-grid", "#23263a", "#26263b", "#35374d"],
  control: ["--surface", "#1f2335", "#313244", "#343746"],
  pressed: ["--pale", "#292e42", "#45475a", "#44475a"],
  separator: ["--line", "#2a2e42", "#585b70", "#565b79"],
  secondary: ["--muted", "#a9b1d6", "#bac2de", "#f8f8f2"],
  tertiary: ["--tertiary", "#8088ad", "#a6adc8", "#a4a6bd"],
  quiet: ["--quiet", "#565f89", "#6c7086", "#6272a4"],
  icons: ["--rest-icon", "#737aa2", "#9399b2", "#9b9cb7"],
  onAccent: ["--on-indigo", "#161d31", "#211733", "#311327"],
  focusFill: ["--focus-fill", "#283457", "#2e4060", "#343858"],
  warning: ["--amber", "#e0af68", "#f9e2af", "#ffb86c"],
  error: ["--red", "#f7768e", "#f38ba8", "#ff8080"],
  success: ["--green", "#9ece6a", "#a6e3a1", "#50fa7b"],
  outgoing: ["--map-outgoing", "#7aa2f7", "#89b4fa", "#8be9fd"],
  incoming: ["--map-incoming", "#ff9e64", "#fab387", "#ffb86c"],
  "kind.type": ["--map-kind-type", "#b0e8f8", "#c8e8f8", "#90d8f8"],
  "kind.constant": ["--map-kind-constant", "#ce81ff", "#f8b888", "#c090f8"],
  "kind.mixed": ["--map-kind-mixed", "#60e0b0", "#78a890", "#68b8a8"],
  "code.string": ["--source-string", "#9ece6a", "#a6e3a1", "#f1fa8c"],
  "code.literal": ["--source-literal", "#ff9e64", "#fab387", "#bd93f9"],
  "code.comment": ["--source-comment", "#8088ad", "#9399b2", "#a4a6bd"],
  "code.type": ["--source-type", "#2ac3de", "#f9e2af", "#8be9fd"],
  "code.function": ["--source-function", "#7aa2f7", "#89b4fa", "#50fa7b"],
  "language.go": ["--language-go", "#7dcfff", "#89dceb", "#8be9fd"],
} as const satisfies Record<string, readonly [`--${string}`, ...Triple]>;

export type Token = keyof typeof tokens;
export type Overrides = Partial<Record<Token, Colour>>;
export type CustomPalette = { base: Theme; colors: Overrides };
export type Palette = { name: Theme | "Custom"; custom: CustomPalette };

export const tokenNames = Object.keys(tokens) as Token[];
export const defaultPalette: Palette = {
  name: themes[0],
  custom: { base: themes[0], colors: {} },
};

export function colourAt(palette: Palette, token: Token): Colour {
  const base = palette.name === "Custom" ? palette.custom.base : palette.name;
  if (palette.name === "Custom") {
    const override = palette.custom.colors[token];
    if (override) return override;
  }
  const [, ...values] = tokens[token];
  return values[themes.indexOf(base)];
}

export function isColour(value: unknown): value is Colour {
  return typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value);
}

export function readPalette(
  text: string,
): { palette: CustomPalette; unknown: string[] } | undefined {
  if (!text || text.length > 8192) return;
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return;
  }
  if (
    !raw ||
    typeof raw !== "object" ||
    !("version" in raw) ||
    raw.version !== 1 ||
    !("base" in raw) ||
    !("colors" in raw) ||
    !raw.colors ||
    typeof raw.colors !== "object" ||
    Array.isArray(raw.colors)
  )
    return;
  const base = themes.find((theme) => theme === raw.base);
  if (!base) return;
  const colors: Overrides = {};
  const unknown: string[] = [];
  for (const [name, colour] of Object.entries(raw.colors)) {
    const token = tokenNames.find((token) => token === name);
    if (!token) {
      unknown.push(name);
      continue;
    }
    if (!isColour(colour)) return;
    colors[token] = colour;
  }
  return { palette: { base, colors }, unknown };
}

export function writePalette(palette: CustomPalette) {
  return JSON.stringify({ version: 1, ...palette });
}

export function applyPalette(palette: Palette, root: HTMLElement) {
  for (const token of tokenNames) {
    root.style.setProperty(tokens[token][0], colourAt(palette, token));
  }
  root.dataset.theme = palette.name;
  root.dataset.palette = writePalette(palette.custom);
}

export function contrast(left: Colour, right: Colour) {
  const luminance = (colour: Colour) => {
    const linear = (offset: number) => {
      const channel = parseInt(colour.slice(offset, offset + 2), 16) / 255;
      return channel <= 0.04045
        ? channel / 12.92
        : ((channel + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * linear(1) + 0.7152 * linear(3) + 0.0722 * linear(5);
  };
  const a = luminance(left);
  const b = luminance(right);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}
