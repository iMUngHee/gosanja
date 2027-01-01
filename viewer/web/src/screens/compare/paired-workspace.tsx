import {
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
} from "react";
import { Button, Dialog, DialogTrigger, Popover } from "react-aria-components";
import type {
  Location,
  MapDirectionKey,
  MapKey,
  MapParentScope,
  MapReply,
  PairedChange,
  PairedMapReply,
  PairedMapRequest,
  Route,
  Row,
  SummaryDirection,
} from "../../../bindings/gosanja_web.js";
import type { CompoundMapInput } from "../../../bindings/gosanja_map.js";
import type { Side } from "../../data/compare/commit-evidence.ts";
import {
  directoryChangeBookmark,
  type CompareAddress,
  type DiffBookmark,
  type PairedBookmark,
  type PairedSelection,
} from "../../data/compare/navigation.ts";
import type { Send } from "../../data/browser-worker.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { useScopeCopy } from "../../i18n/scope-copy.ts";
import { AtlasIcon } from "../../icons/icons.tsx";
import { CompoundMap } from "../../map/compound-map.tsx";
import type { MapItem } from "../../map/compound-painter.ts";
import { fileLabels, mapItemTitle } from "../../map/scene-data.ts";
import { MapExplorer } from "../../panels/map-explorer.tsx";
import { MapFilters } from "../../panels/map-filters.tsx";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import {
  GapKindComparison,
  GapKindDisclosure,
} from "../../panels/gap-help.tsx";
import { BuildNotice, StatePanel } from "../../ui/notice.tsx";
import { MapWorkspace } from "../../ui/map-workspace.tsx";
import { PairedDirectionPanel } from "./paired-direction.tsx";
import type { EvidenceSummary } from "./evidence.tsx";
import { PairedDiffEvidence } from "./paired-diff-evidence.tsx";
import {
  SummaryCollection,
  useSummaryCollection,
} from "./summary-collection.tsx";
import {
  directionCounts,
  directionTitle,
  pairedScene,
} from "../../map/compare-map.tsx";
import {
  PairedSource,
  snapshotSend,
  useReaderSide,
  type SourceTarget,
} from "./paired-source.tsx";
import "./paired-workspace.css";

type Scene = Extract<MapReply, { kind: "scene" }>;
type Pins = NonNullable<CompoundMapInput["pins"]>;
type Roles = NonNullable<PairedMapRequest["roles"]>;
const root: MapParentScope = { kind: "snapshot" };
const sides: Side[] = ["old", "new"];
const directionGroups = [
  ["added", "addedDirections"],
  ["removed", "removedDirections"],
  ["changed", "changedDirections"],
  ["sites-moved", "movedDirections"],
] as const;
const changeKinds: PairedChange[] = [
  "added",
  "changed",
  "removed",
  "sites-moved",
  "retained",
];
const emptyAppearance = new Map();
const bundleCommand = "gosanja diff OLD NEW --bundle --out comparison.gj";

function parent(scope: MapParentScope): MapParentScope {
  if (scope.kind !== "directory") return root;
  const slash = scope.path.lastIndexOf("/");
  return slash < 0
    ? root
    : { kind: "directory", path: scope.path.slice(0, slash) };
}

function cardScope(card: MapKey, rule?: string): MapParentScope | undefined {
  if (card.kind === "file" || card.kind === "definition") return;
  if (card.kind === "policy-module")
    return rule ? { kind: "policy-module", rule, name: card.name } : undefined;
  return { kind: "directory", path: card.path };
}

function scopeTitle(scope: MapParentScope, home: string) {
  return scope.kind === "snapshot"
    ? home
    : scope.kind === "directory"
      ? scope.path
      : scope.name;
}

export type PairedStatus = {
  old: string;
  current: string;
  toolsMatch?: boolean;
  layersMatch?: boolean;
  testFiles?: PairedMapReply["test_files"];
  hideTests: boolean;
  summaryTestBasis: boolean;
  toggleTests: () => void;
};

export function PairedWorkspace({
  send,
  title,
  theme,
  onOpenAnother,
  hasDiff,
  earlierAddress,
  bundle,
  visible,
  bookmark,
  bookmarkRevision,
  openSide,
  onNavigation,
  archiveVerified,
  hasOriginals,
  evidence,
  onEvidence,
  onStatus,
}: {
  send: CompareSend;
  title: Record<Side, string>;
  theme: string;
  onOpenAnother: () => void;
  hasDiff: boolean;
  earlierAddress: CompareAddress;
  bundle: string;
  visible: boolean;
  bookmark?: PairedBookmark;
  bookmarkRevision?: number;
  openSide?: (
    side: Side,
    target: SourceTarget | undefined,
    hideTests: boolean,
  ) => Promise<void>;
  onNavigation: (bookmark: PairedBookmark, push: boolean) => void;
  archiveVerified?: boolean;
  hasOriginals: Record<Side, boolean>;
  evidence?: EvidenceSummary;
  onEvidence: (summary?: EvidenceSummary) => void;
  onStatus: (status?: PairedStatus) => void;
}) {
  const { labels } = useCompareText();
  const { formatNumber } = useDisplay();
  const copy = useMapCopy();
  const scopeCopy = useScopeCopy();
  const omittedScope = (paths: string[] | undefined) =>
    paths?.length ? (
      <small className="paired-omitted-scope">{scopeCopy.omitted(paths)}</small>
    ) : null;
  const text = labels.paired;
  const [scope, setScope] = useState<MapParentScope>(bookmark?.scope ?? root);
  const [policyRule, setPolicyRule] = useState(bookmark?.policyRule);
  const [selection, select] = useState<PairedSelection | undefined>(
    bookmark?.selection,
  );
  const [sources, setSources] = useState<
    Partial<Record<Side, SourceTarget>> | undefined
  >(bookmark?.sources);
  const [expanded, setExpanded] = useState<MapKey[]>(bookmark?.expanded ?? []);
  const [hideTests, setHideTests] = useState(bookmark?.hideTests ?? true);
  const [summaryTestBasis, setSummaryTestBasis] = useState(
    bookmark?.summaryTestBasis ?? false,
  );
  const [roles, setRoles] = useState<Roles>(bookmark?.roles ?? []);
  const [minimum, setMinimum] = useState(bookmark?.minimum ?? 1);
  const [changes, setChanges] = useState<PairedChange[]>(
    bookmark?.changes ?? [],
  );
  const [cycle, setCycle] = useState(bookmark?.cycle);
  const [collection, setCollection] = useState(bookmark?.collection);
  const [directoryEvidence, setDirectoryEvidence] = useState(
    bookmark?.directoryEvidence,
  );
  const [diff, setDiff] = useState<DiffBookmark | undefined>(bookmark?.diff);
  const firstNavigation = useRef(true);
  const appliedBookmark = useRef(bookmarkRevision);
  const recordNavigation = useEffectEvent(onNavigation);
  const navigation = useMemo<PairedBookmark>(
    () => ({
      scope,
      policyRule,
      selection,
      expanded,
      hideTests,
      summaryTestBasis,
      roles,
      minimum,
      changes,
      sources,
      cycle,
      collection,
      directoryEvidence,
      diff,
    }),
    [
      scope,
      policyRule,
      selection,
      expanded,
      hideTests,
      summaryTestBasis,
      roles,
      minimum,
      changes,
      sources,
      cycle,
      collection,
      directoryEvidence,
      diff,
    ],
  );
  useEffect(() => {
    if (!visible || appliedBookmark.current !== bookmarkRevision) return;
    recordNavigation(navigation, !firstNavigation.current);
    firstNavigation.current = false;
  }, [visible, navigation, bookmarkRevision]);
  const [flow, setFlow] = useState<CompoundMapInput["flow"]>("down");
  const [positions, setPositions] = useState<
    { key: MapKey; origin: Pins[number]["origin"] }[]
  >([]);
  const [shared, setShared] = useState<number[]>([]);
  const [unplaced, setUnplaced] = useState<number[]>([]);
  const [allDirections, setAllDirections] = useState(false);
  const [openGroups, setOpenGroups] = useState<PairedChange[]>([]);
  const [unplacedOpen, setUnplacedOpen] = useState(false);
  const [explorer, setExplorer] = useState(() => innerWidth > 760);
  const [readerOpen, setReaderOpen] = useState(
    () =>
      innerWidth > 760 ||
      Boolean(
        bookmark?.selection ||
        bookmark?.collection ||
        bookmark?.cycle ||
        bookmark?.diff,
      ),
  );

  useEffect(() => {
    if (!explorer || !readerOpen) return;
    const narrow = matchMedia("(max-width: 760px)");
    const collapse = () => {
      if (narrow.matches) setExplorer(false);
    };
    collapse();
    narrow.addEventListener("change", collapse);
    return () => narrow.removeEventListener("change", collapse);
  }, [explorer, readerOpen]);
  const [wideSource, setWideSource] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const [result, setResult] = useState<{
    request: PairedMapRequest;
    key: string;
    collection: boolean;
    pair: PairedMapReply;
    scene: Scene;
  }>();
  const lastResult = useRef(result);
  lastResult.current = result;
  const renderedResult = useRef(result);
  const admittedBookmark = useRef<PairedBookmark | undefined>(undefined);
  const admittedFlow = useRef(flow);
  const pinsScope = useRef<string | undefined>(undefined);
  const [retry, setRetry] = useState<{
    bookmark: PairedBookmark;
    basis: string;
    flow: typeof flow;
  }>();
  function applyBookmark(saved: PairedBookmark, replace: boolean) {
    if (replace) firstNavigation.current = true;
    sourceRequest.current++;
    setScope(saved.scope);
    setPolicyRule(saved.policyRule);
    select(saved.selection);
    setSources(saved.sources);
    setExpanded(saved.expanded ?? []);
    setHideTests(saved.hideTests ?? true);
    setSummaryTestBasis(saved.summaryTestBasis ?? false);
    setRoles(saved.roles ?? []);
    setMinimum(saved.minimum ?? 1);
    setChanges(saved.changes ?? []);
    setCycle(saved.cycle);
    setCollection(saved.collection);
    setDirectoryEvidence(saved.directoryEvidence);
    setDiff(saved.diff);
    setShared([]);
    setUnplaced([]);
  }
  const restoreBookmark = useEffectEvent(applyBookmark);
  useEffect(() => {
    if (appliedBookmark.current === bookmarkRevision) return;
    appliedBookmark.current = bookmarkRevision;
    setRetry(undefined);
    setProblem(undefined);
    setPositions([]);
    setFlow("down");
    restoreBookmark(bookmark ?? { scope: root }, true);
  }, [bookmarkRevision, bookmark]);
  const setTestFilter = useCallback((value: boolean) => {
    setCollection(undefined);
    setHideTests(value);
  }, []);
  const status = result?.pair;
  useEffect(() => {
    if (!visible) return;
    onStatus({
      old: title.old,
      current: title.new,
      toolsMatch: status?.tools_match,
      layersMatch: status?.layers_match,
      testFiles: status?.test_files,
      hideTests,
      summaryTestBasis,
      toggleTests: () => setTestFilter(!hideTests),
    });
    return () => onStatus(undefined);
  }, [
    visible,
    title.old,
    title.new,
    status,
    hideTests,
    summaryTestBasis,
    setTestFilter,
    onStatus,
  ]);
  const [cycles, setCycles] = useState<
    Partial<Record<Side, Extract<MapReply, { kind: "cycles" }>>>
  >({});
  const [cycleMap, setCycleMap] = useState<Scene>();
  const cycleLabels = useMemo(() => fileLabels(cycleMap), [cycleMap]);
  const cardTitle = (key: MapKey) =>
    (key.kind === "file" && cycleLabels.get(key.path)) || mapItemTitle(key);
  const toolbar = useRef<HTMLDivElement>(null);
  const sourceRequest = useRef(0);
  const oldSend = useMemo(() => snapshotSend(send, "old"), [send]);
  const newSend = useMemo(() => snapshotSend(send, "new"), [send]);
  const treeSend = useMemo<Send>(
    () => async (command) => {
      if (command.kind !== "query") return newSend(command);
      const reply = await send({ kind: "compareTree", request: command.query });
      if (reply.kind !== "compareSnapshotResult")
        throw new Error("Unexpected comparison explorer response");
      return reply.reply;
    },
    [send, newSend],
  );
  const oldReader = useReaderSide();
  const newReader = useReaderSide();
  const summary = useSummaryCollection(send, collection, policyRule);
  const collectionRows = summary.result?.page?.items;
  const collectionBookmarks = useMemo(
    () =>
      collectionRows?.map((row) =>
        directoryChangeBookmark(row, hideTests, policyRule),
      ),
    [collectionRows, hideTests, policyRule],
  );
  const summaryDirection =
    directoryEvidence && selection?.kind === "edge"
      ? selection.direction
      : undefined;
  const request = useMemo<PairedMapRequest>(
    () => ({
      scope,
      policy_rule: policyRule,
      expanded: collectionBookmarks
        ? Array.from(
            new Map(
              collectionBookmarks.flatMap((row) =>
                row.expanded.map((key) => [JSON.stringify(key), key] as const),
              ),
            ).values(),
          )
        : expanded,
      hide_tests: hideTests,
      summary_test_basis: summaryTestBasis,
      roles,
      minimum_references: minimum,
      changes,
      summary_directions: summaryDirection
        ? [summaryDirection]
        : (collectionBookmarks?.map((row) => row.selection.direction) ?? []),
    }),
    [
      scope,
      policyRule,
      expanded,
      collectionBookmarks,
      summaryDirection,
      hideTests,
      summaryTestBasis,
      roles,
      minimum,
      changes,
    ],
  );
  const requestKey = JSON.stringify(request);
  const desiredRequest = useRef(requestKey);
  desiredRequest.current = requestKey;
  const active = result?.key === requestKey ? result : undefined;
  const retryBasis = JSON.stringify([
    scope,
    expanded,
    hideTests,
    roles,
    minimum,
    changes,
    policyRule,
    summaryTestBasis,
    flow,
  ]);
  const restoredRetry = retry?.basis === retryBasis ? retry : undefined;
  useEffect(() => {
    if (retry && retry.basis !== retryBasis) setRetry(undefined);
  }, [retry, retryBasis]);
  const currentNavigation = useEffectEvent(() => navigation);
  useEffect(() => {
    if (active && renderedResult.current === active)
      admittedBookmark.current = navigation;
  }, [active, navigation]);
  const graph = useMemo(
    () =>
      result &&
      pairedScene(
        result.scene,
        result.collection
          ? {
              ...result.pair,
              directions: result.pair.summary_directions
                .filter((row) => row.map_line)
                .map((row) => row.direction),
            }
          : result.pair,
        formatNumber,
        text.attachArea,
      ),
    [result, formatNumber, text.attachArea],
  );
  const displayedScope = result
    ? JSON.stringify(result.request.scope)
    : undefined;
  const pins = useMemo(
    () =>
      (pinsScope.current === displayedScope ? positions : []).flatMap(
        ({ key, origin }) => {
          const id = graph?.ids.get(JSON.stringify(key));
          return id === undefined ? [] : [{ id, origin }];
        },
      ),
    [positions, graph, displayedScope],
  );
  const pair = active?.pair;
  const firstChangedFile = changes.length
    ? undefined
    : pair?.first_changed_file;
  const unavailableCards = useMemo(
    () =>
      new Set(
        graph?.cards.flatMap((card, id) => {
          const row = graph.pairCards.get(JSON.stringify(card));
          return row &&
            [row.previous, row.current].some(
              (side) =>
                side.kind === "value" &&
                side.value.scope_gap &&
                !side.value.counts,
            )
            ? [id]
            : [];
        }),
      ),
    [graph],
  );
  const filterScene = active && {
    ...active.scene,
    hidden_directions: active.pair.hidden_directions,
    eligible_directions: active.pair.eligible_directions,
    maximum_references: active.pair.maximum_references,
    hidden_test_files: active.pair.hidden_test_files,
    directions: active.pair.directions.length ? active.scene.directions : [],
  };
  const summaryProjection = summaryDirection
    ? active?.pair.summary_directions[0]
    : undefined;
  const selectedId =
    selection?.kind === "card"
      ? graph?.ids.get(JSON.stringify(selection.card))
      : selection?.kind === "edge" &&
          (!summaryDirection || summaryProjection?.map_line)
        ? graph?.directionIds.get(JSON.stringify(selection.direction))
        : undefined;
  const selected: MapItem | undefined =
    selection && selectedId !== undefined
      ? { kind: selection.kind, id: selectedId }
      : undefined;
  const selectedCard =
    selection?.kind === "card"
      ? graph?.pairCards.get(JSON.stringify(selection.card))
      : undefined;
  const selectedDirection =
    selection?.kind === "edge"
      ? summaryDirection
        ? summaryProjection?.direction
        : graph?.pairDirections.get(JSON.stringify(selection.direction))
      : undefined;
  const selectedPath =
    selection?.kind === "card" && selection.card.kind === "file"
      ? selection.card.path
      : undefined;

  useEffect(() => {
    if (lastResult.current?.key === requestKey) return;
    let current = true;
    setProblem(undefined);
    async function load() {
      const reply = await send({ kind: "comparePairedMap", request });
      if (
        !current ||
        desiredRequest.current !== requestKey ||
        reply.kind !== "comparePairedMapResult"
      )
        return;
      if (
        request.hide_tests &&
        !request.summary_test_basis &&
        !reply.map.test_files.some(Boolean)
      ) {
        // Without either file list the comparison cannot compute filtered deltas.
        firstNavigation.current = true;
        setHideTests(false);
        return;
      }
      const map = await newSend({
        kind: "map",
        query: { ...request, minimum_references: 1, action: { kind: "scene" } },
      }).catch(async (error: unknown) => {
        if (reply.map.item_counts.current !== 0) throw error;
        const old = await oldSend({
          kind: "map",
          query: { ...request, action: { kind: "scene" } },
        });
        if (old.kind !== "map" || old.result.kind !== "scene") throw error;
        return { ...old, result: { ...old.result, cards: [], directions: [] } };
      });
      if (
        current &&
        desiredRequest.current === requestKey &&
        map.kind === "map" &&
        map.result.kind === "scene"
      ) {
        setResult({
          request,
          key: requestKey,
          collection: !!currentNavigation().collection,
          pair: reply.map,
          scene: map.result,
        });
        performance.mark("gosanja.compare.paired");
      }
    }
    void load().catch((error) => {
      if (!current || desiredRequest.current !== requestKey) return;
      setProblem(problemFrom(error, "requestFailed"));
      recover(currentNavigation(), flow);
    });
    return () => {
      current = false;
    };
  }, [send, requestKey, newSend, oldSend]);

  function recover(target: PairedBookmark, targetFlow: typeof flow) {
    const previous = admittedBookmark.current;
    if (!previous) return;
    setRetry({
      bookmark: target,
      flow: targetFlow,
      basis: JSON.stringify([
        previous.scope,
        previous.expanded ?? [],
        previous.hideTests ?? true,
        previous.roles ?? [],
        previous.minimum ?? 1,
        previous.changes ?? [],
        previous.policyRule,
        previous.summaryTestBasis ?? false,
        admittedFlow.current,
      ]),
    });
    setResult(renderedResult.current);
    setFlow(admittedFlow.current);
    applyBookmark(previous, true);
  }

  useEffect(() => {
    let current = true;
    setCycleMap(undefined);
    if (!cycle) return;
    const read = cycle.side === "old" ? oldSend : newSend;
    void read({
      kind: "map",
      query: {
        scope: { kind: "cycle", id: cycle.id, parent: scope },
        policy_rule: policyRule,
        hide_tests: hideTests,
        action: { kind: "scene" },
      },
    })
      .then((reply) => {
        if (current && reply.kind === "map" && reply.result.kind === "scene")
          setCycleMap(reply.result);
      })
      .catch((error) => {
        if (current) setProblem(problemFrom(error, "requestFailed"));
      });
    return () => {
      current = false;
    };
  }, [cycle, scope, policyRule, hideTests, oldSend, newSend]);

  function openScope(next: MapParentScope) {
    sourceRequest.current++;
    setScope(next);
    select(undefined);
    setSources(undefined);
    setShared([]);
    setUnplaced([]);
    setCycles({});
    setCycle(undefined);
    setCollection(undefined);
    setDirectoryEvidence(false);
    setDiff(undefined);
  }

  function openSummaryDirection(row: SummaryDirection) {
    const target = directoryChangeBookmark(row, hideTests, policyRule);
    openScope(target.scope);
    setExpanded(target.expanded);
    chooseDirection(target.selection.direction);
    setDirectoryEvidence(true);
  }

  function chooseCard(card: MapKey, showSource = true) {
    const pending = ++sourceRequest.current;
    select({ kind: "card", card });
    setReaderOpen(true);
    if (innerWidth <= 760) setExplorer(false);
    setShared([]);
    if (card.kind !== "file" || !showSource) {
      setSources(undefined);
      return;
    }
    const row = graph?.pairCards.get(JSON.stringify(card));
    if (row) {
      setSources({
        old: row.previous.kind === "value" ? { path: card.path } : undefined,
        new: row.current.kind === "value" ? { path: card.path } : undefined,
      });
    } else {
      void Promise.all(
        sides.map(async (side) => {
          const reply = await send({
            kind: "compareHasFile",
            side,
            path: card.path,
          });
          return [
            side,
            reply.kind === "compareHasFileResult" && reply.recorded
              ? { path: card.path }
              : undefined,
          ] as const;
        }),
      )
        .then((targets) => {
          if (pending === sourceRequest.current)
            setSources(Object.fromEntries(targets));
        })
        .catch((error) => {
          if (pending === sourceRequest.current)
            setProblem(problemFrom(error, "requestFailed"));
        });
    }
  }

  function chooseDirection(direction: MapDirectionKey) {
    sourceRequest.current++;
    setDirectoryEvidence(false);
    select({ kind: "edge", direction });
    setReaderOpen(true);
    if (innerWidth <= 760) setExplorer(false);
    setSources(undefined);
    setShared([]);
  }

  function clearSelection() {
    if (!selection && !sources && !shared.length && !directoryEvidence)
      return false;
    sourceRequest.current++;
    select(undefined);
    setSources(undefined);
    setShared([]);
    setDirectoryEvidence(false);
    return true;
  }

  async function openSource(
    side: Side,
    location: Location,
    definitionKey?: string,
  ) {
    const pending = ++sourceRequest.current;
    const other = side === "old" ? "new" : "old";
    let counterpart = sources?.[other];
    if (counterpart?.path !== location.file) {
      counterpart = undefined;
      try {
        const reply = await send({
          kind: "compareHasFile",
          side: other,
          path: location.file,
        });
        if (reply.kind === "compareHasFileResult" && reply.recorded)
          counterpart = { path: location.file };
      } catch (error) {
        if (pending === sourceRequest.current)
          setProblem(problemFrom(error, "requestFailed"));
      }
    }
    if (pending === sourceRequest.current)
      setSources({
        [side]: { path: location.file, focus: location, definitionKey },
        [other]: counterpart,
      });
  }

  function readInMap(side: Side) {
    const target = sources?.[side];
    if (!target || !openSide) return;
    return () =>
      void openSide(side, target, hideTests).catch((error) =>
        setProblem(problemFrom(error, "requestFailed")),
      );
  }

  function openRow(row: Row, enter: boolean) {
    const route = row.route;
    if (route?.kind === "file") chooseCard({ kind: "file", path: route.path });
    else if (route?.kind === "files") {
      if (enter) openScope({ kind: "directory", path: route.directory });
      else chooseCard({ kind: "directory", path: route.directory });
    } else if (route?.kind === "entity" && row.location) {
      const location = row.location;
      chooseCard({ kind: "file", path: location.file }, false);
      const pending = sourceRequest.current;
      void Promise.all(
        sides.map(async (side) => {
          const result = await (side === "old" ? oldSend : newSend)({
            kind: "query",
            query: {
              route,
              offset: 0,
              hide_tests: hideTests,
              target: undefined,
            },
          });
          const focus =
            result.kind === "result"
              ? result.view.rows.find(
                  (entry) => entry.location?.kind === "definition",
                )?.location
              : undefined;
          return [
            side,
            focus
              ? { path: focus.file, focus, definitionKey: route["key"] }
              : undefined,
          ] as const;
        }),
      )
        .then((targets) => {
          if (pending === sourceRequest.current)
            setSources(Object.fromEntries(targets));
        })
        .catch((error) => {
          if (pending === sourceRequest.current)
            setProblem(problemFrom(error, "requestFailed"));
        });
    }
  }

  function enterCard(card?: MapKey) {
    if (!card) return;
    const next = cardScope(card, active?.scene.active_rule);
    if (next) openScope(next);
    else chooseCard(card);
  }

  function toggleGroup(card: MapKey) {
    const key = JSON.stringify(card);
    setExpanded((prior) =>
      prior.some((item) => JSON.stringify(item) === key)
        ? prior.filter((item) => JSON.stringify(item) !== key)
        : [...prior, card],
    );
  }

  async function listCycles(side: Side, offset = 0) {
    try {
      const read = side === "old" ? oldSend : newSend;
      const reply = await read({
        kind: "map",
        query: {
          scope,
          policy_rule: policyRule,
          hide_tests: hideTests,
          action: { kind: "cycles", offset },
        },
      });
      if (reply.kind === "map" && reply.result.kind === "cycles") {
        const page = reply.result;
        setCycles((saved) => ({ ...saved, [side]: page }));
      }
    } catch (error) {
      setProblem(problemFrom(error, "requestFailed"));
    }
  }

  function onEntity(side: Side, route: Route, focus?: Location) {
    if (focus)
      void openSource(
        side,
        focus,
        route.kind === "entity" ? route["key"] : undefined,
      );
    else if (route.kind === "file")
      chooseCard({ kind: "file", path: route.path });
  }

  function count(value?: number) {
    return value === undefined ? "–" : formatNumber(value);
  }

  function fileDefinitionCounts(row: PairedMapReply["items"][number]) {
    function value(side: typeof row.previous) {
      return side.kind === "value"
        ? side.value.counts?.definitions
        : side.kind === "absent"
          ? 0
          : undefined;
    }
    return copy.cardDefinitionCount(
      range(value(row.previous), value(row.current)),
    );
  }

  function range(old?: number, current?: number, comparable = true) {
    return count(old) + (comparable ? " → " : " / ") + count(current);
  }

  const selectedDirectory =
    selection?.kind === "card" &&
    (selection.card.kind === "directory" ||
      selection.card.kind === "module-directory")
      ? selection.card.path
      : scope.kind === "directory"
        ? scope.path
        : undefined;
  const fileRoute: Route | undefined = selectedPath
    ? { kind: "file", path: selectedPath }
    : selectedDirectory !== undefined
      ? { kind: "files", directory: selectedDirectory }
      : undefined;
  const comparisonIssue = (issues: PairedMapReply["direction_issues"]) =>
    issues.length ? (
      <span className="paired-comparison-issue">
        <strong>{text.notComparable}</strong>
        {issues.map((issue) => {
          const path =
            "path" in issue && issue.path !== "." ? " · " + issue.path : "";
          let reason = text.issues[issue.kind];
          if (issue.kind === "layer") {
            const layer = issue.layer.toLowerCase();
            const states = [issue.previous, issue.current];
            const present = states.indexOf("present");
            if (
              present >= 0 &&
              states.some(
                (state) => state === "absent" || state === "not-requested",
              )
            ) {
              reason = text.layerOnly(layer, title[sides[present]]);
            } else {
              reason = text.layerIssue(
                layer,
                `${title.old} ${text.layerStates[issue.previous]}`,
                `${title.new} ${text.layerStates[issue.current]}`,
              );
            }
          }
          return (
            <span key={JSON.stringify(issue)}>
              {reason}
              {path}
            </span>
          );
        })}
      </span>
    ) : null;
  const edgeRows = (kind?: PairedChange) =>
    pair?.directions
      .filter((row) => !kind || row.change === kind)
      .map((row) => (
        <li key={JSON.stringify(row.key)}>
          <button type="button" onClick={() => chooseDirection(row.key)}>
            <span>{directionTitle(row.key)}</span>
            <small>{directionCounts(row, formatNumber)}</small>
          </button>
        </li>
      ));
  const itemRows = pair?.items.filter(
    (row) => row.change && row.change !== "retained",
  );
  const cycleBases = pair?.cycle_test_basis.map((basis, index) =>
    basis === "includes-tests" && !pair.test_files[index]
      ? text.cyclesWithoutTestList
      : text.cycleTestBasis[basis],
  );
  const canvas = graph && (
    <CompoundMap
      items={graph.items}
      directions={graph.directions}
      history={graph.history}
      flow={flow}
      toggleDirection={() =>
        setFlow((value) => (value === "down" ? "right" : "down"))
      }
      pins={pins}
      onPins={(next) =>
        setPositions(
          next.flatMap(({ id, origin }) => {
            const key = graph.cards[id];
            return key ? [{ key, origin }] : [];
          }),
        )
      }
      canReset={pins.length > 0}
      scope={displayedScope ?? ""}
      projectionPending={!active}
      onLayout={(ready) => {
        if (ready) {
          renderedResult.current = result;
          admittedBookmark.current = navigation;
          admittedFlow.current = flow;
          if (pinsScope.current !== displayedScope) {
            pinsScope.current = displayedScope;
            setPositions([]);
          }
        } else if (renderedResult.current) {
          setProblem(
            problemFrom(new Error(copy.canvas.unavailable), "requestFailed"),
          );
          recover(navigation, flow);
        }
      }}
      selected={selected}
      onClear={clearSelection}
      showCardCounts
      unavailableCards={unavailableCards}
      alwaysLabels
      formatNumber={formatNumber}
      label={{ map: copy.map, sites: copy.siteCount, ...copy.canvas }}
      onUnplacedLabels={setUnplaced}
      onShared={(ids) => {
        select(undefined);
        setShared(ids);
        setReaderOpen(true);
      }}
      onSelect={(item) => {
        if (item.kind === "card") chooseCard(graph.cards[item.id]);
        else chooseDirection(graph.directionKeys[item.id]);
      }}
      enter={(id) => enterCard(graph.cards[id])}
      ink={graph.ink}
      verdicts={emptyAppearance}
      icon={emptyAppearance}
      describe={(item) => {
        if (item.kind === "card") {
          const card = graph.cards[item.id];
          const change = graph.history.itemChange.get(item.id);
          const row = graph.pairCards.get(JSON.stringify(card));
          const missing = row
            ? [row.previous, row.current].flatMap((side, index) =>
                side.kind === "value" && side.value.scope_gap
                  ? [
                      title[sides[index]] +
                        " · " +
                        scopeCopy.status(side.value.scope_gap),
                    ]
                  : [],
              )
            : [];
          return [
            mapItemTitle(card),
            ...(change ? [text[change]] : []),
            ...missing,
          ];
        }
        return [
          directionTitle(graph.directionKeys[item.id]),
          graph.history.directionCounts.get(item.id) ?? "",
        ];
      }}
      theme={theme}
    />
  );

  return (
    <MapWorkspace
      className="compound-workspace paired-workspace"
      sourceOpen={!!sources}
      dismissSelection={clearSelection}
      dismissDrawer={() => setReaderOpen(false)}
      dismissSource={() => setSources(undefined)}
    >
      {status && (
        <BuildNotice
          changes={status.build_changes}
          title={text.buildsDiffer}
          reason={text.buildEffect}
        />
      )}
      {explorer && (
        <MapExplorer
          send={treeSend}
          hideTests={hideTests}
          selected={fileRoute}
          label={copy.explorer}
          filterLabel={copy.filterTree}
          onPick={(row) => openRow(row, false)}
          onEnter={(row) => openRow(row, true)}
          rowStatus={(row) => {
            const route = row.route;
            if (route?.kind !== "file" && route?.kind !== "files") return;
            const card: MapKey =
              route.kind === "file"
                ? { kind: "file", path: route.path }
                : { kind: "directory", path: route.directory };
            const kind = graph?.pairCards.get(JSON.stringify(card))?.change;
            return kind && kind !== "retained" ? (
              <small className="paired-tree-status" data-change={kind}>
                {text[kind]}
              </small>
            ) : undefined;
          }}
        />
      )}
      <section className="compound-workspace-center">
        <header className="paired-scope">
          <div className="map-navigation paired-toolbar" ref={toolbar}>
            <button
              type="button"
              aria-label={copy.explorer}
              aria-pressed={explorer}
              onClick={() => {
                setExplorer(!explorer);
                if (!explorer && innerWidth <= 760) setReaderOpen(false);
              }}
            >
              <AtlasIcon name="folder" />
            </button>
            <h1 title={`${title.old} → ${title.new}`}>
              {title.old} → {title.new}
            </h1>
            {scope.kind !== "snapshot" && (
              <button
                type="button"
                aria-label={copy.up}
                onClick={() => openScope(parent(scope))}
              >
                ↑
              </button>
            )}
            <button type="button" onClick={() => openScope(root)}>
              {copy.home}
            </button>
            {scope.kind !== "snapshot" && (
              <code
                className="paired-scope-path"
                title={scopeTitle(scope, copy.home)}
              >
                {scopeTitle(scope, copy.home)}
              </code>
            )}
            {selection?.kind === "card" && selection.card.kind !== "file" && (
              <>
                <button type="button" onClick={() => enterCard(selection.card)}>
                  {copy.show}
                </button>
                <button
                  type="button"
                  aria-label={mapItemTitle(selection.card)}
                  onClick={() => toggleGroup(selection.card)}
                >
                  {expanded.some(
                    (key) =>
                      JSON.stringify(key) === JSON.stringify(selection.card),
                  )
                    ? "−"
                    : "+"}
                </button>
              </>
            )}
            <MapFilters
              scene={filterScene}
              testFilesAvailable={pair?.test_files.some(Boolean)}
              toolbar={toolbar}
              hideTests={hideTests}
              roles={roles}
              minimum={minimum}
              setHideTests={setTestFilter}
              setRoles={(value) => {
                setCollection(undefined);
                setRoles(value);
              }}
              setMinimum={(value) => {
                setCollection(undefined);
                setMinimum(value);
              }}
              onOpenChange={() => {}}
            />
            <DialogTrigger>
              <Button aria-label={text.changeKinds}>{text.changeKinds}</Button>
              <Popover className="compound-filter-popover">
                <Dialog aria-label={text.changeKinds}>
                  {changeKinds.map((kind) => (
                    <Button
                      key={kind}
                      autoFocus={kind === changeKinds[0]}
                      aria-pressed={changes.includes(kind)}
                      onPress={() =>
                        setChanges((prior) =>
                          prior.includes(kind)
                            ? prior.filter((value) => value !== kind)
                            : [...prior, kind],
                        )
                      }
                    >
                      {changes.includes(kind) && (
                        <span aria-hidden="true">✓ </span>
                      )}
                      {text[kind]}
                    </Button>
                  ))}
                </Dialog>
              </Popover>
            </DialogTrigger>
            <button
              type="button"
              className="paired-panel-toggle"
              aria-label={text.changes}
              aria-pressed={readerOpen}
              title={text.changes}
              onClick={() => {
                setReaderOpen(!readerOpen);
                if (!readerOpen && innerWidth <= 760) setExplorer(false);
              }}
            >
              <span
                className="shell-panel-icon"
                data-panel-side="right"
                aria-hidden="true"
              />
            </button>
            <button
              type="button"
              aria-label={labels.openAnother}
              title={labels.openAnother}
              onClick={onOpenAnother}
            >
              <AtlasIcon name="open" />
            </button>
          </div>
        </header>
        {problem && (
          <div className="map-projection-error" data-retaining={Boolean(graph)}>
            <StatePanel title={copy.canvas.unavailable}>
              <ProblemNotice problem={problem} contextInDetails />
              {restoredRetry && (
                <button
                  className="shell-button shell-primary"
                  type="button"
                  onClick={() => {
                    toolbar.current?.querySelector("button")?.focus();
                    setRetry(undefined);
                    setProblem(undefined);
                    setFlow(restoredRetry.flow);
                    applyBookmark(restoredRetry.bookmark, false);
                  }}
                >
                  {copy.retry}
                </button>
              )}
            </StatePanel>
          </div>
        )}
        {!graph && !problem && (
          <div role="status" className="map-projection-error">
            <StatePanel title={copy.loadingScope} />
          </div>
        )}
        {canvas && (
          <div className="paired-map">
            {canvas}
            <div className="map-legend-slot">
              <ul aria-label={copy.legend} className="map-legend paired-legend">
                {pair?.item_issues.length === 0 && (
                  <>
                    {(["added", "changed", "removed"] as const).map((kind) => (
                      <li key={kind} data-change={kind}>
                        <span aria-hidden="true">
                          {{ added: "+", changed: "∼", removed: "−" }[kind]}
                        </span>
                        {text[kind]}
                      </li>
                    ))}
                  </>
                )}
              </ul>
            </div>
          </div>
        )}
      </section>
      {readerOpen && (
        <aside
          className="map-selection paired-selection"
          aria-label={text.changes}
        >
          <header className="map-panel-title">
            <h2>
              {selection?.kind === "card"
                ? cardTitle(selection.card)
                : selection?.kind === "edge"
                  ? summaryDirection?.from.kind === "directory" &&
                    summaryDirection.to.kind === "directory"
                    ? summaryDirection.from.path +
                      " → " +
                      summaryDirection.to.path
                    : directionTitle(selection.direction)
                  : text.changes}
            </h2>
            {selection && (
              <button type="button" onClick={clearSelection}>
                {text.backToScope}
              </button>
            )}
          </header>
          {pair && (
            <div className="paired-panel-summary">
              {!collection && !selection && (
                <div className="paired-level">
                  <span>{text.currentLevel}</span>
                  {firstChangedFile && (
                    <button
                      type="button"
                      title={firstChangedFile.path}
                      onClick={() => {
                        const { path, previous, current } = firstChangedFile;
                        const slash = path.lastIndexOf("/");
                        openScope(
                          slash < 0
                            ? root
                            : { kind: "directory", path: path.slice(0, slash) },
                        );
                        // Record scope, selection and both source sides in a single history entry.
                        chooseCard({ kind: "file", path }, false);
                        setSources({
                          old: previous ? { path } : undefined,
                          new: current ? { path } : undefined,
                        });
                      }}
                    >
                      {text.firstChangedFile}{" "}
                      <code>{firstChangedFile.path}</code>
                      <span aria-hidden="true">→</span>
                    </button>
                  )}
                </div>
              )}
              {pair.gap_kinds.length > 0 && (
                <GapKindDisclosure>
                  <GapKindComparison
                    kinds={pair.gap_kinds}
                    sideLabels={[labels.old, labels.new]}
                  />
                </GapKindDisclosure>
              )}
              {pair.scope_gaps?.flatMap((gaps, index) =>
                gaps.map((gap) => (
                  <p
                    key={`${sides[index]}:${gap.adapter}=${gap.path}`}
                    className="paired-comparison-issue"
                  >
                    <span>
                      <AtlasIcon name="gap" /> {labels[sides[index]]} ·{" "}
                      <code>{gap.path}</code> · {scopeCopy.status(gap)}
                    </span>
                  </p>
                )),
              )}
              {!collection && !selection && (
                <dl className="paired-figures">
                  <div>
                    <dt>{text.items}</dt>
                    <dd>
                      {range(
                        pair.item_counts.previous,
                        pair.item_counts.current,
                        pair.item_issues.length === 0,
                      )}
                    </dd>
                    {omittedScope(pair.omitted_paths)}
                    {comparisonIssue(pair.item_issues)}
                  </div>
                  <div>
                    <dt>{text.directions}</dt>
                    <dd>
                      {range(
                        pair.direction_counts.previous,
                        pair.direction_counts.current,
                        pair.direction_issues.length === 0,
                      )}
                    </dd>
                    {omittedScope(pair.omitted_paths)}
                    {comparisonIssue(pair.direction_issues)}
                    {pair.direction_counts.added !== undefined && (
                      <small>
                        {pair.direction_counts.added === 0 &&
                        pair.direction_counts.removed === 0 &&
                        pair.direction_counts.changed === 0 &&
                        pair.direction_counts.sites_moved === 0
                          ? text.noDirectionChanges
                          : text.directionDelta(
                              count(pair.direction_counts.added),
                              count(pair.direction_counts.removed),
                              count(pair.direction_counts.changed),
                            )}
                      </small>
                    )}
                    {!!pair.direction_counts.sites_moved && (
                      <small className="paired-moved-total">
                        {text.movedSiteTotal(
                          count(pair.direction_counts.sites_moved),
                        )}
                      </small>
                    )}
                  </div>
                  <div>
                    <dt>{text.cycles}</dt>
                    <dd>
                      {range(
                        ...pair.cycle_files,
                        pair.cycle_issues.length === 0,
                      )}
                    </dd>
                    {omittedScope(pair.omitted_paths)}
                    <small className="paired-cycle-basis">
                      {cycleBases?.[0] === cycleBases?.[1]
                        ? cycleBases?.[0]
                        : sides.map((side, index) => (
                            <span key={side}>
                              {title[side]} · {cycleBases?.[index]}
                            </span>
                          ))}
                    </small>
                    {pair.cycle_excluded_kinds.length > 0 && (
                      <small className="paired-cycle-basis">
                        {copy.cycleExclusions(
                          pair.cycle_excluded_kinds.join(", "),
                        )}
                      </small>
                    )}
                    {comparisonIssue(pair.cycle_issues)}
                  </div>
                </dl>
              )}
              {archiveVerified && (
                <p className="paired-verified">{labels.comparisonTransport}</p>
              )}
            </div>
          )}
          {pair && (
            <div className="paired-selection-body">
              {collection && !selection && (
                <SummaryCollection
                  collection={collection}
                  query={summary}
                  placed={
                    new Set(
                      [...(graph?.directionIds.entries() ?? [])]
                        .filter(
                          ([, id]) => !graph?.history.hiddenDirections.has(id),
                        )
                        .map(([key]) => key),
                    )
                  }
                  openChange={openSummaryDirection}
                  close={() => setCollection(undefined)}
                />
              )}
              {!collection && !selection && (
                <>
                  <div className="paired-cycle-buttons">
                    {sides.map(
                      (side, index) =>
                        Boolean(pair.cycle_files[index]) && (
                          <button
                            type="button"
                            key={side}
                            onClick={() => void listCycles(side)}
                          >
                            {side === "old"
                              ? text.previousCycle
                              : text.currentCycle}
                          </button>
                        ),
                    )}
                  </div>
                  {sides.map(
                    (side) =>
                      cycles[side] && (
                        <section
                          key={side}
                          className="paired-cycle-list"
                          aria-label={title[side]}
                        >
                          <h3>{title[side]}</h3>
                          <ul>
                            {cycles[side].rows.map((row) => (
                              <li key={row.id}>
                                <button
                                  type="button"
                                  onClick={() => setCycle({ side, id: row.id })}
                                >
                                  {row.directory}
                                  <small>
                                    {copy.cardFileCount(count(row.files))}
                                  </small>
                                </button>
                              </li>
                            ))}
                          </ul>
                          {cycles[side].next !== undefined && (
                            <button
                              type="button"
                              onClick={() =>
                                void listCycles(side, cycles[side]?.next)
                              }
                            >
                              →
                            </button>
                          )}
                        </section>
                      ),
                  )}
                  {cycle && (
                    <section aria-label={text.cycles}>
                      <h3>
                        {title[cycle.side]} · {text.cycles}
                      </h3>
                      {cycleMap?.expired_cycle && <p>{copy.expiredCycle}</p>}
                      {cycleMap && !cycleMap.expired_cycle && (
                        <ul>
                          {cycleMap.cards.map((item) => (
                            <li key={JSON.stringify(item.key)}>
                              <button
                                type="button"
                                onClick={() => chooseCard(item.key)}
                              >
                                {cardTitle(item.key)}
                              </button>
                            </li>
                          ))}
                        </ul>
                      )}
                    </section>
                  )}
                  {shared.length > 0 && graph && (
                    <section>
                      <h3>{copy.shared}</h3>
                      <ul>
                        {shared.map((id) => (
                          <li key={id}>
                            <button
                              type="button"
                              onClick={() =>
                                chooseDirection(graph.directionKeys[id])
                              }
                            >
                              {directionTitle(graph.directionKeys[id])}
                            </button>
                          </li>
                        ))}
                      </ul>
                    </section>
                  )}
                  {unplaced.length > 0 && graph && (
                    <section>
                      <button
                        type="button"
                        aria-expanded={unplacedOpen}
                        onClick={() => setUnplacedOpen(!unplacedOpen)}
                      >
                        {copy.unplacedCounts}
                      </button>
                      {unplacedOpen && (
                        <ul>
                          {unplaced.map((id) => (
                            <li key={id}>
                              <button
                                type="button"
                                onClick={() =>
                                  chooseDirection(graph.directionKeys[id])
                                }
                              >
                                {directionTitle(graph.directionKeys[id])}
                                <small>
                                  {graph.history.directionCounts.get(id)}
                                </small>
                              </button>
                            </li>
                          ))}
                        </ul>
                      )}
                    </section>
                  )}
                  {pair.direction_issues.length > 0 && (
                    <section>
                      <h3>{text.changedDirections}</h3>
                      {comparisonIssue(pair.direction_issues)}
                    </section>
                  )}
                  {directionGroups.map(([kind, heading]) => {
                    const rows = edgeRows(kind);
                    const expanded = openGroups.includes(kind);
                    return rows?.length ? (
                      <section
                        key={kind}
                        data-change={kind === "sites-moved" ? undefined : kind}
                      >
                        <h3>{text[heading]}</h3>
                        <ul>{expanded ? rows : rows.slice(0, 4)}</ul>
                        {rows.length > 4 && (
                          <button
                            type="button"
                            aria-expanded={expanded}
                            onClick={() =>
                              setOpenGroups((open) =>
                                open.includes(kind)
                                  ? open.filter((value) => value !== kind)
                                  : [...open, kind],
                              )
                            }
                          >
                            {expanded ? text.showLess : labels.displayMore}
                          </button>
                        )}
                      </section>
                    ) : null;
                  })}
                  {pair.item_issues.length > 0 ? (
                    <section>
                      <h3>{text.changedItems}</h3>
                      {comparisonIssue(pair.item_issues)}
                    </section>
                  ) : (
                    !!itemRows?.length && (
                      <section>
                        <h3>{text.changedItems}</h3>
                        <ul>
                          {itemRows.map((row) => (
                            <li
                              key={JSON.stringify(row.key)}
                              data-change={row.change}
                            >
                              <button
                                type="button"
                                onClick={() => chooseCard(row.key)}
                              >
                                <span>{mapItemTitle(row.key)}</span>
                                <small>
                                  {row.change && text[row.change]}
                                  {row["key"].kind === "file" &&
                                    ` · ${fileDefinitionCounts(row)}`}
                                </small>
                              </button>
                            </li>
                          ))}
                        </ul>
                      </section>
                    )
                  )}
                  <button
                    type="button"
                    className="paired-all-directions paired-disclosure disclosure-chevron"
                    aria-expanded={allDirections}
                    onClick={() => setAllDirections(!allDirections)}
                  >
                    {text.allDirections}
                  </button>
                  {allDirections &&
                    (pair.directions.length ? (
                      <ul>{edgeRows()}</ul>
                    ) : (
                      <p className="paired-disclosure-empty" role="status">
                        {pair.direction_issues.length
                          ? copy.evidenceUnavailable
                          : text.noDependencies}
                      </p>
                    ))}
                </>
              )}
              {selection?.kind === "card" && (
                <>
                  {selectedCard?.change && (
                    <p data-change={selectedCard.change}>
                      {text[selectedCard.change]}
                      {selection.card.kind === "file" &&
                        ` · ${fileDefinitionCounts(selectedCard)}`}
                    </p>
                  )}
                  {selection.card.kind !== "file" && <p>{text.pickFile}</p>}
                </>
              )}
              {selection?.kind === "edge" &&
                (selectedDirection || directoryEvidence) && (
                  <>
                    {selectedDirection ? (
                      <p
                        data-change={
                          selectedDirection.change === "sites-moved"
                            ? undefined
                            : selectedDirection.change
                        }
                      >
                        {selectedDirection.change === "sites-moved" &&
                          `${text["sites-moved"]} · `}
                        {directionCounts(selectedDirection, formatNumber)}
                      </p>
                    ) : null}
                    {summaryProjection && !summaryProjection.map_line && (
                      <p>{text.noSeparateMapLine}</p>
                    )}
                    <PairedDirectionPanel
                      key={"old" + JSON.stringify(selection.direction)}
                      map={request}
                      direction={selection.direction}
                      side="old"
                      title={title.old}
                      send={send}
                      sideSend={oldSend}
                      reader={oldReader}
                      openSource={openSource}
                      summaryDirectory={directoryEvidence}
                    />
                    <PairedDirectionPanel
                      key={"new" + JSON.stringify(selection.direction)}
                      map={request}
                      direction={selection.direction}
                      side="new"
                      title={title.new}
                      send={send}
                      sideSend={newSend}
                      reader={newReader}
                      openSource={openSource}
                      summaryDirectory={directoryEvidence}
                    />
                  </>
                )}
              {hasDiff ? (
                <PairedDiffEvidence
                  send={send}
                  hideTests={hideTests}
                  path={selectedPath}
                  onSources={setSources}
                  earlierAddress={earlierAddress}
                  bookmark={diff}
                  summary={evidence}
                  onEvidence={onEvidence}
                  onBookmark={setDiff}
                  openSide={
                    openSide &&
                    ((side, target) => openSide(side, target, hideTests))
                  }
                  bundle={bundle}
                />
              ) : (
                <div className="paired-diff-guidance">
                  <p>{text.pairOnly}</p>
                  <code>{bundleCommand}</code>
                </div>
              )}
            </div>
          )}
        </aside>
      )}
      {sources && (
        <section
          className="paired-source-dock"
          data-map-drawer="source"
          data-wide={wideSource}
          aria-label={copy.source}
        >
          <div className="paired-source-toolbar">
            <button
              type="button"
              onClick={() => {
                sourceRequest.current++;
                setSources(undefined);
              }}
            >
              {text.closeSource}
            </button>
          </div>
          <div className="paired-source-columns">
            <PairedSource
              hasOriginals={hasOriginals.old}
              title={title.old}
              openInMap={readInMap("old")}
              wide={wideSource}
              toggleWidth={() => setWideSource((wide) => !wide)}
              target={sources.old}
              reader={oldReader}
              send={oldSend}
              hideTests={hideTests}
              onEntity={(route, focus) => onEntity("old", route, focus)}
              unavailable={selectedCard?.previous.kind === "unavailable"}
            />
            <PairedSource
              hasOriginals={hasOriginals.new}
              title={title.new}
              openInMap={readInMap("new")}
              wide={wideSource}
              toggleWidth={() => setWideSource((wide) => !wide)}
              target={sources.new}
              reader={newReader}
              send={newSend}
              hideTests={hideTests}
              onEntity={(route, focus) => onEntity("new", route, focus)}
              unavailable={selectedCard?.current.kind === "unavailable"}
            />
          </div>
        </section>
      )}
    </MapWorkspace>
  );
}
