import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { MapScene } from "../../bindings/gosanja_map.js";
import type { CompareEdge, CompareModule } from "../../bindings/gosanja_web.js";
import { backingSize, geometryBounds, paintMap } from "../map-painter.ts";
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
  const [viewport, setViewport] = useState(1);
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
        map = new bindings.MapScene({
          revision: 1,
          nodes: modules.map(({ id, path, layer, order }) => ({
            id,
            rank: layer,
            ordinal: order,
            label: path.split("/").at(-1) ?? path,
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
            minimum: bindings.label_minimum_zoom(),
            kinds: bindings.MapSelection,
            geometry: {
              nodes: packed.nodes,
              cards: packed.cards,
              edges: packed.edges,
              points: packed.points,
              edge_label_positions: packed.edge_label_positions,
              node_labels: packed.node_labels,
              edge_labels: packed.edge_labels,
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
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setViewport(entry.contentRect.width);
    });
    observer.observe(host.current);
    return () => observer.disconnect();
  }, []);

  const bounds = useMemo(
    () => scene && geometryBounds(scene.geometry),
    [scene],
  );
  const fitted =
    bounds && scene
      ? Math.max(
          scene.minimum,
          Math.min(1, (viewport - 28) / (bounds.right - bounds.left)),
        )
      : 1;
  const scale = zoom ?? fitted;
  const edgeId = activeEdge
    ? edges.findIndex(
        ({ from, to }) => from === activeEdge.from && to === activeEdge.to,
      )
    : -1;
  const marginX = 14;
  const marginY = 42;
  const width = bounds
    ? Math.ceil((bounds.right - bounds.left) * scale + marginX * 2)
    : 1;
  const height = bounds
    ? Math.ceil((bounds.bottom - bounds.top) * scale + marginY + 14)
    : 1;
  const left = bounds ? marginX - bounds.left * scale : 0;
  const top = bounds ? marginY - bounds.top * scale : 0;
  const drawable = width * height * devicePixelRatio ** 2 <= 16_000_000;
  const groups = useMemo(() => {
    if (!scene) return [];
    const moduleById = new Map(modules.map((module) => [module.id, module]));
    const bands = new Map<
      number,
      { x: number; width: number; crates: Set<string> }
    >();
    const { nodes, cards } = scene.geometry;
    for (let i = 0; i < nodes.length; i += 3) {
      const module = moduleById.get(nodes[i]!);
      if (!module) continue;
      const rank = nodes[i + 1]!;
      const x = cards[(i / 3) * 4]!;
      const right = x + cards[(i / 3) * 4 + 2]!;
      const band = bands.get(rank);
      if (band) {
        const start = Math.min(band.x, x);
        band.width = Math.max(band.x + band.width, right) - start;
        band.x = start;
        band.crates.add(module.cluster);
      } else
        bands.set(rank, {
          x,
          width: right - x,
          crates: new Set([module.cluster]),
        });
    }
    return Array.from(bands, ([rank, { x, width, crates }]) => ({
      rank,
      x,
      width,
      name: [...crates].sort().join(" · "),
    }));
  }, [scene, modules]);

  useEffect(() => {
    const surface = canvas.current;
    if (!surface || !scene || !bounds || !drawable) return;
    function paint() {
      const dpr = devicePixelRatio;
      const context = surface?.getContext("2d");
      if (!surface || !context || !scene) return;
      const size = { width, height };
      const backing = backingSize(size, dpr);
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
        scene.geometry,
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
        hovered === undefined ? undefined : { kind: "edge", id: hovered },
      );
      setOmittedLabels(labelCounts.omitted);
    }
    paint();
    const resolution = matchMedia("(resolution: " + devicePixelRatio + "dppx)");
    resolution.addEventListener("change", paint, { once: true });
    return () => resolution.removeEventListener("change", paint);
  }, [
    scene,
    edgeId,
    activeModule,
    bounds,
    drawable,
    scale,
    left,
    top,
    width,
    height,
    theme,
    hovered,
  ]);

  function itemAt(event: MouseEvent): MapItem | undefined {
    if (!scene || !canvas.current) return;
    const rect = canvas.current.getBoundingClientRect();
    scene.map.pick(event.clientX - rect.left, event.clientY - rect.top);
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
          {labels.scope}{" "}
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
      {(failed || !drawable) && <p role="status">{labels.mapUnavailable}</p>}
      <div
        ref={host}
        class="compare-map-scroll"
        tabIndex={0}
        aria-label={labels.map}
      >
        {scene && drawable && (
          <div class="compare-map-sheet" style={{ width, height }}>
            <canvas
              ref={canvas}
              style={{ width, height }}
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
                key={group.rank}
                class="compare-crate-band"
                title={group.name}
                style={{
                  left: left + group.x * scale,
                  width: group.width * scale,
                }}
              >
                {group.name}
              </strong>
            ))}
          </div>
        )}
      </div>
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
    </section>
  );
}
