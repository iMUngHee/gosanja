import { createRequire } from "node:module";
import type { AST } from "svelte/compiler";
import type { ComponentFormat } from "../components.ts";
import { joined, type Span } from "./spans.ts";

const load = createRequire(import.meta.url);

interface Node {
  type: string;
}

// The template nodes that hold no expression themselves, only in their children.
const PLAIN: ReadonlySet<string> = new Set([
  "Attribute",
  "Comment",
  "Component",
  "Fragment",
  "RegularElement",
  "SlotElement",
  "SvelteBody",
  "SvelteBoundary",
  "SvelteDocument",
  "SvelteFragment",
  "SvelteHead",
  "SvelteSelf",
  "SvelteWindow",
  "Text",
  "TitleElement",
]);

export const svelte: ComponentFormat = {
  extension: ".svelte",
  transformer: () => ({
    name: "svelte2tsx",
    version: (load("svelte2tsx/package.json") as { version: string }).version,
  }),
  read(text) {
    const { parse } = load("svelte/compiler") as typeof import("svelte/compiler");
    let root: AST.Root;
    try {
      root = parse(text, { modern: true });
    } catch {
      try {
        // A style can be in another language than CSS, which a preprocessor reads.
        root = parse(withoutStyles(text), { modern: true });
      } catch {
        return undefined;
      }
    }
    // A missing script is undefined, although the types say null.
    const scripts = [root.module, root.instance].filter((script) => script != null);
    scripts.sort((a, b) => a.start - b.start);
    return {
      typescript: scripts.some(({ attributes }) => attributes.some(namesTypeScript)),
      // The compiler's node type leaves the offsets out.
      scripts: scripts.map(({ content }) => content as unknown as Span),
      markup: joined(
        root.fragment.nodes.filter(holdsCode),
        root.css ? [...scripts, root.css] : scripts,
      ),
      tags: root.fragment.nodes.flatMap(componentTags),
    };
  },
};

function withoutStyles(text: string): string {
  return text.replace(
    /(<style\b[^>]*>)([^]*?)(?=<\/style>)/g,
    (_, tag: string, style: string) => tag + style.replace(/[^\n]/g, " "),
  );
}

function namesTypeScript({ name, value }: AST.Attribute): boolean {
  if (name !== "lang" || !Array.isArray(value)) return false;
  const [part] = value;
  return part?.type === "Text" && ["ts", "typescript"].includes(part.data.toLowerCase());
}

function holdsCode(node: Node): boolean {
  return !PLAIN.has(node.type) || inside(node).some(holdsCode);
}

function componentTags(node: Node): Span[] {
  const below = inside(node)
    .filter(({ type }) => type === "Fragment")
    .flatMap(inside)
    .flatMap(componentTags);
  if (node.type !== "Component") return below;
  const { start, name } = node as AST.Component;
  // `<Menu.Item` renders what its last name refers to.
  const written = start + 1;
  return [{ start: written + name.lastIndexOf(".") + 1, end: written + name.length }, ...below];
}

// The nodes directly below one, such as its attributes and fragments.
function inside(node: Node): Node[] {
  return Object.values(node)
    .flat()
    .filter(
      (part: unknown): part is Node => typeof part === "object" && part !== null && "type" in part,
    );
}
