// What the base index says at a position.

import { type Document, SymbolRole } from "@scip-code/scip";
import { type Range, scipRange } from "../ranges.ts";

export function compareRange(a: Range, b: Range): number {
  return a[0] - b[0] || a[1] - b[1] || a[2] - b[2] || a[3] - b[3];
}

/** Whether `inner` lies within `outer`. */
export function within(inner: Range, outer: Range): boolean {
  const startsAfter = inner[0] > outer[0] || (inner[0] === outer[0] && inner[1] >= outer[1]);
  const endsBefore = inner[2] < outer[2] || (inner[2] === outer[2] && inner[3] <= outer[3]);
  return startsAfter && endsBefore;
}

const isGlobal = (symbol: string): boolean => !symbol.startsWith("local ");

/** One global definition of the base: its symbol, its name range and the extent the index gives
 * it, if any. */
export interface Definition {
  symbol: string;
  name: Range;
  enclosing?: Range;
}

/** What a document of the base index says at positions. */
export class IndexedDocument {
  /** Global definitions by the start of their name, `line:col`. */
  private readonly definitions = new Map<string, Definition[]>();
  /** Global symbols referred to at an exact range, `l:c:l:c`. */
  private readonly references = new Map<string, Set<string>>();
  private readonly reads = new Set<string>();
  /** Exact ranges that refer to a local symbol. */
  private readonly locals = new Set<string>();

  constructor(document: Document) {
    for (const occurrence of document.occurrences) {
      const range = scipRange(occurrence.range);
      if (range === undefined || occurrence.symbol === "") continue;
      const defines = (occurrence.symbolRoles & SymbolRole.Definition) !== 0;
      if (!isGlobal(occurrence.symbol)) {
        if (!defines) this.locals.add(range.join(":"));
        continue;
      }
      if (defines) {
        const key = `${range[0]}:${range[1]}`;
        const sites = this.definitions.get(key) ?? [];
        const enclosing = scipRange(occurrence.enclosingRange);
        // A repeated observation of one site is one site (the engine merges them too).
        const seen = sites.find(
          (site) => site.symbol === occurrence.symbol && compareRange(site.name, range) === 0,
        );
        if (seen === undefined) {
          const definition: Definition = { symbol: occurrence.symbol, name: range };
          if (enclosing !== undefined) definition.enclosing = enclosing;
          sites.push(definition);
        } else if (seen.enclosing === undefined && enclosing !== undefined) {
          seen.enclosing = enclosing;
        }
        this.definitions.set(key, sites);
      } else {
        const key = range.join(":");
        if ((occurrence.symbolRoles & SymbolRole.ReadAccess) !== 0) this.reads.add(key);
        const symbols = this.references.get(key) ?? new Set<string>();
        symbols.add(occurrence.symbol);
        this.references.set(key, symbols);
      }
    }
  }

  /** The one global definition whose name starts at `line`, `col`, or undefined when there is
   * none or several, which would leave an anchor there unresolved. */
  definitionAt(line: number, col: number): Definition | undefined {
    const sites = this.definitions.get(`${line}:${col}`);
    return sites !== undefined && sites.length === 1 ? sites[0] : undefined;
  }

  /** The definitions that definitionAt finds. */
  soleDefinitions(): Definition[] {
    return [...this.definitions.values()].filter((sites) => sites.length === 1).flat();
  }

  /** The global symbols the document defines. */
  definedSymbols(): string[] {
    return [...this.definitions.values()].flatMap((sites) => sites.map((site) => site.symbol));
  }

  /** The global symbols referred to exactly at `range`. */
  referencesAt(range: Range): ReadonlySet<string> {
    return this.references.get(range.join(":")) ?? new Set();
  }

  readsValue(range: Range): boolean {
    return this.reads.has(range.join(":"));
  }

  /** Whether a local symbol is referred to exactly at `range`. */
  refersToLocal(range: Range): boolean {
    return this.locals.has(range.join(":"));
  }
}
