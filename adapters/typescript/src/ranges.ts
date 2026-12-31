// Ranges in the manifest's unit, UTF-16 code units from the start of the line, which is
// TypeScript's own `character`.

import type ts from "typescript";

/** `[startLine, startCol, endLine, endCol]`, zero-based, end exclusive. */
export type Range = [number, number, number, number];

export function rangeOf(sf: ts.SourceFile, start: number, end: number): Range {
  const a = sf.getLineAndCharacterOfPosition(start);
  const b = sf.getLineAndCharacterOfPosition(end);
  return [a.line, a.character, b.line, b.character];
}

/** The range of `node` from its first token, past leading trivia. */
export function nodeRange(sf: ts.SourceFile, node: ts.Node): Range {
  return rangeOf(sf, node.getStart(sf), node.end);
}

/** A SCIP range, three or four integers, as four. */
export function scipRange(range: number[]): Range | undefined {
  const [a = 0, b = 0, c = 0, d = 0] = range;
  if (range.length === 3) return [a, b, a, c];
  if (range.length === 4) return [a, b, c, d];
  return undefined;
}
