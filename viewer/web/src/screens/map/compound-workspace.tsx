import {
  compoundGraph,
  fileLabels,
  mapItemTitle,
} from "../../map/scene-data.js";
import {
  startTransition,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import {
  Button,
  Dialog,
  DialogTrigger,
  Popover,
  Tab,
  TabList,
  TabPanel,
  Tabs,
} from "react-aria-components";
import type {
  Location,
  MapDefinition,
  MapDirectionKey,
  MapKey,
  MapGapKey,
  MapEvidenceGrouping,
  MapParentScope,
  MapOutlineRow,
  MapReply,
  MapRequest,
  MapScope,
  MapSelectionKey,
  MapSiteRow,
  Row,
  Route,
  View,
} from "../../../bindings/gosanja_web.js";
import type { CompoundMapInput } from "../../../bindings/gosanja_map.js";
import type { Send } from "../../data/browser-worker.ts";
import type { SnapshotPolicy } from "../../data/worker.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import {
  mapRoles,
  type MapBookmark,
  type MapDirection,
  type Navigation,
} from "../../data/navigation.ts";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { useScopeCopy } from "../../i18n/scope-copy.ts";
import { AtlasIcon } from "../../icons/icons.tsx";
import { FileIcon, fileIconSource } from "../../icons/file-icon.tsx";
import { CompoundMap, type MapLegend } from "../../map/compound-map.tsx";
import type {
  DefinitionCardAnchor,
  DefinitionCameraControl,
} from "../../map/definition-card.ts";
import type { MapItem } from "../../map/compound-painter.ts";
import { MapDependencyEvidence } from "../../panels/map-dependency-evidence.tsx";
import { MapDefinitionOutline } from "../../panels/map-definition-outline.tsx";
import { MapFilters } from "../../panels/map-filters.tsx";
import { MapExplorer } from "../../panels/map-explorer.tsx";
import { MapPolicyEvidence } from "../../panels/map-policy-evidence.tsx";
import { SourcePane, type CachedSource } from "../../panels/source.tsx";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { Notice, StatePanel } from "../../ui/notice.js";
import { ResizeHandle } from "../../ui/resize-handle.tsx";
import { GapReader } from "./gap-reader.tsx";
import {
  HomePart,
  homeOf,
  PartOverview,
  useParts,
  type OpenPart,
  type PartSubject,
} from "./part-overview.tsx";
import { policyMarks } from "./policy-marks.ts";
import { LayerMap } from "./layer-map.tsx";
import { ScopeOverview } from "./scope-overview.tsx";
import {
  definitionAddress,
  definitionExpansion,
  fileDefinitionScope,
  saveDefinitionExpansion,
  type DefinitionReferenceTarget,
} from "./definition-navigation.ts";
import type { WorkspaceAction } from "./snapshot.tsx";
import "./compound-workspace.css";

type Scene = Extract<MapReply, { kind: "scene" }>;
type DependencyTotals = {
  groups: number;
  references: number;
  unplaced: number;
  unlocated: number;
};
type Neighborhood = Extract<MapReply, { kind: "neighborhoods" }>["incoming"];
type SourceEntry = {
  path: string;
  focus?: Location;
  reference?: DefinitionReferenceTarget | null;
};
type SourceHistory = { entries: SourceEntry[]; index: number };
type MapLocation = {
  navigation: Navigation & { map: MapBookmark };
  basis: string;
  selection: MapSelectionKey | undefined;
  route: Route | undefined;
  source: SourceHistory;
  card: MapKey | undefined;
  direction: MapDirection;
};
type Panel = NonNullable<MapBookmark["panel"]>;
type Pin = NonNullable<CompoundMapInput["pins"]>[number];
type StoredPin = [key: string, x: number, y: number];

const root: MapParentScope = { kind: "snapshot" };
const rootRoute: Route = { kind: "files", directory: "" };
const noKeys: MapKey[] = [];

/** A folder or module is read as a whole first, and a file from its source. */
function defaultPanel(selection?: MapSelectionKey): Panel {
  return selection?.kind === "boundary" ? "overview" : "source";
}

/** What the map has open now, so that one change keeps the rest. */
function expandedKeys(scene: Scene | undefined) {
  return (
    scene?.cards.flatMap(({ key, expanded }, id) => {
      const frame = scene.card_details[id]?.policy_frame;
      return (frame ? frame === "expanded" : expanded) ? [key] : [];
    }) ?? noKeys
  );
}
const noPins: StoredPin[] = [];
const concurrentProjectionRows = 256;
const explorerLimits = { initial: 262, minimum: 200, maximum: 460 };
const readerLimits = { initial: 500, minimum: 340, maximum: 880 };

function EvidenceTabPanel({
  id,
  active,
  children,
  hint,
}: {
  id: Panel;
  active: boolean;
  children: ReactNode;
  hint: string;
}) {
  const pane = useRef<HTMLDivElement>(null);
  const contents = useRef<HTMLDivElement>(null);
  const [moreBelow, setMoreBelow] = useState(false);
  useLayoutEffect(() => {
    const scroller = pane.current;
    const body = contents.current;
    if (!active || !scroller || !body) return;
    const update = () =>
      setMoreBelow(
        scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight > 1,
      );
    const size = new ResizeObserver(update);
    size.observe(scroller);
    size.observe(body);
    scroller.addEventListener("scroll", update, { passive: true });
    update();
    return () => {
      size.disconnect();
      scroller.removeEventListener("scroll", update);
    };
  }, [active]);
  return (
    <>
      <TabPanel id={id} ref={pane}>
        <div ref={contents}>{children}</div>
      </TabPanel>
      {active && moreBelow && (
        <p className="map-evidence-scroll-hint" aria-hidden="true">
          ↓ {hint}
        </p>
      )}
    </>
  );
}

function usePanelWidth(panel: string, limits: typeof readerLimits) {
  const name = "gosanja-width-" + panel;
  const [width, setWidth] = useState(() => {
    try {
      const stored = Number(localStorage.getItem(name));
      if (stored >= limits.minimum && stored <= limits.maximum) return stored;
    } catch {
      // The default also applies in a browsing context without storage.
    }
    return limits.initial;
  });
  return [
    width,
    (next: number) => {
      setWidth(next);
      try {
        localStorage.setItem(name, String(next));
      } catch {}
    },
  ] as const;
}

function readPins(storage: string): StoredPin[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(storage) ?? "[]");
    if (!Array.isArray(saved)) return noPins;
    return saved.filter(
      (pin): pin is StoredPin =>
        Array.isArray(pin) &&
        pin.length === 3 &&
        typeof pin[0] === "string" &&
        typeof pin[1] === "number" &&
        Number.isFinite(pin[1]) &&
        typeof pin[2] === "number" &&
        Number.isFinite(pin[2]),
    );
  } catch {
    return noPins;
  }
}

function leaf(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

function defaultDefinitionFolds(outline: readonly MapDefinition[]) {
  const containers = new Set(outline.map((row) => row.parent));
  return outline
    .filter(
      (row) =>
        containers.has(row.token) &&
        ["struct", "enum", "union"].includes(row.raw_kind ?? ""),
    )
    .map((row) => row.token);
}

function parent(path: string): MapParentScope {
  const at = path.lastIndexOf("/");
  return at < 0 ? root : { kind: "directory", path: path.slice(0, at) };
}

function scopeTitle(scope: MapScope, home: string): string {
  return scope.kind === "snapshot"
    ? home
    : scope.kind === "directory"
      ? scope.path
      : scope.kind === "policy-module"
        ? scope.name
        : scope.kind === "file"
          ? scope.path
          : scopeTitle(scope.parent, home);
}

export function CompoundWorkspace({
  send,
  initial,
  onNavigate,
  onTestFilesAvailable,
  cachedSource,
  sourceFolder,
  hasOriginals,
  snapshotIdentity,
  policy,
  openTarget,
  wrapSource,
  mapDirection,
  toggleDirection,
  action,
  showCounts,
  alwaysMapLabels,
  theme,
}: {
  send: Send;
  initial?: Navigation;
  onNavigate: (entry: Navigation, replace?: boolean) => void;
  onTestFilesAvailable: (available: boolean) => void;
  cachedSource: RefObject<CachedSource | undefined>;
  sourceFolder: RefObject<ReadonlyMap<string, File> | undefined>;
  hasOriginals: boolean;
  snapshotIdentity?: string;
  policy?: SnapshotPolicy;
  openTarget: (row: Row) => void;
  wrapSource: RefObject<boolean>;
  mapDirection: MapDirection;
  toggleDirection: () => void;
  action?: WorkspaceAction;
  showCounts: boolean;
  alwaysMapLabels: boolean;
  theme: string;
}) {
  const { messages, text, formatNumber } = useDisplay();
  const copy = useMapCopy();
  const scopeCopy = useScopeCopy();
  const initialFile =
    initial?.route.kind === "file" ? initial.route.path : undefined;
  const policyRule = initial?.map?.policyRule;
  const legacy = !initial?.map ? initial?.structure : undefined;
  const [scope, setScope] = useState<MapScope>(
    initial?.map?.scope ??
      (legacy?.scope.kind === "directory" &&
      legacy.scope.path &&
      legacy.scope.path !== "."
        ? { kind: "directory", path: legacy.scope.path }
        : initialFile
          ? parent(initialFile)
          : initial?.route.kind === "files" && initial.route.directory
            ? { kind: "directory", path: initial.route.directory }
            : root),
  );
  const [selection, setSelection] = useState<MapSelectionKey | undefined>(
    initial?.map?.selection ??
      (scope.kind === "file"
        ? undefined
        : initialFile
          ? { kind: "file", path: initialFile }
          : initial?.route.kind === "entity"
            ? { kind: "definition", key: initial.route.key }
            : undefined),
  );
  const [route, setRoute] = useState<Route | undefined>(
    initial &&
      initial.route.kind !== "files" &&
      initial.route.kind !== "overview"
      ? initial.route
      : undefined,
  );
  const [result, setResult] = useState<View>();
  const [resultOffset, setResultOffset] = useState(initial?.offset ?? 0);
  const [resultParent, setResultParent] = useState(initial?.parent);
  const [expanded, setExpanded] = useState<MapKey[] | undefined>(
    initial?.map?.expanded ?? (legacy?.edge ? noKeys : undefined),
  );
  const [board, setBoard] = useState(initial?.map?.board);
  const [hideTests, setHideTests] = useState(initial?.hideTests ?? true);
  const [roles, setRoles] = useState(
    initial?.map?.roles ?? mapRoles.filter((role) => role === legacy?.role),
  );
  const [minimum, setMinimum] = useState(initial?.map?.minimum ?? 1);
  const [chosenPanel, setPanel] = useState<Panel>(
    initial?.map?.panel ?? defaultPanel(selection),
  );
  const [projection, setProjection] = useState<{
    scope: string;
    model: Scene;
    key: string;
    hideTests: boolean;
    selectedRoles: boolean;
  }>();
  const [detail, setDetail] = useState<MapReply>();
  const [totals, setTotals] = useState<{
    incoming: DependencyTotals;
    outgoing: DependencyTotals;
  }>();
  const [detailUnavailable, setDetailUnavailable] = useState(false);
  const [neighbor, setNeighbor] = useState<{
    basis: string;
    key: MapDirectionKey;
  }>();
  const [openedPart, setOpenedPart] = useState<
    OpenPart & { subject: string }
  >();
  const [neighborhood, setNeighborhood] = useState<{
    incoming: Neighborhood;
    outgoing: Neighborhood;
  }>();
  const [readerAction, setReaderAction] = useState<{
    kind: "find" | "line";
    id: number;
  }>();
  const [group, setGroup] =
    useState<
      Extract<MapRequest["action"], { kind: "dependencies" }>["group"]
    >();
  const [detailOffset, setDetailOffset] = useState(0);
  const [detailPages, setDetailPages] = useState<number[]>([]);
  const [siteIndex, setSiteIndex] = useState<number>();
  const [groupIncoming, setGroupIncoming] = useState(false);
  const [evidenceGrouping, setEvidenceGrouping] =
    useState<MapEvidenceGrouping>();
  const [pendingSite, setPendingSite] = useState<number>();
  const [gapKind, setGapKind] = useState<string | null>();
  const [gapGroup, setGapGroup] = useState<MapGapKey>();
  const pendingGapFile = useRef<MapGapKey | undefined>(undefined);
  const [definitions, setDefinitions] = useState<Row[]>([]);
  const [outline, setOutline] = useState(new Map<string, MapOutlineRow>());
  const [definitionDetail, setDefinitionDetail] = useState<View>();
  const [hiddenFile, setHiddenFile] = useState<string>();
  const [sourceRevision, setSourceRevision] = useState(0);
  const refreshSourceEvidence = useCallback(() => {
    setSourceRevision((revision) => revision + 1);
  }, []);
  const sourceAttached = useCallback(
    (value?: CachedSource) => {
      cachedSource.current = value;
      refreshSourceEvidence();
    },
    [cachedSource, refreshSourceEvidence],
  );
  const [directoryView, setDirectoryView] = useState<View>();
  const restoredRepresentative = useRef(false);
  const [showAll, setShowAll] = useState(false);
  const [source, setSource] = useState<SourceHistory>(() => {
    const path =
      legacy?.site === undefined
        ? (initial?.focus?.file ??
          initialFile ??
          (scope.kind === "file" ? scope.path : undefined))
        : undefined;
    return path
      ? { entries: [{ path, focus: initial?.focus }], index: 0 }
      : { entries: [], index: -1 };
  });
  const [addressFocus, setAddressFocus] = useState(
    legacy?.site === undefined ? initial?.focus : undefined,
  );
  const [legacyUnavailable, setLegacyUnavailable] = useState(
    legacy?.scope.kind === "group",
  );
  const [expiredDefinition, setExpiredDefinition] = useState(false);
  const [shared, setShared] = useState<Scene["directions"]>([]);
  const sharedRequest = useRef<Omit<MapRequest, "action"> | undefined>(
    undefined,
  );
  const [filterOpen, setFilterOpen] = useState(false);
  const [legend, setLegend] = useState<MapLegend>();
  const [legendFocus, setLegendFocus] = useState<{
    scope: MapScope;
    mark: string;
  }>();
  const updateLegend = useCallback((next: MapLegend) => {
    setLegend(next);
    setLegendFocus((current) =>
      current && !next.verdicts.includes(current.mark) ? undefined : current,
    );
  }, []);
  const legendVerdict =
    legendFocus?.scope === scope && legend?.verdicts.includes(legendFocus.mark)
      ? legendFocus.mark
      : undefined;
  const [explorer, setExplorer] = useState(() => innerWidth >= 960);
  const [reader, setReader] = useState(
    () => innerWidth >= 1280 || Boolean(initialFile || initial?.map?.panel),
  );
  const [wideReader, setWideReader] = useState(false);
  const [explorerWidth, resizeExplorer] = usePanelWidth(
    "explorer",
    explorerLimits,
  );
  const [readerWidth, resizeReader] = usePanelWidth("reader", readerLimits);
  const widths = {
    "--shell-explorer": explorerWidth + "px",
    "--shell-reader": readerWidth + "px",
  } as CSSProperties;
  const [problem, setProblem] = useState<Problem>();
  const [layoutFailure, setLayoutFailure] = useState<{
    basis: string;
    scope: MapScope;
    diagnostic?: string;
    recovered: boolean;
  }>();
  const [retry, setRetry] = useState<{ target: MapLocation; basis: string }>();
  const [retryRevision, setRetryRevision] = useState(0);
  const latestNavigation = useRef<MapLocation | undefined>(undefined);
  const acceptedNavigation = useRef<MapLocation | undefined>(undefined);
  const [savedPins, setSavedPins] = useState(new Map<string, StoredPin[]>());
  const [unplacedLabels, setUnplacedLabels] = useState<number[]>([]);
  const [icons, setIcons] = useState(new Map<number, HTMLImageElement>());
  const lastAction = useRef<number | undefined>(undefined);
  const savedDefinitionFocus = useRef(
    initial?.route.kind === "entity" ? initial.focus : undefined,
  );
  const restoredLegacy = useRef(false);
  const firstAddress = useRef(true);
  const workspace = useRef<HTMLElement>(null);
  // An address that points to a line opens the reader below the map on phones.
  // Keep the line in view without moving the surrounding application.
  useLayoutEffect(() => {
    const box = workspace.current;
    if (
      box &&
      initialFile &&
      initial?.focus &&
      box.scrollHeight > box.clientHeight
    ) {
      box.scrollTop = box.scrollHeight;
    }
  }, [initialFile, initial?.focus]);
  const mapArea = useRef<HTMLElement>(null);
  const toolbar = useRef<HTMLElement>(null);
  const selectedCard = useRef<MapKey | undefined>(undefined);
  const clearedDefinitionScope = useRef<string | undefined>(undefined);
  const scopeId = JSON.stringify(scope);
  const scene = projection?.model;
  const fileScope = scope.kind === "file" ? scope : undefined;
  const fileMap =
    projection?.scope === scopeId ? scene?.definition_file : undefined;
  const fileStateId = JSON.stringify([snapshotIdentity, policyRule, scope]);
  const [, invalidateFileExpansion] = useState(0);
  const fileExpansion = fileScope
    ? definitionExpansion(fileStateId)
    : undefined;
  const definitionPick = useRef(0);
  const definitionCamera = useRef<DefinitionCameraControl | undefined>(
    undefined,
  );
  const definitionOpening = useRef<
    | {
        scope: string;
        token: string;
        frame: DefinitionCardAnchor;
      }
    | undefined
  >(undefined);
  const focused =
    fileScope?.view.kind === "focused"
      ? fileMap?.outline.find((row) => row.token === fileMap.anchor)
      : undefined;
  const activeDefinition =
    selection?.kind === "definition" || selection?.kind === "definition-group"
      ? (fileMap?.outline.find((row) => row.key === selection.key) ??
        scene?.cards.find((card) => card.definition?.key === selection.key)
          ?.definition)
      : clearedDefinitionScope.current === scopeId
        ? undefined
        : focused;
  const titles = useMemo(
    () =>
      new Map(
        scene?.cards.flatMap(({ key, definition }) =>
          key.kind === "definition" && definition
            ? [[key.token, definition.name] as const]
            : [],
        ),
      ),
    [scene],
  );
  const labels = useMemo(() => fileLabels(scene), [scene]);
  const title = (key: MapKey) =>
    key.kind === "definition"
      ? (titles.get(key.token) ?? mapItemTitle(key))
      : key.kind === "file"
        ? (labels.get(key.path) ?? mapItemTitle(key))
        : mapItemTitle(key);
  const policySelection =
    selection?.kind === "policy-direction" ? selection : undefined;
  const policyMapDirection =
    policySelection && scene?.active_rule === policySelection.rule
      ? scene?.directions.find(
          ({ key }) =>
            key.from.kind === "policy-module" &&
            key.from.name === policySelection.from &&
            key.to.kind === "policy-module" &&
            key.to.name === policySelection.to,
        )
      : undefined;
  const drawnDirection =
    selection?.kind === "direction" || !!policyMapDirection;
  const openGapKind =
    gapKind === null
      ? undefined
      : (
          scene?.gap_kinds.find((row) => row.kind === gapKind) ??
          scene?.gap_kinds[0]
        )?.kind;
  const testFilesAvailable = scene?.test_files_available;
  const gapCards = useMemo(
    () =>
      new Set(
        scene?.card_details.flatMap((card, id) =>
          card.recorded_gaps ? [id] : [],
        ),
      ),
    [scene],
  );
  const unavailableCards = useMemo(
    () =>
      new Set(
        scene?.cards.flatMap((card, id) =>
          card.scope_gap && !card.counts ? [id] : [],
        ),
      ),
    [scene],
  );
  const countGaps = (count: number, hiddenTestFiles: number) =>
    copy.gaps +
    " " +
    formatNumber(count) +
    (hiddenTestFiles > 0 ? " · " + copy.gapsIncludeHiddenTests : "");
  useEffect(() => {
    if (testFilesAvailable === undefined) return;
    onTestFilesAvailable(testFilesAvailable);
  }, [testFilesAvailable, onTestFilesAvailable]);
  const cycleDirectory = useMemo(() => {
    if (scope.kind !== "cycle" || !scene || scene.expired_cycle)
      return undefined;
    let common: string[] | undefined;
    for (const card of scene.cards) {
      if (card.key.kind !== "file") continue;
      const parts = card.key.path.split("/").slice(0, -1);
      if (common === undefined) common = parts;
      else {
        const different = common.findIndex(
          (part, index) => part !== parts[index],
        );
        if (different >= 0) common = common.slice(0, different);
      }
    }
    return common?.join("/") || ".";
  }, [scene, scope.kind]);
  const cycleTitle =
    scene && cycleDirectory
      ? `${copy.cycle} · ${cycleDirectory} · ${copy.files} ${formatNumber(scene.counts.files)}`
      : copy.cycle;
  const pinScope = JSON.stringify([scene?.active_rule, scope, mapDirection]);
  const pinStorage = snapshotIdentity
    ? "gosanja:map-pins:" + snapshotIdentity + ":" + pinScope
    : undefined;
  const positions = useMemo(
    () =>
      savedPins.get(pinScope) ?? (pinStorage ? readPins(pinStorage) : noPins),
    [pinScope, pinStorage, savedPins],
  );
  const currentSource = source.entries[source.index];
  const unselected = !fileScope && !selection && !route && !shared.length;
  const nothingSelected = unselected && !currentSource;
  const boundary = selection?.kind === "boundary" ? selection : undefined;
  const partSubject: PartSubject | undefined =
    selection?.kind === "file"
      ? selection
      : boundary ||
        (unselected &&
        (scope.kind === "policy-module" ||
          (scope.kind === "directory" && scope.path !== "."))
          ? { kind: "boundary", scope }
          : !selection && fileScope && !activeDefinition
            ? { kind: "file", path: fileScope.path }
            : undefined);
  const openPanels: Panel[] = [
    ...(unselected || partSubject ? (["overview"] as const) : []),
    ...(nothingSelected ? [] : (["source"] as const)),
    ...(nothingSelected || boundary ? [] : (["definitions"] as const)),
    ...(nothingSelected && scope.kind === "snapshot"
      ? []
      : (["outgoing", "incoming"] as const)),
    "gaps",
  ];
  const panel = openPanels.includes(chosenPanel)
    ? chosenPanel
    : (openPanels[0] ?? "source");
  const neighborBasis = JSON.stringify([
    scope,
    selection,
    panel,
    expanded,
    roles,
    minimum,
    hideTests,
  ]);
  const neighborDirection =
    neighbor?.basis === neighborBasis ? neighbor.key : undefined;
  const selectedMapDirection = neighborDirection ?? policyMapDirection?.key;
  const query = useMemo(
    () => ({
      scope,
      hide_tests: hideTests,
      roles,
      minimum_references: minimum,
      policy_rule:
        selection?.kind === "policy-direction" ? selection.rule : policyRule,
      expanded,
      collapsed_definitions: fileExpansion?.collapsed,
      collapsed_peer_files: fileExpansion?.peers,
    }),
    [
      scope,
      hideTests,
      roles,
      minimum,
      expanded,
      fileExpansion,
      selection?.kind === "policy-direction" ? selection.rule : policyRule,
    ],
  );
  const queryKey = JSON.stringify(query);
  const {
    key: partKey,
    parts,
    unavailable: partsUnavailable,
  } = useParts(
    send,
    partSubject ??
      (fileScope ? { kind: "file", path: fileScope.path } : undefined),
    query,
  );
  const partOpen =
    panel === "overview" && openedPart?.subject === partKey
      ? openedPart
      : undefined;
  const desiredProjection = useRef(queryKey);
  desiredProjection.current = queryKey;
  const installedProjection = useRef(projection);
  installedProjection.current = projection;
  const renderedProjection = useRef(projection);
  const [paintedProjection, setPaintedProjection] =
    useState<typeof projection>();
  const projectionPending = projection?.key !== queryKey;
  const scopeCountsReady =
    !projectionPending && paintedProjection === projection;
  const retryBasis = JSON.stringify([
    scope,
    expanded,
    roles,
    minimum,
    hideTests,
    mapDirection,
  ]);
  const failedLayout =
    layoutFailure?.basis === retryBasis ? layoutFailure : undefined;
  const retryTarget = retry?.basis === retryBasis ? retry.target : undefined;

  useEffect(() => {
    if (retry && retry.basis !== retryBasis) setRetry(undefined);
  }, [retry, retryBasis]);

  useEffect(() => {
    if (installedProjection.current?.key === queryKey) return;
    let current = true;
    setProblem(undefined);
    void send({ kind: "map", query: { ...query, action: { kind: "scene" } } })
      .then((reply) => {
        if (
          !current ||
          desiredProjection.current !== queryKey ||
          reply.kind !== "map" ||
          reply.result.kind !== "scene"
        )
          return;
        const model = reply.result;
        const next = {
          scope: scopeId,
          model,
          key: queryKey,
          hideTests: query.hide_tests && model.test_files_available,
          selectedRoles: query.roles.length > 0,
        };
        // Let React yield while reconciling the keyboard-accessible list.
        if (
          model.cards.length + model.directions.length >=
          concurrentProjectionRows
        )
          startTransition(() => setProjection(next));
        else setProjection(next);
      })
      .catch((error: unknown) => {
        if (!current || desiredProjection.current !== queryKey) return;
        setProblem(problemFrom(error, "snapshotFailed"));
        recoverNavigation();
      });
    return () => {
      current = false;
    };
  }, [queryKey, retryRevision, send, scopeId]);

  useEffect(() => {
    if (clearedDefinitionScope.current !== scopeId)
      clearedDefinitionScope.current = undefined;
    if (!focused || selection || clearedDefinitionScope.current === scopeId)
      return;
    setSelection({ kind: "definition", key: focused.key });
    if (!addressFocus) openSource(focused.location.file, focused.location);
  }, [focused, selection, addressFocus, scopeId]);

  useEffect(() => {
    if (!fileScope || !fileMap?.expired_anchor) return;
    setExpiredDefinition(true);
    setSelection(undefined);
    setScope(
      fileDefinitionScope(fileScope.path, fileScope.parent, { kind: "whole" }),
    );
  }, [fileScope, fileMap?.expired_anchor]);

  useEffect(() => {
    if (!scene || !legacy?.edge || restoredLegacy.current) return;
    let current = true;
    const bookmark = {
      scope: legacy.scope,
      groups: legacy.groups,
      site: legacy.site,
      role: legacy.role,
      ...legacy.edge,
    };
    void send({
      kind: "map",
      query: {
        ...query,
        action: {
          kind: "restore-legacy",
          bookmark: {
            ...bookmark,
            scope:
              bookmark.scope.kind === "directory" && bookmark.scope.path === "."
                ? { kind: "directory", path: "" }
                : bookmark.scope,
          },
        },
      },
    })
      .then((reply) => {
        if (
          !current ||
          reply.kind !== "map" ||
          reply.result.kind !== "restored-legacy"
        )
          return;
        restoredLegacy.current = true;
        const { direction, location } = reply.result;
        if (direction) {
          setSelection({ kind: "direction", direction });
          setPanel(location ? "source" : "incoming");
        }
        if (location) openSource(location.file, location);
        setLegacyUnavailable(
          !direction || (bookmark.site !== undefined && !location),
        );
      })
      .catch(() => {
        if (current) setLegacyUnavailable(true);
      });
    return () => {
      current = false;
    };
  }, [scene, legacy, send, query]);

  useEffect(() => {
    let current = true;
    setDetail(undefined);
    setDetailUnavailable(false);
    if (projectionPending) return;
    const request: MapRequest["action"] | undefined =
      panel === "gaps"
        ? gapGroup
          ? { kind: "gap-evidence", offset: detailOffset, group: gapGroup }
          : openGapKind
            ? { kind: "gaps", gap_kind: openGapKind, offset: detailOffset }
            : undefined
        : panel === "overview"
          ? partSubject && partOpen
            ? {
                kind: "dependencies",
                selection: partSubject,
                part: partOpen.part,
                incoming: partOpen.incoming,
                offset: detailOffset,
                group,
                grouping: "referenced-definition",
              }
            : undefined
          : panel === "incoming" ||
              panel === "outgoing" ||
              selection?.kind === "direction" ||
              selection?.kind === "policy-direction" ||
              (group !== undefined && panel === "source")
            ? {
                kind: "dependencies",
                selection: selectedMapDirection
                  ? { kind: "direction", direction: selectedMapDirection }
                  : (selection ?? { kind: "scope" }),
                incoming:
                  panel === "incoming" || (panel === "source" && groupIncoming),
                offset: detailOffset,
                group,
                grouping: neighborDirection
                  ? "depending-file"
                  : evidenceGrouping,
              }
            : undefined;
    const openPendingGap = (location?: Location) => {
      if (
        request?.kind !== "gap-evidence" ||
        pendingGapFile.current !== request.group
      )
        return;
      pendingGapFile.current = undefined;
      if (request.group.file) openSource(request.group.file, location, false);
    };
    if (request)
      void send({ kind: "map", query: { ...query, action: request } })
        .then((reply) => {
          if (!current || reply.kind !== "map") return;
          setDetail(reply.result);
          if (reply.result.kind === "gap-evidence")
            openPendingGap(
              reply.result.rows.find((row) => row.location)?.location,
            );
        })
        .catch(() => {
          if (!current) return;
          setDetailUnavailable(true);
          openPendingGap();
        });
    return () => {
      current = false;
    };
  }, [
    send,
    query,
    projectionPending,
    selection,
    panel,
    group,
    groupIncoming,
    evidenceGrouping,
    gapGroup,
    openGapKind,
    detailOffset,
    neighborDirection,
    selectedMapDirection,
    partOpen,
  ]);

  function changeGroup(next?: typeof group) {
    setGroup(next);
    if (next) setGroupIncoming(panel === "incoming");
    setGapGroup(undefined);
    pendingGapFile.current = undefined;
    setDetailOffset(0);
    setDetailPages([]);
    setSiteIndex(undefined);
    setPendingSite(undefined);
  }

  function sitePage(next?: number) {
    if (next !== undefined) {
      setDetailPages((pages) => [...pages, detailOffset]);
      setDetailOffset(next);
    } else if (detailPages.length) {
      setDetailOffset(detailPages.at(-1) ?? 0);
      setDetailPages((pages) => pages.slice(0, -1));
    }
  }

  function chooseSite(site: MapSiteRow, index: number, publish = true) {
    setSiteIndex(index);
    if (site.location)
      openSource(
        site.location.file,
        site.location,
        publish,
        site.target && site.target_identity
          ? { token: site.target_identity, key: site.to, location: site.target }
          : null,
      );
    else setSource((history) => ({ ...history, index: -1 }));
  }

  function stepSite(direction: -1 | 1) {
    if (detail?.kind !== "sites" || siteIndex === undefined) return;
    const next = siteIndex + direction;
    if (next < 0 || next >= detail.total) return;
    const site = detail.rows[next - detailOffset];
    if (site) chooseSite(site, next, false);
    else {
      setPendingSite(next);
      sitePage(direction === 1 ? detail.next : undefined);
    }
  }

  useEffect(() => {
    if (pendingSite === undefined || detail?.kind !== "sites") return;
    const row = detail.rows[pendingSite - detailOffset];
    if (row) {
      chooseSite(row, pendingSite, false);
      setPendingSite(undefined);
    }
  }, [detail, detailOffset, pendingSite]);

  useEffect(() => {
    let current = true;
    setDefinitions([]);
    setDefinitionDetail(undefined);
    setHiddenFile(undefined);
    setDirectoryView(undefined);
    const target: Route | undefined =
      selection?.kind === "definition" && fileScope
        ? { kind: "entity", key: selection.key }
        : selection?.kind === "file"
          ? { kind: "file", path: selection.path }
          : fileScope
            ? { kind: "file", path: fileScope.path }
            : route?.kind === "files" || route?.kind === "entity"
              ? route
              : undefined;
    if (!target) return;
    const request =
      target.kind === "file" && hideTests && !fileScope
        ? send({
            kind: "map",
            query: {
              scope,
              policy_rule: policyRule,
              hide_tests: hideTests,
              action: {
                kind: "file-definitions",
                path: target.path,
                offset: resultOffset,
              },
            },
          })
        : send({
            kind: "query",
            query: {
              route: target,
              offset: target.kind === "files" ? 0 : resultOffset,
              hide_tests: hideTests,
              target: undefined,
            },
          });
    void request
      .then((reply) => {
        if (!current) return;
        const fileResult =
          reply.kind === "map" && reply.result.kind === "file-definitions"
            ? reply.result
            : undefined;
        const view = reply.kind === "result" ? reply.view : fileResult?.view;
        if (!view) return;
        if (target.kind === "file") {
          if (fileResult?.hidden) setHiddenFile(target.path);
          setDefinitionDetail(view);
          setDefinitions(
            view.rows.filter((row) => row.route?.kind === "entity"),
          );
        }
        if (target.kind === "entity") {
          setDefinitionDetail(view);
          const locations = view.rows.filter((row) => row.location);
          const body = locations.find(
            (row) =>
              typeof row.label === "object" &&
              row.label.id === "definitionBody",
          );
          const focus = (body ?? locations[0])?.location;
          if (focus && !fileScope && !savedDefinitionFocus.current)
            openSource(focus.file, focus);
        }
        if (target.kind === "files") {
          setDirectoryView(view);
          if (view.representative_file) openSource(view.representative_file);
        }
      })
      .catch((error: unknown) => {
        if (current) setProblem(problemFrom(error, "fileTreeFailed"));
      });
    return () => {
      current = false;
    };
  }, [
    selection,
    route,
    send,
    hideTests,
    resultOffset,
    fileScope,
    scope,
    policyRule,
  ]);

  useEffect(() => {
    setResult(undefined);
    if (
      !route ||
      route.kind === "file" ||
      route.kind === "files" ||
      route.kind === "entity" ||
      route.kind === "gaps"
    )
      return;
    let current = true;
    void send({
      kind: "query",
      query: {
        route,
        offset: resultOffset,
        hide_tests: hideTests,
        target: undefined,
      },
    })
      .then((reply) => {
        if (current && reply.kind === "result") setResult(reply.view);
      })
      .catch(() => {
        if (current) setDetailUnavailable(true);
      });
    return () => {
      current = false;
    };
  }, [route, resultOffset, hideTests, send]);

  useEffect(() => {
    setOutline(new Map());
    if (fileScope || panel !== "definitions" || !definitions.length) return;
    let current = true;
    const keys = definitions.flatMap((row) =>
      row.route?.kind === "entity" ? [row.route.key] : [],
    );
    void send({
      kind: "map",
      query: {
        scope,
        hide_tests: hideTests,
        roles,
        policy_rule: policyRule,
        action: { kind: "outline", keys },
      },
    })
      .then((reply) => {
        if (current && reply.kind === "map" && reply.result.kind === "outline")
          setOutline(new Map(reply.result.rows.map((row) => [row.key, row])));
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [
    panel,
    definitions,
    scope,
    hideTests,
    roles,
    send,
    fileScope,
    policyRule,
  ]);

  const graph = useMemo(() => compoundGraph(scene, labels), [scene, labels]);

  const pins = useMemo(
    () =>
      positions.flatMap(([key, x, y]) => {
        const id = graph.ids.get(key);
        return id === undefined
          ? []
          : [{ id, origin: [x, y] as [number, number] }];
      }),
    [positions, graph.ids],
  );

  function savePins(next: Pin[], reset = false) {
    const saved: StoredPin[] = reset
      ? []
      : positions.filter(([key]) => !graph.ids.has(key));
    for (const pin of next) {
      const card = scene?.cards[pin.id];
      if (card) saved.push([JSON.stringify(card.key), ...pin.origin]);
    }
    setSavedPins((previous) => new Map(previous).set(pinScope, saved));
    try {
      if (pinStorage && saved.length)
        localStorage.setItem(pinStorage, JSON.stringify(saved));
      else if (pinStorage) localStorage.removeItem(pinStorage);
    } catch {
      // This session still keeps the accepted positions.
    }
  }

  useEffect(() => {
    let current = true;
    void Promise.all(
      graph.items.map(async ({ id, label, kind }) => {
        const img = new Image();
        img.src = fileIconSource(label, kind !== "file");
        await img.decode().catch(() => {});
        return [id, img] as const;
      }),
    ).then((items) => {
      if (current) setIcons(new Map(items));
    });
    return () => {
      current = false;
    };
  }, [graph.items]);

  function openSource(
    path: string,
    focus?: Location,
    publish = true,
    reference?: DefinitionReferenceTarget | null,
  ) {
    setReader(true);
    if (innerWidth < 960) setExplorer(false);
    if (publish) setAddressFocus(focus);
    setSource(({ entries, index }) => {
      const current = entries[index];
      if (
        current?.path === path &&
        JSON.stringify(current.focus) === JSON.stringify(focus) &&
        JSON.stringify(current.reference) === JSON.stringify(reference)
      )
        return { entries, index };
      const next = [
        ...entries.slice(0, index < 0 ? entries.length : index + 1),
        { path, focus, reference },
      ];
      return { entries: next, index: next.length - 1 };
    });
  }

  function openScope(next: MapScope) {
    setBoard(undefined);
    definitionPick.current++;
    definitionOpening.current = undefined;
    restoredLegacy.current = true;
    setLegacyUnavailable(false);
    setExpiredDefinition(false);
    selectedCard.current = undefined;
    setScope(next);
    if (JSON.stringify(next) !== JSON.stringify(scope)) setShowAll(false);
    setSelection(undefined);
    setExpanded(undefined);
    setRoute(undefined);
    setResultParent(undefined);
    setResultOffset(0);
    changeGroup();
    setGapKind(undefined);
    setShared([]);
    setAddressFocus(undefined);
    setSource((history) => ({ ...history, index: -1 }));
    setPanel(next.kind === "file" ? "source" : "overview");
  }

  function changeRoles(next: typeof roles) {
    setRoles(next);
    if (partOpen) changeGroup();
  }

  function changeTests(hide: boolean) {
    setHideTests(hide);
    if (partOpen) changeGroup();
    // What the map opened by itself stays open, so a selection inside it survives.
    setExpanded((previous) => {
      if (previous) return previous;
      const open = projection?.scope === scopeId ? expandedKeys(scene) : [];
      return open.length ? open : undefined;
    });
  }

  function openFileScope(path: string) {
    if (fileScope?.path === path) return;
    const fileParent =
      scope.kind !== "file" &&
      graph.ids.has(JSON.stringify({ kind: "file", path }))
        ? scope
        : parent(path);
    const next = fileDefinitionScope(path, fileParent, { kind: "whole" });
    const id = JSON.stringify([snapshotIdentity, policyRule, next]);
    saveDefinitionExpansion(id, {
      ...definitionExpansion(id),
      explicitWhole: false,
    });
    openScope(next);
    setRoute({ kind: "file", path });
    openSource(path);
  }

  function focusDefinition(
    definition: Pick<MapDefinition, "key" | "token" | "location">,
    explicit = false,
  ) {
    const { location, key, token } = definition;
    if (fileScope && fileScope.path !== location.file && !explicit) {
      openSource(location.file, location);
      setPanel("source");
      return;
    }
    if (
      explicit ||
      !fileScope ||
      fileScope.view.kind === "focused" ||
      !fileExpansion?.explicitWhole
    ) {
      const target = fileDefinitionScope(
        location.file,
        fileScope?.path === location.file
          ? fileScope.parent
          : parent(location.file),
        { kind: "focused", anchor: token },
      );
      if (fileScope?.path === location.file) {
        if (activeDefinition?.token === token)
          rememberDefinitionAnchor(target, token);
        setScope(target);
      } else openScope(target);
    }
    setSelection({ kind: "definition", key });
    setRoute({ kind: "entity", key });
    selectedCard.current = { kind: "definition", token };
    changeGroup();
    setShared([]);
    openSource(location.file, location);
    setPanel("source");
  }

  function rememberDefinitionAnchor(next: MapScope, token: string) {
    const id = graph.ids.get(JSON.stringify({ kind: "definition", token }));
    const frame =
      id === undefined ? undefined : definitionCamera.current?.anchor(id);
    definitionOpening.current =
      frame && frame.zoom >= 0.7
        ? { scope: JSON.stringify([next, mapDirection]), token, frame }
        : undefined;
  }

  function showWholeFile() {
    if (!fileScope) return;
    if (fileScope.view.kind === "whole") {
      const current = definitionExpansion(fileStateId);
      saveDefinitionExpansion(fileStateId, { ...current, explicitWhole: true });
      invalidateFileExpansion((value) => value + 1);
      return;
    }
    const next = fileDefinitionScope(fileScope.path, fileScope.parent, {
      kind: "whole",
    });
    const id = JSON.stringify([snapshotIdentity, policyRule, next]);
    const stored = definitionExpansion(id);
    const outline = fileMap?.outline ?? [];
    const parents = new Map(outline.map((row) => [row.token, row.parent]));
    const ancestors = new Set<string>();
    for (
      let token = activeDefinition?.parent;
      token;
      token = parents.get(token)
    )
      ancestors.add(token);
    const defaultClosed = defaultDefinitionFolds(outline);
    saveDefinitionExpansion(id, {
      ...stored,
      collapsed: (stored.collapsed ?? defaultClosed).filter(
        (token) => !ancestors.has(token),
      ),
      explicitWhole: true,
    });
    if (activeDefinition) {
      rememberDefinitionAnchor(next, activeDefinition.token);
      setSelection({ kind: "definition", key: activeDefinition.key });
      selectedCard.current = {
        kind: "definition",
        token: activeDefinition.token,
      };
    }
    changeGroup();
    setShared([]);
    setScope(next);
  }

  function toggleDefinitionGroup(token: string) {
    if (!fileScope || !fileMap || !fileExpansion) return;
    const defaults =
      fileScope.view.kind === "whole"
        ? fileMap.outline.filter((row) => row.collapsed).map((row) => row.token)
        : defaultDefinitionFolds(fileMap.outline);
    const closed = new Set(fileExpansion.collapsed ?? defaults);
    if (!closed.delete(token)) closed.add(token);
    saveDefinitionExpansion(fileStateId, {
      ...fileExpansion,
      collapsed: [...closed],
    });
    invalidateFileExpansion((value) => value + 1);
  }

  function leaveFileScope() {
    if (!fileScope) return;
    openScope(fileScope.parent);
    setSelection({ kind: "file", path: fileScope.path });
    setRoute({ kind: "file", path: fileScope.path });
    setPanel("source");
    openSource(fileScope.path);
  }

  function togglePeerFile(path: string) {
    if (!fileExpansion) return;
    const closed = new Set(fileExpansion.peers);
    if (!closed.delete(path)) closed.add(path);
    saveDefinitionExpansion(fileStateId, {
      ...fileExpansion,
      peers: [...closed],
    });
    invalidateFileExpansion((value) => value + 1);
  }

  function locateDefinition(key: string, location: Location) {
    const pick = ++definitionPick.current;
    void send({
      kind: "map",
      query: {
        ...query,
        action: { kind: "definition-identity", path: location.file, key },
      },
    })
      .then((reply) => {
        if (
          pick === definitionPick.current &&
          reply.kind === "map" &&
          reply.result.kind === "definition-identity"
        )
          focusDefinition(reply.result.definition, true);
      })
      .catch((error: unknown) => {
        if (pick === definitionPick.current)
          setProblem(problemFrom(error, "snapshotFailed"));
      });
  }

  const sourceReference = currentSource?.reference;
  const sourceTarget = sourceReference
    ? {
        href: definitionAddress(
          fileDefinitionScope(
            sourceReference.location.file,
            fileScope?.path === sourceReference.location.file
              ? fileScope.parent
              : parent(sourceReference.location.file),
            { kind: "focused", anchor: sourceReference.token },
          ),
          { policyRule, roles, minimum, panel: "source" },
          sourceReference.location,
          hideTests,
        ),
        open: () =>
          locateDefinition(sourceReference.key, sourceReference.location),
      }
    : sourceReference;

  function openRow(row: Row, enter = false) {
    setBoard(undefined);
    if (row.target) {
      openTarget(row);
      return;
    }
    const next = row.route;
    if (!next) {
      if (row.location) openSource(row.location.file, row.location);
      return;
    }
    if (next.kind === "file" && enter) {
      openFileScope(next.path);
      return;
    }
    if (
      fileScope &&
      (next.kind === "file" || (next.kind === "files" && !enter))
    ) {
      setRoute(next);
      if (next.kind === "file") {
        changeGroup();
        setPanel("source");
        openSource(
          next.path,
          row.location ??
            (next.path === fileScope.path
              ? undefined
              : { file: next.path, line: 0 }),
        );
      }
      return;
    }
    if (next.kind === "entity" && row.location && (fileScope || enter)) {
      const recorded = fileMap?.outline.find((item) => item.key === next.key);
      if (recorded) focusDefinition(recorded);
      else locateDefinition(next.key, row.location);
      return;
    }
    savedDefinitionFocus.current = undefined;
    if (route)
      setResultParent({ route, offset: resultOffset, focus: addressFocus });
    setRoute(next);
    setResultOffset(row.offset ?? 0);
    setShared([]);
    changeGroup();
    setPanel(next.kind === "files" ? "overview" : "source");
    if (next.kind === "files") {
      if (enter) {
        openScope(
          next.directory ? { kind: "directory", path: next.directory } : root,
        );
        return;
      }
      selectedCard.current = { kind: "directory", path: next.directory };
      setSelection({
        kind: "boundary",
        scope: { kind: "directory", path: next.directory },
      });
      setAddressFocus(undefined);
      setSource((history) => ({ ...history, index: -1 }));
    } else if (next.kind === "file") {
      selectedCard.current = { kind: "file", path: next.path };
      if (!graph.ids.has(JSON.stringify(selectedCard.current))) {
        setScope(parent(next.path));
        setExpanded(noKeys);
      }
      setSelection({ kind: "file", path: next.path });
      openSource(next.path, row.location);
    } else if (next.kind === "entity") {
      if (row.location) {
        selectedCard.current = { kind: "file", path: row.location.file };
        if (!graph.ids.has(JSON.stringify(selectedCard.current))) {
          setScope(parent(row.location.file));
          setExpanded(noKeys);
        }
      }
      setSelection({ kind: "definition", key: next.key });
    } else if (row.location) {
      openSource(row.location.file, row.location);
    }
  }

  function clearSelection() {
    if (nothingSelected && panel === "overview" && !activeDefinition) return;
    clearedDefinitionScope.current =
      fileScope?.view.kind === "focused" ? scopeId : undefined;
    selectedCard.current = undefined;
    setRoute(undefined);
    setSelection(undefined);
    changeGroup();
    setShared([]);
    setAddressFocus(undefined);
    setSource((history) => ({ ...history, index: -1 }));
    setPanel("overview");
  }

  useEffect(() => {
    if (!action || lastAction.current === action.id) return;
    lastAction.current = action.id;
    if (board && action.kind === "clear") {
      setBoard([]);
      return;
    }
    if (action.kind === "explorer" || action.kind === "reader")
      setBoard(undefined);
    if (action.kind === "explorer") {
      setExplorer(!explorer);
      if (!explorer && innerWidth < 960) setReader(false);
    }
    if (action.kind === "reader") {
      setReader(!reader);
      if (!reader && innerWidth < 960) setExplorer(false);
    }
    if (action.kind === "tests" && testFilesAvailable) {
      changeTests(!hideTests);
    }
    if (action.kind === "gaps") {
      openScope(root);
      setReader(true);
      setPanel("gaps");
    }
    if (action.kind === "up") {
      if (fileScope) leaveFileScope();
      if (scope.kind === "directory") openScope(parent(scope.path));
      if (scope.kind === "cycle") openScope(scope.parent);
      if (scope.kind === "policy-module") openScope(root);
    }
    if (action.kind === "clear") {
      if (fileScope?.view.kind === "focused") {
        showWholeFile();
        return;
      }
      clearSelection();
    }
    if (action.kind === "result")
      openRow(action.row, action.row.route?.kind === "entity");
    if (
      action.kind === "zoom-in" ||
      action.kind === "zoom-out" ||
      action.kind === "fit"
    ) {
      workspace.current
        ?.querySelector<HTMLButtonElement>(
          `[data-map-shortcut="${action.kind}"]`,
        )
        ?.click();
    }
    if (action.kind === "previous-site") stepSite(-1);
    if (action.kind === "next-site") stepSite(1);
    if (action.kind === "find" || action.kind === "line") {
      if (!currentSource) return;
      setReader(true);
      setReaderAction({ kind: action.kind, id: action.id });
    }
  }, [action]);

  const navigation = useMemo<MapLocation["navigation"]>(
    () => ({
      section: "Structure",
      directory: scope.kind === "directory" ? scope.path : "",
      route: fileScope
        ? { kind: "file", path: fileScope.path }
        : (route ?? rootRoute),
      offset: resultOffset,
      hideTests,
      focus: addressFocus,
      parent: resultParent,
      map: {
        scope,
        board,
        policyRule,
        selection:
          fileScope?.view.kind === "focused" && selection?.kind === "definition"
            ? undefined
            : selection,
        expanded: fileScope ? undefined : expanded,
        roles,
        minimum,
        panel,
      },
    }),
    [
      scope,
      fileScope,
      board,
      policyRule,
      route,
      selection,
      expanded,
      roles,
      minimum,
      panel,
      hideTests,
      addressFocus,
      resultParent,
      resultOffset,
    ],
  );
  useLayoutEffect(() => {
    const location = {
      navigation,
      basis: retryBasis,
      route,
      selection,
      source,
      card: selectedCard.current,
      direction: mapDirection,
    };
    latestNavigation.current = location;
    if (!projectionPending && renderedProjection.current === projection)
      acceptedNavigation.current = location;
  }, [
    navigation,
    retryBasis,
    route,
    selection,
    source,
    projection,
    projectionPending,
    mapDirection,
  ]);
  useEffect(() => {
    const replace = firstAddress.current;
    firstAddress.current = false;
    onNavigate(navigation, replace);
  }, [navigation, onNavigate]);

  function restoreNavigation(location: MapLocation, replace: boolean) {
    const { navigation, route, selection, source, card } = location;
    const { map } = navigation;
    if (replace) firstAddress.current = true;
    if (location.direction !== mapDirection) toggleDirection();
    definitionPick.current++;
    selectedCard.current = card;
    setScope(map.scope);
    setBoard(map.board);
    setExpanded(map.expanded);
    setRoles(map.roles ?? []);
    setMinimum(map.minimum ?? 1);
    setHideTests(navigation.hideTests ?? true);
    setPanel(map.panel ?? defaultPanel(map.selection));
    setSelection(selection);
    setRoute(route);
    setSource(source);
    setAddressFocus(navigation.focus);
    setResultParent(navigation.parent);
    setResultOffset(navigation.offset);
    setShared([]);
    changeGroup();
  }

  function recoverNavigation() {
    const target = latestNavigation.current;
    if (!target) return;
    const previous = acceptedNavigation.current;
    setRetry({ target, basis: previous?.basis ?? target.basis });
    if (previous) {
      setProjection(renderedProjection.current);
      restoreNavigation(previous, true);
    }
  }

  function choose(item: MapItem) {
    if (projectionPending) return;
    setShared([]);
    changeGroup();
    setReader(true);
    if (item.kind === "edge") {
      const direction = scene?.directions[item.id];
      if (!direction) return;
      selectedCard.current = undefined;
      setSelection({ kind: "direction", direction: direction.key });
      setPanel("incoming");
      return;
    }
    const card = scene?.cards[item.id];
    if (!card) return;
    const key = card.key;
    if (card.definition) {
      focusDefinition(card.definition);
      return;
    }
    if (fileScope && key.kind === "file") {
      togglePeerFile(key.path);
      return;
    }
    if (
      key.kind === "file" ||
      key.kind === "directory" ||
      key.kind === "module-directory"
    ) {
      openRow({
        label: title(key),
        provenance: [],
        route:
          key.kind === "file"
            ? { kind: "file", path: key.path }
            : { kind: "files", directory: key.path },
      });
      selectedCard.current = key;
    } else {
      selectedCard.current = key;
      setRoute(undefined);
      setAddressFocus(undefined);
      setSource((history) => ({ ...history, index: -1 }));
      setSelection(
        key.kind === "policy-module" && scene?.active_rule
          ? {
              kind: "boundary",
              scope: {
                kind: "policy-module",
                rule: scene.active_rule,
                name: key.name,
              },
            }
          : { kind: "scope" },
      );
      setPanel(key.kind === "policy-module" ? "overview" : "source");
      const representative = scene?.card_details[item.id]?.representative_file;
      if (representative) openSource(representative);
    }
  }

  function showShared(ids: number[]) {
    if (projectionPending) return;
    selectedCard.current = undefined;
    setSelection(undefined);
    setRoute(undefined);
    changeGroup();
    setPanel("source");
    sharedRequest.current = query;
    setShared(
      ids.flatMap((id) =>
        scene?.directions[id] ? [scene.directions[id]] : [],
      ),
    );
    setReader(true);
  }

  function enter(id: number) {
    if (projectionPending) return;
    const card = scene?.cards[id];
    const key = card?.key;
    if (card?.definition) {
      if (
        fileScope?.path === card.definition.location.file &&
        (card.expanded || card.definition.collapsed)
      )
        toggleDefinitionGroup(card.definition.token);
      else focusDefinition(card.definition, true);
      return;
    }
    if (key?.kind === "file") {
      if (fileScope) togglePeerFile(key.path);
      else openFileScope(key.path);
      return;
    }
    if (key?.kind === "directory" || key?.kind === "module-directory")
      openScope({ kind: "directory", path: key.path });
    if (key?.kind === "policy-module" && scene?.active_rule)
      openScope({
        kind: "policy-module",
        rule: scene.active_rule,
        name: key.name,
      });
  }

  const cardKey =
    (fileScope && activeDefinition && selection?.kind !== "direction"
      ? { kind: "definition", token: activeDefinition.token }
      : selectedCard.current) ??
    (selection?.kind === "boundary"
      ? selection.scope.kind === "directory"
        ? { kind: "directory", path: selection.scope.path }
        : selection.scope.kind === "policy-module"
          ? { kind: "policy-module", name: selection.scope.name }
          : undefined
      : undefined);
  const selectedId = cardKey
    ? graph.ids.get(JSON.stringify(cardKey))
    : selection?.kind === "file"
      ? graph.ids.get(JSON.stringify({ kind: "file", path: selection.path }))
      : undefined;
  const directionId =
    selection?.kind === "direction"
      ? scene?.directions.findIndex(
          (row) =>
            JSON.stringify(row.key) === JSON.stringify(selection.direction),
        )
      : policyMapDirection
        ? scene?.directions.indexOf(policyMapDirection)
        : undefined;
  const split = scene?.cycle_analysis?.splits.find(
    (row) => row.direction === directionId,
  );
  const splitTotal = split && scene?.directions[split.direction].references;
  const selected: MapItem | undefined =
    selectedId !== undefined
      ? { kind: "card", id: selectedId }
      : directionId !== undefined && directionId >= 0
        ? { kind: "edge", id: directionId }
        : undefined;
  const selectedModel =
    selectedId === undefined ? undefined : scene?.cards[selectedId];
  const definitionCards = useMemo(
    () =>
      new Map(
        scene?.cards.flatMap(({ definition }, id) =>
          definition
            ? [
                [
                  id,
                  {
                    ...definition,
                    outside: definition.location.file !== fileMap?.path,
                    fileLabel: labels.get(definition.location.file),
                  },
                ] as const,
              ]
            : [],
        ),
      ),
    [scene, fileMap?.path, labels],
  );
  const definitionFocus = useMemo(() => {
    if (!fileScope || !activeDefinition || !scene) return undefined;
    const token = activeDefinition.token;
    const id = graph.ids.get(JSON.stringify({ kind: "definition", token }));
    if (id === undefined) return undefined;
    const checkpoint = definitionOpening.current;
    const opening =
      checkpoint?.scope === JSON.stringify([fileScope, mapDirection]) &&
      checkpoint.token === token
        ? checkpoint.frame
        : undefined;
    const parents = new Set<string>();
    const outline = new Map(
      fileMap?.outline.map((row) => [row.token, row.parent]),
    );
    for (
      let parent = activeDefinition.parent;
      parent;
      parent = outline.get(parent)
    )
      parents.add(parent);
    const peers =
      fileScope.view.kind === "focused"
        ? scene.cards.flatMap(({ key }, peer) =>
            peer !== id &&
            (key.kind !== "definition" || !parents.has(key.token))
              ? [peer]
              : [],
          )
        : [];
    return {
      id,
      opening,
      peers,
      revealLabel: (count: number, name: string) =>
        copy.revealPeer(formatNumber(count), name),
      returnLabel: copy.returnToDefinition(activeDefinition.name),
    };
  }, [
    activeDefinition,
    copy,
    fileMap,
    fileScope,
    formatNumber,
    graph.ids,
    mapDirection,
    scene,
  ]);
  const selectedDetails =
    selectedId === undefined ? undefined : scene?.card_details[selectedId];
  const frame = selectedDetails?.policy_frame;
  const cardExpanded = frame ? frame === "expanded" : selectedModel?.expanded;
  const moduleSelected = selectedModel?.key.kind === "policy-module";
  const representativeFile = selectedDetails?.representative_file;
  useEffect(() => {
    if (!moduleSelected || restoredRepresentative.current) return;
    restoredRepresentative.current = true;
    if (
      (panel === "source" || panel === "overview") &&
      !currentSource &&
      !addressFocus &&
      representativeFile
    )
      openSource(representativeFile);
  }, [moduleSelected, representativeFile, panel, currentSource, addressFocus]);
  const neighborhoodKey =
    fileScope || selection?.kind === "definition"
      ? undefined
      : selectedModel?.key;
  useEffect(() => {
    setTotals(undefined);
    if (
      projectionPending ||
      neighborhoodKey ||
      !selection ||
      !["file", "definition", "boundary"].includes(selection.kind)
    )
      return;
    let current = true;
    const count = async (incoming: boolean): Promise<DependencyTotals> => {
      const reply = await send({
        kind: "map",
        query: {
          scope,
          roles,
          hide_tests: hideTests,
          policy_rule: policyRule,
          action: {
            kind: "dependencies",
            selection,
            incoming,
            offset: 0,
            group: undefined,
          },
        },
      });
      if (reply.kind === "map" && reply.result.kind === "dependencies")
        return {
          groups: reply.result.total,
          references: reply.result.references,
          unplaced: reply.result.unplaced_targets,
          unlocated: reply.result.unlocated,
        };
      throw new Error("Dependency summary unavailable");
    };
    void Promise.all([count(true), count(false)])
      .then(([incoming, outgoing]) => {
        if (current) setTotals({ incoming, outgoing });
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [
    send,
    scope,
    roles,
    hideTests,
    policyRule,
    selection,
    neighborhoodKey,
    projectionPending,
  ]);

  useEffect(() => {
    setNeighborhood(undefined);
    if (projectionPending || !neighborhoodKey) return;
    let current = true;
    void send({
      kind: "map",
      query: {
        ...query,
        action: { kind: "neighborhoods", item: neighborhoodKey },
      },
    })
      .then((reply) => {
        if (
          !current ||
          reply.kind !== "map" ||
          reply.result.kind !== "neighborhoods"
        )
          return;
        setNeighborhood({
          incoming: reply.result.incoming,
          outgoing: reply.result.outgoing,
        });
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [neighborhoodKey, projectionPending, query, send]);
  const directionTabs = (["outgoing", "incoming"] as const).filter((tab) =>
    openPanels.includes(tab),
  );
  const scopeSummary =
    scene &&
    projection?.scope === scopeId &&
    unselected &&
    panel === "overview";
  // The overview keeps the whole panel until one of its references is opened.
  const readerSource =
    panel === "overview" && siteIndex === undefined ? undefined : currentSource;
  const directoryFiles =
    directoryView?.rows.filter((row) => row.route?.kind === "file") ?? [];
  const noRepresentative =
    (moduleSelected && !representativeFile) ||
    (directoryView && !directoryView.representative_file);
  const selectedFile =
    selection?.kind === "file"
      ? selection.path
      : fileScope && !activeDefinition
        ? fileScope.path
        : undefined;
  const fileHidden =
    hideTests &&
    (fileScope
      ? fileMap?.hidden === true
      : hiddenFile !== undefined && hiddenFile === selectedFile);
  const hiddenDefinitions = fileScope
    ? fileHidden
      ? (scene?.counts.definitions ?? 0)
      : 0
    : selection?.kind === "file" && hideTests
      ? (definitionDetail?.excluded ?? 0)
      : 0;
  const homePart = homeOf(parts, partSubject);
  function openPart(part: MapKey) {
    if (part.kind === "file")
      openRow({
        label: part.path,
        provenance: [],
        route: { kind: "file", path: part.path },
      });
    else if (part.kind === "policy-module" && scene?.active_rule)
      openScope({
        kind: "policy-module",
        rule: scene.active_rule,
        name: part.name,
      });
    else if (part.kind === "directory" || part.kind === "module-directory")
      openScope(
        part.path === "." ? root : { kind: "directory", path: part.path },
      );
  }
  const hiddenNotice = (fileHidden || hiddenDefinitions > 0) && (
    <p className="map-panel-notice" role="status">
      {fileHidden && copy.hiddenDefinitionFile}{" "}
      {hiddenDefinitions > 0 &&
        copy.hiddenDefinitions(formatNumber(hiddenDefinitions))}{" "}
      <button type="button" onClick={() => changeTests(false)}>
        {messages.includeTests}
      </button>
    </p>
  );
  const recordedLines = selectedFile
    ? definitionDetail?.facts.find(({ label }) => label.id === "recordedLines")
        ?.value
    : undefined;
  const selectedDirectory =
    route?.kind === "files" &&
    route.directory &&
    (scope.kind !== "directory" || scope.path !== route.directory)
      ? route.directory
      : undefined;
  const activeTitle =
    selection?.kind === "policy-direction"
      ? selection.from + " → " + selection.to
      : selection?.kind === "direction"
        ? title(selection.direction.from) +
          " → " +
          title(selection.direction.to)
        : activeDefinition
          ? activeDefinition.name
          : selection?.kind === "definition" && definitionDetail
            ? text(definitionDetail.title)
            : selectedDirectory
              ? leaf(selectedDirectory)
              : selectedModel
                ? title(selectedModel.key)
                : selection?.kind === "file"
                  ? title(selection)
                  : scope.kind === "cycle"
                    ? cycleTitle
                    : scopeTitle(boundary?.scope ?? scope, copy.home);
  const ink = useMemo(() => {
    const colours = new Map<number, string>();
    scene?.directions.forEach((row, id) => {
      if (row.policy?.verdict)
        colours.set(id, policyMarks[row.policy.verdict].color);
    });
    return colours;
  }, [scene]);
  const verdicts = useMemo(() => {
    const marks = new Map<number, string>();
    scene?.directions.forEach((row, id) => {
      if (row.policy?.verdict)
        marks.set(id, policyMarks[row.policy.verdict].mark + " ");
    });
    return marks;
  }, [scene]);
  const ruleEvidence =
    detail?.kind === "policy-direction"
      ? detail.evidence
      : directionId !== undefined && directionId >= 0
        ? scene?.directions[directionId]?.policy
        : undefined;
  const detailPaging =
    detail &&
    "next" in detail &&
    (detailPages.length || detail.next !== undefined) ? (
      <nav className="map-detail-paging" aria-label={copy.evidencePages}>
        <button
          type="button"
          disabled={!detailPages.length}
          onClick={() => sitePage()}
        >
          {panel === "gaps" ? copy.previousGapPage : messages.previousPaths}
        </button>
        <button
          type="button"
          disabled={detail.next === undefined}
          onClick={() => sitePage(detail.next)}
        >
          {panel === "gaps" ? copy.nextGapPage : messages.morePaths}
        </button>
      </nav>
    ) : null;

  const evidence = (grouping: MapEvidenceGrouping) => (
    <MapDependencyEvidence
      detail={detail}
      splitBasis={
        split && splitTotal && split.references !== splitTotal
          ? copy.splitBasis(
              formatNumber(split.references),
              formatNumber(splitTotal),
            )
          : undefined
      }
      unavailable={detailUnavailable}
      drawnDirection={drawnDirection || !!neighborDirection}
      filesOnly={!!neighborDirection || !!partOpen}
      grouping={evidenceGrouping ?? grouping}
      setGrouping={(grouping) => {
        setEvidenceGrouping(grouping);
        changeGroup();
      }}
      offset={detailOffset}
      paging={detailPaging}
      selectedSite={siteIndex}
      cachedSource={cachedSource}
      sourceFolder={sourceFolder}
      sourceRevision={sourceRevision}
      send={send}
      changeGroup={changeGroup}
      chooseSite={chooseSite}
      openTarget={(location) => {
        if (partOpen) changeGroup();
        openSource(location.file, location);
        setPanel("source");
      }}
    />
  );

  if (
    board &&
    !problem &&
    scope.kind === "snapshot" &&
    (projectionPending || scene?.active_rule)
  ) {
    return (
      <LayerMap
        send={send}
        hideTests={hideTests}
        scene={projection?.scope === scopeId ? scene : undefined}
        pending={projectionPending}
        selected={board}
        select={setBoard}
        close={() => setBoard(undefined)}
        open={(item) => {
          setBoard(undefined);
          choose(item);
        }}
      />
    );
  }
  return (
    <section
      className="compound-workspace"
      ref={workspace}
      aria-label={copy.map}
      data-explorer={explorer}
      data-reader={reader}
      data-reader-wide={wideReader}
      data-file-map={!!fileScope}
      style={widths}
    >
      {explorer && (
        <MapExplorer
          send={send}
          hideTests={hideTests}
          selected={
            route ??
            (scope.kind === "directory"
              ? { kind: "files", directory: scope.path }
              : undefined)
          }
          selectedFile={
            route?.kind === "entity" ? addressFocus?.file : undefined
          }
          fileDefinitions={
            fileScope && {
              path: fileScope.path,
              outline: fileMap?.outline,
              selected:
                route?.kind === "files" ||
                (route?.kind === "file" && route.path !== fileScope.path)
                  ? undefined
                  : activeDefinition?.token,
              collapsed:
                fileScope.view.kind === "focused"
                  ? (fileExpansion?.collapsed ??
                    defaultDefinitionFolds(fileMap?.outline ?? []))
                  : undefined,
              select: focusDefinition,
              toggle: toggleDefinitionGroup,
            }
          }
          label={copy.explorer}
          filterLabel={copy.filterTree}
          onPick={(row) => openRow(row, row.route?.kind === "entity")}
          onEnter={(row) => openRow(row, true)}
        />
      )}
      {explorer && (
        <ResizeHandle
          label={copy.explorerWidth}
          side="left"
          size={explorerWidth}
          minimum={explorerLimits.minimum}
          maximum={explorerLimits.maximum}
          resize={resizeExplorer}
        />
      )}
      {reader && !wideReader && (
        <ResizeHandle
          label={copy.readerWidth}
          side="right"
          size={readerWidth}
          minimum={readerLimits.minimum}
          maximum={readerLimits.maximum}
          resize={resizeReader}
        />
      )}
      <section ref={mapArea} className="compound-workspace-center">
        <header ref={toolbar} className="map-navigation">
          <button
            type="button"
            aria-label={copy.explorer}
            aria-pressed={explorer}
            onClick={() => {
              setExplorer(!explorer);
              if (!explorer && innerWidth < 960) setReader(false);
            }}
          >
            <AtlasIcon name="folder" />
          </button>
          <button type="button" onClick={() => openScope(root)}>
            {copy.home}
          </button>
          {scene?.active_rule && (
            <button
              type="button"
              onClick={() => {
                openScope(root);
                setExpanded([]);
                setRoles([]);
                setMinimum(1);
                setBoard([]);
              }}
            >
              {copy.board}
            </button>
          )}
          <DialogTrigger>
            <Button aria-label={copy.browseEvidence}>⋯</Button>
            <Popover className="compound-filter-popover">
              <Dialog aria-label={copy.browseEvidence}>
                {({ close }) => (
                  <>
                    <Button
                      autoFocus
                      onPress={() => {
                        close();
                        openRow({
                          label: messages.targets,
                          route: { kind: "targets" },
                          provenance: [],
                        });
                      }}
                    >
                      {messages.targets}
                    </Button>
                    <Button
                      onPress={() => {
                        close();
                        openRow({
                          label: messages.externals,
                          route: { kind: "externals" },
                          provenance: [],
                        });
                      }}
                    >
                      {messages.externals}
                    </Button>
                  </>
                )}
              </Dialog>
            </Popover>
          </DialogTrigger>
          {scope.kind !== "snapshot" && scope.kind !== "cycle" && (
            <code>{scopeTitle(scope, copy.home)}</code>
          )}
          {scope.kind === "cycle" && (
            <code className="map-scope-cycle">{cycleTitle}</code>
          )}
          {scope.kind !== "snapshot" && (
            <button
              type="button"
              aria-label={copy.up}
              onClick={() =>
                fileScope
                  ? leaveFileScope()
                  : openScope(
                      scope.kind === "directory"
                        ? parent(scope.path)
                        : scope.kind === "cycle"
                          ? scope.parent
                          : root,
                    )
              }
            >
              ↑
            </button>
          )}
          {!fileScope && selection?.kind === "file" && (
            <button type="button" onClick={() => openFileScope(selection.path)}>
              {copy.enterDefinition}
            </button>
          )}
          {fileScope && (
            <div className="map-definition-modes">
              <button
                type="button"
                onClick={showWholeFile}
                aria-pressed={fileScope.view.kind === "whole"}
              >
                {copy.wholeFile}
              </button>
              <button
                type="button"
                disabled={!activeDefinition}
                onClick={() => {
                  if (activeDefinition) focusDefinition(activeDefinition, true);
                }}
                aria-pressed={fileScope.view.kind === "focused"}
              >
                {copy.selectedDefinition}
              </button>
            </div>
          )}
          {(selectedDirectory ||
            (selectedModel &&
              !fileScope &&
              selectedModel.key.kind !== "file")) && (
            <button
              type="button"
              onClick={() => {
                if (selectedDirectory)
                  openScope({ kind: "directory", path: selectedDirectory });
                else if (selectedId !== undefined) enter(selectedId);
              }}
            >
              {copy.show}
            </button>
          )}
          {!fileScope &&
            selectedModel &&
            selectedModel.key.kind !== "file" &&
            frame !== "fixed" && (
              <button
                type="button"
                aria-pressed={cardExpanded}
                onClick={() =>
                  setExpanded((previous) => {
                    const items = previous ?? expandedKeys(scene);
                    return cardExpanded
                      ? items.filter(
                          (key) =>
                            JSON.stringify(key) !==
                            JSON.stringify(selectedModel.key),
                        )
                      : [...items, selectedModel.key];
                  })
                }
              >
                {cardExpanded ? "−" : "+"}
              </button>
            )}
          <MapFilters
            toolbar={toolbar}
            boundary={
              mapArea.current && mapArea.current.clientWidth >= 320
                ? mapArea.current
                : undefined
            }
            scene={!projectionPending ? scene : undefined}
            testFilesAvailable={testFilesAvailable}
            hideTests={hideTests}
            roles={roles}
            minimum={minimum}
            setHideTests={changeTests}
            setRoles={changeRoles}
            setMinimum={setMinimum}
            onOpenChange={setFilterOpen}
          />
        </header>
        {(failedLayout || problem) && (
          <div
            className="map-projection-error"
            data-layout-failure={failedLayout ? "" : undefined}
            data-retaining={Boolean(failedLayout?.recovered ?? scene)}
          >
            <StatePanel title={copy.canvas.unavailable}>
              {failedLayout ? (
                <Notice
                  description={copy.layoutFailed(
                    scopeTitle(failedLayout.scope, copy.home),
                    failedLayout.recovered,
                  )}
                  diagnosticText={failedLayout.diagnostic}
                  labels={messages}
                />
              ) : (
                problem && <ProblemNotice problem={problem} contextInDetails />
              )}
              {retryTarget && (
                <button
                  type="button"
                  className="shell-button shell-primary"
                  onClick={() => {
                    toolbar.current?.querySelector("button")?.focus();
                    setRetry(undefined);
                    setLayoutFailure(undefined);
                    restoreNavigation(retryTarget, false);
                    setRetryRevision((previous) => previous + 1);
                  }}
                >
                  {copy.retry}
                </button>
              )}
            </StatePanel>
          </div>
        )}
        {!failedLayout && !problem && !scene && (
          <div className="map-projection-error" role="status">
            <StatePanel title={copy.loadingScope} />
          </div>
        )}
        {scene?.expired_cycle && (
          <p role="status">
            {copy.expiredCycle}{" "}
            <button
              type="button"
              onClick={() => {
                if (scope.kind === "cycle") openScope(scope.parent);
              }}
            >
              {copy.up}
            </button>
          </p>
        )}
        {legacyUnavailable && <p role="status">{copy.expiredSite}</p>}
        {expiredDefinition && <p role="status">{copy.expiredDefinition}</p>}
        {fileMap?.hidden && (
          <p role="status">
            {copy.hiddenDefinitionFile}{" "}
            <button type="button" onClick={() => changeTests(false)}>
              {copy.clearFilters}
            </button>
          </p>
        )}
        {scene && (
          <CompoundMap
            items={graph.items}
            directions={graph.directions}
            flow={mapDirection}
            toggleDirection={toggleDirection}
            pins={pins}
            canReset={positions.length > 0}
            scope={pinScope}
            selected={selected}
            showCardCounts={showCounts}
            gapCards={gapCards}
            unavailableCards={unavailableCards}
            alwaysLabels={alwaysMapLabels}
            formatNumber={formatNumber}
            label={{
              map: copy.map,
              sites: copy.siteCount,
              ...copy.canvas,
              unavailable: undefined,
              retry: retryTarget ? undefined : copy.retry,
            }}
            onPins={savePins}
            onUnplacedLabels={setUnplacedLabels}
            onLegendChange={updateLegend}
            legendVerdict={legendVerdict}
            onSelect={choose}
            onClear={clearSelection}
            onShared={showShared}
            enter={enter}
            ink={ink}
            verdicts={verdicts}
            icon={icons}
            describe={(item) => {
              if (item.kind === "card") {
                const card = scene.cards[item.id];
                if (!card) return [];
                if (card.definition) {
                  const { name, raw_kind, location, hidden_members } =
                    card.definition;
                  return [
                    name,
                    [raw_kind, location.file + ":" + (location.line + 1)]
                      .filter(Boolean)
                      .join(" · "),
                    ...(hidden_members
                      ? [copy.memberCount(formatNumber(hidden_members))]
                      : []),
                  ];
                }
                const detail = scene.card_details[item.id];
                const lines = [
                  card.key.kind === "policy-module"
                    ? card.key.name
                    : card.key.kind === "definition"
                      ? card.key.token
                      : card.key.path,
                ];
                if (card.counts) {
                  lines.push(
                    card.key.kind === "file"
                      ? copy.cardDefinitionCount(
                          formatNumber(card.counts.definitions),
                        )
                      : copy.cardFileCount(formatNumber(card.counts.files)),
                  );
                }
                if (card.scope_gap)
                  lines.push(scopeCopy.status(card.scope_gap));
                if (detail?.recorded_gaps)
                  lines.push(
                    countGaps(detail.recorded_gaps, detail.hidden_test_files),
                  );
                return lines;
              }
              const direction = scene.directions[item.id];
              if (!direction) return [];
              const lines = [
                title(direction.key.from) + " → " + title(direction.key.to),
                copy.references(formatNumber(direction.references)),
              ];
              if (direction.policy?.verdict)
                lines.push(copy.policyVerdict[direction.policy.verdict]);
              if (direction.policy?.references !== undefined)
                lines.push(
                  copy.policy +
                    " · " +
                    formatNumber(BigInt(direction.policy.references)),
                );
              return lines;
            }}
            theme={theme}
            definitionCards={fileScope ? definitionCards : undefined}
            definitionFocus={definitionFocus}
            projectionPending={projectionPending}
            onLayout={(ready, error) => {
              if (ready) {
                setLayoutFailure((failure) =>
                  failure?.recovered && failure.basis === retryBasis
                    ? failure
                    : undefined,
                );
                renderedProjection.current = projection;
                setPaintedProjection(projection);
                acceptedNavigation.current = latestNavigation.current;
              } else {
                const previous = acceptedNavigation.current;
                setLayoutFailure({
                  basis: previous?.basis ?? retryBasis,
                  scope,
                  diagnostic: problemFrom(error, "requestFailed").diagnostic,
                  recovered: !!previous,
                });
                if (previous) recoverNavigation();
              }
            }}
            definitionCamera={definitionCamera}
          />
        )}
        <section className="map-accessible-items" aria-label={copy.mapItems}>
          <div className="map-panel-title">
            <h2>{copy.mapItems}</h2>
          </div>
          <div className="map-accessible-items-scroll">
            <ul>
              {graph.items.map((item) => {
                const detail = scene?.card_details[item.id];
                return (
                  <li key={item.id}>
                    <button
                      type="button"
                      aria-label={
                        detail?.recorded_gaps
                          ? item.label +
                            " · " +
                            countGaps(
                              detail.recorded_gaps,
                              detail.hidden_test_files,
                            )
                          : undefined
                      }
                      onClick={() => choose({ kind: "card", id: item.id })}
                      onDoubleClick={() => enter(item.id)}
                      onKeyDown={(event) => {
                        if (
                          event.key === "Enter" &&
                          (fileScope ||
                            scene?.cards[item.id]?.key.kind === "file")
                        ) {
                          event.preventDefault();
                          enter(item.id);
                        }
                      }}
                    >
                      {item.label}
                    </button>
                  </li>
                );
              })}
            </ul>
            <ul>
              {graph.directions.map((direction) => (
                <li key={direction.id}>
                  <button
                    type="button"
                    onClick={() => choose({ kind: "edge", id: direction.id })}
                  >
                    {graph.items[direction.from]?.label} →{" "}
                    {graph.items[direction.to]?.label} ·{" "}
                    {formatNumber(direction.count)}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        </section>
        <div className="map-legend-slot">
          <ul
            className="map-legend"
            aria-label={copy.legend}
            aria-hidden={!scene || !legend}
          >
            {scene && legend?.single && (
              <li>
                <i aria-hidden="true" className="map-legend-single" />
                {copy.singleDirection}
              </li>
            )}
            {scene && legend?.shared && (
              <li>
                <i aria-hidden="true" className="map-legend-shared" />
                {copy.shared}
              </li>
            )}
            {scene && legend?.feedback && (
              <li>
                <i aria-hidden="true" className="map-legend-feedback" />
                {copy.feedbackDirection}
              </li>
            )}
            {scene && legend?.outgoing && (
              <li style={{ color: "var(--map-outgoing)" }}>
                ─ {copy.outgoing}
              </li>
            )}
            {scene && legend?.incoming && (
              <li style={{ color: "var(--map-incoming)" }}>
                ─ {copy.incoming}
              </li>
            )}
            {scene &&
              (["allowed", "test-only", "violation", "held"] as const).map(
                (verdict) => {
                  const { color } = policyMarks[verdict];
                  const mark = policyMarks[verdict].mark + " ";
                  return legend?.verdicts.includes(mark) ? (
                    <li key={verdict} style={{ color: `var(${color})` }}>
                      <button
                        type="button"
                        aria-pressed={legendVerdict === mark}
                        onClick={() =>
                          setLegendFocus(
                            legendVerdict === mark
                              ? undefined
                              : { scope, mark },
                          )
                        }
                      >
                        {mark}
                        {copy.policyVerdict[verdict]}
                      </button>
                    </li>
                  ) : null;
                },
              )}
          </ul>
        </div>
      </section>
      {reader && (
        <aside className="map-selection" aria-label={activeTitle}>
          <header className="map-panel-title">
            <h2 title={activeTitle}>{activeTitle}</h2>
            {homePart && <HomePart home={homePart} open={openPart} />}
            {!readerSource && !scopeSummary && (
              <button
                type="button"
                className="map-reader-width"
                aria-pressed={wideReader}
                onClick={() => setWideReader((value) => !value)}
              >
                {copy.widen}
              </button>
            )}
          </header>
          <Tabs
            className="react-aria-Tabs map-inspector-tabs"
            data-source={Boolean(readerSource)}
            selectedKey={panel}
            onSelectionChange={(value) => {
              setPanel(value as Panel);
              setEvidenceGrouping(undefined);
              changeGroup();
            }}
          >
            <TabList aria-label={activeTitle}>
              {openPanels.includes("overview") && (
                <Tab id="overview">{copy.overview}</Tab>
              )}
              {openPanels.includes("source") && (
                <Tab id="source">{copy.source}</Tab>
              )}
              {openPanels.includes("definitions") && (
                <Tab id="definitions" aria-label={copy.definitions}>
                  {copy.definitions}
                  <span className="map-tab-count" aria-hidden="true">
                    {(selection?.kind === "file" ||
                      selection?.kind === "definition") &&
                    definitionDetail?.total !== undefined &&
                    !fileHidden
                      ? formatNumber(definitionDetail.total)
                      : ""}
                  </span>
                </Tab>
              )}
              {directionTabs.map((tab) => (
                <Tab key={tab} id={tab} aria-label={copy[tab]}>
                  {copy[tab]}
                  <span className="map-tab-count" aria-hidden="true">
                    {!fileHidden &&
                    (neighborhood || (totals && !neighborhoodKey))
                      ? formatNumber(
                          neighborhood?.[tab].items ??
                            (fileScope
                              ? totals?.[tab].references
                              : totals?.[tab].groups) ??
                            0,
                        )
                      : ""}
                  </span>
                </Tab>
              ))}
              {panel === "gaps" && <Tab id="gaps">{copy.gaps}</Tab>}
            </TabList>
            <div className="map-inspector-metadata">
              {fileScope?.view.kind === "whole" &&
                !!activeDefinition?.internal_references && (
                  <button
                    type="button"
                    onClick={() => {
                      changeGroup();
                      setEvidenceGrouping("depending-file");
                      setSelection({
                        kind: "definition-group",
                        key: activeDefinition.key,
                      });
                      setPanel("incoming");
                    }}
                  >
                    {copy.internalReferences(
                      formatNumber(activeDefinition.internal_references),
                    )}
                  </button>
                )}
              {selectedFile && (
                <div className="map-file-facts">
                  <span title={selectedFile}>{selectedFile}</span>
                  {recordedLines !== undefined && (
                    <span>
                      {text(recordedLines)}
                      {copy.lineUnit}
                    </span>
                  )}
                </div>
              )}
              {!fileHidden &&
                panel !== "overview" &&
                (neighborhood || totals) && (
                  <div className="map-selection-totals">
                    {(["incoming", "outgoing"] as const).map((tab) => {
                      const drawn = neighborhood?.[tab];
                      const detail = totals?.[tab];
                      if (drawn)
                        return (
                          <span key={tab}>
                            {copy.mapDependencyTotal(
                              copy[tab],
                              formatNumber(drawn.items),
                              formatNumber(drawn.references),
                            )}
                          </span>
                        );
                      if (detail && !neighborhoodKey)
                        return (
                          <span key={tab}>
                            {fileScope
                              ? [
                                  copy[tab],
                                  copy.siteCount(
                                    formatNumber(detail.references),
                                  ),
                                  detail.unplaced
                                    ? copy.unplacedTargetCount(
                                        formatNumber(detail.unplaced),
                                      )
                                    : null,
                                  detail.unlocated
                                    ? formatNumber(detail.unlocated) +
                                      " " +
                                      copy.unlocated
                                    : null,
                                ]
                                  .filter(Boolean)
                                  .join(" · ")
                              : copy.dependencyTotal(
                                  copy[tab],
                                  formatNumber(detail.groups),
                                  formatNumber(detail.references),
                                  tab === "incoming",
                                )}
                          </span>
                        );
                      return null;
                    })}
                  </div>
                )}
              {policy?.kind === "unavailable" && (
                <p className="map-panel-notice" role="status">
                  {copy.policyUnavailable(policy.reason, policy.attachmentFile)}
                </p>
              )}
              {scene &&
                selection?.kind !== "direction" &&
                selection?.kind !== "policy-direction" && (
                  <div className="map-scope-facts">
                    {!scopeCountsReady ? (
                      <span
                        className="map-scope-count-placeholder"
                        aria-hidden="true"
                      />
                    ) : (
                      <>
                        {selection && <span>{copy.scope}</span>}
                        {scene.scope_gap && (
                          <span>
                            <AtlasIcon name="gap" />{" "}
                            {scopeCopy.status(scene.scope_gap)}
                          </span>
                        )}
                        {(!scene.scope_gap || scene.counts.files > 0) && (
                          <span className="map-scope-counts">
                            {copy.cardFileCount(
                              formatNumber(scene.counts.files),
                            )}
                            {" · "}
                            {copy.cardDefinitionCount(
                              formatNumber(scene.counts.definitions),
                            )}
                          </span>
                        )}
                        <button
                          type="button"
                          onClick={() => {
                            changeGroup();
                            setPanel("gaps");
                          }}
                        >
                          {countGaps(scene.gaps, scene.hidden_test_files)}
                        </button>
                      </>
                    )}
                  </div>
                )}
              {!!unplacedLabels.length && (
                <section
                  className="map-unplaced-counts"
                  aria-label={copy.unplacedCounts}
                >
                  <h3>{copy.unplacedCounts}</h3>
                  <ul className="map-evidence-rows compound-map-unplaced">
                    {unplacedLabels.map((id) => {
                      const direction = graph.directions[id];
                      return (
                        direction && (
                          <li key={id}>
                            <button
                              type="button"
                              onClick={() => choose({ kind: "edge", id })}
                            >
                              <AtlasIcon name="reference" />
                              <span>
                                {graph.items[direction.from]?.label} →{" "}
                                {graph.items[direction.to]?.label}
                              </span>
                              <small>{formatNumber(direction.count)}</small>
                              <span aria-hidden="true">▸</span>
                            </button>
                          </li>
                        )
                      );
                    })}
                  </ul>
                </section>
              )}
              {ruleEvidence && (
                <MapPolicyEvidence
                  rule={policySelection?.rule ?? scene?.active_rule}
                  evidence={ruleEvidence}
                  mapReferences={
                    directionId === undefined
                      ? undefined
                      : scene?.directions[directionId]?.references
                  }
                  basis={scene?.policy_count_basis}
                  withoutTestFiles={projection?.hideTests ?? hideTests}
                  selectedRoles={projection?.selectedRoles ?? false}
                  openSource={(location) => {
                    openSource(location.file, location);
                    setPanel("source");
                  }}
                />
              )}
              {!!shared.length && (
                <section className="map-shared-lines" aria-label={copy.shared}>
                  <h2>
                    {filterOpen || sharedRequest.current !== query
                      ? copy.previousDependencies
                      : copy.shared}
                  </h2>
                  <ul>
                    {shared.map(({ key, references }) => {
                      const id =
                        scene?.directions.findIndex(
                          (row) =>
                            JSON.stringify(row.key) === JSON.stringify(key),
                        ) ?? -1;
                      return (
                        <li key={JSON.stringify(key)}>
                          <button
                            type="button"
                            disabled={id < 0 || projectionPending}
                            onClick={() => choose({ kind: "edge", id })}
                          >
                            {title(key.from)} → {title(key.to)} ·{" "}
                            {formatNumber(references)}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              )}
            </div>
            {openPanels.includes("overview") && (
              <EvidenceTabPanel
                id="overview"
                active={panel === "overview"}
                hint={copy.moreBelow}
              >
                {hiddenNotice}
                <div className="map-scope-summary">
                  {partSubject && partsUnavailable && (
                    <p className="map-panel-notice" role="status">
                      {copy.evidenceUnavailable}
                    </p>
                  )}
                  {!fileHidden && partSubject && parts && (
                    <PartOverview
                      key={partKey}
                      subject={partSubject}
                      parts={parts}
                      opened={partOpen}
                      toggle={(part) => {
                        changeGroup();
                        setPanel("overview");
                        setOpenedPart(part && { ...part, subject: partKey });
                      }}
                      openPart={openPart}
                      evidence={evidence("referenced-definition")}
                    />
                  )}
                  {scopeSummary && (
                    <ScopeOverview
                      scene={scene}
                      scopeId={scopeId}
                      cycleNote={
                        scope.kind === "cycle" &&
                        !scene.expired_cycle &&
                        !scene.cycle_analysis
                          ? roles.length || minimum > 1
                            ? copy.splitFilters
                            : copy.splitLimit
                          : undefined
                      }
                      title={title}
                      choose={choose}
                      openFile={(path) =>
                        openRow({
                          label: path,
                          provenance: [],
                          route: { kind: "file", path },
                        })
                      }
                      showAll={showAll}
                      setShowAll={setShowAll}
                    />
                  )}
                </div>
                {unselected && !scopeSummary && (
                  <div className="map-source-empty">
                    <span
                      className="map-scope-count-placeholder"
                      aria-hidden="true"
                    />
                  </div>
                )}
              </EvidenceTabPanel>
            )}
            <TabPanel
              id="source"
              className="react-aria-TabPanel map-source-tab"
            >
              {fileHidden && hiddenNotice}
              {result && (
                <section
                  className="map-result-rows"
                  aria-label={text(result.title)}
                >
                  <header>
                    {resultParent && (
                      <button
                        type="button"
                        onClick={() => {
                          setRoute(resultParent.route);
                          setResultOffset(resultParent.offset);
                          setResultParent(undefined);
                        }}
                      >
                        {messages.back}
                      </button>
                    )}
                    <strong>{text(result.title)}</strong>
                  </header>
                  <ul>
                    {[...result.links, ...result.rows].map((row, index) => (
                      <li key={index}>
                        <button type="button" onClick={() => openRow(row)}>
                          {text(row.label)}{" "}
                          {row.detail && <small>{text(row.detail)}</small>}
                        </button>
                      </li>
                    ))}
                  </ul>
                  {(result.previous !== undefined ||
                    result.next !== undefined) && (
                    <nav>
                      <button
                        type="button"
                        disabled={result.previous === undefined}
                        onClick={() => setResultOffset(result.previous ?? 0)}
                      >
                        {messages.previousPaths}
                      </button>
                      <button
                        type="button"
                        disabled={result.next === undefined}
                        onClick={() => setResultOffset(result.next ?? 0)}
                      >
                        {messages.morePaths}
                      </button>
                    </nav>
                  )}
                </section>
              )}
              {!!directoryFiles.length && (
                <ul className="map-directory-files">
                  {directoryFiles.map((row) => (
                    <li key={text(row.label)}>
                      <button
                        type="button"
                        onClick={() =>
                          row.route?.kind === "file" &&
                          openSource(row.route.path)
                        }
                      >
                        {text(row.label)}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {!currentSource &&
                (noRepresentative || (!directoryFiles.length && !result)) && (
                  <div className="map-source-empty">
                    {!scopeCountsReady ? (
                      <span
                        className="map-scope-count-placeholder"
                        aria-hidden="true"
                      />
                    ) : noRepresentative ? (
                      <>
                        <h3>{copy.chooseSourceFile}</h3>
                        <p>{copy.noRepresentativeFile}</p>
                        <button
                          type="button"
                          onClick={() => {
                            setExplorer(true);
                            if (innerWidth < 960) setReader(false);
                            requestAnimationFrame(() =>
                              workspace.current
                                ?.querySelector<HTMLInputElement>(
                                  ".map-explorer input[type=search]",
                                )
                                ?.focus(),
                            );
                          }}
                        >
                          {copy.chooseInExplorer}
                        </button>
                      </>
                    ) : (
                      <p className="map-source-prompt">{copy.select}</p>
                    )}
                  </div>
                )}
            </TabPanel>
            <EvidenceTabPanel
              id="definitions"
              active={panel === "definitions"}
              hint={copy.moreBelow}
            >
              {hiddenNotice}
              {fileHidden ? null : fileMap && !activeDefinition ? (
                <section aria-label={copy.fileDefinitions}>
                  <ul className="map-detail-rows">
                    {fileMap.outline.map((definition) => (
                      <li key={definition.token}>
                        <button
                          type="button"
                          onClick={() => focusDefinition(definition)}
                        >
                          {definition.name} <small>{definition.raw_kind}</small>
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              ) : definitions.length ? (
                <section aria-label={copy.fileDefinitions}>
                  <MapDefinitionOutline
                    rows={definitions}
                    outline={outline}
                    open={openRow}
                  />
                </section>
              ) : selection?.kind === "definition" && definitionDetail ? (
                <ul className="map-detail-rows">
                  {definitionDetail.rows
                    .filter((row) => row.location)
                    .map((row, index) => (
                      <li key={index}>
                        <button
                          type="button"
                          onClick={() => {
                            if (!row.location) return;
                            openSource(row.location.file, row.location);
                            setPanel("source");
                          }}
                        >
                          {text(row.label)}
                        </button>
                      </li>
                    ))}
                </ul>
              ) : (
                <p>{copy.noEntries}</p>
              )}
              {(definitionDetail?.previous !== undefined ||
                definitionDetail?.next !== undefined) && (
                <nav
                  className="map-detail-paging"
                  aria-label={copy.definitions}
                >
                  <button
                    type="button"
                    onClick={() =>
                      setResultOffset(definitionDetail?.previous ?? 0)
                    }
                    disabled={definitionDetail?.previous === undefined}
                  >
                    {messages.previousResults}
                  </button>
                  <button
                    type="button"
                    onClick={() => setResultOffset(definitionDetail?.next ?? 0)}
                    disabled={definitionDetail?.next === undefined}
                  >
                    {messages.moreResults}
                  </button>
                </nav>
              )}
            </EvidenceTabPanel>
            {(["incoming", "outgoing"] as const).map((tab) => {
              return (
                <EvidenceTabPanel
                  id={tab}
                  key={tab}
                  active={panel === tab}
                  hint={copy.moreBelow}
                >
                  {neighborhood && (
                    <ul className="map-evidence-rows map-neighbor-rows">
                      {neighborhood[tab].rows.map(({ key, references }) => {
                        const endpoint = tab === "incoming" ? key.from : key.to;
                        const inside = tab === "incoming" ? key.to : key.from;
                        const active =
                          JSON.stringify(key) ===
                          JSON.stringify(neighborDirection);
                        const label = title(endpoint);
                        const crossesChild =
                          neighborhoodKey?.kind === "directory" &&
                          (inside.kind !== "directory" ||
                            inside.path !== neighborhoodKey.path);
                        const directionLabel = crossesChild
                          ? title(key.from) + " → " + title(key.to)
                          : label;
                        const path =
                          endpoint.kind === "policy-module"
                            ? endpoint.name
                            : endpoint.kind === "definition"
                              ? label
                              : endpoint.path;
                        const count = copy.siteCount(formatNumber(references));
                        return (
                          <li key={JSON.stringify(key)}>
                            <button
                              type="button"
                              aria-label={
                                (crossesChild ? directionLabel : path) +
                                " · " +
                                count
                              }
                              aria-expanded={active}
                              onClick={() => {
                                changeGroup();
                                setNeighbor(
                                  active
                                    ? undefined
                                    : { basis: neighborBasis, key },
                                );
                              }}
                            >
                              <FileIcon
                                path={path}
                                directory={endpoint.kind !== "file"}
                              />
                              <span>{directionLabel}</span>
                              <small>{count}</small>
                              <span aria-hidden="true">
                                {active ? "▾" : "▸"}
                              </span>
                            </button>
                            {active && (
                              <div className="map-neighbor-evidence">
                                {evidence(
                                  tab === "incoming" || drawnDirection
                                    ? "depending-file"
                                    : "referenced-definition",
                                )}
                              </div>
                            )}
                          </li>
                        );
                      })}
                    </ul>
                  )}
                  {neighborhood?.[tab].outside_references !== undefined && (
                    <p className="map-outside-dependencies">
                      {copy.outsideDependencies(
                        copy[tab],
                        formatNumber(neighborhood[tab].outside_references ?? 0),
                      )}
                    </p>
                  )}
                  {neighborhood && !neighborDirection && (
                    <p className="map-detail-basis">{copy.drawnBasis}</p>
                  )}
                  {fileHidden
                    ? hiddenNotice
                    : !neighborhoodKey &&
                      evidence(
                        tab === "incoming" || drawnDirection
                          ? "depending-file"
                          : "referenced-definition",
                      )}
                </EvidenceTabPanel>
              );
            })}
            {panel === "gaps" && (
              <TabPanel id="gaps">
                {scene && (
                  <GapReader
                    kinds={scene.gap_kinds}
                    openKind={openGapKind}
                    file={gapGroup}
                    detail={detail}
                    unavailable={detailUnavailable}
                    preview={{
                      cachedSource,
                      sourceFolder,
                      sourceRevision,
                      send,
                    }}
                    paging={detailPaging}
                    toggleKind={(kind) => {
                      changeGroup();
                      setGapKind(kind === openGapKind ? null : kind);
                    }}
                    selectFile={(key) => {
                      changeGroup();
                      setGapGroup(key);
                      pendingGapFile.current = key;
                    }}
                    closeFile={() => changeGroup()}
                    openLocation={(location) =>
                      openSource(location.file, location)
                    }
                  />
                )}
              </TabPanel>
            )}
          </Tabs>
          {readerSource && (
            <div className="map-reader-source">
              {siteIndex !== undefined && detail?.kind === "sites" && (
                <nav className="map-source-sites" aria-label={copy.incoming}>
                  <button
                    type="button"
                    disabled={siteIndex === 0}
                    onClick={() => stepSite(-1)}
                  >
                    {messages.previousSite}
                  </button>
                  <span>
                    {formatNumber(siteIndex + 1)} / {formatNumber(detail.total)}
                  </span>
                  <button
                    type="button"
                    disabled={siteIndex + 1 >= detail.total}
                    onClick={() => stepSite(1)}
                  >
                    {messages.nextSite}
                  </button>
                </nav>
              )}
              {currentSource ? (
                <>
                  {shared.length > 0 && (
                    <p className="map-source-previous">{copy.previousSource}</p>
                  )}
                  <SourcePane
                    key={currentSource.path}
                    path={currentSource.path}
                    focus={shared.length ? undefined : currentSource.focus}
                    referenceTarget={shared.length ? undefined : sourceTarget}
                    send={send}
                    onEntity={(route, location) => {
                      if (location) openSource(location.file, location);
                      else openRow({ label: "", provenance: [], route });
                    }}
                    cachedSource={cachedSource}
                    sourceFolder={sourceFolder}
                    hasOriginals={hasOriginals}
                    wrapSource={wrapSource}
                    hideTests={hideTests}
                    onAttachment={sourceAttached}
                    onFolder={refreshSourceEvidence}
                    mapReader={{
                      action: readerAction,
                      back:
                        source.index > 0
                          ? () =>
                              setSource((history) => ({
                                ...history,
                                index: history.index - 1,
                              }))
                          : undefined,
                      forward:
                        source.index < source.entries.length - 1
                          ? () =>
                              setSource((history) => ({
                                ...history,
                                index: history.index + 1,
                              }))
                          : undefined,
                      wide: wideReader,
                      toggleWidth: () => setWideReader((value) => !value),
                    }}
                  />
                </>
              ) : null}
            </div>
          )}
        </aside>
      )}
    </section>
  );
}
