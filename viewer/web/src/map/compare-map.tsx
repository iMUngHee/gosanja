import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { MapScene } from "../../bindings/gosanja_map.js";
import type { CompareEdge, CompareModule } from "../../bindings/gosanja_web.js";
import {
  backingSize,
  geometryBounds,
  measureCardWidths,
  paintMap,
  returningEdges,
} from "./map-painter.ts";
import type { MapGeometry, MapItem } from "./map-painter.ts";
import { compareCodePoints, directionLabel } from "../data/compare/labels.ts";

type Bindings = typeof import("../../bindings/gosanja_map.js");
type MapSize = { width: number; height: number };
type Scene = {
  map: MapScene;
  geometry: MapGeometry;
  edges: readonly CompareEdge[];
  minimum: number;
  kinds: Bindings["MapSelection"];
};
let loading: Promise<Bindings> | undefined;
const cardsPerRow = 5;
type DirectionHit = { ids: readonly number[]; hidden: number };
type CanvasHit = { card: number } | { directions: DirectionHit };
const noDirections: DirectionHit = { ids: [], hidden: 0 };

function moduleGroups(modules: readonly CompareModule[]) {
  const grouped = new Map<number, Map<string, CompareModule[]>>();
  for (const module of modules) {
    let layer = grouped.get(module.layer);
    if (!layer) grouped.set(module.layer, (layer = new Map()));
    const cluster = layer.get(module.cluster);
    if (cluster) cluster.push(module);
    else layer.set(module.cluster, [module]);
  }
  return [...grouped.entries()]
    .sort(([a], [b]) => a - b)
    .flatMap(([, layer]) =>
      [...layer.entries()]
        .sort(([a], [b]) => compareCodePoints(a, b))
        .map(([, cluster]) =>
          cluster.sort((a, b) => a.order - b.order || a.id - b.id),
        ),
    );
}

type CompareMapLabels = {
  changedDirection: string;
  closeSharedDirections: string;
  directionCount: (count: number) => string;
  fitMap: string;
  hiddenDirections: string;
  incomingDirections: string;
  map: string;
  mapLabelHelp: string;
  mapLegend: string;
  mapUnavailable: string;
  minimumReferences: string;
  moduleGroups: string;
  omittedMapLabels: (count: number) => string;
  outgoingDirections: string;
  selectedDirectionHidden: string;
  selectedMapCount: string;
  sharedDirections: string;
  shortFitMap: string;
  shortMapLegend: string;
  shortMinimumReferences: string;
  unchangedDirection: string;
  zoomIn: string;
  zoomOut: string;
};

export function CompareMap({
  labels,
  number,
  modules,
  edges,
  activeModule,
  activeEdge,
  theme,
  wide,
  onModule,
  onEdge,
}: {
  labels: CompareMapLabels;
  number: Intl.NumberFormat;
  modules: CompareModule[];
  edges: CompareEdge[];
  activeModule?: number;
  activeEdge?: CompareEdge;
  theme: string;
  wide: boolean;
  onModule: (id: number) => void;
  onEdge: (edge: CompareEdge) => void;
}) {
  const [scene, setScene] = useState<Scene>();
  const activeMap = useRef<MapScene | undefined>(undefined);
  const [failed, setFailed] = useState(false);
  const [viewport, setViewport] = useState<MapSize>({ width: 1, height: 1 });
  const [overviewViewport, setOverviewViewport] = useState<MapSize>();
  const [dpr, setDpr] = useState(() => devicePixelRatio);
  const [zoom, setZoom] = useState<number>();
  const [omittedLabels, setOmittedLabels] = useState(0);
  const [minimumReferences, setMinimumReferences] = useState(1);
  const [hovered, setHovered] = useState(noDirections);
  const [picked, setPicked] = useState(noDirections);
  const pickedList = useRef<HTMLElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const overviewFrame = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const pointer = useRef<{ x: number; y: number } | undefined>(undefined);
  const wheelAnchor = useRef<
    | {
        x: number;
        y: number;
        worldX: number;
        worldY: number;
      }
    | undefined
  >(undefined);
  const moduleById = useMemo(
    () => new Map(modules.map((module) => [module.id, module])),
    [modules],
  );
  const maxReferences = edges.reduce(
    (maximum, { counts }) => Math.max(maximum, ...counts),
    1,
  );
  const strength = Math.min(minimumReferences, maxReferences);
  const hidden = useMemo(
    () =>
      new Set(
        edges.flatMap(({ counts }, id) =>
          Math.max(...counts) < strength ? [id] : [],
        ),
      ),
    [edges, strength],
  );
  const visibleEdges = useMemo(
    () => edges.filter((_, id) => !hidden.has(id)),
    [edges, hidden],
  );
  useEffect(() => {
    let alive = true;
    let map: MapScene | undefined;
    setFailed(false);
    setScene(undefined);
    setZoom(undefined);
    setOmittedLabels(0);
    setHovered(noDirections);
    setPicked(noDirections);
    if (modules.length === 0) return;
    loading ??= import("../../bindings/gosanja_map.js")
      .then(async (bindings) => {
        await bindings.default();
        return bindings;
      })
      .catch((error: unknown) => {
        loading = undefined;
        throw error;
      });
    void loading
      .then((bindings) => {
        if (!alive) return;
        const minimum = bindings.label_minimum_zoom();
        let nextRank = 0;
        const rows = moduleGroups(modules).flatMap((group) => {
          const rank = nextRank;
          const count = Math.ceil(group.length / cardsPerRow);
          const cards = Math.ceil(group.length / count);
          nextRank += count;
          return group.map(({ id, path, cluster }, i) => ({
            id,
            rank: rank + Math.floor(i / cards),
            ordinal: i % cards,
            label: (path.startsWith(cluster + "/")
              ? path.slice(cluster.length + 1)
              : path
            ).replace(/^src\//, ""),
          }));
        });
        const measure = document.createElement("canvas").getContext("2d");
        const font = getComputedStyle(document.documentElement)
          .getPropertyValue("--mono")
          .trim();
        const widths = measure
          ? measureCardWidths(
              measure,
              rows.map(({ label }) => label),
              minimum,
              font,
            )
          : [];
        map = new bindings.MapScene({
          revision: 1,
          readable: true,
          bundled: true,
          top_down: true,
          nodes: rows.map((node, index) => ({
            ...node,
            width: widths[index],
          })),
          edges: edges.map(({ from, to }, id) => ({
            id,
            source: from,
            target: to,
            label: "",
          })),
        });
        const packed = map.take_packed();
        if (!packed) throw new Error("Missing module map geometry");
        try {
          const { edges: routes, points } = packed;
          activeMap.current = map;
          setScene({
            map,
            minimum,
            kinds: bindings.MapSelection,
            edges,
            geometry: {
              nodes: packed.nodes,
              cards: packed.cards,
              edges: routes,
              points,
              edge_label_positions: packed.edge_label_positions,
              node_labels: packed.node_labels,
              edge_labels: packed.edge_labels,
              shared_corridors: packed.shared_corridors,
              dashed_edges: returningEdges(routes, points),
              muted_edges: new Set(
                edges.flatMap(({ counts }, id) =>
                  counts[0] === counts[1] ? [id] : [],
                ),
              ),
            },
          });
        } finally {
          packed.free();
        }
      })
      .catch(() => {
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
      if (activeMap.current === map) activeMap.current = undefined;
      map?.free();
    };
  }, [modules, edges]);
  useEffect(() => {
    if (scene && scene.map === activeMap.current)
      scene.map.set_hidden_edges(Uint32Array.from(hidden));
  }, [scene, hidden]);
  useEffect(() => setPicked(noDirections), [hidden]);
  useEffect(() => {
    if (picked.ids.length > 1)
      pickedList.current?.querySelector("button")?.focus();
  }, [picked]);
  useEffect(() => {
    const area = host.current;
    const overview = overviewFrame.current;
    if (!area) return;
    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const { width, height } = area.getBoundingClientRect();
        if (width > 0 && height > 0)
          setViewport((prior) =>
            prior.width === width && prior.height === height
              ? prior
              : { width, height },
          );
        if (!overview) return;
        const size = overview.getBoundingClientRect();
        if (size.width > 0 && size.height > 0)
          setOverviewViewport((prior) =>
            prior?.width === size.width && prior.height === size.height
              ? prior
              : { width: size.width, height: size.height },
          );
      });
    });
    observer.observe(area);
    if (overview) observer.observe(overview);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [wide]);
  useEffect(() => {
    const resolution = matchMedia("(resolution: " + dpr + "dppx)");
    const update = () => setDpr(devicePixelRatio);
    resolution.addEventListener("change", update);
    return () => resolution.removeEventListener("change", update);
  }, [dpr]);

  const geometry = useMemo(() => {
    if (!scene) return;
    const packed = scene.geometry.edges;
    const labels: string[] = [];
    for (let i = 0; i < packed.length; i += 5) {
      const [old, next] = scene.edges[packed[i]!]!.counts;
      labels.push(
        old === next ? "" : number.format(old) + " → " + number.format(next),
      );
    }
    return { ...scene.geometry, edge_labels: labels };
  }, [scene, number]);

  const bounds = useMemo(
    () => scene && geometryBounds(scene.geometry),
    [scene],
  );
  const groups = useMemo(() => {
    if (!scene) return [];
    const bands = new Map<string, { y: number; name: string }>();
    const { nodes, cards } = scene.geometry;
    for (let i = 0; i < nodes.length; i += 3) {
      const module = moduleById.get(nodes[i]!);
      if (!module) continue;
      const group = JSON.stringify([module.layer, module.cluster]);
      const y = cards[(i / 3) * 4 + 1]!;
      const band = bands.get(group);
      if (!band || y < band.y) bands.set(group, { y, name: module.cluster });
    }
    const ordered = Array.from(bands, ([group, layout]) => ({
      group,
      ...layout,
    }));
    ordered.sort((a, b) => a.y - b.y);
    return ordered.some(({ name }) => name !== ordered[0]?.name) ? ordered : [];
  }, [scene, moduleById]);
  const marginX = 14;
  const marginY = 42;
  const groupWidth = 110;
  const gutter = wide && groups.length > 0 ? groupWidth + 14 : 0;
  function fit({ width, height }: MapSize) {
    return bounds && scene
      ? Math.max(
          scene.minimum,
          Math.min(
            1,
            (width - gutter - marginX * 2) / (bounds.right - bounds.left),
            (height - marginY - marginX) / (bounds.bottom - bounds.top),
          ),
        )
      : 1;
  }
  const fitted = fit(viewport);
  // A bookmark can restore drawers before the map first measures its viewport.
  const initialViewport = wide ? overviewViewport : viewport;
  const initialScale = initialViewport && fit(initialViewport);
  useLayoutEffect(() => {
    if (
      scene &&
      initialViewport &&
      initialViewport.width > 1 &&
      initialViewport.height > 1
    )
      setZoom((current) => current ?? initialScale);
  }, [scene, initialScale, initialViewport]);
  const scale = zoom ?? initialScale ?? fitted;

  const edgeId = activeEdge
    ? edges.findIndex(
        ({ from, to }) => from === activeEdge.from && to === activeEdge.to,
      )
    : -1;
  const width = bounds
    ? Math.max(
        Math.floor(viewport.width - gutter),
        Math.ceil((bounds.right - bounds.left) * scale + marginX * 2),
      )
    : 1;
  const height = bounds
    ? Math.max(
        Math.floor(viewport.height),
        Math.ceil((bounds.bottom - bounds.top) * scale + marginY + marginX),
      )
    : 1;
  const left = bounds ? marginX - bounds.left * scale : 0;
  const top = bounds ? marginY - bounds.top * scale : 0;
  const captions = useMemo(() => {
    if (!gutter) return [];
    const measure = document.createElement("canvas").getContext("2d");
    if (!measure) return [];
    const style = getComputedStyle(document.documentElement);
    const size = Number.parseFloat(style.fontSize) * 0.75;
    const lineRatio = 1.4;
    const lineHeight = size * lineRatio;
    const family = style.getPropertyValue("--mono").trim();
    measure.font = `${size}px ${family}`;
    const fits = (text: string) =>
      measure.measureText(text).width <= groupWidth;
    const wordBoundary = /(?<=[/ -])/u;
    return groups.map((group, index) => {
      const y = top + group.y * scale;
      const next = groups[index + 1];
      const end = next ? top + next.y * scale : height;
      const space = Math.max(0, end - y - 2);
      const maxLines = Math.floor(space / lineHeight);
      const fontSize = Math.min(size, space / lineRatio);
      const leading = Math.min(lineHeight, space);
      const font = `${fontSize}px/${leading}px ${family}`;
      const caption = { ...group, y, font, space };
      if (!maxLines) return { ...caption, text: "…" };
      const name = group.name.replace(/\s+/gu, " ");
      const lines: string[] = [];
      let line = "";
      let used = 0;
      for (const word of name.split(wordBoundary)) {
        if (!fits(line + word)) {
          if (lines.length + 1 >= maxLines || !fits(word)) break;
          lines.push(line);
          line = "";
        }
        line += word;
        used += word.length;
      }
      if (used < name.length) {
        const words = line.split(wordBoundary);
        const ellipsized = () => words.join("").replace(/[/ -]+$/u, "") + "…";
        while (words.length && !fits(ellipsized())) words.pop();
        line = ellipsized();
      }
      lines.push(line);
      return { ...caption, text: lines.join("\n") };
    });
  }, [gutter, groups, top, height, scale]);
  useLayoutEffect(() => {
    const anchor = wheelAnchor.current;
    const area = host.current;
    if (!anchor || !area) return;
    wheelAnchor.current = undefined;
    area.scrollLeft = gutter + left + anchor.worldX * scale - anchor.x;
    area.scrollTop = top + anchor.worldY * scale - anchor.y;
  }, [gutter, left, top, scale]);
  useEffect(() => {
    const area = host.current;
    if (!area || !scene) return;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) {
        if (!event.deltaY) return;
        const factor = event.deltaY < 0 ? 1.15 : 1 / 1.15;
        const next = Math.max(scene.minimum, Math.min(1.3, scale * factor));
        if (next === scale) return;
        const rect = area.getBoundingClientRect();
        const x = event.clientX - rect.left;
        const y = event.clientY - rect.top;
        wheelAnchor.current = {
          x,
          y,
          worldX: (x + area.scrollLeft - gutter - left) / scale,
          worldY: (y + area.scrollTop - top) / scale,
        };
        setZoom(next);
        return;
      }
      const unit = [1, 16, area.clientHeight][event.deltaMode] ?? 1;
      const horizontal = event.shiftKey && !event.deltaX;
      area.scrollLeft += (horizontal ? event.deltaY : event.deltaX) * unit;
      if (!horizontal) area.scrollTop += event.deltaY * unit;
    };
    area.addEventListener("wheel", wheel, { passive: false });
    return () => area.removeEventListener("wheel", wheel);
  }, [gutter, left, top, scale, scene]);
  const pixels = width * height;
  const drawable = pixels <= 16_000_000;

  useEffect(() => {
    const surface = canvas.current;
    if (!surface || !scene || !geometry || !drawable) return;
    function paint() {
      const context = surface?.getContext("2d");
      if (
        !surface ||
        !context ||
        !scene ||
        !geometry ||
        scene.map !== activeMap.current
      )
        return;
      const size = { width, height };
      const backing = backingSize(
        size,
        Math.min(dpr, Math.sqrt(16_000_000 / pixels)),
      );
      if (surface.width !== backing.width) surface.width = backing.width;
      if (surface.height !== backing.height) surface.height = backing.height;
      const style = getComputedStyle(surface);
      const css = (name: string) => style.getPropertyValue(name).trim();
      const selected: MapItem | undefined =
        edgeId >= 0 && !hidden.has(edgeId)
          ? { kind: "edge", id: edgeId }
          : activeModule === undefined
            ? undefined
            : { kind: "card", id: activeModule };
      const state = scene.map.state();
      scene.map.zoom_at(0, 0, scale / state.zoom);
      const scaled = scene.map.state();
      scene.map.pan(left - scaled.x, top - scaled.y);
      state.free();
      scaled.free();
      const labelCounts = paintMap(
        context,
        size,
        backing,
        { ...geometry, hidden_edges: hidden },
        { x: left, y: top, zoom: scale },
        {
          background: css("--canvas"),
          card: css("--surface"),
          border: css("--line"),
          text: css("--text"),
          edge: css("--source-function"),
          active: css("--indigo"),
          mono: css("--mono"),
        },
        selected,
        hovered.ids.length !== 1 || edgeId >= 0
          ? undefined
          : { kind: "edge", id: hovered.ids[0]! },
      );
      setOmittedLabels(labelCounts.omitted);
    }
    paint();
  }, [
    scene,
    edgeId,
    activeModule,
    bounds,
    geometry,
    drawable,
    scale,
    left,
    top,
    width,
    height,
    pixels,
    dpr,
    theme,
    hovered,
    hidden,
  ]);

  const itemAt = useCallback(
    (x: number, y: number): CanvasHit | undefined => {
      if (!scene || scene.map !== activeMap.current || !canvas.current) return;
      const rect = canvas.current.getBoundingClientRect();
      const { map, kinds } = scene;
      const target: [number, number] = [x - rect.left, y - rect.top];
      map.pick(...target);
      const state = map.state();
      const card = state.selection === kinds.Card ? state.id : undefined;
      state.free();
      if (card !== undefined) return { card };
      const ids = [...map.picked_edges()];
      if (!ids.length || !hidden.size)
        return { directions: { ids, hidden: 0 } };
      map.set_hidden_edges(new Uint32Array());
      try {
        map.pick(...target);
        const unfiltered = map.picked_edges();
        // A closer hidden-only stroke can cover a different connection.
        const hiddenCount = unfiltered.some((id) => ids.includes(id))
          ? unfiltered.filter((id) => hidden.has(id)).length
          : 0;
        return { directions: { ids, hidden: hiddenCount } };
      } finally {
        map.set_hidden_edges(Uint32Array.from(hidden));
      }
    },
    [scene, hidden],
  );

  const updateHover = useCallback(() => {
    const at = pointer.current;
    const hit =
      at && document.elementFromPoint(at.x, at.y) === canvas.current
        ? itemAt(at.x, at.y)
        : undefined;
    const next = hit && "directions" in hit ? hit.directions : noDirections;
    setHovered((prior) =>
      prior.hidden === next.hidden &&
      prior.ids.length === next.ids.length &&
      prior.ids.every((id, i) => id === next.ids[i])
        ? prior
        : next,
    );
  }, [itemAt]);
  useEffect(() => {
    updateHover();
    document.addEventListener("scroll", updateHover, true);
    return () => document.removeEventListener("scroll", updateHover, true);
  }, [updateHover, left, scale]);
  const hoveredDirections = hovered.ids.flatMap((id) =>
    edges[id] && !hidden.has(id) ? [edges[id]!] : [],
  );
  const pickedDirections = picked.ids.flatMap((id) =>
    edges[id] && !hidden.has(id) ? [edges[id]!] : [],
  );
  const incoming =
    activeModule === undefined
      ? []
      : visibleEdges.filter(({ to }) => to === activeModule);
  const outgoing =
    activeModule === undefined
      ? []
      : visibleEdges.filter(({ from }) => from === activeModule);
  const hiddenIn =
    activeModule === undefined
      ? 0
      : edges.filter(({ to }, id) => to === activeModule && hidden.has(id))
          .length;
  const hiddenOut =
    activeModule === undefined
      ? 0
      : edges.filter(({ from }, id) => from === activeModule && hidden.has(id))
          .length;
  const showCounts = (directions: readonly CompareEdge[]) => {
    let old = 0;
    let after = 0;
    for (const { counts } of directions) {
      old += counts[0];
      after += counts[1];
    }
    return number.format(old) + " → " + number.format(after);
  };
  function showHidden(count: number) {
    return count
      ? " · " + labels.hiddenDirections + " " + number.format(count)
      : "";
  }
  function directionList(directions: readonly CompareEdge[]) {
    return (
      <ul>
        {directions.map((edge) => (
          <li key={edge.from + "/" + edge.to}>
            <button
              type="button"
              onClick={() => {
                setPicked(noDirections);
                onEdge(edge);
              }}
            >
              {directionLabel(edge, moduleById)} · {showCounts([edge])}
            </button>
          </li>
        ))}
      </ul>
    );
  }

  return (
    <section className="compare-map" aria-label={labels.map}>
      {wide && (
        <div
          className="compare-map-overview-frame"
          ref={overviewFrame}
          aria-hidden="true"
        />
      )}
      <div className="compare-map-controls map-workspace-controls">
        <button
          className="quiet"
          type="button"
          onClick={() => setZoom(Math.max(scene?.minimum ?? 1, scale / 1.2))}
          aria-label={labels.zoomOut}
        >
          −
        </button>
        <button
          className="quiet"
          type="button"
          aria-label={labels.fitMap}
          onClick={() => setZoom(fitted)}
        >
          {labels.shortFitMap}
        </button>
        <button
          className="quiet"
          type="button"
          onClick={() => setZoom(Math.min(1.3, scale * 1.2))}
          aria-label={labels.zoomIn}
        >
          +
        </button>
        <span className="compare-map-zoom">
          {number.format(Math.round(scale * 100))}%
        </span>
        <label className="compare-map-minimum">
          <span>{labels.shortMinimumReferences}</span>
          <input
            type="range"
            aria-label={labels.minimumReferences}
            min={1}
            max={maxReferences}
            value={strength}
            disabled={maxReferences === 1}
            onInput={(event) =>
              setMinimumReferences(event.currentTarget.valueAsNumber)
            }
          />
          <span>{number.format(strength)}</span>
        </label>
        <details className="map-workspace-legend compare-map-legend">
          <summary aria-label={labels.mapLegend}>
            {labels.shortMapLegend}
          </summary>
          <div className="panel">
            <div data-direction="changed">{labels.changedDirection}</div>
            <div data-direction="unchanged">{labels.unchangedDirection}</div>
            {groups.length > 0 && (
              <ul
                className="compare-map-groups"
                aria-label={labels.moduleGroups}
              >
                {groups.map((group) => (
                  <li key={group.group}>
                    <button
                      type="button"
                      onClick={(event) => {
                        const legend = event.currentTarget.closest("details");
                        if (legend) legend.open = false;
                        const area = host.current;
                        if (area) {
                          area.scrollTop = top + group.y * scale - marginY;
                          area.focus({ preventScroll: true });
                        }
                      }}
                    >
                      {group.name}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </details>
      </div>
      <div
        ref={host}
        className="compare-map-scroll"
        tabIndex={0}
        aria-label={labels.map}
      >
        {scene && drawable && (
          <div
            className="compare-map-sheet"
            style={{ width: `${width + gutter}px`, height: `${height}px` }}
          >
            <canvas
              ref={canvas}
              style={{ marginInlineStart: `${gutter}px`, width: `${width}px` }}
              onClick={(event) => {
                const item = itemAt(event.clientX, event.clientY);
                if (!item) return;
                if ("card" in item) {
                  setPicked(noDirections);
                  onModule(item.card);
                } else {
                  const { directions } = item;
                  const edge =
                    directions.ids.length === 1
                      ? edges[directions.ids[0]!]
                      : undefined;
                  if (edge) {
                    setPicked(noDirections);
                    onEdge(edge);
                  } else setPicked(directions);
                }
              }}
              onPointerMove={(event) => {
                pointer.current = { x: event.clientX, y: event.clientY };
                updateHover();
              }}
              onPointerLeave={() => {
                pointer.current = undefined;
                setHovered(noDirections);
              }}
              data-module-count={modules.length}
              data-change-labels={
                edges.filter(({ counts }) => counts[0] !== counts[1]).length
              }
              aria-hidden="true"
            />
            {captions.map(({ group, name, y, font, space, text }) => (
              <strong
                key={group}
                className="compare-crate-band"
                title={name}
                style={{
                  top: `${y}px`,
                  width: `${groupWidth}px`,
                  maxBlockSize: `${space}px`,
                  font,
                }}
              >
                {text}
              </strong>
            ))}
          </div>
        )}
      </div>
      {pickedDirections.length > 1 && (
        <section
          ref={pickedList}
          className="compare-shared-directions"
          aria-label={labels.sharedDirections}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            setPicked(noDirections);
            host.current?.focus();
          }}
        >
          <strong>
            {labels.sharedDirections} · {number.format(pickedDirections.length)}{" "}
            · {showCounts(pickedDirections)}
            {showHidden(picked.hidden)}
          </strong>
          <button
            type="button"
            onClick={() => {
              setPicked(noDirections);
              host.current?.focus();
            }}
          >
            {labels.closeSharedDirections}
          </button>
          {directionList(pickedDirections)}
        </section>
      )}
      {activeModule !== undefined &&
        (
          [
            ["incoming", labels.incomingDirections, incoming, hiddenIn],
            ["outgoing", labels.outgoingDirections, outgoing, hiddenOut],
          ] as const
        ).map(([position, label, directions, hiddenCount]) => (
          <details
            key={position}
            className="map-workspace-boundary compare-boundary-directions"
            data-direction={position}
          >
            <summary>
              {label} · {number.format(directions.length)} ·{" "}
              {showCounts(directions)}
              {showHidden(hiddenCount)}
            </summary>
            {directionList(directions)}
          </details>
        ))}
      <div className="compare-map-hover">
        {hoveredDirections.length > 0 && (
          <p className="compare-map-count" role="tooltip">
            {(hoveredDirections.length > 1 || hovered.hidden > 0) && (
              <>{labels.directionCount(hoveredDirections.length)} · </>
            )}
            {showCounts(hoveredDirections)}
            {showHidden(hovered.hidden)}
          </p>
        )}
      </div>
      <div className="compare-map-status map-workspace-notices">
        {(failed || !drawable) && <p role="status">{labels.mapUnavailable}</p>}
        {hidden.size > 0 && (
          <p className="compare-map-count">
            {labels.hiddenDirections} · {number.format(hidden.size)}
          </p>
        )}
        {scene && drawable && omittedLabels > 0 && (
          <details className="compare-map-notice">
            <summary>{labels.omittedMapLabels(omittedLabels)}</summary>
            <p>{labels.mapLabelHelp}</p>
          </details>
        )}
      </div>
      {activeEdge && (
        <div className="compare-map-context">
          <p className="compare-map-count">
            {labels.selectedMapCount} · {showCounts([activeEdge])}
          </p>
          {edgeId >= 0 && hidden.has(edgeId) && (
            <p className="compare-map-count">
              {labels.selectedDirectionHidden}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
