import {
  startTransition,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent,
  type RefObject,
} from "react";
import type {
  CompoundMapInput,
  CompoundMapScene,
  HistoricalAreas,
  HistoricalMapInput,
} from "../../bindings/gosanja_map.js";
import gapIcon from "../../../../docs/assets/icons/gap.svg?raw";
import type { MapItem } from "./compound-painter.ts";
import { backingSize } from "./compound-painter.ts";
import {
  measureDirectionLabel,
  paintCompound,
  readCompoundFrame,
  readPaintedRoutes,
  type PaintedRoutes,
  type CompoundFrame,
} from "./compound-painter.ts";
import { loadMap } from "./structure-map.tsx";
import { CompoundLayoutWorker } from "./compound-layout.ts";
import {
  paintDefinitionCard,
  placePeerCue,
  type CssBox,
  type DefinitionCard,
  type DefinitionCameraControl,
  type DefinitionFocus,
} from "./definition-card.ts";

const gapOutline = new Path2D(
  new DOMParser()
    .parseFromString(gapIcon, "image/svg+xml")
    .querySelector("path")
    ?.getAttribute("d") ?? "",
);

type InputCard = CompoundMapInput["items"][number];
type InputDirection = CompoundMapInput["directions"][number];
type Position = [number, number];
type Pins = NonNullable<CompoundMapInput["pins"]>;
type Viewport = { width: number; height: number };
const smallScene = (items: InputCard[], directions: InputDirection[]) =>
  items.length <= 12 && directions.length <= 16;

function hasOverview(map: CompoundMapScene, { width, height }: Viewport) {
  const overview = map.minimap(width, height, 144, 96);
  const show = Boolean(overview?.show);
  overview?.free();
  return show;
}

type CameraFocus = Pick<DefinitionFocus, "id" | "opening">;

function openCamera(
  map: CompoundMapScene,
  width: number,
  height: number,
  focus: CameraFocus | undefined,
) {
  if (!map.fit_initial(width, height) || !focus) return;
  if (focus.opening) {
    const fitted = map.view_state();
    map.zoom_at(0, 0, focus.opening.zoom / fitted.zoom);
    fitted.free();
    map.align_item(focus.id, ...focus.opening.position);
  } else {
    map.reveal_item(focus.id, width, height);
  }
}
type CountBox = CssBox & { id: number };
export type MapLegend = Omit<PaintedRoutes, "directions"> & {
  incoming: boolean;
  outgoing: boolean;
  verdicts: string[];
};
type PaintData = {
  items: InputCard[];
  directions: InputDirection[];
  history?: HistoricalPresentation;
  gapCards?: ReadonlySet<number>;
  definitionCards?: ReadonlyMap<number, DefinitionCard>;
  definitionFocus?: DefinitionFocus;
  icon: ReadonlyMap<number, HTMLImageElement>;
  ink: ReadonlyMap<number, string>;
  verdicts: ReadonlyMap<number, string>;
};
type PeerCue = {
  side: number;
  id: number;
  count: number;
  caption: string;
  position?: CssBox;
};

type Scene = {
  map: CompoundMapScene;
  frame: CompoundFrame;
  kinds: Awaited<ReturnType<typeof loadMap>>["MapSelection"];
  request: object;
  pins: string;
  presentation: PaintData;
  cameraAdjusted: boolean;
  selected?: MapItem;
  alternate?: {
    map: CompoundMapScene;
    frame: CompoundFrame;
    preferred: boolean;
  };
  areas?: HistoricalAreas["areas"];
  counts?: { request: string; labels: Uint32Array; label_boxes: Float64Array };
};

function freeScene(scene: Scene | undefined) {
  scene?.map.free();
  scene?.alternate?.map.free();
}

function fitPreview(scene: Scene, { width, height }: Viewport) {
  scene.map.fit(width, height);
  const other = scene.alternate;
  if (!other) return;
  other.map.fit(width, height);
  const current = scene.map.view_state();
  const alternative = other.map.view_state();
  if (
    alternative.zoom > current.zoom ||
    (alternative.zoom === current.zoom && other.preferred)
  ) {
    [scene.map, other.map] = [other.map, scene.map];
    [scene.frame, other.frame] = [other.frame, scene.frame];
    other.preferred = !other.preferred;
    scene.counts = undefined;
  }
  current.free();
  alternative.free();
}

type CanvasAction =
  { kind: "zoom"; multiplier: number } | { kind: "fit" } | { kind: "reset" };

type Labels = {
  map: string;
  loading: string;
  unavailable?: string;
  retry?: string;
  fit: string;
  zoomIn: string;
  zoomOut: string;
  zoom: string;
  down: string;
  right: string;
  reset: string;
  minimap: string;
  sites: (count: string) => string;
};

export type HistoricalPresentation = {
  geometry: HistoricalMapInput;
  directionCounts: ReadonlyMap<number, string>;
  hiddenDirections: ReadonlySet<number>;
  itemChange: ReadonlyMap<number, "added" | "changed" | "removed">;
  areaLabel: (group: string, count: string) => string;
};

type Gesture = {
  start: Position;
  last: Position;
  item?: number;
  origin?: Position;
  preview?: { at: Position; size: Position; label: string };
  moved: boolean;
};

export function CompoundMap({
  directions: currentDirections,
  items: currentItems,
  history,
  flow,
  toggleDirection,
  pins,
  canReset,
  scope,
  selected: selection,
  fitAll = false,
  showCardCounts,
  gapCards,
  unavailableCards,
  alwaysLabels,
  formatNumber,
  label,
  onPins,
  onUnplacedLabels,
  onLegendChange,
  legendVerdict,
  onSelect,
  onClear,
  onShared,
  enter,
  ink,
  verdicts,
  icon,
  describe,
  theme,
  definitionCards,
  definitionFocus,
  definitionCamera,
  projectionPending = false,
  onLayout,
}: {
  items: InputCard[];
  directions: InputDirection[];
  history?: HistoricalPresentation;
  flow: CompoundMapInput["flow"];
  toggleDirection: () => void;
  pins: Pins;
  canReset: boolean;
  scope: string;
  selected?: MapItem;
  fitAll?: boolean;
  showCardCounts: boolean;
  gapCards?: ReadonlySet<number>;
  unavailableCards?: ReadonlySet<number>;
  alwaysLabels: boolean;
  formatNumber: (value: number) => string;
  label: Labels;
  onPins: (pins: Pins, reset?: boolean) => void;
  onUnplacedLabels: (ids: number[]) => void;
  onLegendChange?: (legend: MapLegend) => void;
  legendVerdict?: string;
  onSelect: (item: MapItem) => void;
  onClear?: () => void;
  onShared: (ids: number[]) => void;
  enter: (id: number) => void;
  ink: ReadonlyMap<number, string>;
  verdicts: ReadonlyMap<number, string>;
  icon: ReadonlyMap<number, HTMLImageElement>;
  describe: (item: MapItem) => string[];
  theme: string;
  definitionCards?: ReadonlyMap<number, DefinitionCard>;
  definitionFocus?: DefinitionFocus;
  definitionCamera?: RefObject<DefinitionCameraControl | undefined>;
  projectionPending?: boolean;
  onLayout?: (ready: boolean, error?: unknown) => void;
}) {
  const selectionKind = selection?.kind;
  const selectionId = selection?.id;
  const selected = useMemo(
    () =>
      selectionKind !== undefined && selectionId !== undefined
        ? { kind: selectionKind, id: selectionId }
        : undefined,
    [selectionKind, selectionId],
  );
  const items = useMemo(
    () =>
      history ? [...currentItems, ...history.geometry.items] : currentItems,
    [currentItems, history],
  );
  const paired = Boolean(history);
  const directions = useMemo(
    () =>
      history
        ? [...currentDirections, ...history.geometry.directions]
        : currentDirections,
    [currentDirections, history],
  );
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const minimap = useRef<HTMLCanvasElement>(null);
  const active = useRef<Scene | undefined>(undefined);
  const paintedRoutes = useRef(new WeakMap<CompoundFrame, PaintedRoutes>());
  const reportedLegend = useRef("");
  const lastPainted = useRef<Scene | undefined>(undefined);
  const correctedOverview = useRef<Scene | undefined>(undefined);
  const layoutWorker = useRef<CompoundLayoutWorker | undefined>(undefined);
  const layoutRequest = useMemo(
    () => ({
      scope,
      flow,
      currentItems,
      currentDirections,
      history,
      verdicts,
      fitAll,
      formatNumber,
    }),
    [
      scope,
      flow,
      currentItems,
      currentDirections,
      history,
      verdicts,
      fitAll,
      formatNumber,
    ],
  );
  const requested = useRef(layoutRequest);
  requested.current = layoutRequest;
  const pendingZoom = useRef<typeof layoutRequest | undefined>(undefined);
  const pendingProjection = useRef(projectionPending);
  pendingProjection.current = projectionPending;
  const presentation = useRef<PaintData>({
    items,
    directions,
    history,
    gapCards,
    definitionCards,
    definitionFocus,
    icon,
    ink,
    verdicts,
  });
  presentation.current = {
    items,
    directions,
    history,
    gapCards,
    definitionCards,
    definitionFocus,
    icon,
    ink,
    verdicts,
  };
  const pinHandler = useRef(onPins);
  pinHandler.current = onPins;
  const layoutHandler = useRef(onLayout);
  layoutHandler.current = onLayout;
  const [drop, setDrop] = useState<{
    request: typeof layoutRequest;
    pins: Pins;
    reset?: boolean;
  }>();
  const currentDrop = drop?.request === layoutRequest ? drop : undefined;
  const layoutPins = currentDrop?.pins ?? pins;
  const pinKey = JSON.stringify(layoutPins);
  const [layoutPending, setLayoutPending] = useState(true);
  const [layoutRetry, setLayoutRetry] = useState(0);
  const pending = projectionPending || layoutPending;
  const interactive = !pending && active.current?.request === layoutRequest;
  const lastScope = useRef<string | undefined>(undefined);
  const viewport = useRef<Viewport>({ width: 0, height: 0 });
  const gesture = useRef<Gesture | undefined>(undefined);
  const hoverTimer = useRef<number | undefined>(undefined);
  const [hover, setHover] = useState<MapItem>();
  const hoverKind = hover?.kind;
  const hoverId = hover?.id;
  const hoverEmphasis = useMemo(
    () =>
      hoverKind !== undefined &&
      hoverId !== undefined &&
      (hoverKind !== selectionKind || hoverId !== selectionId)
        ? { kind: hoverKind, id: hoverId }
        : undefined,
    [hoverKind, hoverId, selectionKind, selectionId],
  );
  const [countBoxes, setCountBoxes] = useState<CountBox[]>([]);
  const [hoveredCount, setHoveredCount] = useState<number>();
  const [focusedCount, setFocusedCount] = useState<number>();
  const activeCount = hoveredCount ?? focusedCount;
  const hoverPoint = useRef<Position>([0, 0]);
  const tooltipId = useId();
  const [paint, setPaint] = useState(0);
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [zoomInput, setZoomInput] = useState<string>();
  const [overview, setOverview] = useState(false);
  const [peerCues, setPeerCues] = useState<PeerCue[]>([]);
  const focusRequest = useRef(definitionFocus);
  focusRequest.current = definitionFocus;
  const fileRequest = useRef<CameraFocus | undefined>(undefined);
  fileRequest.current =
    !history && selected?.kind === "card" && items[selected.id]?.kind === "file"
      ? selected
      : undefined;
  const preview = useRef<HTMLSpanElement>(null);
  const previewFrame = useRef<number | undefined>(undefined);
  const localSelection = useRef<
    | {
        request: object;
        before?: MapItem;
        item?: MapItem;
      }
    | undefined
  >(undefined);
  const optimistic = localSelection.current;
  const currentSelection =
    optimistic?.request === layoutRequest &&
    optimistic.before?.kind === selectionKind &&
    optimistic.before?.id === selectionId
      ? optimistic.item
      : selected;
  const paintKind = currentSelection?.kind;
  const paintId = currentSelection?.id;
  const paintSelection = useMemo(
    () =>
      paintKind !== undefined && paintId !== undefined
        ? { kind: paintKind, id: paintId }
        : undefined,
    [paintKind, paintId],
  );
  useLayoutEffect(() => {
    const optimistic = localSelection.current;
    if (
      optimistic &&
      (optimistic.request !== layoutRequest ||
        optimistic.before?.kind !== selectionKind ||
        optimistic.before?.id !== selectionId)
    )
      localSelection.current = undefined;
  }, [layoutRequest, selectionKind, selectionId]);
  const unplacedLabels = useRef("");

  function hidePreview() {
    if (previewFrame.current !== undefined)
      cancelAnimationFrame(previewFrame.current);
    previewFrame.current = undefined;
    if (preview.current) preview.current.hidden = true;
  }

  useLayoutEffect(() => {
    gesture.current = undefined;
    hidePreview();
    setDrop(undefined);
    setHover(undefined);
    setHoveredCount(undefined);
    setFocusedCount(undefined);
  }, [layoutRequest, projectionPending]);

  useEffect(() => {
    if (!definitionCamera) return;
    definitionCamera.current = {
      anchor(id) {
        const map = active.current?.map;
        const point = map?.item_anchor(id);
        if (!map || !point) return undefined;
        const { width, height } = viewport.current;
        if (
          point[0] < 0 ||
          point[0] > width ||
          point[1] < 0 ||
          point[1] > height
        )
          return undefined;
        const state = map.view_state();
        const anchor = {
          position: [point[0], point[1]] as Position,
          zoom: state.zoom,
        };
        state.free();
        return anchor;
      },
    };
    return () => {
      definitionCamera.current = undefined;
    };
  }, [definitionCamera]);

  const resizeViewport = useCallback(
    ({ width, height }: Viewport, invalidate = true) => {
      const next = { width, height };
      const previous = viewport.current;
      if (previous.width === next.width && previous.height === next.height)
        return;
      viewport.current = next;
      if (active.current && next.width && next.height) {
        const { map } = active.current;
        const focus = focusRequest.current;
        if (fitAll) fitPreview(active.current, next);
        else if (
          (!focus && !active.current.cameraAdjusted) ||
          !previous.width ||
          !previous.height
        ) {
          openCamera(
            map,
            next.width,
            next.height,
            focus ?? fileRequest.current,
          );
        } else if (paired && Math.abs(next.height - previous.height) >= 90) {
          map.fit(next.width, next.height);
        } else if (!focus) {
          map.pan(
            (next.width - previous.width) / 2,
            (next.height - previous.height) / 2,
          );
        } else if (
          !focus.opening &&
          (next.width < previous.width || next.height < previous.height)
        ) {
          const subject = Uint32Array.of(focus.id);
          if (
            !map.offscreen_items(subject, previous.width, previous.height)
              .length &&
            map.offscreen_items(subject, next.width, next.height).length
          ) {
            map.reveal_item(focus.id, next.width, next.height);
          }
        }
      }
      if (invalidate) setPaint((value) => value + 1);
    },
    [fitAll, paired],
  );

  const measureBeforePaint =
    !history && !fitAll && smallScene(items, directions);
  useLayoutEffect(() => {
    // Preserve the final mini-map reservation without forcing large views to reflow.
    if (measureBeforePaint && host.current)
      resizeViewport(host.current.getBoundingClientRect(), false);
  }, [measureBeforePaint, overview, resizeViewport]);

  useEffect(() => {
    const area = host.current;
    if (!area) return;
    const observer = new ResizeObserver(([entry]) =>
      resizeViewport(entry.contentRect),
    );
    observer.observe(area);
    return () => observer.disconnect();
  }, [resizeViewport]);

  useEffect(() => {
    if (projectionPending) return;
    if (
      active.current?.request === layoutRequest &&
      active.current.pins === pinKey
    ) {
      setLayoutPending(false);
      return;
    }
    let live = true;
    setLayoutPending(true);
    const rebuild = async () => {
      // Subsequent layouts use the queue so one gesture owns one admission.
      const local =
        !active.current &&
        !history &&
        !fitAll &&
        smallScene(currentItems, currentDirections);
      let worker: CompoundLayoutWorker | undefined;
      if (!local) {
        layoutWorker.current ??= new CompoundLayoutWorker();
        worker = layoutWorker.current;
        worker.warm();
      }
      const bindings = await loadMap();
      if (!live) return;
      const context = canvas.current?.getContext("2d");
      if (!context || !canvas.current)
        throw new Error("Map canvas is unavailable");
      const mono = getComputedStyle(canvas.current)
        .getPropertyValue("--mono")
        .trim();
      await document.fonts.load(`12px ${mono}`).catch(() => {});
      if (!live) return;
      context.font = `12px ${mono}`;
      const measureItems = (cards: InputCard[]) =>
        cards.map((item) => {
          const quantity = item.kind === "file" ? item.definitions : item.files;
          const width =
            context.measureText(item.label).width +
            context.measureText(formatNumber(quantity ?? 0)).width +
            37;
          return { ...item, width: Math.min(304, Math.max(156, width)) };
        });
      const measureDirections = (
        values: InputDirection[],
        historical: boolean,
      ) =>
        values.map((direction) => ({
          ...direction,
          label: {
            kind: "measured" as const,
            size: measureDirectionLabel(
              context,
              (historical
                ? history?.directionCounts.get(direction.id)
                : undefined) ??
                (verdicts.get(direction.id) ?? "") +
                  formatNumber(direction.count),
              0.68,
              mono,
            ),
          },
        }));
      const input: CompoundMapInput = {
        revision: 1,
        items: measureItems(currentItems),
        directions: measureDirections(currentDirections, false),
        historical: history
          ? {
              items: measureItems(history.geometry.items),
              directions: measureDirections(history.geometry.directions, true),
            }
          : undefined,
        flow,
        pins: layoutPins,
        inline_labels: true,
      };
      const layouts = await worker?.layout({
        input,
        alternate: fitAll,
      });
      if (
        !live ||
        requested.current !== layoutRequest ||
        (currentDrop && pendingProjection.current)
      )
        return;
      const maps: CompoundMapScene[] = [];
      try {
        if (layouts) {
          for (const bytes of layouts)
            maps.push(
              bindings.CompoundMapScene.from_layout(bytes, input.revision),
            );
        } else maps.push(new bindings.CompoundMapScene(input));
        const { width, height } = viewport.current;
        const [first, alternate] = maps.map((map) => {
          if (history)
            map.set_hidden_edges(Uint32Array.from(history.hiddenDirections));
          const packed = map.take_packed();
          if (!packed) throw new Error("Missing map geometry");
          try {
            return { map, frame: readCompoundFrame(packed) };
          } finally {
            packed.free();
          }
        });
        const { map } = first;
        const previous = active.current;
        if (!fitAll)
          openCamera(
            map,
            width,
            height,
            focusRequest.current ?? fileRequest.current,
          );
        const sameScope = lastScope.current === scope;
        const saved =
          !fitAll &&
          previous &&
          !currentDrop?.reset &&
          (sameScope || pendingZoom.current === layoutRequest)
            ? previous.map.view_state()
            : undefined;
        if (saved) {
          const fitted = map.view_state();
          if (sameScope) {
            map.zoom_at(0, 0, saved.zoom / fitted.zoom);
            const scaled = map.view_state();
            map.pan(saved.x - scaled.x, saved.y - scaled.y);
            scaled.free();
          } else {
            map.zoom_at(width / 2, height / 2, saved.zoom / fitted.zoom);
          }
          fitted.free();
          saved.free();
        }
        if (pendingZoom.current === layoutRequest)
          pendingZoom.current = undefined;
        const next: Scene = {
          ...first,
          alternate: alternate && { ...alternate, preferred: false },
          areas: history ? map.historical_areas().areas : undefined,
          kinds: bindings.MapSelection,
          request: layoutRequest,
          pins: pinKey,
          presentation: presentation.current,
          cameraAdjusted: !!saved && !!previous?.cameraAdjusted,
        };
        if (fitAll && width && height) fitPreview(next, { width, height });
        setOverview(hasOverview(next.map, { width, height }));
        active.current = next;
        if (lastScope.current !== scope) {
          setHoveredCount(undefined);
          setFocusedCount(undefined);
        }
        lastScope.current = scope;
        freeScene(previous);
        if (currentDrop) {
          pinHandler.current(currentDrop.pins, currentDrop.reset);
          setDrop(undefined);
          hidePreview();
        }
        setReady(true);
        setFailed(false);
        setLayoutPending(false);
        setPaint((value) => value + 1);
        layoutHandler.current?.(true);
        if (local) {
          requestAnimationFrame(() => {
            if (!live || active.current !== next || layoutWorker.current)
              return;
            const worker = new CompoundLayoutWorker();
            try {
              worker.warm();
              layoutWorker.current = worker;
            } catch {
              // The next background layout can retry worker construction.
            }
          });
        }
      } catch (error) {
        for (const map of maps) map.free();
        throw error;
      }
    };
    void rebuild().catch((error: unknown) => {
      if (!live || requested.current !== layoutRequest) return;
      if (currentDrop) {
        setDrop(undefined);
        hidePreview();
      } else layoutHandler.current?.(false, error);
      setFailed(true);
      setLayoutPending(false);
    });
    return () => {
      live = false;
    };
  }, [
    currentDirections,
    currentItems,
    fitAll,
    history,
    flow,
    formatNumber,
    currentDrop,
    layoutPins,
    layoutRequest,
    layoutRetry,
    pinKey,
    projectionPending,
    scope,
    verdicts,
  ]);

  useEffect(
    () => () => {
      freeScene(active.current);
      active.current = undefined;
      layoutWorker.current?.close();
      hidePreview();
      window.clearTimeout(hoverTimer.current);
    },
    [],
  );

  function draw(time: number) {
    const current = active.current;
    const surface = canvas.current;
    const context = surface?.getContext("2d");
    const size = viewport.current;
    if (
      !current ||
      !surface ||
      !context ||
      size.width === 0 ||
      size.height === 0
    )
      return;
    const matching = current.request === layoutRequest && !projectionPending;
    if (matching) {
      current.presentation = presentation.current;
      current.selected = paintSelection;
    }
    const {
      items,
      directions,
      history,
      gapCards,
      definitionCards,
      definitionFocus,
      icon,
      ink,
      verdicts,
    } = current.presentation;
    const paintedSelection = current.selected;
    const style = getComputedStyle(surface);
    const colorsByName = new Map<string, string>();
    const css = (name: string) => {
      const value =
        colorsByName.get(name) ?? style.getPropertyValue(name).trim();
      colorsByName.set(name, value);
      return value;
    };
    const { map, frame, kinds } = current;
    let legendEmphasis: Set<number> | undefined;
    if (onLegendChange) {
      let routes = paintedRoutes.current.get(frame);
      if (!routes) {
        routes = readPaintedRoutes(frame);
        paintedRoutes.current.set(frame, routes);
      }
      const { directions: painted, single, shared, feedback } = routes;
      const marks: string[] = [];
      let incoming = false;
      let outgoing = false;
      for (const { id, from, to } of directions) {
        if (!painted.has(id)) continue;
        const mark = verdicts.get(id);
        if (mark && !marks.includes(mark)) marks.push(mark);
        if (legendVerdict && mark === legendVerdict) {
          (legendEmphasis ??= new Set()).add(id);
        }
        if (paintedSelection?.kind === "card") {
          incoming ||= to === paintedSelection.id;
          outgoing ||= from === paintedSelection.id;
        }
      }
      const legend = {
        single,
        shared,
        feedback,
        incoming,
        outgoing,
        verdicts: marks,
      };
      const signature = JSON.stringify(legend);
      if (reportedLegend.current !== signature) {
        reportedLegend.current = signature;
        onLegendChange(legend);
      }
    }
    const count =
      activeCount === undefined
        ? undefined
        : { kind: "edge" as const, id: activeCount };
    const emphasis = paintedSelection ?? hoverEmphasis;
    map.select(
      emphasis?.kind === "card"
        ? kinds.Card
        : emphasis
          ? kinds.Edge
          : kinds.None,
      emphasis?.id ?? 0,
    );
    const labelFocus = map.focus();
    if (count) map.select(kinds.Edge, count.id);
    const state = map.view_state();
    const nameSize = Math.min(17, Math.max(12, 10 / state.zoom));
    const namesOnly = fitAll && nameSize * state.zoom < 8;
    const focus = count ? map.focus() : labelFocus;
    const focused = focus.directions;
    const labelled = labelFocus.directions;
    const focusedDirection =
      history && paintedSelection?.kind === "edge"
        ? paintedSelection.id
        : undefined;
    const sparseLabels = Boolean(
      history && state.zoom < 0.5 && focusedDirection === undefined,
    );
    const labels = directions.map(({ id, count }, index) =>
      !namesOnly &&
      !history?.hiddenDirections.has(id) &&
      ((alwaysLabels && !sparseLabels) ||
        (directions.length <= 12 && !sparseLabels) ||
        labelled[index] !== 0 ||
        activeCount === id ||
        legendEmphasis?.has(id) ||
        (hoverEmphasis?.kind === "edge" && hoverEmphasis.id === id)) &&
      (focusedDirection === undefined || focusedDirection === id)
        ? (history?.directionCounts.get(id) ??
          (verdicts.get(id) ?? "") + formatNumber(count))
        : "",
    );
    const requested = labels.flatMap((text, id) => (text ? [id] : []));
    let displayFrame = frame;
    if ((history || directions.length > 12) && requested.length) {
      const request = requested.join();
      if (current.counts?.request !== request) {
        const ids = Uint32Array.from(requested);
        const counts = history
          ? map.measured_labels(
              ids,
              Float64Array.from(
                requested.flatMap((id) =>
                  measureDirectionLabel(
                    context,
                    labels[id],
                    0.68,
                    css("--mono"),
                  ),
                ),
              ),
            )
          : map.requested_labels(ids);
        current.counts = {
          request,
          labels: counts.labels,
          label_boxes: counts.label_boxes,
        };
        counts.free();
      }
      displayFrame = {
        ...frame,
        labels: current.counts.labels,
        label_boxes: current.counts.label_boxes,
      };
    }
    const labelIds = new Set(displayFrame.labels);
    const missing = requested.filter((id) => !labelIds.has(id));
    const signature = missing.join();
    if (unplacedLabels.current !== signature) {
      unplacedLabels.current = signature;
      onUnplacedLabels(missing);
    }
    const directionInk = new Map<number, { color: string; priority: number }>();
    for (const [index, direction] of directions.entries()) {
      const highlighted = legendEmphasis?.has(direction.id);
      const weight = highlighted ? 4 : focused[index];
      const changeColor = history && ink.get(direction.id);
      const color = highlighted
        ? css(ink.get(direction.id) ?? "--indigo")
        : changeColor
          ? css(changeColor)
          : weight === 1
            ? css("--map-incoming")
            : weight >= 2
              ? css("--map-outgoing")
              : css(ink.get(direction.id) ?? "--tertiary");
      if (color) directionInk.set(direction.id, { color, priority: weight });
    }
    const backing = backingSize(
      size,
      Math.min(
        devicePixelRatio,
        Math.sqrt(16_000_000 / (size.width * size.height)),
      ),
    );
    if (surface.width !== backing.width) surface.width = backing.width;
    if (surface.height !== backing.height) surface.height = backing.height;
    const mono = css("--mono");
    const colorText = css("--text");
    const accent = css("--indigo");
    const colors = {
      background: css("--canvas"),
      grid: css("--canvas-grid"),
      card: css("--surface"),
      border: css("--line"),
      text: colorText,
      edge: css("--map-outgoing"),
      active: accent,
      mono,
    };
    const mini = map.minimap(size.width, size.height, 144, 96);
    const peers = definitionFocus?.peers.length
      ? [definitionFocus.id, ...definitionFocus.peers]
      : undefined;
    const missed = peers?.length
      ? map.offscreen_items(Uint32Array.from(peers), size.width, size.height)
      : [];
    const visibleCounts: CountBox[] = [];
    const cardBoxes: CssBox[] = [];
    const kindWidths = new Map<string, number>();
    paintCompound(context, size, backing, displayFrame, state, colors, {
      hidden: history?.hiddenDirections ?? new Set(),
      muted: new Set(),
      selected: count ? undefined : paintedSelection,
      hovered:
        count?.id ??
        (hoverEmphasis?.kind === "edge" ? hoverEmphasis.id : undefined),
      labelText: labels,
      directionInk,
      emphasis: legendEmphasis,
      inlineLabels: true,
      paintBackground:
        history && current.areas?.length
          ? (ctx) => {
              ctx.save();
              ctx.strokeStyle = css("--red");
              ctx.lineWidth = 1.2 / state.zoom;
              ctx.setLineDash([4 / state.zoom, 3 / state.zoom]);
              for (const area of current.areas ?? []) {
                const [x, y, width, height] = area.bounds;
                ctx.beginPath();
                ctx.roundRect(x, y, width, height, 6);
                ctx.stroke();
                const original = frame.items.findIndex(
                  (value, index) => index % 8 === 0 && value === area.group,
                );
                if (original >= 0) {
                  const [left, top, groupWidth, groupHeight] =
                    frame.boxes.slice(
                      (original / 8) * 4,
                      (original / 8) * 4 + 4,
                    );
                  const clamp = (value: number, min: number, max: number) =>
                    Math.max(min, Math.min(max, value));
                  const middleX = x + width / 2,
                    middleY = y + height / 2;
                  const sourceX = clamp(middleX, left, left + groupWidth);
                  const sourceY = clamp(middleY, top, top + groupHeight);
                  ctx.beginPath();
                  ctx.moveTo(sourceX, sourceY);
                  ctx.lineTo(
                    clamp(sourceX, x, x + width),
                    clamp(sourceY, y, y + height),
                  );
                  ctx.stroke();
                }
              }
              ctx.restore();
            }
          : undefined,
      paintForeground:
        history && current.areas?.length
          ? (ctx) => {
              ctx.save();
              const font = Math.max(12, 8 / state.zoom);
              ctx.font = `${font}px ${mono}`;
              ctx.textBaseline = "top";
              ctx.textAlign = "left";
              for (const {
                bounds: [x, y, width],
                group,
                items: removed,
              } of current.areas ?? []) {
                const gap = Math.min(width / 5, Math.max(8, 4 / state.zoom));
                ctx.fillStyle = colors.background;
                ctx.fillRect(x + gap / 2, y + 4, width - gap, font + 5);
                ctx.fillStyle = colorText;
                ctx.fillText(
                  history.areaLabel(
                    items[group].label,
                    formatNumber(removed.length),
                  ),
                  x + gap,
                  y + 6,
                  width - gap * 2,
                );
              }
              ctx.restore();
            }
          : undefined,
      onLabel(id, [left, top, width, height]) {
        if (
          left + width > 0 &&
          left < size.width &&
          top + height > 0 &&
          top < size.height
        )
          visibleCounts.push({ id, left, top, width, height });
      },
      paintCard(
        ctx,
        [x, y, width, height],
        { id, active: selectedOrNeighbor, container },
      ) {
        const item = items[id];
        if (!item) return;
        const selectedCard =
          !count &&
          paintedSelection?.kind === "card" &&
          paintedSelection.id === id;
        if (missed.length)
          cardBoxes.push({
            left: state.x + x * state.zoom,
            top: state.y + y * state.zoom,
            width: width * state.zoom,
            height: (container ? 26 : height) * state.zoom,
          });
        const definition = definitionCards?.get(id);
        if (definition) {
          paintDefinitionCard(ctx, [x, y, width, height], definition, {
            zoom: state.zoom,
            mono,
            label: colorText,
            muted: css("--muted"),
            base: container ? colors.background : colors.card,
            border: accent,
            edge: css("--map-kind-directory"),
            selected: selectedCard,
            connected: selectedOrNeighbor,
            group: container,
            viewport: [
              -state.x / state.zoom,
              (size.width - state.x) / state.zoom,
            ],
            formatNumber,
          });
          return;
        }
        const change = history?.itemChange.get(id);
        const unavailable = unavailableCards?.has(id);
        const tint = unavailable
          ? css("--muted")
          : change === "removed"
            ? css("--red")
            : change === "added"
              ? css("--green")
              : change === "changed"
                ? css("--amber")
                : item.kind === "file"
                  ? css("--map-kind-file")
                  : css("--map-kind-directory");
        ctx.globalAlpha = 1;
        ctx.lineWidth = (selectedCard ? 2.5 : 1) / state.zoom;
        ctx.strokeStyle = selectedCard ? accent : tint;
        ctx.fillStyle = container ? colors.background : colors.card;
        if (unavailable || (container && !selectedCard) || change === "removed")
          ctx.setLineDash([4, 4]);
        ctx.beginPath();
        ctx.roundRect(x, y, width, height, 6);
        ctx.fill();
        if (!container) {
          ctx.globalAlpha = selectedCard
            ? 0.22
            : selectedOrNeighbor
              ? 0.14
              : 0.07;
          ctx.fillStyle = tint;
          ctx.fill();
        }
        ctx.globalAlpha = selectedCard || selectedOrNeighbor ? 1 : 0.55;
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.globalAlpha = 1;
        if (!container) {
          ctx.fillStyle = tint;
          ctx.fillRect(x, y + 5, 3, height - 10);
        }
        if (namesOnly) {
          ctx.font = `${8 / state.zoom}px ${mono}`;
          ctx.fillStyle = colorText;
          ctx.textAlign = "left";
          ctx.textBaseline = "middle";
          ctx.fillText(
            item.label,
            x + 10,
            y + (container ? 14 : height / 2),
            width - 20,
          );
          return;
        }
        const glyph = icon.get(id);
        if (glyph?.complete && glyph.naturalWidth)
          ctx.drawImage(glyph, x + 10, y + 7, 14, 14);
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        const kindSize = Math.min(14, Math.max(10, 8 / state.zoom));
        const hasGaps = unavailable || gapCards?.has(id);
        ctx.font = `${kindSize}px ${mono}`;
        ctx.fillStyle = tint;
        const mark =
          change === "added"
            ? "+ "
            : change === "removed"
              ? "− "
              : change === "changed"
                ? "∼ "
                : "";
        const kind = mark + item.kind.toUpperCase();
        const kindX = glyph ? 30 : 11;
        let textWidth = kindWidths.get(kind);
        if (textWidth === undefined) {
          textWidth = ctx.measureText(kind).width;
          kindWidths.set(kind, textWidth);
        }
        const kindWidth = Math.min(textWidth, width * 0.4);
        ctx.fillText(kind, x + kindX, y + 14, kindWidth);
        const showName =
          !mini?.show ||
          state.zoom >= 0.6 ||
          (hoverEmphasis?.kind === "card" && hoverEmphasis.id === id) ||
          selectedCard;
        if (container && showName) {
          const nameX = kindX + kindWidth + 8;
          ctx.font = `${nameSize}px ${mono}`;
          ctx.fillStyle = colorText;
          ctx.fillText(
            item.label,
            x + nameX,
            y + 14,
            Math.max(1, width - nameX - (hasGaps ? 66 : 48)),
          );
        } else if (showName) {
          ctx.font = `${nameSize}px ${mono}`;
          ctx.fillStyle = colorText;
          ctx.fillText(
            item.label,
            x + 11,
            y + 35,
            width - (showCardCounts ? 60 : 23),
          );
        }
        if (showCardCounts && item.files !== undefined) {
          const count =
            container || item.kind !== "file" ? item.files : item.definitions;
          ctx.textAlign = "right";
          ctx.font = `${kindSize}px ${mono}`;
          ctx.fillStyle = css("--muted");
          ctx.fillText(
            formatNumber(count ?? 0),
            x + width - 9,
            y + (container ? 14 : 35),
          );
        }
        if (hasGaps) {
          const glyphX = x + width - (container && showCardCounts ? 52 : 14);
          ctx.save();
          ctx.translate(glyphX - 8, y + 6);
          ctx.scale(2 / 3, 2 / 3);
          ctx.strokeStyle = css("--muted");
          ctx.lineWidth = 2;
          ctx.lineCap = "round";
          ctx.lineJoin = "round";
          ctx.stroke(gapOutline);
          ctx.restore();
        }
      },
    });
    setCountBoxes((previous) =>
      previous.length === visibleCounts.length &&
      previous.every(({ id, left, top, width, height }, index) => {
        const next = visibleCounts[index];
        return (
          id === next.id &&
          left === next.left &&
          top === next.top &&
          width === next.width &&
          height === next.height
        );
      })
        ? previous
        : visibleCounts,
    );
    if (definitionFocus && missed.length) {
      const occupied = [...visibleCounts, ...cardBoxes];
      const bySide: number[][] = [[], [], [], []];
      for (let index = 0; index < missed.length; index += 2)
        bySide[missed[index]].push(missed[index + 1]);
      context.save();
      context.font = `11px ${mono}`;
      setPeerCues(
        bySide.flatMap((ids, side) => {
          const id = ids[0];
          if (id === undefined) return [];
          const count = ids.length;
          const caption =
            id === definitionFocus.id
              ? "↩"
              : ["←", "→", "↑", "↓"][side] + " " + formatNumber(count);
          const width = Math.max(
            40,
            Math.ceil(context.measureText(caption).width) + 16,
          );
          const position = placePeerCue(side, width, size, occupied);
          if (position) occupied.push(position);
          return [{ side, id, count, caption, position }];
        }),
      );
      context.restore();
    } else {
      setPeerCues((previous) => (previous.length ? [] : previous));
    }
    if (
      hoveredCount !== undefined &&
      !visibleCounts.some(({ id }) => id === hoveredCount)
    )
      setHoveredCount(undefined);
    if (
      focusedCount !== undefined &&
      !visibleCounts.some(({ id }) => id === focusedCount)
    )
      setFocusedCount(undefined);
    const miniContext = minimap.current?.getContext("2d");
    setOverview(Boolean(mini?.show));
    if (mini?.show && miniContext) {
      miniContext.clearRect(0, 0, 144, 96);
      miniContext.fillStyle = colors.card;
      miniContext.fillRect(0, 0, 144, 96);
      if (current.areas?.length) {
        miniContext.strokeStyle = css("--red");
        miniContext.setLineDash([2, 2]);
        for (const area of current.areas) {
          const [x, y, width, height] = area.bounds;
          miniContext.strokeRect(
            mini.x + x * mini.scale,
            mini.y + y * mini.scale,
            width * mini.scale,
            height * mini.scale,
          );
        }
        miniContext.setLineDash([]);
      }
      miniContext.fillStyle = accent;
      for (let index = 0; index < frame.boxes.length; index += 4) {
        if (frame.items[(index / 4) * 8 + 2] & 1) continue;
        miniContext.fillRect(
          mini.x + frame.boxes[index] * mini.scale,
          mini.y + frame.boxes[index + 1] * mini.scale,
          Math.max(1, frame.boxes[index + 2] * mini.scale),
          Math.max(1, frame.boxes[index + 3] * mini.scale),
        );
      }
      if (mini.viewport.length === 4) {
        const [x, y, width, height] = mini.viewport;
        miniContext.strokeStyle = colorText;
        miniContext.strokeRect(x, y, width, height);
      }
    }
    setZoom(state.zoom);
    mini?.free();
    if (count) labelFocus.free();
    focus.free();
    state.free();
    lastPainted.current = current;
    surface.dataset.paintedFrame = String(time);
    const painted = paintedSelection
      ? paintedSelection.kind + ":" + paintedSelection.id
      : "";
    if (surface.dataset.paintedSelection !== painted) {
      surface.dataset.paintedSelection = painted;
      surface.dataset.selectionFrame = String(time);
    }
  }

  useLayoutEffect(() => {
    const scene = active.current;
    if (
      scene &&
      scene !== lastPainted.current &&
      !scene.presentation.history &&
      !fitAll &&
      smallScene(scene.presentation.items, scene.presentation.directions)
    ) {
      if (host.current)
        resizeViewport(host.current.getBoundingClientRect(), false);
      const show = hasOverview(scene.map, viewport.current);
      if (show !== overview && correctedOverview.current !== scene) {
        // An automatic fit can change whether the mini-map needs space.
        correctedOverview.current = scene;
        setOverview(show);
        return;
      }
      draw(performance.now());
      return;
    }
    const frameId = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frameId);
  }, [
    activeCount,
    alwaysLabels,
    definitionCards,
    definitionFocus,
    directions,
    fitAll,
    formatNumber,
    gapCards,
    hoverEmphasis,
    unavailableCards,
    hoveredCount,
    history,
    focusedCount,
    icon,
    ink,
    items,
    layoutRequest,
    onUnplacedLabels,
    onLegendChange,
    legendVerdict,
    overview,
    paint,
    projectionPending,
    paintSelection,
    resizeViewport,
    scope,
    showCardCounts,
    theme,
    verdicts,
  ]);

  function point(event: PointerEvent<HTMLCanvasElement>): Position {
    const box = event.currentTarget.getBoundingClientRect();
    return [event.clientX - box.left, event.clientY - box.top];
  }

  function run(action: CanvasAction) {
    const current = active.current;
    if (!current) return;
    const { width, height } = viewport.current;
    if (action.kind === "zoom") {
      current.cameraAdjusted = true;
      if (current.request !== layoutRequest)
        pendingZoom.current = layoutRequest;
      current.map.zoom_at(width / 2, height / 2, action.multiplier);
    }
    if (action.kind === "fit") {
      current.cameraAdjusted = true;
      pendingZoom.current = undefined;
      current.map.fit(width, height);
    }
    if (action.kind === "reset" && interactive)
      setDrop({ request: layoutRequest, pins: [], reset: true });
    setPaint((value) => value + 1);
  }

  function countText(id: number) {
    const direction = directions[id];
    const from = items[direction.from].label;
    const to = items[direction.to].label;
    return (
      from +
      " → " +
      to +
      " · " +
      (history?.directionCounts.get(id) ??
        label.sites(formatNumber(direction.count)))
    );
  }

  const countTarget =
    interactive &&
    countBoxes.find(({ id }) => id === activeCount && directions[id]);
  const hoverText = countTarget
    ? [countText(countTarget.id)]
    : hover && interactive
      ? describe(hover)
      : [];
  const tooltipPoint = countTarget
    ? [
        countTarget.left + countTarget.width / 2,
        countTarget.top + countTarget.height / 2,
      ]
    : hoverPoint.current;

  function commitZoom() {
    const value = Number(zoomInput);
    if (zoomInput && value > 0 && Number.isFinite(value))
      run({ kind: "zoom", multiplier: value / (zoom * 100) });
    setZoomInput(undefined);
  }

  function hit(position: Position) {
    const current = active.current;
    if (!current) return;
    const result = current.map.hit(...position);
    try {
      if (result.kind === current.kinds.Card)
        return { kind: "card" as const, id: result.id };
      if (result.kind === current.kinds.Edge)
        return { kind: "directions" as const, ids: [...result.candidates] };
    } finally {
      result.free();
    }
  }

  useEffect(() => {
    const surface = host.current;
    if (!surface) return;
    const wheel = (event: WheelEvent) => {
      const current = active.current;
      if (!current) return;
      event.preventDefault();
      current.cameraAdjusted = true;
      const rect = surface.getBoundingClientRect();
      if (event.ctrlKey || event.metaKey) {
        if (current.request !== requested.current)
          pendingZoom.current = requested.current;
        current.map.zoom_at(
          event.clientX - rect.left,
          event.clientY - rect.top,
          Math.exp(-event.deltaY * 0.003),
        );
      } else {
        current.map.pan(-event.deltaX, -event.deltaY);
      }
      setPaint((value) => value + 1);
    };
    surface.addEventListener("wheel", wheel, { passive: false });
    return () => surface.removeEventListener("wheel", wheel);
  }, []);

  function selectCanvas(item?: MapItem) {
    if (!interactive || (!item && !onClear)) return;
    if (item || currentSelection) {
      localSelection.current = {
        request: layoutRequest,
        before: selected,
        item,
      };
      setPaint((value) => value + 1);
    }
    startTransition(() => {
      if (item) onSelect(item);
      else onClear?.();
    });
  }

  function finish(event: PointerEvent<HTMLCanvasElement>) {
    const drag = gesture.current;
    gesture.current = undefined;
    if (!drag || !interactive) {
      hidePreview();
      return;
    }
    const position = point(event);
    if (drag.moved) {
      const current = active.current;
      if (current && drag.origin && drag.item !== undefined) {
        const state = current.map.view_state();
        const origin = [
          drag.origin[0] + (position[0] - drag.start[0]) / state.zoom,
          drag.origin[1] + (position[1] - drag.start[1]) / state.zoom,
        ];
        state.free();
        try {
          const nearest = current.map.nearest_pin(
            drag.item,
            origin[0],
            origin[1],
          );
          const next: Pins = [
            ...pins.filter((pin) => pin.id !== drag.item),
            { id: drag.item, origin: [nearest[0], nearest[1]] },
          ];
          setDrop({ request: layoutRequest, pins: next });
        } catch {
          hidePreview();
        }
      }
      return;
    }
    hidePreview();
    const picked = hit(position);
    if (picked?.kind === "card") selectCanvas(picked);
    else if (picked?.kind === "directions" && picked.ids.length === 1)
      selectCanvas({ kind: "edge", id: picked.ids[0] });
    else if (picked?.kind === "directions") onShared(picked.ids);
    else selectCanvas();
  }

  function renderPeerCue({ side, id, count, caption, position }: PeerCue) {
    const item = items[id];
    if (!definitionFocus || !item) return null;
    const description =
      id === definitionFocus.id
        ? definitionFocus.returnLabel
        : definitionFocus.revealLabel(count, item.label);
    return (
      <button
        key={side}
        type="button"
        className="map-peer-reveal"
        data-side={side}
        data-edge={position ? "" : undefined}
        aria-label={description}
        title={description}
        style={position}
        onClick={() => {
          const { width, height } = viewport.current;
          active.current?.map.reveal_item(id, width, height);
          setPaint((value) => value + 1);
          canvas.current?.focus();
        }}
      >
        {caption}
      </button>
    );
  }

  return (
    <section
      className="compound-map"
      aria-label={label.map}
      data-overflow={overview}
      data-map-update={pending ? "" : undefined}
    >
      <div className="compound-map-surface" ref={host}>
        <canvas
          ref={canvas}
          aria-label={label.map}
          aria-describedby={
            hoverText.length && !countTarget ? tooltipId : undefined
          }
          tabIndex={0}
          onKeyDown={(event) => {
            if (
              interactive &&
              event.key === "Enter" &&
              selected?.kind === "card"
            ) {
              event.preventDefault();
              enter(selected.id);
            }
          }}
          data-ready={ready}
          aria-busy={pending}
          data-zoom={zoom}
          onPointerDown={(event) => {
            if (event.button !== 0) return;
            const start = point(event);
            const picked = interactive ? hit(start) : undefined;
            const id = picked?.kind === "card" ? picked.id : undefined;
            const frame = active.current?.frame;
            const slot =
              frame && id !== undefined
                ? frame.items.findIndex(
                    (value, index) => index % 8 === 0 && value === id,
                  ) / 8
                : -1;
            const origin: Position | undefined =
              frame && slot >= 0
                ? [frame.boxes[slot * 4], frame.boxes[slot * 4 + 1]]
                : undefined;
            const state =
              id === undefined ? undefined : active.current?.map.view_state();
            const cardPreview =
              state && origin && frame && id !== undefined
                ? {
                    at: [
                      state.x + origin[0] * state.zoom,
                      state.y + origin[1] * state.zoom,
                    ] as Position,
                    size: [
                      frame.boxes[slot * 4 + 2] * state.zoom,
                      frame.boxes[slot * 4 + 3] * state.zoom,
                    ] as Position,
                    label: items[id].label,
                  }
                : undefined;
            state?.free();
            if (cardPreview) setHover(undefined);
            gesture.current = {
              start,
              last: start,
              item: id,
              origin,
              preview: cardPreview,
              moved: false,
            };
            event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            const position = point(event);
            const drag = gesture.current;
            if (drag) {
              drag.moved ||=
                Math.hypot(
                  position[0] - drag.start[0],
                  position[1] - drag.start[1],
                ) > 4;
              if (!drag.moved) return;
              if (drag.preview) {
                if (previewFrame.current === undefined)
                  previewFrame.current = requestAnimationFrame((time) => {
                    previewFrame.current = undefined;
                    const image = preview.current;
                    if (!image || !drag.preview) return;
                    const { at, size, label } = drag.preview;
                    const x = at[0] + drag.last[0] - drag.start[0];
                    const y = at[1] + drag.last[1] - drag.start[1];
                    image.textContent = label;
                    image.style.width = size[0] + "px";
                    image.style.height = size[1] + "px";
                    image.style.transform = `translate(${x}px, ${y}px)`;
                    image.dataset.paintedFrame = String(time);
                    image.hidden = false;
                  });
              } else {
                if (active.current) active.current.cameraAdjusted = true;
                active.current?.map.pan(
                  position[0] - drag.last[0],
                  position[1] - drag.last[1],
                );
                setPaint((value) => value + 1);
              }
              drag.last = position;
              return;
            }
            window.clearTimeout(hoverTimer.current);
            if (!interactive) return;
            hoverPoint.current = position;
            hoverTimer.current = window.setTimeout(() => {
              const picked = hit(position);
              setHover(
                picked?.kind === "card"
                  ? picked
                  : picked?.ids.length === 1
                    ? { kind: "edge", id: picked.ids[0] }
                    : undefined,
              );
            }, 150);
          }}
          onPointerLeave={() => {
            window.clearTimeout(hoverTimer.current);
            setHover(undefined);
          }}
          onPointerUp={finish}
          onPointerCancel={() => {
            gesture.current = undefined;
            hidePreview();
          }}
          onDoubleClick={(event) => {
            if (!interactive) return;
            const bounds = event.currentTarget.getBoundingClientRect();
            const picked = hit([
              event.clientX - bounds.left,
              event.clientY - bounds.top,
            ]);
            if (picked?.kind === "card") enter(picked.id);
          }}
        />
        {interactive &&
          peerCues.filter(({ position }) => position).map(renderPeerCue)}
        {interactive &&
          countBoxes
            .filter(({ id }) => directions[id])
            .map(({ id, ...style }) => (
              <button
                key={id}
                type="button"
                className="compound-map-count"
                aria-label={countText(id)}
                style={style}
                onPointerEnter={() => setHoveredCount(id)}
                onPointerLeave={() => setHoveredCount(undefined)}
                onFocus={() => setFocusedCount(id)}
                onBlur={() => setFocusedCount(undefined)}
                onClick={() => selectCanvas({ kind: "edge", id })}
              />
            ))}
        <span
          ref={preview}
          className="compound-map-ghost"
          aria-hidden="true"
          hidden
        />
        {!!hoverText.length && (
          <div
            className="compound-map-tooltip"
            id={tooltipId}
            role="tooltip"
            style={{
              left: Math.max(
                4,
                Math.min(tooltipPoint[0] + 12, viewport.current.width - 244),
              ),
              top: Math.max(
                4,
                Math.min(tooltipPoint[1] + 12, viewport.current.height - 96),
              ),
            }}
          >
            {hoverText.map((line) => (
              <div key={line}>{line}</div>
            ))}
          </div>
        )}
      </div>
      <canvas
        className="compound-map-mini"
        ref={minimap}
        hidden={!overview}
        aria-label={label.minimap}
        width={144}
        height={96}
        onPointerDown={(event) => {
          const current = active.current;
          if (!current) return;
          const { width, height } = viewport.current;
          const mini = current.map.minimap(width, height, 144, 96);
          if (!mini) return;
          const [x, y] = point(event);
          const state = current.map.view_state();
          current.cameraAdjusted = true;
          current.map.pan(
            width / 2 - state.x - ((x - mini.x) / mini.scale) * state.zoom,
            height / 2 - state.y - ((y - mini.y) / mini.scale) * state.zoom,
          );
          state.free();
          mini.free();
          setPaint((value) => value + 1);
        }}
      />
      <div
        className="compound-map-controls"
        data-peer-fallback={
          peerCues.some(({ position }) => !position) || undefined
        }
      >
        {(pending || (failed && (label.unavailable || label.retry))) && (
          <div className="compound-map-notice">
            {(pending || label.unavailable) && (
              <span role="status">
                {pending ? label.loading : label.unavailable}
              </span>
            )}
            {failed && !pending && label.retry && (
              <button
                type="button"
                onClick={() => setLayoutRetry((value) => value + 1)}
              >
                {label.retry}
              </button>
            )}
          </div>
        )}
        {interactive &&
          peerCues.filter(({ position }) => !position).map(renderPeerCue)}
        <button
          type="button"
          aria-label={label.zoomOut}
          data-map-shortcut="zoom-out"
          onClick={() => run({ kind: "zoom", multiplier: 1 / 1.2 })}
        >
          −
        </button>
        <label className="compound-map-zoom">
          <input
            aria-label={label.zoom}
            inputMode="decimal"
            value={zoomInput ?? String(Math.round(zoom * 100))}
            onChange={(event) => setZoomInput(event.currentTarget.value)}
            onBlur={commitZoom}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                commitZoom();
              }
              if (event.key === "Escape") {
                setZoomInput(undefined);
                event.stopPropagation();
              }
            }}
          />
          %
        </label>
        <button
          type="button"
          aria-label={label.zoomIn}
          data-map-shortcut="zoom-in"
          onClick={() => run({ kind: "zoom", multiplier: 1.2 })}
        >
          +
        </button>
        <button
          type="button"
          data-map-shortcut="fit"
          onClick={() => run({ kind: "fit" })}
        >
          {label.fit}
        </button>
        {(["down", "right"] as const).map((direction) => (
          <button
            key={direction}
            type="button"
            aria-pressed={flow === direction}
            aria-label={label[direction]}
            title={label[direction]}
            onClick={() => {
              if (flow !== direction) toggleDirection();
            }}
          >
            {direction === "down" ? "↓" : "→"}
          </button>
        ))}
        {canReset && (
          <button
            type="button"
            disabled={!interactive}
            onClick={() => run({ kind: "reset" })}
          >
            {label.reset}
          </button>
        )}
      </div>
    </section>
  );
}
