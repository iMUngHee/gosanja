import type {
  CompareEdge,
  CompareModule,
} from "../../../bindings/gosanja_web.js";

export function directionLabel(
  edge: CompareEdge,
  modules: ReadonlyMap<number, CompareModule>,
) {
  return (
    (modules.get(edge.from)?.path ?? String(edge.from)) +
    " → " +
    (modules.get(edge.to)?.path ?? String(edge.to))
  );
}

export function compareCodePoints(left: string, right: string): number {
  for (let i = 0; i < Math.min(left.length, right.length);) {
    const a = left.codePointAt(i)!;
    const b = right.codePointAt(i)!;
    if (a !== b) return a - b;
    i += a > 0xffff ? 2 : 1;
  }
  return left.length - right.length;
}
