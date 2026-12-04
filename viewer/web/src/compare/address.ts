import type { CompareImpact } from "../../bindings/gosanja_web.js";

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
  selection: string | undefined,
  receipt: object,
  push: boolean,
) {
  const url = new URL(location.href);
  if (url.searchParams.get("mode") !== "compare") return;
  const keys = {
    compareGroup:
      navigation.group === "publicSurface" ? undefined : navigation.group,
    comparePane: pane === "map" ? undefined : pane,
    compareMap: map === "map" ? undefined : map,
    compareModule: navigation.module,
    compareHideTests: navigation.hideTests ? "1" : undefined,
    compareHideLines: navigation.hideLines ? "1" : undefined,
    compareHideHeld: navigation.hideHeld ? "1" : undefined,
    compareSelection: selection,
  };
  for (const [name, value] of Object.entries(keys)) {
    if (value === undefined) url.searchParams.delete(name);
    else url.searchParams.set(name, String(value));
  }
  const state = { ...history.state, gosanjaCompare: receipt };
  if (push && url.href !== location.href) history.pushState(state, "", url);
  else history.replaceState(state, "", url);
}
