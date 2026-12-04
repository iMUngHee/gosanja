import type {
  Location,
  Route,
  StructureRole,
  StructureScope,
} from "../bindings/gosanja_web.js";
import { localeFrom } from "./locale.ts";
import type { Locale } from "./locale.ts";

export type StructureBookmark = {
  scope: StructureScope;
  groups: string[];
  edge?: { from: string; to: string };
  site?: number;
  role?: StructureRole;
};

export const structureRoles = [
  "roleless",
  "import",
  "write",
  "read",
  "render",
  "generated",
  "test",
  "forward-definition",
  "unknown",
] as const satisfies readonly StructureRole[];

export const themes = ["Tokyo Night", "Catppuccin", "Dracula"] as const;
export type Theme = (typeof themes)[number];
export type MapDirection = "down" | "right";

export type Navigation = {
  section: "Overview" | "Structure" | "Confidence";
  directory: string;
  route: Route;
  offset: number;
  focus?: Location;
  owner?: Extract<Route, { kind: "entity" | "external" }>;
  parent?: { route: Route; offset: number; focus?: Location };
  site?: {
    route: Extract<Route, { kind: "sites" | "related-sites" }>;
    offset: number;
    total: number;
  };
  hideTests?: boolean;
  target?: string;
  structure?: StructureBookmark;
};

export const navigationLimit = 8192;

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function natural(value: unknown): number | undefined {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0
    ? value
    : undefined;
}

function routeFrom(value: unknown): Route | undefined {
  const data = record(value);
  const { kind, key: rawKey } = data;
  const key = typeof rawKey === "string" ? rawKey : undefined;
  switch (kind) {
    case "overview":
    case "targets":
    case "externals":
    case "flat-files":
      return { kind };
    case "files":
      return typeof data.directory === "string"
        ? { kind, directory: data.directory }
        : undefined;
    case "file":
      return typeof data.path === "string"
        ? { kind, path: data.path }
        : undefined;
    case "entity":
    case "declarations":
    case "collision":
      return key === undefined ? undefined : { kind, key };
    case "entities":
      return {
        kind,
        parent: typeof data.parent === "string" ? data.parent : undefined,
      };
    case "search":
      return typeof data.text === "string"
        ? { kind, text: data.text }
        : undefined;
    case "gaps":
      return {
        kind,
        file: typeof data.file === "string" ? data.file : undefined,
        entity: typeof data.entity === "string" ? data.entity : undefined,
      };
    case "relationships":
    case "related-sites":
      return key === undefined || typeof data.incoming !== "boolean"
        ? undefined
        : { kind, key, incoming: data.incoming };
    case "sites": {
      const id = natural(data.id);
      return id === undefined ? undefined : { kind, id };
    }
    case "outline": {
      if (key === undefined || !Array.isArray(data.path)) return undefined;
      const path = data.path.map(natural);
      return path.every((index) => index !== undefined)
        ? { kind, key, path }
        : undefined;
    }
    case "external": {
      const { manager, name, version } = record(data.package);
      return typeof manager === "string" &&
        typeof name === "string" &&
        typeof version === "string"
        ? { kind, package: { manager, name, version } }
        : undefined;
    }
    default:
      return undefined;
  }
}

function readLocation(value: unknown): Location | undefined {
  const { file, line, column, end, kind } = record(value);
  const row = natural(line);
  if (typeof file !== "string" || row === undefined) return undefined;
  const endLine = Array.isArray(end) ? natural(end[0]) : undefined;
  const endColumn = Array.isArray(end) ? natural(end[1]) : undefined;
  return {
    file,
    line: row,
    column: natural(column),
    end:
      endLine !== undefined && endColumn !== undefined
        ? [endLine, endColumn]
        : undefined,
    kind:
      kind === "definition" || kind === "reference" || kind === "gap"
        ? kind
        : undefined,
  };
}

function structureFrom(value: unknown): StructureBookmark | undefined {
  const saved = record(value);
  const scope = record(saved.scope);
  if (
    !Array.isArray(saved.groups) ||
    !saved.groups.every((entry) => typeof entry === "string")
  )
    return undefined;
  const parsedScope =
    scope.kind === "directory" && typeof scope.path === "string"
      ? { kind: "directory" as const, path: scope.path }
      : scope.kind === "group" && typeof scope.owner === "string"
        ? { kind: "group" as const, owner: scope.owner }
        : undefined;
  if (!parsedScope) return undefined;
  const edge = record(saved.edge);
  const role = structureRoles.find((role) => role === saved.role);
  return {
    scope: parsedScope,
    groups: [...new Set<string>(saved.groups)].sort(),
    edge:
      typeof edge.from === "string" && typeof edge.to === "string"
        ? { from: edge.from, to: edge.to }
        : undefined,
    site: saved.role === undefined || role ? natural(saved.site) : undefined,
    role,
  };
}

export function readAddress(query = location.search) {
  const search = new URLSearchParams(query);
  const theme =
    themes.find((name) => name === search.get("theme")) ?? themes[0];
  let navigation: Navigation | undefined;
  const saved = search.get("view");
  if (saved && saved.length < navigationLimit) {
    try {
      const data = record(JSON.parse(saved));
      const route = routeFrom(data.route);
      const section = data.section;
      if (
        route &&
        (section === "Overview" ||
          section === "Structure" ||
          section === "Confidence")
      ) {
        const site = record(data.site);
        const offset = natural(site.offset);
        const total = natural(site.total);
        const target = record(data.target);
        const owner = routeFrom(data.owner);
        const parent = record(data.parent);
        const parentRoute = routeFrom(parent.route);
        navigation = {
          route,
          section,
          directory: typeof data.directory === "string" ? data.directory : "",
          offset: natural(data.offset) ?? 0,
          focus: readLocation(data.focus),
          owner:
            owner?.kind === "entity" || owner?.kind === "external"
              ? owner
              : undefined,
          parent: parentRoute
            ? {
                route: parentRoute,
                offset: natural(parent.offset) ?? 0,
                focus: readLocation(parent.focus),
              }
            : undefined,
          site:
            (route.kind === "sites" || route.kind === "related-sites") &&
            offset !== undefined &&
            total !== undefined &&
            offset < total
              ? { route, offset, total }
              : undefined,
          hideTests: data.hideTests === true,
          structure: structureFrom(data.structure),
          target:
            typeof data.target === "string"
              ? data.target
              : typeof target.id === "string"
                ? target.id
                : undefined,
        };
      }
    } catch {
      // A malformed bookmark opens the snapshot at its overview.
    }
  }
  const mapDirection: MapDirection =
    search.get("map-direction") === "right" ? "right" : "down";
  return {
    theme,
    navigation,
    mapDirection,
    language: localeFrom(search.get("lang")),
    snapshot: search.get("snapshot") ?? undefined,
  };
}

export function writeLanguage(language: Locale | undefined) {
  const url = new URL(location.href);
  if (language === undefined) url.searchParams.delete("lang");
  else url.searchParams.set("lang", language);
  if (url.href !== location.href) history.replaceState(history.state, "", url);
}

export function writeMapDirection(direction: MapDirection) {
  const url = new URL(location.href);
  if (direction === "right") url.searchParams.set("map-direction", "right");
  else url.searchParams.delete("map-direction");
  if (url.href !== location.href) history.replaceState(history.state, "", url);
}

export function writeAddress(
  theme: Theme,
  snapshot?: string,
  navigation?: Navigation,
  mode: "push" | "replace" = "replace",
  input?: number,
  documentId?: string,
) {
  const url = new URL(location.href);
  if (theme === themes[0]) url.searchParams.delete("theme");
  else url.searchParams.set("theme", theme);
  if (snapshot) url.searchParams.set("snapshot", snapshot);
  else url.searchParams.delete("snapshot");
  if (navigation) url.searchParams.set("view", JSON.stringify(navigation));
  else url.searchParams.delete("view");
  if (
    url.href !== location.href ||
    history.state?.input !== input ||
    history.state?.documentId !== documentId
  ) {
    const state = { input, documentId };
    if (mode === "push") history.pushState(state, "", url);
    else history.replaceState(state, "", url);
  }
}
