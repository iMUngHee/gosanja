// Join the indexer's value observations to the references in each admitted document.

import { compareBytes } from "../contract.ts";
import type { Range } from "../ranges.ts";
import { compareRange, type IndexedDocument } from "./positions.ts";

export interface RenderSite {
  range: Range;
  symbol: string;
}

export type RenderValues = ReadonlyMap<string, RenderSite[]>;

const compareSite = (a: RenderSite, b: RenderSite) =>
  compareRange(a.range, b.range) || compareBytes(a.symbol, b.symbol);

export function renderSites(sites: RenderSite[], index: IndexedDocument): RenderSite[] {
  const matched = sites.filter(({ range, symbol }) => index.referencesAt(range).has(symbol));
  matched.sort(compareSite);
  return matched.filter((site, i) => {
    const previous = matched[i - 1];
    return previous === undefined || compareSite(previous, site) !== 0;
  });
}
