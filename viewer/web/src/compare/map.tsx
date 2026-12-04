import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { MapScene } from "../../bindings/gosanja_map.js";
import type { CompareEdge, CompareModule } from "../../bindings/gosanja_web.js";
import {
  backingSize,
  geometryBounds,
  measureCardWidths,
  paintMap,
} from "../map-painter.ts";
import type { MapGeometry, MapItem } from "../map-painter.ts";
import { useCompareText } from "./messages.ts";

type Bindings = typeof import("../../bindings/gosanja_map.js");
type Scene = {
  map: MapScene;
  geometry: MapGeometry;
  minimum: number;
  kinds: Bindings["MapSelection"];
};
let loading: Promise<Bindings> | undefined;
const rowsPerColumn = 9;
const readableCardHeight = 15;

function fitVertical(geometry: MapGeometry, factor: number): MapGeometry {
  if (factor >= 1) return geometry;
  const cards = geometry.cards.slice();
  for (let i = 0; i < cards.length; i += 4) {
    cards[i + 1]! *= factor;
    cards[i + 3]! *= factor;
  }
  const scaleY = (points: Float64Array) => {
    const scaled = points.slice();
    for (let i = 1; i < scaled.length; i += 2) scaled[i]! *= factor;
    return scaled;
  };
  return {
    ...geometry,
    cards,
    points: scaleY(geometry.points),
    edge_label_positions: scaleY(geometry.edge_label_positions),
  };
}

function columnGroups(modules: readonly CompareModule[]) {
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
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([, cluster]) =>
          cluster.sort((a, b) => a.order - b.order || a.id - b.id),
        ),
    );
}

export function CompareMap({
  modules,
  edges,
  activeModule,
  activeEdge,
  theme,
  onModule,
  onEdge,
}: {
  modules: CompareModule[];
  edges: CompareEdge[];
  activeModule?: number;
  activeEdge?: CompareEdge;
  theme: string;
  onModule: (id: number) => void;
  onEdge: (edge: CompareEdge) => void;
}) {
  const { labels, locale, number } = useCompareText();
  const [scene, setScene] = useState<Scene>();
  const [failed, setFailed] = useState(false);
  const [viewport, setViewport] = useState({ width: 1, height: 1 });
  const [dpr, setDpr] = useState(() => devicePixelRatio);
  const [zoom, setZoom] = useState<number>();
  const [omittedLabels, setOmittedLabels] = useState(0);
  const [hovered, setHovered] = useState<number>();
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let alive = true;
    let map: MapScene | undefined;
    setFailed(false);
    setScene(undefined);
    setZoom(undefined);
    setOmittedLabels(0);
    setHovered(undefined);
    if (modules.length === 0) return;
    const format = new Intl.NumberFormat(locale);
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
        const columns = columnGroups(modules).flatMap((group) => {
          const rank = nextRank;
          const count = Math.ceil(group.length / rowsPerColumn);
          const rows = Math.ceil(group.length / count);
          nextRank += count;
          return group.map(({ id, path, cluster }, i) => ({
            id,
            rank: rank + Math.floor(i / rows),
            ordinal: i % rows,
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
              columns.map(({ label }) => label),
              minimum,
              font,
            )
          : [];
        map = new bindings.MapScene({
          revision: 1,
          readable: true,
          nodes: columns.map((node, index) => ({
            ...node,
            width: widths[index],
          })),
          edges: edges.map(({ from, to, counts }, id) => ({
            id,
            source: from,
            target: to,
            label:
              counts[0] === counts[1]
                ? ""
                : counts.map((count) => format.format(count)).join(" → "),
          })),
        });
        const packed = map.take_packed();
        if (!packed) throw new Error("Missing module map geometry");
        try {
          setScene({
            map,
            minimum,
            kinds: bindings.MapSelection,
            geometry: {
              nodes: packed.nodes,
              cards: packed.cards,
              edges: packed.edges,
              points: packed.points,
              edge_label_positions: packed.edge_label_positions,
              node_labels: packed.node_labels,
              edge_labels: packed.edge_labels,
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
      map?.free();
    };
  }, [modules, edges, locale]);
  useEffect(() => {
    if (!host.current) return;
    let frame = 0;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width <= 0 || height <= 0) return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() =>
        setViewport((prior) =>
          prior.width === width && prior.height === height
            ? prior
            : { width, height },
        ),
      );
    });
    observer.observe(host.current);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, []);
  useEffect(() => {
    const resolution = matchMedia("(resolution: " + dpr + "dppx)");
    const update = () => setDpr(devicePixelRatio);
    resolution.addEventListener("change", update);
    return () => resolution.removeEventListener("change", update);
  }, [dpr]);

  const bounds = useMemo(
    () => scene && geometryBounds(scene.geometry),
    [scene],
  );
  const marginX = 14;
  const marginY = 42;
  const fitted =
    bounds && scene
      ? Math.max(
          scene.minimum,
          Math.min(
            1,
            (viewport.width - marginX * 2) / (bounds.right - bounds.left),
            (viewport.height - marginY - marginX) /
              (bounds.bottom - bounds.top),
          ),
        )
      : 1;
  const scale = zoom ?? fitted;
  const vertical = useMemo(() => {
    if (!scene || !bounds) return 1;
    let smallest = Infinity;
    for (let i = 3; i < scene.geometry.cards.length; i += 4)
      smallest = Math.min(smallest, scene.geometry.cards[i]!);
    return Math.min(
      1,
      Math.max(
        readableCardHeight / (smallest * fitted),
        (viewport.height - marginY - marginX) /
          ((bounds.bottom - bounds.top) * fitted),
      ),
    );
  }, [scene, bounds, fitted, viewport.height]);
  const geometry = useMemo(
    () => scene && fitVertical(scene.geometry, vertical),
    [scene, vertical],
  );
  const edgeId = activeEdge
    ? edges.findIndex(
        ({ from, to }) => from === activeEdge.from && to === activeEdge.to,
      )
    : -1;
  const width = bounds
    ? Math.max(
        Math.floor(viewport.width),
        Math.ceil((bounds.right - bounds.left) * scale + marginX * 2),
      )
    : 1;
  const height = bounds
    ? Math.max(
        Math.floor(viewport.height),
        Math.ceil(
          (bounds.bottom - bounds.top) * scale * vertical + marginY + marginX,
        ),
      )
    : 1;
  const left = bounds ? marginX - bounds.left * scale : 0;
  const top = bounds ? marginY - bounds.top * scale * vertical : 0;
  const pixels = width * height;
  const drawable = pixels <= 16_000_000;
  const groups = useMemo(() => {
    if (!scene) return [];
    const moduleById = new Map(modules.map((module) => [module.id, module]));
    const bands = new Map<string, { x: number; width: number; name: string }>();
    const { nodes, cards } = scene.geometry;
    for (let i = 0; i < nodes.length; i += 3) {
      const module = moduleById.get(nodes[i]!);
      if (!module) continue;
      const group = JSON.stringify([module.layer, module.cluster]);
      const x = cards[(i / 3) * 4]!;
      const right = x + cards[(i / 3) * 4 + 2]!;
      const band = bands.get(group);
      if (band) {
        const start = Math.min(band.x, x);
        band.width = Math.max(band.x + band.width, right) - start;
        band.x = start;
      } else
        bands.set(group, {
          x,
          width: right - x,
          name: module.cluster,
        });
    }
    return Array.from(bands, ([group, layout]) => ({ group, ...layout }));
  }, [scene, modules]);

  useEffect(() => {
    const surface = canvas.current;
    if (!surface || !scene || !geometry || !drawable) return;
    function paint() {
      const context = surface?.getContext("2d");
      if (!surface || !context || !scene || !geometry) return;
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
        edgeId >= 0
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
        geometry,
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
        hovered === undefined || edgeId >= 0
          ? undefined
          : { kind: "edge", id: hovered },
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
  ]);

  function itemAt(event: MouseEvent): MapItem | undefined {
    if (!scene || !canvas.current) return;
    const rect = canvas.current.getBoundingClientRect();
    const y = event.clientY - rect.top;
    scene.map.pick(event.clientX - rect.left, top + (y - top) / vertical);
    const state = scene.map.state();
    const item =
      state.selection === scene.kinds.Card
        ? { kind: "card" as const, id: state.id }
        : state.selection === scene.kinds.Edge
          ? { kind: "edge" as const, id: state.id }
          : undefined;
    state.free();
    return item;
  }
  const hoveredEdge = hovered === undefined ? undefined : edges[hovered];
  const showCounts = (edge: CompareEdge) =>
    edge.counts.map(number.format).join(" → ");

  return (
    <section class="compare-map" aria-label={labels.map}>
      <div class="compare-map-controls">
        <label>
          {labels.moduleScope}{" "}
          <select
            value={activeModule ?? ""}
            onChange={(event) =>
              onModule(
                event.currentTarget.value === ""
                  ? -1
                  : Number(event.currentTarget.value),
              )
            }
          >
            <option value="">{labels.allModules}</option>
            {modules.map(({ id, path }) => (
              <option key={id} value={id}>
                {path}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          onClick={() => setZoom(Math.max(scene?.minimum ?? 1, scale / 1.2))}
          aria-label={labels.zoomOut}
        >
          −
        </button>
        <button type="button" onClick={() => setZoom(undefined)}>
          {labels.fitMap}
        </button>
        <button
          type="button"
          onClick={() => setZoom(Math.min(1.3, scale * 1.2))}
          aria-label={labels.zoomIn}
        >
          +
        </button>
        <span>{number.format(Math.round(scale * 100))}%</span>
      </div>
      <div
        ref={host}
        class="compare-map-scroll"
        tabIndex={0}
        aria-label={labels.map}
      >
        {scene && drawable && (
          <div
            class="compare-map-sheet"
            style={{ width: `${width}px`, height: `${height}px` }}
          >
            <canvas
              ref={canvas}
              onClick={(event) => {
                const item = itemAt(event);
                if (item?.kind === "card") onModule(item.id);
                if (item?.kind === "edge" && edges[item.id])
                  onEdge(edges[item.id]!);
              }}
              onPointerMove={(event) => {
                const item = itemAt(event);
                setHovered(item?.kind === "edge" ? item.id : undefined);
              }}
              onPointerLeave={() => setHovered(undefined)}
              data-module-count={modules.length}
              data-change-labels={
                edges.filter(({ counts }) => counts[0] !== counts[1]).length
              }
              aria-hidden="true"
            />
            {groups.map((group) => (
              <strong
                key={group.group}
                class="compare-crate-band"
                title={group.name}
                style={{
                  left: `${left + group.x * scale}px`,
                  width: `${group.width * scale}px`,
                }}
              >
                {group.name}
              </strong>
            ))}
          </div>
        )}
      </div>
      <div class="compare-map-status">
        {(failed || !drawable) && <p role="status">{labels.mapUnavailable}</p>}
        {hoveredEdge && (
          <p class="compare-map-count" role="tooltip">
            {showCounts(hoveredEdge)}
          </p>
        )}
        {activeEdge && (
          <p class="compare-map-count">
            {labels.selectedMapCount} · {showCounts(activeEdge)}
          </p>
        )}
        {scene && drawable && omittedLabels > 0 && (
          <p class="compare-map-count" role="status">
            {labels.omittedMapLabels(omittedLabels)}
          </p>
        )}
      </div>
    </section>
  );
}
