import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type {
  CompareChange,
  CompareModule,
  ComparePage,
  CompareTile,
} from "../../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { compareCodePoints } from "../../data/compare/labels.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import {
  comparePage,
  type CompareFilter,
  type CompareSend,
} from "../../data/compare/request.ts";

type Leaf = {
  label: string;
  name: string;
  weight: number;
  description: string;
  change: CompareChange;
  select: () => void;
};
type Positioned = {
  leaf: Leaf;
  x: number;
  y: number;
  width: number;
  height: number;
};

function layout(
  leaves: Leaf[],
  x: number,
  y: number,
  width: number,
  height: number,
): Positioned[] {
  if (leaves.length === 0) return [];
  if (leaves.length === 1) return [{ leaf: leaves[0]!, x, y, width, height }];
  const sum = leaves.reduce((total, item) => total + item.weight, 0);
  let cut = 1;
  let firstWeight = leaves[0]!.weight;
  while (
    cut < leaves.length - 1 &&
    firstWeight + leaves[cut]!.weight / 2 < sum / 2
  )
    firstWeight += leaves[cut++]!.weight;
  const ratio = firstWeight / sum;
  const a = leaves.slice(0, cut);
  const b = leaves.slice(cut);
  return width * 3 >= height * 2
    ? [
        ...layout(a, x, y, width * ratio, height),
        ...layout(b, x + width * ratio, y, width * (1 - ratio), height),
      ]
    : [
        ...layout(a, x, y, width, height * ratio),
        ...layout(b, x, y + height * ratio, width, height * (1 - ratio)),
      ];
}

function dominant(module: CompareModule): CompareChange {
  const { added, removed, changed, rekeyed } = module.changes;
  const modified = changed + rekeyed;
  if (!Math.max(added, removed, modified)) return "unchanged";
  if (modified >= added && modified >= removed) return "changed";
  return added >= removed ? "added" : "removed";
}

export function CompareTreemap({
  send,
  filter,
  modules,
  selected,
  onModule,
  onTile,
}: {
  send: CompareSend;
  filter: CompareFilter;
  modules: CompareModule[];
  selected?: CompareModule;
  onModule: (id: number) => void;
  onTile: (tile: CompareTile) => void;
}) {
  const { labels, number } = useCompareText();
  const [page, setPage] = useState<ComparePage<CompareTile>>();
  const [offset, setOffset] = useState(0);
  const [problem, setProblem] = useState<Problem>();
  const tiles = useRef<HTMLDivElement>(null);
  const [clipped, setClipped] = useState(0);
  useEffect(() => {
    if (!selected) return;
    let active = true;
    void comparePage(
      send,
      { kind: "treemap", module: selected.id },
      filter,
      offset,
    ).then(
      (next) => {
        if (active)
          setPage((previous) =>
            offset && previous
              ? { ...next, items: [...previous.items, ...next.items] }
              : next,
          );
      },
      (error: unknown) => {
        if (active) setProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      active = false;
    };
  }, [selected, filter, send, offset]);
  const leaves = useMemo(() => {
    const crates = new Map<string, Leaf[]>();
    if (selected) {
      crates.set(
        selected.path,
        (page?.items ?? []).map((tile) => ({
          label: tile.name,
          name: tile.name,
          weight: tile.contains_children ? 0 : Number(tile.weight ?? 0),
          change: tile.change,
          description: tile.weight
            ? number.format(BigInt(tile.weight))
            : labels.unmeasured,
          select: () => onTile(tile),
        })),
      );
    } else {
      for (const module of modules) {
        const lines = Math.max(...module.lines.map(Number));
        const leaf: Leaf = {
          label:
            module.path === module.cluster
              ? module.path
              : module.path
                  .slice(module.cluster.length + 1)
                  .replace(/^src\//, ""),
          name: module.path,
          weight: Math.max(7, Math.sqrt(lines)),
          change: dominant(module),
          description: number.format(lines),
          select: () => onModule(module.id),
        };
        const group = crates.get(module.cluster);
        if (group) group.push(leaf);
        else crates.set(module.cluster, [leaf]);
      }
    }
    return crates;
  }, [modules, selected, page, onModule, onTile, labels, number]);
  const groups = Array.from(leaves, ([name, items]) => ({
    name,
    items,
    measured: items
      .filter((item) => item.weight > 0)
      .sort((a, b) => b.weight - a.weight || compareCodePoints(a.name, b.name)),
  }));
  const unplotted = groups.reduce(
    (count, group) => count + group.items.length - group.measured.length,
    0,
  );
  useLayoutEffect(() => {
    const surface = tiles.current;
    if (!surface) return;
    const update = () => {
      const buttons = [...surface.querySelectorAll("button")];
      setClipped(
        buttons.filter(
          (button) =>
            button.offsetWidth > 0 &&
            (button.scrollWidth > button.clientWidth ||
              button.scrollHeight > button.clientHeight),
        ).length,
      );
    };
    update();
    const resize = new ResizeObserver(update);
    resize.observe(surface);
    return () => resize.disconnect();
  }, [leaves]);
  return (
    <>
      {problem && <ProblemNotice problem={problem} />}
      <ul className="compare-treemap-legend" aria-label={labels.treemapLegend}>
        {(["added", "removed", "changed", "unchanged"] as const).map(
          (change) => (
            <li key={change} data-change={change}>
              {labels[change]}
            </li>
          ),
        )}
      </ul>
      <div className="compare-treemap" ref={tiles} aria-label={labels.treemap}>
        {groups
          .filter(({ measured }) => measured.length > 0)
          .map(({ name, measured }) => (
            <div
              key={name}
              className="compare-treemap-group"
              style={{
                flexGrow: measured.reduce((sum, leaf) => sum + leaf.weight, 0),
              }}
            >
              <strong title={name}>{name}</strong>
              <div className="compare-tiles">
                {layout(measured, 0, 0, 150, 100).map(
                  ({ leaf, x, y, width, height }, i) => {
                    const title = [
                      leaf.name,
                      labels[leaf.change],
                      leaf.description,
                    ].join(" · ");
                    return (
                      <button
                        key={i}
                        type="button"
                        title={title}
                        aria-label={title}
                        tabIndex={-1}
                        data-change={leaf.change}
                        onClick={leaf.select}
                        style={{
                          left: x / 1.5 + "%",
                          top: y + "%",
                          width: width / 1.5 + "%",
                          height: height + "%",
                        }}
                      >
                        {leaf.label}
                      </button>
                    );
                  },
                )}
              </div>
            </div>
          ))}
      </div>
      {clipped > 0 && <p>{labels.treemapOmittedLabels(clipped)}</p>}
      {unplotted > 0 && <p>{labels.treemapUnplotted(unplotted)}</p>}
      <details className="compare-tile-list">
        <summary>{selected?.path ?? labels.allModules}</summary>
        {groups.map(({ name, items }) => (
          <ul key={name}>
            {items.map((leaf, i) => (
              <li key={i}>
                <button type="button" onClick={leaf.select}>
                  <strong>{leaf.name}</strong>
                  <span>
                    {labels[leaf.change]} · {leaf.description}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        ))}
      </details>
      {page?.next_offset !== undefined && (
        <button type="button" onClick={() => setOffset(page.next_offset!)}>
          {labels.displayMore} ·{" "}
          {number.format(page.visibility.matching - page.next_offset)}
        </button>
      )}
    </>
  );
}
