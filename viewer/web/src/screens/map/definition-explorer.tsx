import { useEffect, useRef, useState } from "react";
import {
  Button,
  Collection,
  Tree,
  TreeItem,
  TreeItemContent,
} from "react-aria-components";
import type { MapDefinition } from "../../../bindings/gosanja_web.js";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";

type Branch = { definition: MapDefinition; children: Branch[] };

export function DefinitionExplorer({
  path,
  outline,
  selected,
  select,
  toggle,
}: {
  path: string;
  outline: MapDefinition[];
  selected?: string;
  select: (definition: MapDefinition) => void;
  toggle: (token: string) => void;
}) {
  const { formatNumber } = useDisplay();
  const copy = useMapCopy();
  const [filter, setFilter] = useState("");
  const tree = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (selected)
      tree.current
        ?.querySelector('[data-selected="true"]')
        ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [selected, outline]);
  const match = filter.trim().toLocaleLowerCase();
  const nodes = new Map<string, Branch>(
    outline.map((definition) => [
      definition.token,
      { definition, children: [] },
    ]),
  );
  const roots: Branch[] = [];
  for (const entry of nodes.values()) {
    const parent =
      entry.definition.parent && nodes.get(entry.definition.parent);
    (parent ? parent.children : roots).push(entry);
  }
  const opened = new Set(
    outline.flatMap((row) =>
      !row.collapsed && nodes.get(row.token)?.children.length
        ? [row.token]
        : [],
    ),
  );
  function visible(branches: Branch[]): Branch[] {
    return branches.flatMap((branch) => {
      const children = visible(branch.children);
      const { name, raw_kind, token } = branch.definition;
      if (match && children.length) opened.add(token);
      if (
        !match ||
        children.length ||
        `${name} ${raw_kind ?? ""}`.toLocaleLowerCase().includes(match)
      )
        return [{ ...branch, children }];
      return [];
    });
  }
  function render(branch: Branch) {
    const { definition, children } = branch;
    return (
      <TreeItem
        id={definition.token}
        textValue={definition.name}
        aria-label={definition.name}
        hasChildItems={children.length > 0}
      >
        <TreeItemContent>
          {({ isExpanded }) => (
            <>
              {children.length > 0 && (
                <Button
                  slot="chevron"
                  className="map-tree-chevron"
                  aria-label={copy.toggleDefinition(
                    definition.name,
                    isExpanded,
                  )}
                >
                  {isExpanded ? "▾" : "▸"}
                </Button>
              )}
              <span className="map-tree-definition">{definition.raw_kind}</span>
              <span className="map-tree-name" title={definition.name}>
                {definition.name}
              </span>
              {definition.hidden_members > 0 && (
                <span
                  className="map-tree-count"
                  aria-label={copy.memberCount(
                    formatNumber(definition.hidden_members),
                  )}
                >
                  {formatNumber(definition.hidden_members)}
                </span>
              )}
            </>
          )}
        </TreeItemContent>
        <Collection items={children}>{render}</Collection>
      </TreeItem>
    );
  }
  const rows = visible(roots);
  return (
    <aside className="map-explorer" aria-label={copy.explorer}>
      <div className="map-panel-title">{copy.explorer}</div>
      <input
        type="search"
        aria-label={copy.filterTree}
        placeholder={copy.filterTree}
        value={filter}
        onChange={(event) => setFilter(event.currentTarget.value)}
      />
      <div className="map-panel-title" title={path}>
        {path.split("/").at(-1)}
      </div>
      <Tree
        ref={tree}
        aria-label={copy.explorer}
        items={rows}
        expandedKeys={opened}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={selected ? [selected] : []}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const token = keys.values().next().value;
          const entry =
            typeof token === "string" ? nodes.get(token) : undefined;
          if (entry) select(entry.definition);
        }}
        onExpandedChange={(next) => {
          if (match) return;
          const changed = [...nodes.keys()].find(
            (token) => next.has(token) !== opened.has(token),
          );
          if (changed) toggle(changed);
        }}
      >
        {render}
      </Tree>
    </aside>
  );
}
