import { createRequire } from "node:module";
import type { ConvertToTsxResult, ExtractedScript } from "@astrojs/astro2tsx";
import ts from "typescript";
import type { ComponentFormat } from "../components.ts";
import { joined, scriptText, type Span } from "./spans.ts";
import { WrittenText } from "./written-text.ts";

const load = createRequire(import.meta.url);

export const astro: ComponentFormat = {
  extension: ".astro",
  transformer: () => ({
    name: "astro2tsx",
    version: (load("@astrojs/astro2tsx/package.json") as { version: string }).version,
  }),
  indexerModule: new URL("./astro-indexer.ts", import.meta.url).href,
  read(text) {
    let tsx: ConvertToTsxResult;
    try {
      tsx = convert(text);
    } catch {
      return undefined;
    }
    const position = (script: ExtractedScript): Span => script.position;
    const scripts = [
      ...frontmatter(tsx),
      ...tsx.scripts.filter((script) => isModule(script) && hasText(script)).map(position),
    ];
    const written = new WrittenText(text, tsx.code, tsx.mappings);
    const unread = scriptSources(tsx).filter(
      (source) => bundledFile(source, written) === undefined,
    );
    const template: Template = {
      written,
      scripts,
      // JavaScript that is not bundled, such as `onclick="go()"`, and a file whose name the
      // generated code writes in another way.
      code: [
        ...tsx.scripts.filter(isLoose).map(position),
        ...unread.flatMap(({ tag }) => writtenSpan(tag, written) ?? []),
      ],
    };
    return {
      typescript: true,
      scripts,
      markup: joined(
        templateNodes(tsx).flatMap((node) => codeIn(node, template)),
        [...scripts, ...tsx.styles.map((style) => style.position)],
      ),
      // The generated code has them as JSX, where the indexer sees them.
      tags: [],
    };
  },
};

/** Generates TypeScript for a component, or throws where its text has a syntax error. */
export function convert(text: string, fileName = "Component.astro"): ConvertToTsxResult {
  const { convertToTsx } = load("@astrojs/astro2tsx") as typeof import("@astrojs/astro2tsx");
  const tsx = convertToTsx(text, { filename: fileName, ambientTypes: true });
  if (tsx.hasParseErrors) throw new Error(tsx.diagnostics[0]?.message ?? "a syntax error");
  return tsx;
}

/** What Astro bundles as modules beside the component's own: the code of a `<script>` tag, or
 * the file that its `src` names. Each is a text as long as the component's, at its positions. */
export function bundledModules(text: string, tsx: ConvertToTsxResult): string[] {
  const written = new WrittenText(text, tsx.code, tsx.mappings);
  const scripts = tsx.scripts.filter(isModule).map(({ position }) => ({
    at: position.start,
    module: scriptText(text, [position]),
  }));
  const files = scriptSources(tsx).flatMap((source) => {
    const file = bundledFile(source, written);
    if (file === undefined) return [];
    const { tag: at, literal } = file;
    const name = scriptText(text, [literal]);
    // `import ` is as long as `<script`.
    return [{ at, module: `${name.slice(0, at)}import ${name.slice(at + "import ".length)}` }];
  });
  return [...scripts, ...files].sort((a, b) => a.at - b.at).map(({ module }) => module);
}

interface ScriptSource {
  tag: ts.JsxOpeningLikeElement;
  name: ts.StringLiteral;
}

/** The `<script>` tags with `src` alone. Another attribute leaves the tag to the browser. */
function scriptSources({ code }: ConvertToTsxResult): ScriptSource[] {
  if (!code.includes("<script")) return [];
  const sources: ScriptSource[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isJsxOpeningLikeElement(node) && node.tagName.getText() === "script") {
      const [attribute, another] = node.attributes.properties;
      if (
        attribute !== undefined &&
        another === undefined &&
        ts.isJsxAttribute(attribute) &&
        attribute.name.getText() === "src" &&
        attribute.initializer !== undefined &&
        ts.isStringLiteral(attribute.initializer)
      ) {
        sources.push({ tag: node, name: attribute.initializer });
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(parsed(code));
  return sources;
}

/** Where a tag names its file, unless the name is without quotes or has a character reference. */
function bundledFile(
  { tag, name }: ScriptSource,
  written: WrittenText,
): { tag: number; literal: Span } | undefined {
  const at = written.at(tag.getStart(), tag.getStart() + "<script".length);
  const start = written.at(name.getStart(), name.end);
  return typeof at === "number" && typeof start === "number" && !name.text.includes("&")
    ? { tag: at, literal: { start, end: start + name.getWidth() } }
    : undefined;
}

function parsed(code: string): ts.SourceFile {
  return ts.createSourceFile("a.tsx", code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
}

// The package declares these names as an enum, which a type-only import cannot use.
const isModule = ({ type }: ExtractedScript): boolean => String(type) === "processed-module";
const hasText = ({ content }: ExtractedScript): boolean => content.trim() !== "";
const isLoose = (script: ExtractedScript): boolean =>
  !isModule(script) && String(script.type) !== "json" && hasText(script);

const FENCE = "---".length;

function frontmatter({ frontmatterStatus, frontmatterSource }: ConvertToTsxResult): Span[] {
  const { start, end } = frontmatterSource;
  return String(frontmatterStatus) === "closed" ? [{ start: start + FENCE, end: end - FENCE }] : [];
}

interface Template {
  written: WrittenText;
  scripts: Span[];
  code: Span[];
}

function templateNodes({ code, body }: ConvertToTsxResult): readonly ts.Node[] {
  for (const statement of parsed(code).statements) {
    if (statement.pos > body.start || statement.end < body.end) continue;
    if (ts.isExpressionStatement(statement) && ts.isJsxElement(statement.expression)) {
      return statement.expression.children;
    }
  }
  return [];
}

// The outermost markup in a node that holds code and no script of its own.
function codeIn(node: ts.Node, template: Template): Span[] {
  const span = writtenSpan(node, template.written);
  if (span === undefined) return [];
  const holds = ({ start, end }: Span): boolean => span.start <= start && end <= span.end;
  const scripts = template.scripts.filter(holds);
  if (scripts.length === 0) {
    return hasExpression(node) || template.code.some(holds) ? [span] : [];
  }
  if (ts.isJsxElement(node)) {
    return [node.openingElement, ...node.children].flatMap((part) => codeIn(part, template));
  }
  // An expression is code up to the script and behind it.
  const starts = [span.start, ...scripts.map(({ end }) => end)];
  const ends = [...scripts.map(({ start }) => start), span.end];
  return starts.map((start, index) => ({ start, end: ends[index]! }));
}

// A comment becomes an expression without anything in it.
function hasExpression(node: ts.Node): boolean {
  if (ts.isJsxExpression(node)) return node.expression !== undefined;
  return ts.isJsxSpreadAttribute(node) || ts.forEachChild(node, hasExpression) === true;
}

function writtenSpan(node: ts.Node, written: WrittenText): Span | undefined {
  const start = written.at(node.getStart(), node.getStart() + 1);
  const last = written.at(node.end - 1, node.end);
  return typeof start === "number" && typeof last === "number" && start <= last
    ? { start, end: last + 1 }
    : undefined;
}
