import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import type { MapScene as Scene } from "../bindings/gosanja_map.js";
import type { StructureMapView } from "../bindings/gosanja_web.js";
import { useDisplay } from "./display-text.js";
import {
  backingSize,
  cardBounds,
  cardsOutside,
  geometryBounds,
  paintMap,
  zoomMultiplier,
} from "./map-painter.js";
import type { Bounds, MapGeometry, MapItem } from "./map-painter.js";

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
  fileCounts: number[];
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
  const formatFiles = useRef(labels.cardFiles);
  formatFiles.current = labels.cardFiles;
  const [pending, setPending] = useState(true);
  const [failure, setFailure] = useState(false);
  const [retry, setRetry] = useState(0);
  const [wide, setWide] = useState(false);
  const [outside, setOutside] = useState(0);
  const [revealClipped, setRevealClipped] = useState(false);
  const [hoveredCard, setHoveredCard] = useState<number>();
  const frame = useRef(0);
  const pendingReveal = useRef(false);
  const pointer = useRef<[number, number] | undefined>(undefined);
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
      if (pointer.current) current.map.pick(...pointer.current);
      const camera = current.map.state();
      try {
        surface.dataset.zoom = String(camera.zoom);
        const cropped = cardsOutside(current.geometry, camera, size);
        setOutside((old) => (old === cropped ? old : cropped));
        const hovered =
          pointer.current && camera.selection === current.kinds.Edge
            ? { kind: "edge" as const, id: camera.id }
            : undefined;
        setHoveredCard(
          pointer.current && camera.selection === current.kinds.Card
            ? camera.id
            : undefined,
        );
        paintMap(
          context,
          size,
          backing,
          {
            ...current.geometry,
            node_details: current.fileCounts.map((count) =>
              formatFiles.current(count),
            ),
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
            active: value("--amber"),
            mono: value("--mono"),
          },
          selected.current,
          hovered,
        );
      } finally {
        camera.free();
      }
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
    const geometry = active.current?.geometry;
    const bounds = geometry && geometryBounds(geometry);
    setRevealClipped(false);
    if (bounds) fitBounds(bounds, true);
  }

  function fitBounds(bounds: Bounds, fromOrigin = false) {
    const current = active.current;
    if (!current || !canvas.current) return;
    const { width, height } = canvas.current.getBoundingClientRect();
    if (width < 1 || height < 1) return;
    const state = current.map.state();
    const preferred = Math.min(
      fromOrigin ? 1.25 : state.zoom,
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
    const offset = (available: number, rendered: number) =>
      fromOrigin
        ? Math.max(14, (available - rendered) / 2)
        : (available - rendered) / 2;
    current.map.pan(
      offset(width, (bounds.right - bounds.left) * fitted.zoom) -
        bounds.left * fitted.zoom -
        fitted.x,
      offset(height, (bounds.bottom - bounds.top) * fitted.zoom) -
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
            const nodes = packed.nodes;
            const files = new Map(
              view.nodes.map(({ node, counts }) => [
                node.id,
                counts.files.shown,
              ]),
            );
            active.current = {
              map,
              minimum: bindings.label_minimum_zoom(),
              kinds: bindings.MapSelection,
              fileCounts: Array.from(
                { length: nodes.length / 3 },
                (_, i) => files.get(nodes[i * 3]) ?? 0,
              ),
              geometry: {
                nodes,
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
        requestAnimationFrame(() => {
          if (alive) fit();
        });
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

  function reveal(allowWiden: boolean) {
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
      const from = cardBounds(current.geometry, edges[edge + 1]);
      const to = cardBounds(current.geometry, edges[edge + 2]);
      if (!from || !to) return;
      const cards = {
        left: Math.min(from.left, to.left),
        top: Math.min(from.top, to.top),
        right: Math.max(from.right, to.right),
        bottom: Math.max(from.bottom, to.bottom),
      };
      const fits = (bounds: Bounds) =>
        (bounds.right - bounds.left) * current.minimum <= width - 28 &&
        (bounds.bottom - bounds.top) * current.minimum <= height - 28;
      if (
        allowWiden &&
        !wide &&
        (cards.right - cards.left) * current.minimum > width - 28 &&
        matchMedia("(min-width: 1001px)").matches
      ) {
        pendingReveal.current = true;
        setWide(true);
        return;
      }
      const route = { ...cards };
      const first = edges[edge + 3] * 2;
      const end = first + edges[edge + 4] * 2;
      for (let i = first; i < end; i += 2) {
        route.left = Math.min(route.left, points[i]);
        route.top = Math.min(route.top, points[i + 1]);
        route.right = Math.max(route.right, points[i]);
        route.bottom = Math.max(route.bottom, points[i + 1]);
      }
      setRevealClipped(allowWiden && !fits(cards));
      fitBounds(fits(route) ? route : cards);
    }
    repaint();
  }

  useLayoutEffect(() => {
    if (!pendingReveal.current || !wide) return;
    pendingReveal.current = false;
    reveal(true);
  }, [wide]);

  useEffect(() => {
    setRevealClipped(false);
    if (selection?.kind === "edge" && !pending) reveal(false);
  }, [selection?.kind, selection?.id, pending]);

  const hoveredName = view.nodes.find(({ node }) => node.id === hoveredCard)
    ?.node.name;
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
          pointer.current = undefined;
          drag.current = { x: event.clientX, y: event.clientY, moved: false };
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          const start = drag.current;
          if (!start) {
            const rect = event.currentTarget.getBoundingClientRect();
            pointer.current = [
              event.clientX - rect.left,
              event.clientY - rect.top,
            ];
            repaint();
            return;
          }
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
        onPointerLeave={() => {
          pointer.current = undefined;
          repaint();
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
      {hoveredName && (
        <p class="structure-card-tooltip" role="tooltip">
          {hoveredName}
        </p>
      )}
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
          <button
            class="quiet"
            disabled={!selection}
            onClick={() => reveal(true)}
          >
            {labels.reveal}
          </button>
          <button
            class="quiet structure-widen"
            aria-pressed={wide}
            onClick={() => setWide(!wide)}
          >
            {labels.widen}
          </button>
        </div>
      )}
      {(revealClipped || !!outside) && (
        <p class="structure-offscreen">
          {revealClipped ? labels.revealClipped : labels.offscreen(outside)}
        </p>
      )}
    </div>
  );
}
