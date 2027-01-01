import type {
  Location,
  MapKey,
  MapParentScope,
  MapScope,
  MapSelectionKey,
  Route,
} from "../../bindings/gosanja_web.js";
import { localeFrom } from "../i18n/locale.ts";
import type { Locale } from "../i18n/locale.ts";

import {
  mapRoles,
  navigationLimit,
  structureRoles,
} from "../data/navigation.ts";
import type {
  MapBookmark,
  MapDirection,
  Navigation,
  StructureBookmark,
} from "../data/navigation.js";
import { themes } from "../theme/schemes.ts";
import type { Theme } from "../theme/schemes.js";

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

function mapParentFrom(value: unknown): MapParentScope | undefined {
  const { kind, path, rule, name } = record(value);
  if (kind === "snapshot") return { kind };
  if (kind === "directory" && typeof path === "string") return { kind, path };
  if (
    kind === "policy-module" &&
    typeof rule === "string" &&
    typeof name === "string"
  )
    return { kind, rule, name };
}

function mapKeyFrom(value: unknown): MapKey | undefined {
  const { kind, path, module, name, token } = record(value);
  if (kind === "definition" && definitionToken(token)) return { kind, token };
  if ((kind === "directory" || kind === "file") && typeof path === "string")
    return { kind, path };
  if (kind === "policy-module" && typeof name === "string")
    return { kind, name };
  if (
    kind === "module-directory" &&
    typeof module === "string" &&
    typeof path === "string"
  )
    return { kind, module, path };
}

function definitionToken(value: unknown): value is string {
  return typeof value === "string" && /^d:[A-Za-z0-9_-]{43}$/.test(value);
}

function enclosingMapScope(
  value: unknown,
): Exclude<MapScope, { kind: "file" }> | undefined {
  const data = record(value);
  const parent = mapParentFrom(data.parent);
  return data.kind === "cycle" && typeof data.id === "string" && parent
    ? { kind: "cycle", id: data.id, parent }
    : mapParentFrom(value);
}

function mapSelectionFrom(value: unknown): MapSelectionKey | undefined {
  const {
    kind,
    path,
    key,
    direction,
    rule,
    from: reportFrom,
    to: reportTo,
  } = record(value);
  if (kind === "scope") return { kind };
  if (kind === "boundary") {
    const scope = mapParentFrom(record(value).scope);
    if (scope) return { kind, scope };
  }
  if (kind === "file" && typeof path === "string") return { kind, path };
  if (kind === "definition" && typeof key === "string") return { kind, key };
  if (kind === "definition-group" && typeof key === "string")
    return { kind, key };
  if (
    kind === "policy-direction" &&
    typeof rule === "string" &&
    typeof reportFrom === "string" &&
    typeof reportTo === "string"
  )
    return { kind, rule, from: reportFrom, to: reportTo };
  if (kind === "direction") {
    const edge = record(direction);
    const from = mapKeyFrom(edge.from);
    const to = mapKeyFrom(edge.to);
    if (from && to) return { kind, direction: { from, to } };
  }
}

function mapFrom(value: unknown): MapBookmark | undefined {
  const saved = record(value);
  const data = record(saved.scope);
  let scope: MapScope | undefined = enclosingMapScope(saved.scope);
  if (data.kind === "file" && typeof data.path === "string" && data.path) {
    const parent = enclosingMapScope(data.parent);
    const view = record(data.view);
    if (parent && view.kind === "whole")
      scope = {
        kind: "file",
        path: data.path,
        parent,
        view: { kind: "whole" },
      };
    if (parent && view.kind === "focused" && definitionToken(view.anchor))
      scope = {
        kind: "file",
        path: data.path,
        parent,
        view: { kind: "focused", anchor: view.anchor },
      };
  }
  if (!scope) return;
  const expanded = Array.isArray(saved.expanded)
    ? saved.expanded.map(mapKeyFrom)
    : undefined;
  const roles: unknown[] = Array.isArray(saved.roles) ? saved.roles : [];
  const panels = [
    "overview",
    "source",
    "definitions",
    "outgoing",
    "incoming",
    "gaps",
  ] as const;
  return {
    scope,
    board:
      scope.kind === "snapshot" &&
      Array.isArray(saved.board) &&
      saved.board.every((name: unknown) => typeof name === "string")
        ? [...new Set<string>(saved.board)]
        : undefined,
    policyRule:
      typeof saved.policyRule === "string" && saved.policyRule.length > 0
        ? saved.policyRule
        : undefined,
    selection: mapSelectionFrom(saved.selection),
    expanded:
      scope.kind !== "file" && expanded?.every((entry) => entry !== undefined)
        ? expanded
        : undefined,
    roles: mapRoles.filter((role) => roles.includes(role)),
    minimum: natural(saved.minimum),
    panel: panels.find((panel) => panel === saved.panel),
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
          section: section === "Confidence" ? "Structure" : section,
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
          hideTests: data.hideTests !== false,
          structure: structureFrom(data.structure),
          map:
            section === "Confidence"
              ? { scope: { kind: "snapshot" }, panel: "gaps" }
              : mapFrom(data.map),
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
    summaryPrevious: search.get("summary-previous") ?? undefined,
    summaryLocal: search.get("summary-local") === "1",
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
  leaveComparison = false,
) {
  const url = new URL(location.href);
  const sameInput =
    history.state?.input === input && history.state?.documentId === documentId;
  if (!sameInput && mode === "push") {
    url.searchParams.delete("summary-previous");
    url.searchParams.delete("summary-local");
  }
  if (leaveComparison) {
    url.searchParams.delete("mode");
    for (const name of [...url.searchParams.keys()]) {
      if (name.startsWith("compare")) url.searchParams.delete(name);
    }
  }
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
    const state = {
      input,
      documentId,
      summaryInput: sameInput ? history.state?.summaryInput : undefined,
    };
    if (mode === "push") history.pushState(state, "", url);
    else history.replaceState(state, "", url);
  }
}

export function writeSummaryChoice(input?: number, address?: string) {
  const url = new URL(location.href);
  url.searchParams.delete("summary-previous");
  url.searchParams.delete("summary-local");
  if (address) url.searchParams.set("summary-previous", address);
  else if (input !== undefined) url.searchParams.set("summary-local", "1");
  if (url.href !== location.href || history.state?.summaryInput !== input) {
    history.pushState({ ...history.state, summaryInput: input }, "", url);
  }
}
