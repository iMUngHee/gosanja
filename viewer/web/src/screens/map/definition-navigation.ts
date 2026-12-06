import type {
  FileMapParent,
  FileMapView,
  Location,
  MapScope,
} from "../../../bindings/gosanja_web.js";
import type { MapBookmark, Navigation } from "../../data/navigation.ts";

export type DefinitionScope = Extract<MapScope, { kind: "file" }>;
export type DefinitionReferenceTarget = {
  token: string;
  key: string;
  location: Location;
};

type Expansion = {
  collapsed?: string[];
  peers: string[];
  explicitWhole?: boolean;
};

const expansions = new Map<string, Expansion>();
const empty: Expansion = { peers: [] };

export function definitionExpansion(id: string): Expansion {
  return expansions.get(id) ?? empty;
}

export function saveDefinitionExpansion(id: string, expansion: Expansion) {
  expansions.set(id, expansion);
}

export function fileDefinitionScope(
  path: string,
  parent: FileMapParent,
  view: FileMapView,
): DefinitionScope {
  return { kind: "file", path, parent, view };
}

export function definitionAddress(
  scope: DefinitionScope,
  map: Omit<MapBookmark, "scope" | "expanded" | "selection">,
  location: Location,
  hideTests: boolean,
): string {
  const next: Navigation = {
    section: "Structure",
    directory: "",
    route: { kind: "file", path: scope.path },
    offset: 0,
    focus: location,
    hideTests,
    map: { ...map, scope },
  };
  const address = new URL(window.location.href);
  address.searchParams.set("view", JSON.stringify(next));
  return address.href;
}
