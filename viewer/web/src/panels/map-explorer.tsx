import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Button,
  Collection,
  Tree,
  TreeItem,
  TreeItemContent,
} from "react-aria-components";
import type { Key } from "react-aria-components";
import type { Route, Row } from "../../bindings/gosanja_web.js";
import type { Send } from "../data/browser-worker.ts";
import { useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { FileIcon } from "../icons/file-icon.tsx";

type TreeRow = {
  id: string;
  title: string;
  row: Row;
  count?: number;
  children?: TreeRow[];
};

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
  label: string;
  filterLabel: string;
  onPick: (row: Row) => void;
  onEnter: (row: Row) => void;
  rowStatus?: (row: Row) => ReactNode;
}) {
  const { text, formatNumber, messages } = useDisplay();
  const copy = useMapCopy();
  const [filter, setFilter] = useState("");
  const [expanded, setExpanded] = useState<Set<Key>>(new Set());
  const [filterExpansion, setFilterExpansion] = useState<Set<Key>>(new Set());
  const [filtering, setFiltering] = useState(false);
  const [pages, setPages] = useState(new Map<string, TreeRow[]>());
  const loading = useRef(new Set<string>());
  const generation = useRef(0);
  const match = filter.trim().toLocaleLowerCase();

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
      if (typeof id !== "string" || pages.has(id)) continue;
      if (id.startsWith("folder:"))
        void read({ kind: "files", directory: id.slice(7) }, token);
      if (id.startsWith("file:"))
        void read({ kind: "file", path: id.slice(5) }, token);
    }
  }, [expanded, filterExpansion, pages]);

  const root = pages.get("folder:") ?? [];
  function visible(rows: TreeRow[]): TreeRow[] {
    return rows.flatMap((entry) => {
      const children = visible(pages.get(entry.id) ?? []);
      const searchable =
        (entry.row.location?.file ?? "") + " " + entry.title + " " + entry.id;
      return !match ||
        filterExpansion.has(entry.id) ||
        children.length ||
        searchable.toLocaleLowerCase().includes(match)
        ? [{ ...entry, children }]
        : [];
    });
  }

  function renderRow(entry: TreeRow) {
    const folder = entry.row.route?.kind === "files";
    const file = entry.row.route?.kind === "file";
    const definition = entry.row.route?.kind === "entity";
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
        textValue={entry.title}
        aria-label={entry.title}
        hasChildItems={folder || file}
      >
        <TreeItemContent>
          {({ isExpanded }) => (
            <>
              {(folder || file) && (
                <Button
                  slot="chevron"
                  className="map-tree-chevron"
                  aria-label={
                    messages.source === "원문"
                      ? entry.title + (isExpanded ? " 접기" : " 펼치기")
                      : (isExpanded ? "Collapse " : "Expand ") + entry.title
                  }
                >
                  {isExpanded ? "▾" : "▸"}
                </Button>
              )}
              {definition ? (
                <span className="map-tree-definition">
                  {entry.row.badge ? text(entry.row.badge) : "•"}
                </span>
              ) : (
                <FileIcon
                  path={path}
                  directory={folder}
                  expanded={isExpanded}
                />
              )}
              <span className="map-tree-name" title={path}>
                {entry.title}
              </span>
              {rowStatus?.(entry.row)}
              {entry.count !== undefined && (
                <span className="map-tree-count">
                  {formatNumber(entry.count)}
                </span>
              )}
              {(folder || file) && (
                <Button
                  className="map-tree-enter"
                  aria-label={copy.enterRow(entry.title)}
                  onPress={() => onEnter(entry.row)}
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
        if (entry) onEnter(entry.row);
      }}
    >
      <div className="map-panel-title">{label}</div>
      <input
        type="search"
        placeholder={filterLabel}
        aria-label={filterLabel}
        value={filter}
        onChange={(event) => setFilter(event.currentTarget.value)}
      />
      <Tree
        aria-label={label}
        aria-busy={filtering}
        items={treeRows}
        selectionMode="single"
        selectionBehavior="toggle"
        disallowEmptySelection
        selectedKeys={selected ? [routeId(selected)] : []}
        expandedKeys={
          match ? new Set([...expanded, ...filterExpansion]) : expanded
        }
        onExpandedChange={setExpanded}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const id = keys.values().next().value;
          if (id === undefined) return;
          const entry = find(treeRows, id);
          if (entry) onPick(entry.row);
        }}
      >
        {renderRow}
      </Tree>
    </aside>
  );
}
