import type {
  CompareImpact,
  ComparePage,
  CompareReference,
  CompareRow,
} from "../../bindings/gosanja_web.js";
import type { ByteRange, ReferenceSite, Side } from "./commit-evidence.ts";
import { referenceSiteKey } from "./commit-evidence.ts";
import {
  comparePage,
  type CompareFilter,
  type CompareSend,
} from "./request.ts";

const groups: readonly CompareImpact[] = [
  "publicSurface",
  "moduleDependencies",
  "renameCandidates",
  "internal",
];
const panes = ["map", "changes", "source", "both"] as const;
export type ComparePane = (typeof panes)[number];
export type CompareNavigation = {
  group: CompareImpact;
  module?: number;
  hideTests: boolean;
  hideLines: boolean;
  hideHeld: boolean;
};

type SelectionLocator =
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

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function natural(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function range(value: unknown): value is ByteRange {
  return (
    Array.isArray(value) &&
    value.length === 4 &&
    value.every((part) => natural(part) && part <= 0xffffffff)
  );
}

function sideOf(value: unknown): value is Side {
  return value === "old" || value === "new";
}

function readBookmark(value: string | null): CompareBookmark | undefined {
  if (!value || value.length > 8192) return undefined;
  try {
    const data = record(JSON.parse(value));
    const item = Array.isArray(data.item) ? data.item : [];
    const [kind, from, to] = item;
    const symbol = (value: unknown): value is string | null =>
      value === null || typeof value === "string";
    const locator: SelectionLocator | undefined =
      kind === "edge" && natural(from) && natural(to)
        ? [kind, from, to]
        : kind === "candidate" && natural(from)
          ? [kind, from]
          : kind === "entity" && symbol(from) && symbol(to) && (from || to)
            ? [kind, from, to]
            : undefined;
    const sources = Array.isArray(data.sources)
      ? data.sources.flatMap((source): [Side, string, ByteRange][] => {
          const [side, path, bytes] = Array.isArray(source) ? source : [];
          return sideOf(side) && typeof path === "string" && range(bytes)
            ? [[side, path, bytes]]
            : [];
        })
      : undefined;
    const reference = record(data.reference);
    const targets = record(data.targets);
    return {
      bundle: typeof data.bundle === "string" ? data.bundle : undefined,
      item: locator,
      sources,
      reference:
        sideOf(reference.side) &&
        typeof reference.from === "string" &&
        typeof reference.to === "string" &&
        typeof reference.path === "string" &&
        Array.isArray(reference.roles) &&
        reference.roles.every((role) => typeof role === "string") &&
        range(reference.range)
          ? {
              side: reference.side,
              from: reference.from,
              to: reference.to,
              path: reference.path,
              roles: reference.roles,
              range: reference.range,
            }
          : undefined,
      targets: {
        old: typeof targets.old === "string" ? targets.old : undefined,
        new: typeof targets.new === "string" ? targets.new : undefined,
      },
    };
  } catch {
    return undefined;
  }
}

export function readCompareAddress(query = location.search) {
  const params = new URLSearchParams(query);
  const group = groups.find((value) => value === params.get("compareGroup"));
  const pane = panes.find((value) => value === params.get("comparePane"));
  const rawModule = params.get("compareModule");
  const module =
    rawModule !== null && /^(0|[1-9][0-9]{0,9})$/.test(rawModule)
      ? Number(rawModule)
      : undefined;
  return {
    navigation: {
      group: group ?? "publicSurface",
      module: module !== undefined && module <= 0xffffffff ? module : undefined,
      hideTests: params.has("compareHideTests"),
      hideLines: params.has("compareHideLines"),
      hideHeld: params.has("compareHideHeld"),
    } satisfies CompareNavigation,
    pane: pane ?? "map",
    bookmark: readBookmark(params.get("compareSelection")),
    mapKind:
      params.get("compareMap") === "treemap"
        ? ("treemap" as const)
        : ("map" as const),
  };
}

export function writeCompareAddress(
  navigation: CompareNavigation,
  pane: ComparePane,
  map: "map" | "treemap",
  bookmark: CompareBookmark | undefined,
  receipt: object,
  push: boolean,
) {
  const url = new URL(location.href);
  if (url.searchParams.get("mode") !== "compare") return;
  const site = bookmark?.reference;
  const locator =
    bookmark &&
    JSON.stringify({
      ...bookmark,
      reference: site && {
        side: site.side,
        from: site.from,
        to: site.to,
        roles: site.roles,
        path: site.path,
        range: site.range,
      },
    });
  const keys = {
    compareGroup:
      navigation.group === "publicSurface" ? undefined : navigation.group,
    comparePane: pane === "map" ? undefined : pane,
    compareMap: map === "map" ? undefined : map,
    compareModule: navigation.module,
    compareHideTests: navigation.hideTests ? "1" : undefined,
    compareHideLines: navigation.hideLines ? "1" : undefined,
    compareHideHeld: navigation.hideHeld ? "1" : undefined,
    compareSelection: locator && locator.length <= 8192 ? locator : undefined,
  };
  for (const [name, value] of Object.entries(keys)) {
    if (value === undefined) url.searchParams.delete(name);
    else url.searchParams.set(name, String(value));
  }
  const state = { ...history.state, gosanjaCompare: receipt };
  if (push && url.href !== location.href) history.pushState(state, "", url);
  else history.replaceState(state, "", url);
}
