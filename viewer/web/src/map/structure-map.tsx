import type { MapDirection } from "../data/navigation.js";
import type { ReactNode } from "react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { MapScene as Scene } from "../../bindings/gosanja_map.js";
import type {
  StructureMapView,
  StructureEdge,
} from "../../bindings/gosanja_web.js";
import {
  backingSize,
  cardBounds,
  cardsOutside,
  geometryBounds,
  measureCardWidths,
  paintMap,
  referenceInk,
  returningEdges,
  zoomMultiplier,
} from "./map-painter.js";
import type { Bounds, MapGeometry, MapItem } from "./map-painter.js";

type Bindings = typeof import("../../bindings/gosanja_map.js");
let loading: Promise<Bindings> | undefined;
function loadMap() {
  loading ??= import("../../bindings/gosanja_map.js")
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
  bounds?: Bounds;
  viewport?: { width: number; height: number };
  revealedEdge?: number;
  initialFit: boolean;
  minimum: number;
  kinds: Bindings["MapSelection"];
  fileCounts: number[];
  kindsByEdge: ReadonlyMap<
    number,
    StructureEdge["reference_kinds"][number]["kind"] | "mixed"
  >;
};

type ScrollAxis = { maximum: number; position: number };

type StructureMapLabels = {
  callCount: (count: number) => string;
  callFacts: { absent: string };
  cardFiles: (count: number) => string;
  directionCount: (count: number) => string;
  dismissNoticeAction: string;
  dismissNotices: string;
  fit: string;
  implementationCount: (count: number) => string;
  loading: string;
  map: string;
  mapOptions: string;
  offscreen: (count: number) => string;
  omittedFileCounts: (count: number) => string;
  omittedMapLabels: (count: number) => string;
  references: (count: number) => string;
  relationKinds: Record<
    StructureEdge["reference_kinds"][number]["kind"],
    string
  >;
  retry: string;
  reveal: string;
  revealClipped: string;
  roleMatchedReferences: (count: number) => string;
  sceneFailed: string;
  scrollAcross: string;
  scrollDown: string;
  selectCard: string;
  selectedMapCount: (count: string) => string;
  trunkDirections: string;
  zoomIn: string;
  zoomOut: string;
};

export function StructureMap({
  view,
  revision,
  mapDirection,
  selection,
  hiddenEdges,
  roleMatches,
  roleStatus,
  roleControl,
  labels,
  showCounts,
  formatNumber,
  widthLabels,
  filterIcon,
  zoomControlLabel,
  directionControl,
  action,
  onSelect,
  onTrunk,
  onOpen,
}: {
  view: StructureMapView;
  revision: number;
  mapDirection: MapDirection;
  selection?: MapItem;
  hiddenEdges: ReadonlySet<number>;
  roleMatches?: ReadonlyMap<number, number>;
  roleStatus?: string;
  roleControl: ReactNode;
  labels: StructureMapLabels;
  showCounts: boolean;
  formatNumber: (count: number) => string;
  widthLabels: (count: number) => string[];
  filterIcon: ReactNode;
  zoomControlLabel: string;
  directionControl: ReactNode;
  action: ReactNode;
  onSelect: (item: MapItem) => void;
  onTrunk: (ids: number[]) => void;
  onOpen: (item: MapItem) => void;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const active = useRef<ActiveScene>(undefined);
  const sceneDirection = useRef(mapDirection);
  const selected = useRef(selection);
  selected.current = selection;
  const hidden = useRef(hiddenEdges);
  hidden.current = hiddenEdges;
  const mutedRoleEdges = useMemo(
    () =>
      roleMatches &&
      new Set(
        [...roleMatches].filter(([, count]) => count === 0).map(([id]) => id),
      ),
    [roleMatches],
  );
  const roles = useRef({ matches: roleMatches, muted: mutedRoleEdges });
  roles.current = { matches: roleMatches, muted: mutedRoleEdges };
  const format = useRef(formatNumber);
  format.current = formatNumber;
  const countsVisible = useRef(showCounts);
  countsVisible.current = showCounts;
  const formatFiles = useRef(labels.cardFiles);
  formatFiles.current = labels.cardFiles;
  const [pending, setPending] = useState(true);
  const [failure, setFailure] = useState(false);
  const [retry, setRetry] = useState(0);
  const [outside, setOutside] = useState(0);
  const [scroll, setScroll] = useState<[ScrollAxis, ScrollAxis]>();
  const [omittedLabels, setOmittedLabels] = useState(0);
  const [omittedFiles, setOmittedFiles] = useState(0);
  const [revealClipped, setRevealClipped] = useState(false);
  const [noticesClosed, setNoticesClosed] = useState(false);
  const [optionsOpen, setOptionsOpen] = useState(false);
  const optionsButton = useRef<HTMLButtonElement>(null);
  const [hoveredCard, setHoveredCard] = useState<number>();
  const [hoveredEdge, setHoveredEdge] = useState<number>();
  const [hoveredDirections, setHoveredDirections] = useState<number[]>([]);
  const sharedTooltip = useRef<HTMLDivElement>(null);
  const frame = useRef(0);
  const [zoomLevel, setZoomLevel] = useState(100);
  const [zoomDraft, setZoomDraft] = useState<string>();
  const pointer = useRef<[number, number] | undefined>(undefined);
  const drag = useRef<{ x: number; y: number; moved: boolean } | undefined>(
    undefined,
  );

  function trunkMatches(current: ActiveScene, id: number) {
    if (current.geometry.shared_corridors)
      return [...current.map.picked_edges()];
    const trunk = current.geometry.branches?.get(id)?.trunk;
    if (trunk === undefined) return [];
    return [...current.map.picked_edges()].filter(
      (edge) => current.geometry.branches?.get(edge)?.trunk === trunk,
    );
  }

  function repaint() {
    if (frame.current) return;
    frame.current = requestAnimationFrame(paintFrame);
  }

  function paintFrame() {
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
      setZoomLevel(Math.round(camera.zoom * 100));
      const cropped = cardsOutside(current.geometry, camera, size);
      setOutside((old) => (old === cropped ? old : cropped));
      if (current.bounds) {
        const { left, top, right, bottom } = current.bounds;
        const axis = (
          begin: number,
          end: number,
          translation: number,
          room: number,
        ) => {
          const maximum = Math.max(
            0,
            Math.ceil((end - begin) * camera.zoom - room + 28),
          );
          const offset = Math.round(14 - (begin * camera.zoom + translation));
          return {
            maximum,
            position: Math.max(0, Math.min(maximum, offset)),
          };
        };
        const next = [
          axis(left, right, camera.x, width),
          axis(top, bottom, camera.y, height),
        ] as const;
        setScroll((old) =>
          old?.every(
            (value, index) =>
              value.maximum === next[index].maximum &&
              value.position === next[index].position,
          )
            ? old
            : [...next],
        );
      }
      const edgeHits =
        pointer.current && camera.selection === current.kinds.Edge
          ? trunkMatches(current, camera.id)
          : [];
      const directions = edgeHits.length;
      const cardHover =
        pointer.current && camera.selection === current.kinds.Card
          ? camera.id
          : undefined;
      const hovered =
        pointer.current &&
        camera.selection === current.kinds.Edge &&
        directions < 2
          ? { kind: "edge" as const, id: camera.id }
          : undefined;
      setHoveredDirections((prior) =>
        prior.length === edgeHits.length &&
        prior.every((id, index) => id === edgeHits[index])
          ? prior
          : edgeHits,
      );
      setHoveredCard(cardHover);
      setHoveredEdge(hovered?.id);
      const selection = selected.current;
      const visibleSelection =
        selection?.kind === "edge" && hidden.current.has(selection.id)
          ? undefined
          : selection;
      const mapFocus: MapItem | undefined =
        cardHover !== undefined
          ? { kind: "card", id: cardHover }
          : directions > 0
            ? { kind: "edge", id: camera.id }
            : (hovered ?? visibleSelection);
      const emphasis =
        current.geometry.shared_corridors && mapFocus
          ? {
              routeOpacity: Number(value("--map-unrelated-route-opacity")),
              cardOpacity: Number(value("--map-unrelated-card-opacity")),
              card: mapFocus.kind === "card" ? mapFocus.id : undefined,
              directions: new Set<number>(
                mapFocus.kind === "edge"
                  ? directions > 0
                    ? edgeHits
                    : [mapFocus.id]
                  : [],
              ),
            }
          : undefined;
      if (emphasis?.card !== undefined) {
        const ids = current.geometry.edges;
        for (let index = 0; index < ids.length; index += 5) {
          if (
            !hidden.current?.has(ids[index]) &&
            (ids[index + 1] === emphasis.card ||
              ids[index + 2] === emphasis.card)
          ) {
            emphasis.directions.add(ids[index]);
          }
        }
      }
      const labelCounts = paintMap(
        context,
        size,
        backing,
        {
          ...current.geometry,
          hidden_edges: hidden.current,
          muted_edges: roles.current.muted,
          role_opacity: roles.current.muted
            ? Number(value("--map-role-context-opacity"))
            : undefined,
          edge_colors: new Map(
            Array.from(current.kindsByEdge, ([id, kind]) => [
              id,
              value("--map-kind-" + kind),
            ]),
          ),
          node_details: countsVisible.current
            ? current.fileCounts.map((count) => formatFiles.current(count))
            : undefined,
          edge_labels: current.geometry.edge_labels.map((count, index) =>
            format.current(
              roles.current.matches?.get(current.geometry.edges[index * 5]) ??
                Number(count),
            ),
          ),
        },
        camera,
        {
          background: value("--canvas"),
          card: value("--map-card"),
          border: value("--line"),
          text: value("--text"),
          edge: value("--map-kind-other"),
          mixed: value("--map-kind-mixed"),
          active: value("--amber"),
          mono: value("--mono"),
        },
        visibleSelection,
        hovered,
        emphasis,
      );
      setOmittedLabels(labelCounts.omitted);
      setOmittedFiles(labelCounts.fileCountsOmitted ?? 0);
      if (current.initialFit && !surface.dataset.initialFit) {
        const viewport = current.viewport;
        requestAnimationFrame(() => {
          if (active.current !== current || current.viewport !== viewport)
            return;
          const rect = surface.getBoundingClientRect();
          if (viewport?.width === rect.width && viewport.height === rect.height)
            surface.dataset.initialFit = "complete";
        });
      }
    } finally {
      camera.free();
    }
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
    const bounds = active.current?.bounds;
    setRevealClipped(false);
    if (bounds) fitBounds(bounds, true);
  }

  function commitZoom() {
    const percent = Number(zoomDraft);
    if (zoomDraft !== undefined && Number.isFinite(percent) && percent > 0) {
      const camera = active.current?.map.state();
      if (camera) {
        const factor = percent / (camera.zoom * 100);
        camera.free();
        zoom(factor);
      }
    }
    setZoomDraft(undefined);
  }

  function fitBounds(bounds: Bounds, fromOrigin = false) {
    const current = active.current;
    if (!current || !canvas.current) return;
    const { width, height } = canvas.current.getBoundingClientRect();
    if (width < 1 || height < 1) return;
    canvas.current.removeAttribute("data-initial-fit");
    current.viewport = { width, height };
    const state = current.map.state();
    const preferred = Math.min(
      fromOrigin ? 3.4 : state.zoom,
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
    if (fromOrigin) current.initialFit = true;
    repaint();
  }

  useEffect(() => {
    let alive = true;
    const switched = sceneDirection.current !== mapDirection;
    if (switched) {
      pointer.current = undefined;
      setHoveredCard(undefined);
      setHoveredEdge(undefined);
      setHoveredDirections([]);
    }
    canvas.current?.removeAttribute("data-zoom");
    canvas.current?.removeAttribute("data-initial-fit");
    setPending(true);
    setNoticesClosed(false);
    setFailure(false);
    void loadMap()
      .then(async (bindings) => {
        await document.fonts.load('12px "JetBrains Mono"');
        if (!alive) return;
        const surface = canvas.current;
        const context = surface?.getContext("2d");
        const minimum = bindings.label_minimum_zoom();
        const widths =
          surface && context
            ? measureCardWidths(
                context,
                view.nodes.map(({ node }) => node.name),
                minimum,
                getComputedStyle(surface).getPropertyValue("--mono").trim(),
                view.nodes.map(({ counts }) => widthLabels(counts.files.shown)),
              )
            : [];
        const map = new bindings.MapScene({
          revision,
          readable: true,
          bundled: true,
          top_down: true,
          top_down_layout: "layered",
          layer_direction: mapDirection,
          nodes: view.nodes.map(({ node, rank, ordinal }, index) => ({
            id: node.id,
            rank,
            ordinal,
            label: node.name,
            width: widths[index],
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
          map.set_hidden_edges(Uint32Array.from(hidden.current));
          const packed = map.take_packed();
          if (!packed) throw new Error("Map geometry was not initialized");
          try {
            const nodes = packed.nodes;
            const branches = new Map<
              number,
              { trunk: number; atTarget: boolean }
            >();
            const records = packed.branches;
            for (let i = 0; i < records.length; i += 3)
              branches.set(records[i], {
                trunk: records[i + 1],
                atTarget: records[i + 2] === 1,
              });
            const edges = packed.edges;
            const points = packed.points;
            const geometry = {
              nodes,
              cards: packed.cards,
              edges,
              points,
              edge_label_positions: packed.edge_label_positions,
              node_labels: packed.node_labels,
              edge_labels: packed.edge_labels,
              branches,
              dashed_edges: returningEdges(edges, points, mapDirection),
              linked_edge_labels: true,
              shared_corridors: packed.shared_corridors,
            };
            const files = new Map(
              view.nodes.map(({ node, counts }) => [
                node.id,
                counts.files.shown,
              ]),
            );
            active.current = {
              map,
              bounds: geometryBounds(geometry),
              geometry,
              initialFit: false,
              minimum,
              kinds: bindings.MapSelection,
              kindsByEdge: new Map(
                view.edges.map(({ id, reference_kinds }) => [
                  id,
                  referenceInk(reference_kinds),
                ]),
              ),
              fileCounts: Array.from(
                { length: nodes.length / 3 },
                (_, i) => files.get(nodes[i * 3]) ?? 0,
              ),
            };
          } finally {
            packed.free();
          }
        } catch (error) {
          map.free();
          throw error;
        }
        sceneDirection.current = mapDirection;
        setPending(false);
        fit();
        if (selected.current?.kind === "edge") reveal(false);
        else if (switched && selected.current?.kind === "card")
          reveal(false, true);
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
  }, [view, revision, mapDirection, retry]);

  useEffect(() => {
    const surface = canvas.current;
    if (!surface) return;
    const resize = new ResizeObserver(() => {
      const current = active.current;
      const { width, height } = surface.getBoundingClientRect();
      if (!current || !width || !height) return;
      if (!current.initialFit) {
        fit();
      } else {
        // Compact drawers preserve the camera origin at the same width.
        const previous = current.viewport;
        if (previous?.width === width && previous.height === height) return;
        surface.removeAttribute("data-initial-fit");
        if (previous) {
          const compactDrawer =
            width === previous.width &&
            matchMedia("(max-width: 1000px)").matches;
          current.map.pan(
            (width - previous.width) / 2,
            compactDrawer ? 0 : (height - previous.height) / 2,
          );
        }
        current.viewport = { width, height };
      }
      // Match the new CSS size and backing size before this frame is presented.
      cancelAnimationFrame(frame.current);
      paintFrame();
    });
    resize.observe(surface);
    const theme = new MutationObserver(repaint);
    theme.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "data-palette"],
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
      const current = active.current;
      if (!current) return;
      event.preventDefault();
      const rect = surface.getBoundingClientRect();
      if (event.ctrlKey || event.metaKey) {
        zoom(event.deltaY < 0 ? 1.15 : 1 / 1.15, [
          event.clientX - rect.left,
          event.clientY - rect.top,
        ]);
        return;
      }
      const unit = [1, 16, rect.height][event.deltaMode] ?? 1;
      const dx = event.shiftKey && !event.deltaX ? event.deltaY : event.deltaX;
      current.map.pan(
        -dx * unit,
        event.shiftKey && !event.deltaX ? 0 : -event.deltaY * unit,
      );
      repaint();
    };
    surface.addEventListener("wheel", wheel, { passive: false });
    return () => {
      resize.disconnect();
      theme.disconnect();
      resolution.removeEventListener("change", changeDpr);
      surface.removeEventListener("wheel", wheel);
    };
  }, []);

  useEffect(repaint, [selection, formatNumber, roleMatches, showCounts]);

  useEffect(() => {
    active.current?.map.set_hidden_edges(Uint32Array.from(hiddenEdges));
    repaint();
  }, [hiddenEdges]);

  function pick(event: Pick<MouseEvent, "clientX" | "clientY">) {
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

  function reveal(reportClipping: boolean, onlyIfCardClipped = false) {
    const current = active.current;
    const surface = canvas.current;
    const selection = selected.current;
    if (!current || !surface || !selection) return;
    const { width, height } = surface.getBoundingClientRect();
    if (selection.kind === "card") {
      if (onlyIfCardClipped) {
        const card = cardBounds(current.geometry, selection.id);
        if (!card) return;
        const camera = current.map.state();
        const visible =
          card.left * camera.zoom + camera.x >= 0 &&
          card.top * camera.zoom + camera.y >= 0 &&
          card.right * camera.zoom + camera.x <= width &&
          card.bottom * camera.zoom + camera.y <= height;
        camera.free();
        if (visible) return;
      }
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
      const route = { ...cards };
      const first = edges[edge + 3] * 2;
      const end = first + edges[edge + 4] * 2;
      for (let i = first; i < end; i += 2) {
        route.left = Math.min(route.left, points[i]);
        route.top = Math.min(route.top, points[i + 1]);
        route.right = Math.max(route.right, points[i]);
        route.bottom = Math.max(route.bottom, points[i + 1]);
      }
      current.revealedEdge = selection.id;
      const clipped = !fits(cards);
      if (reportClipping && clipped) setNoticesClosed(false);
      setRevealClipped(reportClipping && clipped);
      fitBounds(clipped ? from : fits(route) ? route : cards);
    }
    repaint();
  }

  useEffect(() => {
    setRevealClipped(false);
    if (
      selection?.kind === "edge" &&
      !pending &&
      active.current?.revealedEdge !== selection.id
    ) {
      reveal(false);
    } else if (active.current && selection?.kind !== "edge") {
      active.current.revealedEdge = undefined;
    }
  }, [selection?.kind, selection?.id, pending]);

  const hoveredName = view.nodes.find(({ node }) => node.id === hoveredCard)
    ?.node.name;
  const hoveredDirection = view.edges.find((edge) => edge.id === hoveredEdge);
  const shownFor = ({ id, counts }: StructureEdge) =>
    roleMatches?.get(id) ?? counts.shown;
  const hoveredDescription =
    hoveredDirection &&
    [
      roleMatches && labels.roleMatchedReferences(shownFor(hoveredDirection)),
      labels.references(hoveredDirection.counts.shown) +
        " (" +
        hoveredDirection.reference_kinds
          .filter(({ counts }) => counts.shown > 0)
          .map(
            ({ kind, counts }) =>
              labels.relationKinds[kind] + " " + formatNumber(counts.shown),
          )
          .join(", ") +
        ")",
      view.call_facts.observed_call_rows
        ? labels.callCount(hoveredDirection.independent_facts.calls.shown)
        : labels.callFacts.absent,
      labels.implementationCount(
        hoveredDirection.independent_facts.implements.shown,
      ),
    ]
      .filter(Boolean)
      .join(" · ");
  const sharedIds =
    hoveredDirections.length > 1 ? new Set(hoveredDirections) : undefined;
  const sharedDirections = sharedIds
    ? view.edges.filter(({ id }) => sharedIds.has(id))
    : [];
  const names = sharedIds
    ? new Map(view.nodes.map(({ node }) => [node.id, node.name]))
    : undefined;
  const selectedDirection =
    selection?.kind === "edge"
      ? view.edges.find((edge) => edge.id === selection.id)
      : undefined;
  const selectedCount = selectedDirection && shownFor(selectedDirection);
  function scrollTo(axis: number, offset: number) {
    const current = active.current;
    const surface = canvas.current;
    if (!current?.bounds || !surface) return;
    const { left, top } = current.bounds;
    const camera = current.map.state();
    const x = axis === 0 ? 14 - left * camera.zoom - camera.x - offset : 0;
    const y = axis === 1 ? 14 - top * camera.zoom - camera.y - offset : 0;
    camera.free();
    current.map.pan(x, y);
    repaint();
  }

  return (
    <div className="structure-canvas-host">
      <div className="structure-map-viewport">
        {pending && (
          <p className="muted" role="status">
            {labels.loading}
          </p>
        )}
        {failure && (
          <p role="alert">
            {labels.sceneFailed}{" "}
            <button className="quiet" onClick={() => setRetry(retry + 1)}>
              {labels.retry}
            </button>
          </p>
        )}
        <canvas
          ref={canvas}
          className="structure-canvas map-workspace-surface"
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
            if (!item) return;
            const matches =
              item.kind === "edge" && active.current
                ? trunkMatches(active.current, item.id)
                : [];
            if (matches.length > 1) onTrunk(matches);
            else onSelect(item);
          }}
          onPointerCancel={() => {
            drag.current = undefined;
          }}
          onPointerLeave={(event) => {
            if (
              event.relatedTarget instanceof Node &&
              sharedTooltip.current?.contains(event.relatedTarget)
            )
              return;
            pointer.current = undefined;
            repaint();
          }}
          onDoubleClick={(event) => {
            const item = pick(event);
            if (item?.kind === "card") onOpen(item);
          }}
          onKeyDown={(event) => {
            const { key } = event;
            if (key === "Enter" && selected.current?.kind === "card") {
              event.preventDefault();
              onOpen(selected.current);
              return;
            }
            const delta = {
              ArrowLeft: [32, 0],
              ArrowRight: [-32, 0],
              ArrowUp: [0, 32],
              ArrowDown: [0, -32],
            }[key];
            if (delta) {
              event.preventDefault();
              active.current?.map.pan(delta[0], delta[1]);
              repaint();
            }
          }}
        />
      </div>
      {!!view.nodes.length && (
        <div
          className="detail-actions structure-map-tools map-workspace-controls"
          onKeyDown={(event) => {
            const { key } = event;
            if (key !== "Escape" || !optionsOpen) return;
            event.stopPropagation();
            setOptionsOpen(false);
            optionsButton.current?.focus();
          }}
        >
          <button
            className="quiet"
            aria-label={labels.zoomOut}
            aria-keyshortcuts="-"
            data-map-shortcut="zoom-out"
            title={labels.zoomOut + " (-)"}
            onClick={() => zoom(0.8)}
          >
            −
          </button>
          <label className="shell-map-zoom">
            <input
              aria-label={zoomControlLabel}
              inputMode="decimal"
              value={zoomDraft ?? String(zoomLevel)}
              onFocus={(event) => event.currentTarget.select()}
              onChange={(event) => setZoomDraft(event.currentTarget.value)}
              onBlur={commitZoom}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  event.currentTarget.blur();
                }
                if (event.key === "Escape") {
                  event.stopPropagation();
                  setZoomDraft(undefined);
                }
              }}
            />
            <span aria-hidden="true">%</span>
          </label>
          <button
            className="quiet"
            aria-label={labels.zoomIn}
            aria-keyshortcuts="+"
            data-map-shortcut="zoom-in"
            title={labels.zoomIn + " (+)"}
            onClick={() => zoom(1.25)}
          >
            +
          </button>
          <button
            className="quiet"
            data-map-shortcut="fit"
            aria-keyshortcuts="0"
            title={labels.fit + " (0)"}
            onClick={fit}
          >
            {labels.fit}
          </button>
          {directionControl}
          <button
            className="quiet structure-map-options-toggle"
            ref={optionsButton}
            aria-label={labels.mapOptions}
            aria-expanded={optionsOpen}
            aria-controls="structure-map-options"
            data-role-active={roleStatus !== undefined}
            title={
              roleStatus
                ? labels.mapOptions + " · " + roleStatus
                : labels.mapOptions
            }
            onClick={() => setOptionsOpen(!optionsOpen)}
          >
            {filterIcon}
          </button>
          <div
            className="structure-map-options"
            id="structure-map-options"
            data-expanded={optionsOpen}
          >
            <select
              className="structure-map-card-select"
              aria-label={labels.selectCard}
              value={selection?.kind === "card" ? String(selection.id) : ""}
              onChange={(event) => {
                if (event.currentTarget.value) {
                  pointer.current = undefined;
                  onSelect({
                    kind: "card",
                    id: Number(event.currentTarget.value),
                  });
                  repaint();
                }
              }}
            >
              <option value="" disabled>
                {labels.selectCard}
              </option>
              {view.nodes.map(({ node }) => (
                <option key={node.id} value={node.id}>
                  {node.name}
                </option>
              ))}
            </select>
            <button
              className="quiet"
              disabled={!selection}
              onClick={() => reveal(true)}
            >
              {labels.reveal}
            </button>
            {scroll?.map(({ maximum, position }, axis) =>
              maximum ? (
                <input
                  type="range"
                  key={axis}
                  aria-label={
                    axis === 0 ? labels.scrollAcross : labels.scrollDown
                  }
                  title={axis === 0 ? labels.scrollAcross : labels.scrollDown}
                  min={0}
                  max={maximum}
                  value={position}
                  onInput={(event) =>
                    scrollTo(axis, event.currentTarget.valueAsNumber)
                  }
                />
              ) : null,
            )}
            <div className="structure-role-in-options">{roleControl}</div>
            {action}
            <span
              className="structure-role-status structure-role-menu-status"
              role="status"
            >
              {roleStatus}
            </span>
          </div>
        </div>
      )}
      <div className="structure-map-notices map-workspace-notices">
        <div className="structure-role-desktop">{roleControl}</div>
        <div className="structure-notice-copy">
          <span
            className="structure-role-status structure-role-map-status"
            role="status"
          >
            {roleStatus}
          </span>
          {sharedDirections.length > 1 ? (
            <div
              className="structure-shared-tooltip"
              role="tooltip"
              ref={sharedTooltip}
              onPointerLeave={() => {
                pointer.current = undefined;
                repaint();
              }}
            >
              <p>{labels.directionCount(sharedDirections.length)}</p>
              <ul aria-label={labels.trunkDirections}>
                {sharedDirections.map((edge) => (
                  <li key={edge.id}>
                    {names?.get(edge.from)} → {names?.get(edge.to)} ·{" "}
                    {roleMatches
                      ? labels.roleMatchedReferences(shownFor(edge))
                      : labels.references(edge.counts.shown)}
                  </li>
                ))}
              </ul>
            </div>
          ) : (
            (hoveredName || hoveredDescription !== undefined) && (
              <p className="structure-offscreen" role="tooltip">
                {hoveredName ?? hoveredDescription}
              </p>
            )
          )}
          {!pending && !noticesClosed && (
            <>
              {omittedLabels > 0 && (
                <p className="structure-offscreen" data-omitted={omittedLabels}>
                  {labels.omittedMapLabels(omittedLabels)}
                </p>
              )}
              {omittedFiles > 0 && (
                <p className="structure-offscreen">
                  {labels.omittedFileCounts(omittedFiles)}
                </p>
              )}
              {selectedCount !== undefined && (
                <p className="structure-offscreen">
                  {labels.selectedMapCount(formatNumber(selectedCount))}
                </p>
              )}
              {(revealClipped || !!outside) && (
                <p className="structure-offscreen">
                  {revealClipped
                    ? labels.revealClipped
                    : labels.offscreen(outside)}
                </p>
              )}
            </>
          )}
        </div>
        {!pending &&
          !noticesClosed &&
          (omittedLabels > 0 ||
            omittedFiles > 0 ||
            selectedCount !== undefined ||
            revealClipped ||
            !!outside) && (
            <button
              className="quiet"
              type="button"
              aria-label={labels.dismissNotices}
              onClick={() => setNoticesClosed(true)}
            >
              {labels.dismissNoticeAction}
            </button>
          )}
      </div>
    </div>
  );
}
