// The syntax layer: one row per declaration the base defines at a unique site, with its body,
// written facts, control-flow outline and reference tokens
// (docs/adapters/typescript.md, "What the syntax layer reports").

import * as path from "node:path";
import ts from "typescript";
import { componentFormat } from "../components.ts";
import { compareBytes, type Entry, failed, ok, type Skipped } from "../contract.ts";
import type { Admitted } from "../scip.ts";
import {
  type ComponentSource,
  componentRenders,
  componentSource,
  withMarkup,
} from "./component.ts";
import { type Candidate, candidates, factsOf } from "./declarations.ts";
import { componentIdentityFacts, type IdentityFact, identityFacts } from "./identities.ts";
import { importSites } from "./imports.ts";
import { localTargets } from "./local-targets.ts";
import { outlineOf, type OutlineNode } from "./outline.ts";
import { nodeRange, type Range, rangeOf } from "../ranges.ts";
import { compareRange, IndexedDocument, within } from "./positions.ts";
import { renderSites, type RenderSite, type RenderValues } from "./renders.ts";

/** The deepest outline level written, the Go adapter's limit, well below the 128 levels of
 * nesting the engine's JSON reader accepts in a row. A node at this level that holds more is
 * written as an `opaque` node over its range. */
export const MAX_DEPTH = 32;

export interface Row {
  anchor: { file: string; line: number; col: number };
  body: Range;
  visibility?: string;
  qualifiers?: string[];
  attributes?: string[];
  directives?: string[];
  outline?: OutlineNode[];
}

interface ReferenceTokenRow {
  row: "imports";
  file: string;
  sites: Range[];
}

interface RenderRow {
  row: "renders";
  file: string;
  sites: RenderSite[];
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
  ".json": ts.ScriptKind.JSON,
};

/** The rows of the admitted documents and the layer's entry. */
export function syntaxLayer(
  documents: Admitted[],
  renderValues: RenderValues = new Map(),
): {
  entry: Entry;
  rows: (Row | IdentityFact | ReferenceTokenRow | RenderRow)[];
  problem?: string;
} {
  const rows: Row[] = [];
  const identities: IdentityFact[] = [];
  const imports: ReferenceTokenRow[] = [];
  const renders: RenderRow[] = [];
  const skipped: Skipped[] = [];
  const indexed = documents.map((admitted) => ({
    admitted,
    index: new IndexedDocument(admitted.document),
  }));
  const defined = new Set(indexed.flatMap(({ index }) => index.definedSymbols()));
  for (const { admitted, index } of indexed) {
    const format = componentFormat(admitted.rel);
    const written = format && componentSource(admitted.abs, admitted.text, format);
    if (format !== undefined && written === undefined) {
      skipped.push({ file: admitted.rel, code: "parse-failed" });
      continue;
    }
    const sf = written?.sf ?? sourceFile(admitted);
    if (sf === undefined) continue;
    const program = syntaxProgram(sf);
    if (program.getSyntacticDiagnostics(sf).length > 0) {
      skipped.push({ file: admitted.rel, code: "parse-failed" });
      continue;
    }
    const facts = fileRows(admitted.rel, sf, { index, defined, written }, skipped);
    localTargets(
      sf,
      index,
      facts.map((row) => row.outline),
    );
    // A generated file can hold more rows than a call takes arguments.
    for (const row of facts) rows.push(row);
    const positional =
      written === undefined
        ? identityFacts(admitted.rel, sf, index)
        : componentIdentityFacts(admitted.rel, admitted.text, index);
    for (const fact of positional) identities.push(fact);
    const sites = importSites(sf, index, program);
    if (sites.length > 0) imports.push({ row: "imports", file: admitted.rel, sites });
    const rendered = renderSites(
      [
        ...(renderValues.get(admitted.rel) ?? []),
        ...(written === undefined ? [] : componentRenders(written, index)),
      ],
      index,
    );
    if (rendered.length > 0) renders.push({ row: "renders", file: admitted.rel, sites: rendered });
  }
  const byAnchor = (a: Row | IdentityFact, b: Row | IdentityFact) =>
    compareBytes(a.anchor.file, b.anchor.file) ||
    a.anchor.line - b.anchor.line ||
    a.anchor.col - b.anchor.col;
  rows.sort(byAnchor);
  identities.sort(byAnchor);
  for (const row of rows) {
    if (row.outline !== undefined) row.outline = publishJsx(row.outline, 1);
    const problem = invariantBreak(row);
    if (problem !== undefined) {
      return { entry: failed("adapter-invariant"), rows: [], problem };
    }
  }
  const byFile = (a: { file: string }, b: { file: string }) => compareBytes(a.file, b.file);
  imports.sort(byFile);
  renders.sort(byFile);
  return { entry: ok(skipped), rows: [...rows, ...identities, ...imports, ...renders] };
}

function sourceFile({ rel, abs, text }: Admitted): ts.SourceFile | undefined {
  const kind = KINDS[path.extname(rel)];
  return kind === undefined
    ? undefined
    : ts.createSourceFile(abs, text, ts.ScriptTarget.Latest, true, kind);
}

// The one-file program resolves nothing and loads no library. It supplies syntactic diagnostics
// and can tell when a local declaration shadows the CommonJS require name.
function syntaxProgram(sf: ts.SourceFile): ts.Program {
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
  return ts.createProgram({ rootNames: [sf.fileName], options, host });
}

function fileRows(
  file: string,
  sf: ts.SourceFile,
  {
    index,
    defined,
    written,
  }: {
    index: IndexedDocument;
    defined: ReadonlySet<string>;
    written?: ComponentSource | undefined;
  },
  skipped: Skipped[],
): Row[] {
  const anchored: { candidate: Candidate; body: Range; enclosing?: Range }[] = [];
  for (const candidate of candidates(sf)) {
    const start = anchorStart(sf, candidate);
    const definition = index.definitionAt(start.line, start.character);
    if (definition === undefined) continue;
    const entry: { candidate: Candidate; body: Range; enclosing?: Range } = {
      candidate,
      // A component is its whole file, not from the first token of its script on.
      body:
        written !== undefined && candidate.extent === sf
          ? rangeOf(sf, 0, sf.end)
          : nodeRange(sf, candidate.extent),
    };
    if (definition.enclosing !== undefined) entry.enclosing = definition.enclosing;
    anchored.push(entry);
  }
  // The outline of a definition stops at a nested declaration that has a row of its own, since
  // references there belong to it. A declaration's executable lies within its node, so the walk
  // meets the node first.
  const owners = new Set<ts.Node>(anchored.map(({ candidate }) => candidate.node));

  const rows: Row[] = [];
  for (const { candidate, body, enclosing } of anchored) {
    const start = anchorStart(sf, candidate);
    const row: Row = {
      anchor: { file, line: start.line, col: start.character },
      body,
      ...factsOf(candidate),
    };
    if (candidate.executable !== undefined) {
      // The executable is the declaration's own node, or one inside it that may be another
      // row's node, as the function of `const f = function g() {}` is g's.
      const inner = new Set(owners);
      inner.delete(candidate.executable);
      const executable = outlineOf(candidate.executable, { sf, index, owners: inner, defined });
      const outline = cut(
        written !== undefined && candidate.executable === sf
          ? withMarkup(executable, written)
          : executable,
        1,
      );
      const extent = enclosing ?? body;
      const namesInside = (nodes: OutlineNode[]): boolean =>
        nodes.every(
          (node) =>
            (node.name === undefined || within(node.name, extent)) &&
            (node.children === undefined || namesInside(node.children)),
        );
      if (!outline.every((node) => within(node.range, extent)) || !namesInside(outline)) {
        skipped.push({ file, code: "outline-outside-definition" });
      } else {
        row.outline = outline;
      }
    }
    rows.push(row);
  }
  return rows;
}

// anchorStart is where the base defines a candidate: at its name, or for the module at the
// file's start, the [0, 0, 0] occurrence scip-typescript writes for every document.
function anchorStart(sf: ts.SourceFile, candidate: Candidate): ts.LineAndCharacter {
  if (ts.isSourceFile(candidate.node)) return { line: 0, character: 0 };
  return sf.getLineAndCharacterOfPosition(candidate.anchor.getStart(sf));
}

// cut keeps an outline within MAX_DEPTH levels: a node at the last level that holds nodes is
// replaced by an `opaque` node over its range, which the engine reports as an opaque region, so
// that what lies below is marked unknown rather than claimed empty.
function cut(nodes: OutlineNode[], level: number): OutlineNode[] {
  return nodes.map((node) => {
    if (node.children === undefined) return node;
    // JSX candidates take no level until a local target is established.
    if (node.k === "jsx") return { ...node, children: cut(node.children, level) };
    if (level === MAX_DEPTH) return { k: "opaque", range: node.range };
    return { ...node, children: cut(node.children, level + 1) };
  });
}

// Publish only proven JSX wrappers. Keep the original nodes when a wrapper would push
// one of them beyond the depth limit.
function publishJsx(nodes: OutlineNode[], level: number): OutlineNode[] {
  const reachesLimit = (nodes: OutlineNode[], level: number): boolean =>
    nodes.some((node) =>
      node.k === "jsx"
        ? reachesLimit(node.children ?? [], level)
        : level === MAX_DEPTH || reachesLimit(node.children ?? [], level + 1),
    );

  return nodes.flatMap((node) => {
    if (node.k === "jsx") {
      if (level > MAX_DEPTH) return [];
      const children = node.children ?? [];
      if (node.target === undefined || reachesLimit(children, level)) {
        return publishJsx(children, level);
      }
    }
    if (node.children !== undefined) {
      const children = publishJsx(node.children, level + 1);
      if (children.length > 0) node.children = children;
      else delete node.children;
    }
    return [node];
  });
}

// invariantBreak checks the contract's range rules on a row before it is written: no range ends
// before it starts, a child lies within its parent, siblings are in source order, and a callee
// lies within its call.
export function invariantBreak(row: Row): string | undefined {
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
