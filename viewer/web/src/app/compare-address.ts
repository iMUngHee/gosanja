import type {
  CompareImpact,
  PairedChange,
} from "../../bindings/gosanja_web.js";
import type { ByteRange, Side } from "../data/compare/commit-evidence.ts";
import type {
  CompareAddress,
  CompareBookmark,
  CompareNavigation,
  ComparePane,
  PairedBookmark,
  PairedHistoryReceipt,
  PairedRestore,
  SelectionLocator,
} from "../data/compare/navigation.ts";
import type { ComparisonFile } from "../data/compare/input.ts";
import type { SnapshotPair } from "../data/compare/snapshot-pair.ts";
import {
  autoOpenSnapshot,
  remoteSnapshotInput,
  snapshotAddress,
} from "../data/input.ts";
import { navigationLimit } from "../data/navigation.ts";
import { readAddress } from "./address.ts";

const pairedChanges: PairedChange[] = [
  "added",
  "changed",
  "removed",
  "retained",
];

function pairedInputAddress(input: ComparisonFile | SnapshotPair | undefined) {
  if (!input) return;
  if ("url" in input) return { archive: input.url };
  if ("file" in input)
    return input.address ? { archive: input.address } : undefined;
  const old = snapshotAddress(input.snapshots.old.input);
  const current = snapshotAddress(input.snapshots.new.input);
  return old && current
    ? {
        old,
        current,
        oldIdentity: input.snapshots.old.identity,
        currentIdentity: input.snapshots.new.identity,
      }
    : undefined;
}

export function restorePairedAddress(query = location.search): PairedRestore {
  const params = new URLSearchParams(query);
  const encoded = params.get("comparePair");
  const id = record(history.state).gosanjaPair;
  const restored: PairedRestore = { id: natural(id) ? id : undefined };
  if (!encoded || encoded.length > navigationLimit) return restored;
  try {
    const data = record(JSON.parse(encoded));
    if (typeof data.bundle === "string" && /^[a-f0-9]{64}$/.test(data.bundle))
      restored.bundle = data.bundle;
    const saved = record(data.bookmark);
    const selection = record(saved.selection);
    const card = selection.kind === "card";
    const map = {
      ...saved,
      expanded: card
        ? [
            selection.card,
            ...(Array.isArray(saved.expanded) ? saved.expanded : []),
          ]
        : saved.expanded,
      selection:
        selection.kind === "edge"
          ? { kind: "direction", direction: selection.direction }
          : undefined,
    };
    const mapAddress = (focus?: unknown) =>
      readAddress(
        new URLSearchParams({
          view: JSON.stringify({
            section: "Structure",
            route: { kind: "files", directory: "" },
            map,
            focus,
            hideTests: saved.hideTests,
          }),
        }).toString(),
      ).navigation;
    const state = mapAddress();
    const parsed = state?.map;
    if (
      parsed &&
      parsed.scope.kind !== "cycle" &&
      parsed.scope.kind !== "file"
    ) {
      const currentCard = card ? parsed.expanded?.[0] : undefined;
      const edge =
        parsed.selection?.kind === "direction" &&
        parsed.selection.direction.from.kind !== "definition" &&
        parsed.selection.direction.to.kind !== "definition"
          ? parsed.selection.direction
          : undefined;
      const changes: unknown[] = Array.isArray(saved.changes)
        ? saved.changes
        : [];
      const sources: PairedBookmark["sources"] = {};
      const cycle = record(saved.cycle);
      for (const side of ["old", "new"] as const) {
        const source = record(record(saved.sources)[side]);
        if (typeof source.path === "string" && source.path.length > 0)
          sources[side] = {
            path: source.path,
            focus: mapAddress(source.focus)?.focus,
          };
      }
      restored.bookmark = {
        scope: parsed.scope,
        selection:
          currentCard && currentCard.kind !== "definition"
            ? { kind: "card", card: currentCard }
            : edge
              ? { kind: "edge", direction: edge }
              : undefined,
        expanded: (card ? parsed.expanded?.slice(1) : parsed.expanded)?.filter(
          (key) => key.kind !== "definition",
        ),
        hideTests: state?.hideTests,
        roles: parsed.roles,
        minimum: parsed.minimum,
        changes: pairedChanges.filter((change) => changes.includes(change)),
        sources: sources.old || sources.new ? sources : undefined,
        cycle:
          sideOf(cycle.side) && typeof cycle.id === "string"
            ? { side: cycle.side, id: cycle.id }
            : undefined,
      };
    }
    const source = record(data.source);
    const automatic = (value: unknown) =>
      typeof value === "string"
        ? autoOpenSnapshot(value, document.baseURI, location.origin)
        : undefined;
    const archive = automatic(source.archive);
    const old = automatic(source.old);
    const current = automatic(source.current);
    const identity = (value: unknown) =>
      typeof value === "string" && /^[a-f0-9]{64}$/.test(value)
        ? value
        : undefined;
    if (archive) restored.input = { url: archive };
    else if (old && current && identity(source.currentIdentity)) {
      restored.input = {
        snapshots: {
          old: {
            input: remoteSnapshotInput(old, document.baseURI),
            label: old,
            identity: identity(source.oldIdentity),
          },
          new: {
            input: remoteSnapshotInput(current, document.baseURI),
            label: current,
            identity: identity(source.currentIdentity),
          },
        },
      };
    } else restored.needsInput = true;
  } catch {
    restored.needsInput = true;
  }
  return restored;
}

export function writePairedAddress(
  bookmark: PairedBookmark,
  { id, input, bundle }: PairedHistoryReceipt,
  push: boolean,
) {
  const url = new URL(location.href);
  if (url.searchParams.get("mode") !== "compare") return;
  const value = JSON.stringify({
    bookmark,
    source: pairedInputAddress(input),
    bundle,
  });
  if (value.length > navigationLimit) return;
  url.searchParams.set("comparePair", value);
  const state = { ...history.state, gosanjaPair: id };
  if (push && (url.href !== location.href || history.state?.gosanjaPair !== id))
    history.pushState(state, "", url);
  else history.replaceState(state, "", url);
}

const groups: readonly CompareImpact[] = [
  "publicSurface",
  "moduleDependencies",
  "renameCandidates",
  "internal",
];
const panes = ["map", "changes", "source", "both"] as const;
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

export function readCompareAddress(query = location.search): CompareAddress {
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
