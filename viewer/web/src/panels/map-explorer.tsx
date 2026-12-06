import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Button,
  Collection,
  Tree,
  TreeItem,
  TreeItemContent,
} from "react-aria-components";
import type { Key } from "react-aria-components";
import type { MapDefinition, Route, Row } from "../../bindings/gosanja_web.js";
import type { Send } from "../data/browser-worker.ts";
import { useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { useScopeCopy } from "../i18n/scope-copy.ts";
import { FileIcon } from "../icons/file-icon.tsx";
import { AtlasIcon } from "../icons/icons.tsx";

type TreeRow = {
  id: string;
  title: string;
  count?: number;
  children?: TreeRow[];
} & (
  | { row: Row; definition?: undefined }
  | { row?: undefined; definition: MapDefinition }
);

type FileDefinitions = {
  path: string;
  outline?: MapDefinition[];
  selected?: string;
  collapsed?: string[];
  select: (definition: MapDefinition) => void;
  toggle: (token: string) => void;
};

function definitionRows(outline: MapDefinition[] = []) {
  const rows = new Map<string, TreeRow>();
  for (const definition of outline) {
    rows.set(definition.token, {
      id: definition.token,
      title: definition.name,
      definition,
      children: [],
    });
  }
  const roots: TreeRow[] = [];
  for (const row of rows.values()) {
    const parent = row.definition?.parent;
    const siblings = parent ? rows.get(parent)?.children : undefined;
    (siblings ?? roots).push(row);
  }
  return { rows, roots };
}

function routeId(route: Route): string {
  if (route.kind === "files") return "folder:" + route.directory;
  if (route.kind === "file") return "file:" + route.path;
  if (route.kind === "entity") return "definition:" + route.key;
  return JSON.stringify(route);
}

export function MapExplorer({
  send,
  hideTests,
  selected,
  selectedFile,
  fileDefinitions,
  label,
  filterLabel,
  onPick,
  onEnter,
  rowStatus,
}: {
  send: Send;
  hideTests: boolean;
  selected?: Route;
  selectedFile?: string;
  fileDefinitions?: FileDefinitions;
  label: string;
  filterLabel: string;
  onPick: (row: Row) => void;
  onEnter: (row: Row) => void;
  rowStatus?: (row: Row) => ReactNode;
}) {
  const { text, formatNumber } = useDisplay();
  const copy = useMapCopy();
  const scopeCopy = useScopeCopy();
  const [filter, setFilter] = useState("");
  const [expanded, setExpanded] = useState<Set<Key>>(new Set());
  const [filterExpansion, setFilterExpansion] = useState<Set<Key>>(new Set());
  const [filtering, setFiltering] = useState(false);
  const [pages, setPages] = useState(new Map<string, TreeRow[]>());
  const loading = useRef(new Set<string>());
  const generation = useRef(0);
  const match = filter.trim().toLocaleLowerCase();
  const tree = useRef<HTMLDivElement>(null);
  const scrolledFile = useRef<string>(undefined);
  const scopePath = fileDefinitions?.path;
  const scopeId = scopePath === undefined ? undefined : "file:" + scopePath;
  const outline = fileDefinitions?.outline;
  const definitions = useMemo(() => definitionRows(outline), [outline]);

  useEffect(() => {
    if (!scopePath || !scopeId) {
      scrolledFile.current = undefined;
      return;
    }
    scrolledFile.current = undefined;
    const segments = scopePath.split("/");
    const ancestors = segments
      .slice(0, -1)
      .map((_, index) => "folder:" + segments.slice(0, index + 1).join("/"));
    setExpanded((previous) => new Set([...previous, ...ancestors, scopeId]));
  }, [scopeId, scopePath]);

  useEffect(() => {
    if (!scopeId || scopeId === scrolledFile.current) return;
    const row = tree.current?.querySelector(
      `[data-enter-scope="${CSS.escape(scopeId)}"]`,
    );
    if (!row) return;
    row.scrollIntoView({ block: "nearest", inline: "nearest" });
    scrolledFile.current = scopeId;
  }, [scopeId, pages, expanded, filterExpansion]);

  async function read(route: Route, token: number) {
    const id = routeId(route);
    if (loading.current.has(id)) return;
    loading.current.add(id);
    try {
      let offset = 0;
      const rows: TreeRow[] = [];
      do {
        const reply = await send({
          kind: "query",
          query: { route, offset, hide_tests: hideTests, target: undefined },
        });
        if (token !== generation.current || reply.kind !== "result") return;
        for (const row of reply.view.rows) {
          if (
            !row.route ||
            !["files", "file", "entity"].includes(row.route.kind)
          )
            continue;
          const name = text(row.label);
          const detail =
            typeof row.detail === "object" ? row.detail : undefined;
          rows.push({
            id: routeId(row.route),
            title:
              row.route.kind === "entity"
                ? name
                : name.slice(name.lastIndexOf("/") + 1),
            count:
              detail?.id === "directorySummary"
                ? detail.files
                : detail?.id === "fileSummary"
                  ? detail.definitions
                  : row.count,
            row,
          });
        }
        if (reply.view.next === undefined) break;
        offset = reply.view.next;
      } while (token === generation.current);
      if (token === generation.current)
        setPages((previous) => new Map(previous).set(id, rows));
    } catch {
      if (token === generation.current)
        setPages((previous) => new Map(previous).set(id, []));
    } finally {
      if (token === generation.current) loading.current.delete(id);
    }
  }

  useEffect(() => {
    const token = ++generation.current;
    loading.current.clear();
    setPages(new Map());
    void read({ kind: "files", directory: "" }, token);
    return () => {
      generation.current++;
    };
  }, [hideTests, send, text]);

  useEffect(() => {
    const file =
      selected?.kind === "files"
        ? selected.directory
        : selected?.kind === "file"
          ? selected.path
          : (selectedFile ?? "");
    const segments = file.split("/");
    const parentIds = segments
      .slice(0, -1)
      .map((_, index) => "folder:" + segments.slice(0, index + 1).join("/"));
    if (selected?.kind === "entity" && selectedFile)
      parentIds.push("file:" + selectedFile);
    if (parentIds.length > 0)
      setExpanded((previous) => new Set([...previous, ...parentIds]));
  }, [selected, selectedFile]);

  useEffect(() => {
    setFilterExpansion(new Set());
    setFiltering(false);
    if (!match) return;
    let current = true;
    setFiltering(true);
    void (async () => {
      const ancestors = new Set<Key>();
      async function matches(
        route: Route,
        pathFor: (row: Row) => string | undefined,
      ) {
        let offset: number | undefined = 0;
        while (current && offset !== undefined) {
          const reply = await send({
            kind: "query",
            query: { route, offset, hide_tests: hideTests, target: undefined },
          });
          if (!current || reply.kind !== "result") return;
          for (const row of reply.view.rows) {
            const path = pathFor(row);
            if (!path) continue;
            const parts = path.split("/");
            for (let index = 1; index < parts.length; index++)
              ancestors.add("folder:" + parts.slice(0, index).join("/"));
            if (row.route?.kind === "entity") ancestors.add("file:" + path);
          }
          offset = reply.view.next;
        }
      }
      await matches({ kind: "flat-files" }, (row) =>
        row.route?.kind === "file" &&
        row.route.path.toLocaleLowerCase().includes(match)
          ? row.route.path
          : undefined,
      );
      for (const needle of new Set([
        filter.trim(),
        match,
        match[0].toUpperCase() + match.slice(1),
      ]))
        await matches({ kind: "search", text: needle }, (row) =>
          row.route?.kind === "entity" &&
          typeof row.label === "string" &&
          row.label.toLocaleLowerCase().includes(match)
            ? row.location?.file
            : undefined,
        );
      if (current) setFilterExpansion(ancestors);
    })()
      .finally(() => {
        if (current) setFiltering(false);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [filter, match, hideTests, send]);

  useEffect(() => {
    const token = generation.current;
    for (const id of new Set([...expanded, ...filterExpansion])) {
      if (typeof id !== "string" || id === scopeId || pages.has(id)) continue;
      if (id.startsWith("folder:"))
        void read({ kind: "files", directory: id.slice(7) }, token);
      if (id.startsWith("file:"))
        void read({ kind: "file", path: id.slice(5) }, token);
    }
  }, [expanded, filterExpansion, pages, scopeId]);

  const root = pages.get("folder:") ?? [];
  const openDefinitions = new Set<string>();
  const closedDefinitions = fileDefinitions?.collapsed
    ? new Set(fileDefinitions.collapsed)
    : undefined;
  for (const entry of definitions.rows.values()) {
    const definition = entry.definition;
    if (!definition || !entry.children?.length) continue;
    const collapsed = closedDefinitions?.has(entry.id) ?? definition.collapsed;
    if (!collapsed) openDefinitions.add(entry.id);
  }
  for (
    let parent = definitions.rows.get(fileDefinitions?.selected ?? "")
      ?.definition?.parent;
    parent;
    parent = definitions.rows.get(parent)?.definition?.parent
  ) {
    openDefinitions.add(parent);
  }

  function visible(rows: TreeRow[]): TreeRow[] {
    return rows.flatMap((entry) => {
      const children = visible(
        entry.id === scopeId
          ? definitions.roots
          : (entry.children ?? pages.get(entry.id) ?? []),
      );
      if (match && entry.definition && children.length)
        openDefinitions.add(entry.id);
      const searchable =
        (entry.row?.location?.file ?? "") + " " + entry.title + " " + entry.id;
      return !match ||
        filterExpansion.has(entry.id) ||
        children.length ||
        searchable.toLocaleLowerCase().includes(match)
        ? [{ ...entry, children }]
        : [];
    });
  }

  function renderRow(entry: TreeRow) {
    const route = entry.row?.route;
    const folder = route?.kind === "files";
    const file = route?.kind === "file";
    const definition =
      entry.definition !== undefined || route?.kind === "entity";
    const expandable = folder || file || !!entry.children?.length;
    const path = folder
      ? entry.id.slice(7)
      : file
        ? entry.id.slice(5)
        : entry.title;
    return (
      <TreeItem
        id={entry.id}
        data-path={definition ? undefined : path}
        data-folder={folder ? "" : undefined}
        data-enter-scope={folder || file ? entry.id : undefined}
        data-unavailable={entry.row?.scope_gaps?.length ? "" : undefined}
        textValue={entry.title}
        aria-label={entry.title}
        aria-description={entry.row?.scope_gaps
          ?.map((scope) => scopeCopy.status(scope))
          .join(", ")}
        hasChildItems={expandable}
      >
        <TreeItemContent>
          {({ isExpanded }) => (
            <>
              {expandable ? (
                <Button
                  slot="chevron"
                  className="map-tree-chevron"
                  aria-label={copy.toggleDefinition(entry.title, isExpanded)}
                >
                  {isExpanded ? "▾" : "▸"}
                </Button>
              ) : (
                <span className="map-tree-chevron" aria-hidden="true" />
              )}
              {definition ? (
                <span className="map-tree-definition">
                  {entry.definition?.raw_kind ??
                    (entry.row?.badge ? text(entry.row.badge) : "•")}
                </span>
              ) : (
                <FileIcon
                  path={path}
                  directory={folder}
                  expanded={isExpanded}
                  language={entry.row?.recorded_language}
                />
              )}
              <span className="map-tree-name" title={path}>
                {entry.title}
              </span>
              {entry.row && rowStatus?.(entry.row)}
              {entry.row?.scope_gaps?.map((scope) => (
                <span
                  key={`${scope.adapter}=${scope.path}`}
                  className="map-tree-scope-status muted"
                  title={scope.reason}
                >
                  <AtlasIcon name="gap" />
                  {scopeCopy.status(scope)}
                </span>
              ))}
              {entry.definition && entry.definition.hidden_members > 0 ? (
                <span
                  className="map-tree-count"
                  aria-label={copy.memberCount(
                    formatNumber(entry.definition.hidden_members),
                  )}
                >
                  {formatNumber(entry.definition.hidden_members)}
                </span>
              ) : entry.count !== undefined ? (
                <span className="map-tree-count">
                  {formatNumber(entry.count)}
                </span>
              ) : null}
              {(folder || file) && (
                <Button
                  className="map-tree-enter"
                  aria-label={copy.enterRow(entry.title)}
                  onPress={() => {
                    if (entry.row) onEnter(entry.row);
                  }}
                >
                  <span aria-hidden="true">↵</span>
                </Button>
              )}
            </>
          )}
        </TreeItemContent>
        <Collection items={entry.children}>{renderRow}</Collection>
      </TreeItem>
    );
  }

  const treeRows = visible(root);
  function find(rows: TreeRow[], id: Key): TreeRow | undefined {
    for (const row of rows) {
      if (row.id === id) return row;
      const child = row.children && find(row.children, id);
      if (child) return child;
    }
  }
  return (
    <aside
      className="map-explorer"
      aria-label={label}
      onDoubleClick={(event) => {
        const target = event.target;
        if (!(target instanceof Element) || target.closest("button")) return;
        const id =
          target.closest<HTMLElement>("[data-enter-scope]")?.dataset.enterScope;
        if (id === undefined) return;
        const entry = find(treeRows, id);
        if (entry?.row) onEnter(entry.row);
      }}
    >
      <div className="map-panel-title">
        <h2>{label}</h2>
      </div>
      <input
        type="search"
        placeholder={filterLabel}
        aria-label={filterLabel}
        value={filter}
        onChange={(event) => setFilter(event.currentTarget.value)}
      />
      <Tree
        ref={tree}
        aria-label={label}
        aria-busy={filtering}
        items={treeRows}
        selectionMode="single"
        selectionBehavior="toggle"
        disallowEmptySelection
        selectedKeys={
          fileDefinitions?.selected
            ? [fileDefinitions.selected]
            : selected
              ? [routeId(selected)]
              : []
        }
        expandedKeys={
          new Set([...expanded, ...filterExpansion, ...openDefinitions])
        }
        onExpandedChange={(keys) => {
          const changed = [...definitions.rows.keys()].find(
            (token) => keys.has(token) !== openDefinitions.has(token),
          );
          if (changed) {
            if (!match) fileDefinitions?.toggle(changed);
          } else {
            setExpanded(
              new Set(
                [...keys].filter(
                  (id) => typeof id !== "string" || !definitions.rows.has(id),
                ),
              ),
            );
          }
        }}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const id = keys.values().next().value;
          if (id === undefined) return;
          const entry = find(treeRows, id);
          if (entry?.definition) fileDefinitions?.select(entry.definition);
          else if (entry?.row) onPick(entry.row);
        }}
      >
        {renderRow}
      </Tree>
    </aside>
  );
}
