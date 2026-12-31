import { highlightTree, tagHighlighter, tags } from "@lezer/highlight";
import { componentRegions } from "./component-syntax.ts";
import { SourceText } from "./source-text.ts";

export type Tokens = [start: number, end: number, className: string][][];

const highlighter = tagHighlighter([
  {
    tag: [tags.keyword, tags.operatorKeyword, tags.modifier],
    class: "token-keyword",
  },
  { tag: [tags.string, tags.regexp, tags.escape], class: "token-string" },
  {
    tag: [tags.number, tags.bool, tags.null, tags.atom],
    class: "token-literal",
  },
  { tag: [tags.comment, tags.docString], class: "token-comment" },
  { tag: [tags.typeName, tags.className, tags.namespace], class: "token-type" },
  {
    tag: [tags.function(tags.variableName), tags.function(tags.propertyName)],
    class: "token-function",
  },
]);

async function parserFor(path: string) {
  switch (path.split(".").at(-1)?.toLowerCase()) {
    case "rs":
      return (await import("@lezer/rust")).parser;
    case "go":
      return (await import("@lezer/go")).parser;
    case "js":
    case "mjs":
    case "cjs":
      return (await import("@lezer/javascript")).parser;
    case "jsx":
      return (await import("@lezer/javascript")).parser.configure({
        dialect: "jsx",
      });
    case "ts":
    case "mts":
    case "cts":
      return (await import("@lezer/javascript")).parser.configure({
        dialect: "ts",
      });
    case "tsx":
      return (await import("@lezer/javascript")).parser.configure({
        dialect: "ts jsx",
      });
    default:
      return undefined;
  }
}

type Parser = NonNullable<Awaited<ReturnType<typeof parserFor>>>;
type Tree = Parameters<typeof highlightTree>[0];

/** A part of the text that is code in one language, or has one color. */
interface Part {
  from: number;
  to: number;
  syntax: Parser | string;
}

/** Gives what divides the text of a file into its parts. */
async function divisionFor(path: string): Promise<(text: string) => Part[]> {
  if (/\.(svelte|astro)$/i.test(path)) {
    const syntax = {
      script: await parserFor("script.ts"),
      expression: await parserFor("expression.tsx"),
      string: "token-string",
      comment: "token-comment",
      keyword: "token-keyword",
      type: "token-type",
    };
    return (text) =>
      componentRegions(text).map(({ from, to, kind }) => ({
        from,
        to,
        syntax: syntax[kind]!,
      }));
  }
  const parser = await parserFor(path);
  return (text) =>
    parser ? [{ from: 0, to: text.length, syntax: parser }] : [];
}

interface Colored {
  from: number;
  to: number;
  syntax: Tree | string;
}

export class SourceSyntax {
  private readonly source: SourceText;
  private readonly parts: Promise<Colored[]>;
  private cancelled = false;
  private requestedWindow = 0;

  constructor(path: string, text: string) {
    this.source = new SourceText(text);
    this.parts = this.parse(path).catch(() => []);
  }

  cancel() {
    this.cancelled = true;
  }

  private async parse(path: string): Promise<Colored[]> {
    const { text } = this.source;
    const colored: Colored[] = [];
    const divide = await divisionFor(path);
    if (this.cancelled) return [];
    let deadline = performance.now() + 6;
    for (const { from, to, syntax } of divide(text)) {
      if (typeof syntax === "string") {
        colored.push({ from, to, syntax });
        continue;
      }
      const parse = syntax.startParse(text.slice(from, to));
      let tree: Tree | null = null;
      while (!tree) {
        if (this.cancelled) return [];
        for (let step = 0; step < 64 && !tree; step++) tree = parse.advance();
        if (performance.now() >= deadline) {
          await new Promise<void>((resume) => setTimeout(resume, 0));
          deadline = performance.now() + 6;
        }
      }
      colored.push({ from, to, syntax: tree });
    }
    return colored;
  }

  async window(start: number, count: number): Promise<Tokens> {
    const request = ++this.requestedWindow;
    const parts = await this.parts;
    if (this.cancelled || request !== this.requestedWindow) return [];
    const { starts, text } = this.source;
    const rows: Tokens = Array.from({ length: count }, () => []);
    const color = (from: number, to: number, classes: string) => {
      for (
        let line = Math.max(start, this.source.lineAt(from));
        line < start + count && starts[line] < to;
        line++
      ) {
        const base = starts[line];
        let end = line + 1 < starts.length ? starts[line + 1] - 1 : text.length;
        if (text[end - 1] === "\r") end--;
        const left = Math.max(from, base);
        const right = Math.min(to, end);
        if (right > left)
          rows[line - start].push([left - base, right - base, classes]);
      }
    };
    const first = starts[start];
    const last = starts[start + count] ?? text.length;
    for (const { from, to, syntax } of parts) {
      if (to <= first || from >= last) continue;
      if (typeof syntax === "string") color(from, to, syntax);
      else {
        highlightTree(
          syntax,
          highlighter,
          (left, right, classes) => color(from + left, from + right, classes),
          Math.max(first - from, 0),
          Math.min(last, to) - from,
        );
      }
    }
    return rows;
  }
}
