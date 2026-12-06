import type {
  CompareImpact,
  ComparePage,
  CompareReference,
  CompareRow,
  Location,
  MapDirectionKey,
  MapKey,
  MapParentScope,
  PairedChange,
  PairedMapRequest,
  SummaryDirection,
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
import type { ComparisonFile } from "./input.ts";
import type { SnapshotPair } from "./snapshot-pair.ts";

export type PairedSelection =
  { kind: "card"; card: MapKey } | { kind: "edge"; direction: MapDirectionKey };

export type PairedBookmark = {
  scope: MapParentScope;
  policyRule?: string;
  selection?: PairedSelection;
  expanded?: MapKey[];
  hideTests?: boolean;
  summaryTestBasis?: boolean;
  roles?: PairedMapRequest["roles"];
  minimum?: number;
  changes?: PairedChange[];
  sources?: Partial<
    Record<Side, { path: string; focus?: Location; definitionKey?: string }>
  >;
  cycle?: { side: Side; id: string };
  collection?: "added" | "removed";
  directoryEvidence?: boolean;
  diff?: DiffBookmark;
};

export type DiffBookmark = {
  group?: CompareImpact;
  selection?: CompareBookmark;
};

export type PairedHistoryReceipt = {
  id: number;
  input?: ComparisonFile | SnapshotPair;
  bundle: string;
};

export type PairedRestore = Partial<PairedHistoryReceipt> & {
  bookmark?: PairedBookmark;
  needsInput?: boolean;
};

export type PairedHistoryAccess = {
  read: () => PairedRestore;
  write: (
    bookmark: PairedBookmark,
    receipt: PairedHistoryReceipt,
    push: boolean,
  ) => void;
};

export function directoryChangeBookmark(
  row: SummaryDirection,
  hideTests: boolean,
  policyRule?: string,
) {
  const parents = (path: string) => {
    const segments = path.split("/");
    return segments
      .slice(0, -1)
      .map((_, index) => segments.slice(0, index + 1).join("/"));
  };
  const expanded = [...new Set([...parents(row.from), ...parents(row.to)])]
    .filter((path) => row.scope === "." || path.startsWith(row.scope + "/"))
    .map((path) => ({ kind: "directory" as const, path }));
  return {
    scope: { kind: "directory", path: row.scope },
    expanded,
    hideTests,
    policyRule,
    directoryEvidence: true,
    selection: {
      kind: "edge",
      direction: {
        from: { kind: "directory", path: row.from },
        to: { kind: "directory", path: row.to },
      },
    },
  } satisfies PairedBookmark;
}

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
  bookmark?: CompareBookmark;
};
