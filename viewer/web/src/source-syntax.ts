import { highlightTree, tagHighlighter, tags } from "@lezer/highlight";
import { SourceText } from "./source-text.js";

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

export class SourceSyntax {
  private readonly source: SourceText;
  private readonly tree;
  private cancelled = false;
  private requestedWindow = 0;

  constructor(path: string, text: string) {
    this.source = new SourceText(text);
    this.tree = this.parse(path).catch(() => null);
  }

  cancel() {
    this.cancelled = true;
  }

  private async parse(path: string) {
    const parser = await parserFor(path);
    if (!parser || this.cancelled) return null;
    const parse = parser.startParse(this.source.text);
    let deadline = performance.now() + 6;
    while (!this.cancelled) {
      for (let step = 0; step < 64; step++) {
        const tree = parse.advance();
        if (tree) return tree;
      }
      if (performance.now() >= deadline) {
        await new Promise<void>((resume) => setTimeout(resume, 0));
        deadline = performance.now() + 6;
      }
    }
    return null;
  }

  async window(start: number, count: number): Promise<Tokens> {
    const request = ++this.requestedWindow;
    const tree = await this.tree;
    if (!tree || this.cancelled || request !== this.requestedWindow) return [];
    const { starts, text } = this.source;
    const rows: Tokens = Array.from({ length: count }, () => []);
    highlightTree(
      tree,
      highlighter,
      (from, to, classes) => {
        for (
          let line = Math.max(start, this.source.lineAt(from));
          line < start + count && starts[line] < to;
          line++
        ) {
          const base = starts[line];
          let end =
            line + 1 < starts.length ? starts[line + 1] - 1 : text.length;
          if (text[end - 1] === "\r") end--;
          const left = Math.max(from, base);
          const right = Math.min(to, end);
          if (right > left)
            rows[line - start].push([left - base, right - base, classes]);
        }
      },
      starts[start],
      starts[start + count] ?? text.length,
    );
    return rows;
  }
}
