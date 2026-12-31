/** `[generatedStart, generatedLength, writtenStart, writtenLength, kind]`, where the text of a
 * part of kind 0 is the written one. */
export type Mapping = readonly [number, number, number, number, number, number?];

/** Where the parts of generated TypeScript that repeat a component's text stand in it. */
export class WrittenText {
  readonly #text: string;
  readonly #generated: string;
  readonly #parts: Mapping[];
  readonly #lines: number[];

  constructor(text: string, generated: string, mappings: readonly Mapping[]) {
    this.#text = text;
    this.#generated = generated;
    this.#parts = mappings
      .filter(([, length, , written, kind]) => kind === 0 && length > 0 && length === written)
      .sort((a, b) => a[0] - b[0]);
    this.#lines = [0, ...Array.from(text.matchAll(/\n/g), ({ index }) => index + 1)];
  }

  /** The offset of a generated range in the component, `ambiguous` if it has several, or nothing
   * if a part of it was not written. */
  at(start: number, end: number): number | "ambiguous" | undefined {
    const next = countUpTo(this.#parts, start, ([from]) => from);
    const found = new Set<number>();
    // Parts do not overlap, except where the generated text has two origins.
    for (const [from, length, written] of this.#parts.slice(Math.max(next - 2, 0), next)) {
      if (end <= from + length) found.add(written + start - from);
    }
    if (found.size > 1) return "ambiguous";
    const [origin] = found;
    const token = this.#generated.slice(start, end);
    return origin !== undefined && this.#text.startsWith(token, origin) ? origin : undefined;
  }

  /** The SCIP range between two offsets of the component. */
  range(start: number, end: number): number[] {
    const [line, column] = this.#position(start);
    const [lastLine, lastColumn] = this.#position(end);
    return line === lastLine ? [line, column, lastColumn] : [line, column, lastLine, lastColumn];
  }

  #position(offset: number): [number, number] {
    const line = countUpTo(this.#lines, offset, (start) => start) - 1;
    return [line, offset - this.#lines[line]!];
  }
}

/** How many of the sorted items are not above a limit. */
function countUpTo<T>(items: readonly T[], limit: number, value: (item: T) => number): number {
  let low = 0;
  let high = items.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (value(items[middle]!) <= limit) low = middle + 1;
    else high = middle;
  }
  return low;
}
