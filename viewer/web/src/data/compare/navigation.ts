import type {
  CompareImpact,
  ComparePage,
  CompareReference,
  CompareRow,
} from "../../../bindings/gosanja_web.js";
import {
  referenceSiteKey,
  type ByteRange,
  type ReferenceSite,
  type Side,
} from "./commit-evidence.ts";
import {
  comparePage,
  type CompareFilter,
  type CompareSend,
} from "./request.ts";

export type ComparePane = "map" | "changes" | "source" | "both";
export type CompareNavigation = {
  group: CompareImpact;
  module?: number;
  hideTests: boolean;
  hideLines: boolean;
  hideHeld: boolean;
};

export type SelectionLocator =
  | ["edge", number, number]
  | ["candidate", number]
  | ["entity", string | null, string | null];
export type CompareBookmark = {
  bundle?: string;
  item?: SelectionLocator;
  sources?: [Side, string, ByteRange][];
  reference?: ReferenceSite;
  targets?: Partial<Record<Side, string>>;
};

export function locateRow(row: CompareRow): SelectionLocator {
  if (row.kind === "edge") return ["edge", row.edge.from, row.edge.to];
  if (row.kind === "candidate") return ["candidate", row.id];
  return ["entity", row.old?.["key"] ?? null, row.new?.["key"] ?? null];
}

export async function resolveCompareBookmark(
  send: CompareSend,
  group: CompareImpact,
  filter: CompareFilter,
  bookmark: CompareBookmark,
  signal: AbortSignal,
): Promise<{ row?: CompareRow; reference?: CompareReference }> {
  if (!bookmark.item) return {};
  const sought = JSON.stringify(bookmark.item);
  let row: CompareRow | undefined;
  let offset: number | undefined = 0;
  do {
    signal.throwIfAborted();
    const page: ComparePage<CompareRow> = await comparePage(
      send,
      { kind: "impact", group },
      filter,
      offset,
      200,
    );
    row = page.items.find((item) => JSON.stringify(locateRow(item)) === sought);
    offset = page.next_offset;
  } while (!row && offset !== undefined);
  if (row?.kind !== "edge" || !bookmark.reference) return { row };
  const { from, to } = row.edge;
  const key = referenceSiteKey(bookmark.reference);
  offset = 0;
  do {
    signal.throwIfAborted();
    const page: ComparePage<CompareReference> = await comparePage(
      send,
      {
        kind: "sites",
        side: bookmark.reference.side,
        from,
        to,
      },
      filter,
      offset,
      200,
    );
    const reference = page.items.find((item) => referenceSiteKey(item) === key);
    if (reference) return { row, reference };
    offset = page.next_offset;
  } while (offset !== undefined);
  return { row };
}

export type CompareAddress = {
  navigation: CompareNavigation;
  pane: ComparePane;
  bookmark?: CompareBookmark;
  mapKind: "map" | "treemap";
};
export type CompareHistoryEntry = { address: CompareAddress; receipt: unknown };
export type CompareHistoryAccess = {
  read: () => CompareHistoryEntry;
  onRestore: (listener: (entry: CompareHistoryEntry) => void) => () => void;
  write: (
    navigation: CompareNavigation,
    pane: ComparePane,
    map: CompareAddress["mapKind"],
    bookmark: CompareBookmark | undefined,
    receipt: object,
    push: boolean,
  ) => void;
};
