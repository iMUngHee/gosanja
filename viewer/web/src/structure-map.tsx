import { useEffect, useRef, useState } from "preact/hooks";
import type { MapScene as Scene } from "../bindings/gosanja_map.js";
import type { StructureMapView } from "../bindings/gosanja_web.js";
import { useDisplay } from "./display-text.js";
import {
  backingSize,
  geometryBounds,
  paintMap,
  zoomMultiplier,
} from "./map-painter.js";
import type { MapGeometry, MapItem } from "./map-painter.js";

type Bindings = typeof import("../bindings/gosanja_map.js");
let loading: Promise<Bindings> | undefined;
function loadMap() {
  loading ??= import("../bindings/gosanja_map.js")
    .then(async (bindings) => {
      await bindings.default();
      return bindings;
    })
    .catch((error: unknown) => {
      loading = undefined;
      throw error;
    });
  return loading;
}

type ActiveScene = {
  map: Scene;
  geometry: MapGeometry;
  minimum: number;
  kinds: Bindings["MapSelection"];
};

export function StructureMap({
  view,
  revision,
  selection,
  onSelect,
  onOpen,
}: {
  view: StructureMapView;
  revision: number;
  selection?: MapItem;
  onSelect: (item: MapItem) => void;
  onOpen: (item: MapItem) => void;
}) {
  const { messages, formatNumber } = useDisplay();
  const labels = messages.structure;
  const canvas = useRef<HTMLCanvasElement>(null);
  const active = useRef<ActiveScene>(undefined);
  const selected = useRef(selection);
  selected.current = selection;
  const format = useRef(formatNumber);
  format.current = formatNumber;
  const [pending, setPending] = useState(true);
  const [failure, setFailure] = useState(false);
  const [retry, setRetry] = useState(0);
  const [wide, setWide] = useState(false);
  const frame = useRef(0);
  const drag = useRef<{ x: number; y: number; moved: boolean } | undefined>(
    undefined,
  );

  function repaint() {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const surface = canvas.current;
      const current = active.current;
      if (!surface || !current) return;
      const { width, height } = surface.getBoundingClientRect();
      if (!width || !height) return;
      const size = { width, height };
      const backing = backingSize(size, devicePixelRatio);
      if (surface.width !== backing.width) surface.width = backing.width;
      if (surface.height !== backing.height) surface.height = backing.height;
      const context = surface.getContext("2d");
      if (!context) return;
      const style = getComputedStyle(surface);
      const value = (name: string) => style.getPropertyValue(name).trim();
      const camera = current.map.state();
      surface.dataset.zoom = String(camera.zoom);
      paintMap(
        context,
        size,
        backing,
        {
          ...current.geometry,
          edge_labels: current.geometry.edge_labels.map((count) =>
            format.current(Number(count)),
          ),
        },
        camera,
        {
          background: value("--canvas"),
          card: value("--surface"),
          border: value("--line"),
          text: value("--text"),
          edge: value("--source-function"),
          active: value("--indigo"),
          mono: value("--mono"),
        },
        selected.current,
      );
      camera.free();
    });
  }

  function zoom(multiplier: number, anchor?: [number, number]) {
    const current = active.current;
    const surface = canvas.current;
    if (!current || !surface) return;
    const state = current.map.state();
    const factor = zoomMultiplier(state.zoom, multiplier, current.minimum);
    state.free();
    const { width, height } = surface.getBoundingClientRect();
    const [x, y] = anchor ?? [width / 2, height / 2];
    current.map.zoom_at(x, y, factor);
    repaint();
  }

  function fit() {
    const current = active.current;
    if (!current || !canvas.current) return;
    const bounds = geometryBounds(current.geometry);
    const { width, height } = canvas.current.getBoundingClientRect();
    if (!bounds || width < 1 || height < 1) return;
    const state = current.map.state();
    const preferred = Math.min(
      1.25,
      (width - 28) / (bounds.right - bounds.left),
      (height - 28) / (bounds.bottom - bounds.top),
    );
    current.map.zoom_at(
      0,
      0,
      zoomMultiplier(state.zoom, preferred / state.zoom, current.minimum),
    );
    state.free();
    const fitted = current.map.state();
    current.map.pan(
      Math.max(14, (width - (bounds.right - bounds.left) * fitted.zoom) / 2) -
        bounds.left * fitted.zoom -
        fitted.x,
      Math.max(14, (height - (bounds.bottom - bounds.top) * fitted.zoom) / 2) -
        bounds.top * fitted.zoom -
        fitted.y,
    );
    fitted.free();
    repaint();
  }

  useEffect(() => {
    let alive = true;
    setPending(true);
    setFailure(false);
    void loadMap()
      .then((bindings) => {
        if (!alive) return;
        const map = new bindings.MapScene({
          revision,
          nodes: view.nodes.map(({ node, rank, ordinal }) => ({
            id: node.id,
            rank,
            ordinal,
            label: node.name,
          })),
          edges: view.edges
            .filter((edge) => !edge.incoming && !edge.outgoing)
            .map((edge) => ({
              id: edge.id,
              source: edge.from,
              target: edge.to,
              label: String(edge.counts.shown),
            })),
        });
        try {
          const packed = map.take_packed();
          if (!packed) throw new Error("Map geometry was not initialized");
          try {
            active.current = {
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
            };
          } finally {
            packed.free();
          }
        } catch (error) {
          map.free();
          throw error;
        }
        setPending(false);
        fit();
      })
      .catch(() => {
        if (!alive) return;
        setPending(false);
        setFailure(true);
      });
    return () => {
      alive = false;
      cancelAnimationFrame(frame.current);
      frame.current = 0;
      active.current?.map.free();
      active.current = undefined;
    };
  }, [view, revision, retry]);

  useEffect(() => {
    const surface = canvas.current;
    if (!surface) return;
    const resize = new ResizeObserver(repaint);
    resize.observe(surface);
    const theme = new MutationObserver(repaint);
    theme.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    let resolution = matchMedia("(resolution: " + devicePixelRatio + "dppx)");
    function changeDpr() {
      resolution.removeEventListener("change", changeDpr);
      resolution = matchMedia("(resolution: " + devicePixelRatio + "dppx)");
      resolution.addEventListener("change", changeDpr);
      repaint();
    }
    resolution.addEventListener("change", changeDpr);
    const wheel = (event: WheelEvent) => {
      if (!active.current) return;
      event.preventDefault();
      const rect = surface.getBoundingClientRect();
      zoom(event.deltaY < 0 ? 1.15 : 1 / 1.15, [
        event.clientX - rect.left,
        event.clientY - rect.top,
      ]);
    };
    surface.addEventListener("wheel", wheel, { passive: false });
    return () => {
      resize.disconnect();
      theme.disconnect();
      resolution.removeEventListener("change", changeDpr);
      surface.removeEventListener("wheel", wheel);
    };
  }, []);

  useEffect(repaint, [selection, formatNumber]);

  function pick(event: MouseEvent) {
    const current = active.current;
    if (!current || !canvas.current) return;
    const rect = canvas.current.getBoundingClientRect();
    current.map.pick(event.clientX - rect.left, event.clientY - rect.top);
    const state = current.map.state();
    const item: MapItem | undefined =
      state.selection === current.kinds.Card
        ? { kind: "card", id: state.id }
        : state.selection === current.kinds.Edge
          ? { kind: "edge", id: state.id }
          : undefined;
    state.free();
    return item;
  }

  function reveal() {
    const current = active.current;
    if (!current || !canvas.current || !selection) return;
    const { width, height } = canvas.current.getBoundingClientRect();
    if (selection.kind === "card") {
      current.map.center_card(selection.id, width, height);
    } else {
      const { edges, points } = current.geometry;
      const edge = edges.findIndex(
        (id, index) => index % 5 === 0 && id === selection.id,
      );
      if (edge === -1) return;
      const first = edges[edge + 3] * 2;
      const last = first + edges[edge + 4] * 2 - 2;
      const state = current.map.state();
      current.map.pan(
        width / 2 - ((points[first] + points[last]) * state.zoom) / 2 - state.x,
        height / 2 -
          ((points[first + 1] + points[last + 1]) * state.zoom) / 2 -
          state.y,
      );
      state.free();
    }
    repaint();
  }

  return (
    <div
      class={wide ? "structure-canvas-host map-wide" : "structure-canvas-host"}
    >
      {pending && (
        <p class="muted" role="status">
          {labels.loading}
        </p>
      )}
      {failure && (
        <p role="alert">
          {labels.sceneFailed}{" "}
          <button class="quiet" onClick={() => setRetry(retry + 1)}>
            {labels.retry}
          </button>
        </p>
      )}
      <canvas
        ref={canvas}
        class="structure-canvas"
        aria-label={labels.map}
        tabIndex={0}
        hidden={!view.nodes.length}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          drag.current = { x: event.clientX, y: event.clientY, moved: false };
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          const start = drag.current;
          if (!start) return;
          const dx = event.clientX - start.x;
          const dy = event.clientY - start.y;
          if (!start.moved && Math.hypot(dx, dy) < 4) return;
          active.current?.map.pan(dx, dy);
          drag.current = { x: event.clientX, y: event.clientY, moved: true };
          repaint();
        }}
        onPointerUp={(event) => {
          const start = drag.current;
          drag.current = undefined;
          if (start?.moved) return;
          const item = pick(event);
          if (item) onSelect(item);
        }}
        onPointerCancel={() => {
          drag.current = undefined;
        }}
        onDblClick={(event) => {
          const item = pick(event);
          if (item?.kind === "card") onOpen(item);
        }}
        onKeyDown={(event) => {
          const delta = {
            ArrowLeft: [32, 0],
            ArrowRight: [-32, 0],
            ArrowUp: [0, 32],
            ArrowDown: [0, -32],
          }[event.key];
          if (delta) {
            event.preventDefault();
            active.current?.map.pan(delta[0], delta[1]);
            repaint();
          }
        }}
      />
      {!!view.nodes.length && (
        <div class="detail-actions structure-map-tools">
          <button
            class="quiet"
            aria-label={labels.zoomIn}
            title={labels.zoomIn}
            onClick={() => zoom(1.25)}
          >
            +
          </button>
          <button
            class="quiet"
            aria-label={labels.zoomOut}
            title={labels.zoomOut}
            onClick={() => zoom(0.8)}
          >
            −
          </button>
          <button class="quiet" onClick={fit}>
            {labels.fit}
          </button>
          <button class="quiet" disabled={!selection} onClick={reveal}>
            {labels.reveal}
          </button>
          <button
            class="quiet"
            aria-pressed={wide}
            onClick={() => setWide(!wide)}
          >
            {labels.widen}
          </button>
        </div>
      )}
    </div>
  );
}
