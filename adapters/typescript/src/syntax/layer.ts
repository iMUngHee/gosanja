// The syntax layer: one row per declaration the base defines at a unique site, with its body,
// written facts and control-flow outline, from TypeScript's parser alone
// (docs/adapters/typescript.md, "What the syntax layer reports").

import * as path from "node:path";
import ts from "typescript";
import type { Admitted } from "../base.ts";
import { compareBytes, type Entry, failed, ok, type Skipped } from "../contract.ts";
import { type Candidate, candidates, factsOf } from "./declarations.ts";
import { outlineOf, type OutlineNode } from "./outline.ts";
import { compareRange, IndexedDocument, nodeRange, type Range, within } from "./positions.ts";

/** Deeper outlines are withheld, at the Go adapter's limit, well below the 128 levels of
 * nesting the engine's JSON reader accepts in a row. */
export const MAX_DEPTH = 32;

export interface Row {
  anchor: { file: string; line: number; col: number };
  body: Range;
  visibility?: string;
  qualifiers?: string[];
  attributes?: string[];
  outline?: OutlineNode[];
}

const KINDS: Record<string, ts.ScriptKind> = {
  ".ts": ts.ScriptKind.TS,
  ".mts": ts.ScriptKind.TS,
  ".cts": ts.ScriptKind.TS,
  ".tsx": ts.ScriptKind.TSX,
  ".js": ts.ScriptKind.JS,
  ".mjs": ts.ScriptKind.JS,
  ".cjs": ts.ScriptKind.JS,
  ".jsx": ts.ScriptKind.JSX,
};

/** The rows of the admitted documents and the layer's entry. */
export function syntaxLayer(documents: Admitted[]): {
  entry: Entry;
  rows: Row[];
  problem?: string;
} {
  const rows: Row[] = [];
  const skipped: Skipped[] = [];
  for (const admitted of documents) {
    const kind = KINDS[path.extname(admitted.rel)];
    if (kind === undefined) continue;
    const sf = ts.createSourceFile(admitted.abs, admitted.text, ts.ScriptTarget.Latest, true, kind);
    if (parseFails(sf)) {
      skipped.push({ file: admitted.rel, code: "parse-failed" });
      continue;
    }
    rows.push(...fileRows(admitted.rel, sf, new IndexedDocument(admitted.document), skipped));
  }
  rows.sort(
    (a, b) =>
      compareBytes(a.anchor.file, b.anchor.file) ||
      a.anchor.line - b.anchor.line ||
      a.anchor.col - b.anchor.col,
  );
  for (const row of rows) {
    const problem = invariantBreak(row);
    if (problem !== undefined) {
      return { entry: failed("adapter-invariant"), rows: [], problem };
    }
  }
  return { entry: ok(skipped), rows };
}

// parseFails asks the public API for the file's syntactic diagnostics: a program of this one
// file, which resolves nothing and loads no library.
function parseFails(sf: ts.SourceFile): boolean {
  const options: ts.CompilerOptions = {
    noLib: true,
    noResolve: true,
    types: [],
    allowJs: true,
    jsx: ts.JsxEmit.Preserve,
  };
  const host = ts.createCompilerHost(options);
  host.getSourceFile = (name) => (name === sf.fileName ? sf : undefined);
  host.fileExists = (name) => name === sf.fileName;
  host.readFile = (name) => (name === sf.fileName ? sf.text : undefined);
  const program = ts.createProgram({ rootNames: [sf.fileName], options, host });
  return program.getSyntacticDiagnostics(sf).length > 0;
}

function fileRows(
  file: string,
  sf: ts.SourceFile,
  index: IndexedDocument,
  skipped: Skipped[],
): Row[] {
  const anchored: { candidate: Candidate; body: Range; enclosing?: Range }[] = [];
  for (const candidate of candidates(sf)) {
    const start = sf.getLineAndCharacterOfPosition(candidate.anchor.getStart(sf));
    const definition = index.definitionAt(start.line, start.character);
    if (definition === undefined) continue;
    const entry: { candidate: Candidate; body: Range; enclosing?: Range } = {
      candidate,
      body: nodeRange(sf, candidate.extent),
    };
    if (definition.enclosing !== undefined) entry.enclosing = definition.enclosing;
    anchored.push(entry);
  }
  // The outline of a definition stops at a nested declaration that has a row of its own or an
  // extent in the index, since references there belong to it.
  const owners = new Set<ts.Node>(
    anchored.map(({ candidate }) => candidate.executable ?? candidate.node),
  );
  for (const { candidate } of anchored) owners.add(candidate.node);

  const rows: Row[] = [];
  for (const { candidate, body, enclosing } of anchored) {
    const start = sf.getLineAndCharacterOfPosition(candidate.anchor.getStart(sf));
    const row: Row = {
      anchor: { file, line: start.line, col: start.character },
      body,
      ...factsOf(candidate),
    };
    if (candidate.executable !== undefined) {
      const inner = new Set(owners);
      inner.delete(candidate.node);
      inner.delete(candidate.executable);
      const outline = outlineOf(candidate.executable, { sf, index, owners: inner });
      const extent = enclosing ?? body;
      if (depth(outline) > MAX_DEPTH) {
        skipped.push({ file, code: "outline-too-deep" });
      } else if (!outline.every((node) => within(node.range, extent))) {
        skipped.push({ file, code: "outline-outside-definition" });
      } else {
        row.outline = outline;
      }
    }
    rows.push(row);
  }
  return rows;
}

function depth(nodes: OutlineNode[]): number {
  let deepest = 0;
  for (const node of nodes) deepest = Math.max(deepest, 1 + depth(node.children ?? []));
  return deepest;
}

// invariantBreak checks the contract's range rules on a row before it is written: no range ends
// before it starts, a child lies within its parent, siblings are in source order, and a callee
// lies within its call.
function invariantBreak(row: Row): string | undefined {
  const ordered = (range: Range): boolean =>
    range[0] < range[2] || (range[0] === range[2] && range[1] <= range[3]);
  const check = (nodes: OutlineNode[], parent: Range): string | undefined => {
    let previous: Range | undefined;
    for (const node of nodes) {
      if (!ordered(node.range)) return `a node of ${row.anchor.file} ends before it starts`;
      if (!within(node.range, parent))
        return `a node of ${row.anchor.file} lies outside its parent`;
      if (previous !== undefined && compareRange(previous, node.range) > 0) {
        return `nodes of ${row.anchor.file} are out of order`;
      }
      if (node.callee !== undefined && !within(node.callee, node.range)) {
        return `a callee of ${row.anchor.file} lies outside its call`;
      }
      const deeper = check(node.children ?? [], node.range);
      if (deeper !== undefined) return deeper;
      previous = node.range;
    }
    return undefined;
  };
  if (!ordered(row.body)) return `the body of a row of ${row.anchor.file} ends before it starts`;
  return check(row.outline ?? [], [0, 0, Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER]);
}
