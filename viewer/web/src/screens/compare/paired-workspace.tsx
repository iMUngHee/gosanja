import {
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  type ReactNode,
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
} from "../../../bindings/gosanja_web.js";
import type { CompoundMapInput } from "../../../bindings/gosanja_map.js";
import type { Side } from "../../data/compare/commit-evidence.ts";
import type {
  PairedBookmark,
  PairedSelection,
} from "../../data/compare/navigation.ts";
import type { Send } from "../../data/browser-worker.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { AtlasIcon } from "../../icons/icons.tsx";
import { CompoundMap } from "../../map/compound-map.tsx";
import type { MapItem } from "../../map/compound-painter.ts";
import { mapItemTitle } from "../../map/scene-data.ts";
import { MapExplorer } from "../../panels/map-explorer.tsx";
import { MapFilters } from "../../panels/map-filters.tsx";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { MapWorkspace } from "../../ui/map-workspace.tsx";
import { PairedDirectionPanel } from "./paired-direction.tsx";
import {
  directionCounts,
  directionTitle,
  pairedScene,
} from "./paired-scene.ts";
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
const changeKinds: PairedChange[] = ["added", "changed", "removed", "retained"];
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

export function PairedWorkspace({
  send,
  title,
  theme,
  controls,
  onOpenAnother,
  diffEvidence,
  visible,
  bookmark,
  openSide,
  onNavigation,
  archiveVerified,
}: {
  send: CompareSend;
  title: Record<Side, string>;
  theme: string;
  controls?: ReactNode;
  onOpenAnother: () => void;
  diffEvidence?: ReactNode;
  visible: boolean;
  bookmark?: PairedBookmark;
  openSide?: (
    side: Side,
    target: SourceTarget,
    hideTests: boolean,
  ) => Promise<void>;
  onNavigation: (bookmark: PairedBookmark, push: boolean) => void;
  archiveVerified?: boolean;
}) {
  const { labels } = useCompareText();
  const { formatNumber } = useDisplay();
  const copy = useMapCopy();
  const text = labels.paired;
  const [scope, setScope] = useState<MapParentScope>(bookmark?.scope ?? root);
  const [selection, select] = useState<PairedSelection | undefined>(
    bookmark?.selection,
  );
  const [sources, setSources] = useState<
    Partial<Record<Side, SourceTarget>> | undefined
  >(bookmark?.sources);
  const [expanded, setExpanded] = useState<MapKey[]>(bookmark?.expanded ?? []);
  const [hideTests, setHideTests] = useState(bookmark?.hideTests ?? false);
  const [roles, setRoles] = useState<Roles>(bookmark?.roles ?? []);
  const [minimum, setMinimum] = useState(bookmark?.minimum ?? 1);
  const [changes, setChanges] = useState<PairedChange[]>(
    bookmark?.changes ?? [],
  );
  const [cycle, setCycle] = useState(bookmark?.cycle);
  const firstNavigation = useRef(true);
  const recordNavigation = useEffectEvent(onNavigation);
  useEffect(() => {
    if (!visible) return;
    recordNavigation(
      {
        scope,
        selection,
        expanded,
        hideTests,
        roles,
        minimum,
        changes,
        sources,
        cycle,
      },
      !firstNavigation.current,
    );
    firstNavigation.current = false;
  }, [
    visible,
    scope,
    selection,
    expanded,
    hideTests,
    roles,
    minimum,
    changes,
    sources,
    cycle,
  ]);
  const [flow, setFlow] = useState<CompoundMapInput["flow"]>("down");
  const [pins, setPins] = useState<Pins>([]);
  const [shared, setShared] = useState<number[]>([]);
  const [unplaced, setUnplaced] = useState<number[]>([]);
  const [allDirections, setAllDirections] = useState(false);
  const [openGroups, setOpenGroups] = useState<PairedChange[]>([]);
  const [unplacedOpen, setUnplacedOpen] = useState(false);
  const [explorer, setExplorer] = useState(() => innerWidth > 760);
  const [readerOpen, setReaderOpen] = useState(() => innerWidth > 760);
  const [wideSource, setWideSource] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const [result, setResult] = useState<{
    request: PairedMapRequest;
    pair: PairedMapReply;
    scene: Scene;
  }>();
  const [cycles, setCycles] = useState<
    Partial<Record<Side, Extract<MapReply, { kind: "cycles" }>>>
  >({});
  const [cycleMap, setCycleMap] = useState<Scene>();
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
  const request = useMemo<PairedMapRequest>(
    () => ({
      scope,
      expanded,
      hide_tests: hideTests,
      roles,
      minimum_references: minimum,
      changes,
    }),
    [scope, expanded, hideTests, roles, minimum, changes],
  );
  const active = result?.request === request ? result : undefined;
  const graph = useMemo(
    () =>
      active &&
      pairedScene(active.scene, active.pair, formatNumber, text.attachArea),
    [active, formatNumber, text.attachArea],
  );
  const pair = active?.pair;
  const filterScene = active && {
    ...active.scene,
    hidden_directions: active.pair.hidden_directions,
    eligible_directions: active.pair.eligible_directions,
    maximum_references: active.pair.maximum_references,
    hidden_test_files: active.pair.hidden_test_files,
    directions: active.pair.directions.length ? active.scene.directions : [],
  };
  const selectedId =
    selection?.kind === "card"
      ? graph?.ids.get(JSON.stringify(selection.card))
      : selection?.kind === "edge"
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
      ? graph?.pairDirections.get(JSON.stringify(selection.direction))
      : undefined;
  const selectedPath =
    selection?.kind === "card" && selection.card.kind === "file"
      ? selection.card.path
      : undefined;

  useEffect(() => {
    let current = true;
    setProblem(undefined);
    async function load() {
      const reply = await send({ kind: "comparePairedMap", request });
      if (!current || reply.kind !== "comparePairedMapResult") return;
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
      if (current && map.kind === "map" && map.result.kind === "scene") {
        setResult({ request, pair: reply.map, scene: map.result });
        performance.mark("gosanja.compare.paired");
      }
    }
    void load().catch((error) => {
      if (current) setProblem(problemFrom(error, "requestFailed"));
    });
    return () => {
      current = false;
    };
  }, [send, request, newSend, oldSend]);

  useEffect(() => {
    let current = true;
    setCycleMap(undefined);
    if (!cycle) return;
    const read = cycle.side === "old" ? oldSend : newSend;
    void read({
      kind: "map",
      query: {
        scope: { kind: "cycle", id: cycle.id, parent: scope },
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
  }, [cycle, scope, hideTests, oldSend, newSend]);

  function openScope(next: MapParentScope) {
    sourceRequest.current++;
    setScope(next);
    select(undefined);
    setSources(undefined);
    setShared([]);
    setUnplaced([]);
    setPins([]);
    setCycles({});
    setCycle(undefined);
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
    select({ kind: "edge", direction });
    setReaderOpen(true);
    if (innerWidth <= 760) setExplorer(false);
    setSources(undefined);
    setShared([]);
  }

  function openSource(side: Side, location: Location) {
    const pending = ++sourceRequest.current;
    const other = side === "old" ? "new" : "old";
    setSources((prior) => ({
      ...prior,
      [side]: { path: location.file, focus: location },
    }));
    if (sources?.[other]?.path === location.file) return;
    void send({ kind: "compareHasFile", side: other, path: location.file })
      .then((reply) => {
        if (
          pending === sourceRequest.current &&
          reply.kind === "compareHasFileResult"
        )
          setSources((prior) => ({
            ...prior,
            [other]: reply.recorded ? { path: location.file } : undefined,
          }));
      })
      .catch((error) => {
        if (pending === sourceRequest.current)
          setProblem(problemFrom(error, "requestFailed"));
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
            focus ? { path: focus.file, focus } : undefined,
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
    if (focus) openSource(side, focus);
    else if (route.kind === "file")
      chooseCard({ kind: "file", path: route.path });
  }

  function count(value?: number) {
    return value === undefined ? "–" : formatNumber(value);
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
  const issues = new Map(
    [...(pair?.item_issues ?? []), ...(pair?.direction_issues ?? [])].map(
      (issue) => [JSON.stringify(issue), issue],
    ),
  );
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
      onPins={setPins}
      canReset={pins.length > 0}
      scope={JSON.stringify(scope)}
      selected={selected}
      showCardCounts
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
          return change
            ? [mapItemTitle(card), text[change]]
            : [mapItemTitle(card)];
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
      dismissDrawer={() => setReaderOpen(false)}
      dismissSource={() => setSources(undefined)}
    >
      {explorer && (
        <MapExplorer
          send={treeSend}
          hideTests={hideTests}
          selected={fileRoute}
          label={copy.explorer}
          filterLabel={copy.filterTree}
          onPick={(row) => openRow(row, false)}
          onEnter={(row) => openRow(row, true)}
        />
      )}
      <section className="compound-workspace-center">
        <header className="paired-scope">
          <div className="paired-title">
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
            <h1>
              {title.old} → {title.new}
            </h1>
            <button type="button" onClick={onOpenAnother}>
              {labels.openAnother}
            </button>
            {controls}
          </div>
          <div className="map-navigation paired-toolbar" ref={toolbar}>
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
              <span>{scopeTitle(scope, copy.home)}</span>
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
              setHideTests={setHideTests}
              setRoles={setRoles}
              setMinimum={setMinimum}
              onOpenChange={() => {}}
            />
            <DialogTrigger>
              <Button aria-label={text.changeKinds}>{text.changeKinds}</Button>
              <Popover className="compound-filter-popover">
                <Dialog aria-label={text.changeKinds}>
                  {changeKinds.map((kind) => (
                    <Button
                      key={kind}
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
              aria-pressed={readerOpen}
              onClick={() => {
                setReaderOpen(!readerOpen);
                if (!readerOpen && innerWidth <= 760) setExplorer(false);
              }}
            >
              {text.changes}
            </button>
          </div>
          {issues.size > 0 && (
            <div className="paired-compatibility" role="status">
              <strong>{text.notComparable}</strong>
              <ul>
                {[...issues].map(([key, issue]) => (
                  <li key={key}>
                    {text.issues[issue.kind]}
                    {"path" in issue && " · " + issue.path}
                    {"layer" in issue && " · " + issue.layer}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </header>
        {problem && <ProblemNotice problem={problem} />}
        {!graph && !problem && <p role="status">{copy.loadingScope}</p>}
        {pair && issues.size === 0 && (
          <ul aria-label={copy.legend} className="paired-legend">
            {(["added", "changed", "removed"] as const).map((kind) => (
              <li key={kind} data-change={kind}>
                <span aria-hidden="true">
                  {{ added: "+", changed: "∼", removed: "−" }[kind]}
                </span>
                {text[kind]}
              </li>
            ))}
          </ul>
        )}
        {canvas}
      </section>
      {readerOpen && (
        <aside
          className="map-selection paired-selection"
          aria-label={text.changes}
        >
          <header className="map-panel-title">
            <h2>
              {selection?.kind === "card"
                ? mapItemTitle(selection.card)
                : selection?.kind === "edge"
                  ? directionTitle(selection.direction)
                  : text.changes}
            </h2>
            {selection && (
              <button
                type="button"
                onClick={() => {
                  select(undefined);
                  setSources(undefined);
                }}
              >
                {text.backToScope}
              </button>
            )}
          </header>
          {pair && (
            <div className="paired-selection-body">
              {!selection && (
                <>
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
                      {pair.item_issues.length > 0 && (
                        <small>{text.observed}</small>
                      )}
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
                      {pair.direction_issues.length > 0 && (
                        <small>{text.observed}</small>
                      )}
                      {pair.direction_counts.added !== undefined && (
                        <small>
                          +{count(pair.direction_counts.added)} / −
                          {count(pair.direction_counts.removed)}
                        </small>
                      )}
                    </div>
                    <div>
                      <dt>{text.cycles}</dt>
                      <dd>
                        {range(
                          ...pair.cycle_files,
                          pair.direction_issues.every(
                            (issue) => issue.kind === "policy",
                          ),
                        )}
                      </dd>
                      {pair.direction_issues.some(
                        (issue) => issue.kind !== "policy",
                      ) && <small>{text.observed}</small>}
                    </div>
                  </dl>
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
                                {mapItemTitle(item.key)}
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
                  {(["added", "removed", "changed"] as const).map((kind) => {
                    const rows = edgeRows(kind);
                    const expanded = openGroups.includes(kind);
                    return rows?.length ? (
                      <section key={kind} data-change={kind}>
                        <h3>
                          {
                            text[
                              (kind + "Directions") as
                                | "addedDirections"
                                | "removedDirections"
                                | "changedDirections"
                            ]
                          }
                        </h3>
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
                  {!!itemRows?.length && (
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
                              <small>{row.change && text[row.change]}</small>
                            </button>
                          </li>
                        ))}
                      </ul>
                    </section>
                  )}
                  <button
                    type="button"
                    aria-expanded={allDirections}
                    onClick={() => setAllDirections(!allDirections)}
                  >
                    {text.allDirections}
                  </button>
                  {allDirections && <ul>{edgeRows()}</ul>}
                </>
              )}
              {selection?.kind === "card" && (
                <>
                  {selectedCard?.change && (
                    <p data-change={selectedCard.change}>
                      {text[selectedCard.change]}
                    </p>
                  )}
                  {selection.card.kind !== "file" && <p>{text.pickFile}</p>}
                </>
              )}
              {selection?.kind === "edge" && selectedDirection && (
                <>
                  <p data-change={selectedDirection.change}>
                    {directionCounts(selectedDirection, formatNumber)}
                  </p>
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
                  />
                </>
              )}
              {diffEvidence ?? (
                <div className="paired-diff-guidance">
                  <p>{text.pairOnly}</p>
                  <code>{bundleCommand}</code>
                </div>
              )}
              {archiveVerified && (
                <small className="paired-verified">
                  {labels.comparisonTransport}
                </small>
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
            <button type="button" onClick={() => setSources(undefined)}>
              {text.closeSource}
            </button>
          </div>
          <div className="paired-source-columns">
            <PairedSource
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
