import { Fragment } from "react";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import type {
  Location,
  StructureAction,
  StructureEdge,
  StructureMapView,
  StructureNode,
  StructureReply,
  StructureRelationFactCounts,
  StructureRole,
  StructureScope,
  StructureSite,
} from "../../../bindings/gosanja_web.js";
import type { MapDirection, StructureBookmark } from "../../data/navigation.js";
import { structureRoles } from "../../data/navigation.js";
import type { Send } from "../../data/browser-worker.js";
import { PathLabel } from "../../panels/details.js";
import { AtlasIcon } from "../../icons/icons.js";
import { catalogs } from "../../i18n/messages.js";
import { DisplayLocale, useDisplay } from "../../i18n/display-text.js";
import { shellCopy } from "../../i18n/shell-copy.js";
import { problemFrom } from "../../data/input.js";
import type { Problem } from "../../data/input.js";
import { ProblemNotice } from "../../panels/problem-notice.js";
import { StructureMap } from "../../map/structure-map.js";
import type { MapItem } from "../../map/map-painter.js";

type Loaded = { request: string; revision: number; view: StructureMapView };
type Panel =
  | "dependencies"
  | "external-relations"
  | "suggestions"
  | "neighbors"
  | undefined;
type Sites = Extract<StructureReply, { kind: "sites" }>;
const widthLabels = (count: number) =>
  Object.values(catalogs).map(({ messages }) =>
    messages.structure.cardFiles(count),
  );
const root: StructureScope = { kind: "directory", path: "" };

function nodeKey(node: StructureNode) {
  return node.scope?.kind === "group"
    ? "group:" + node.scope.owner
    : "path:" + node.path;
}

export function StructureInspector({
  showCounts,
  send,
  mapDirection,
  toggleDirection,
  clearSelectionId,
  bookmark,
  onBookmark,
  hideTests,
  siteCleared,
  definition,
  sourceSelected,
  drawer,
  onProperties,
  onOutside,
  onOutsideCount,
  onSource,
  onDefinition,
}: {
  send: Send;
  showCounts: boolean;
  mapDirection: MapDirection;
  toggleDirection: () => void;
  clearSelectionId?: number;
  bookmark: StructureBookmark;
  onBookmark: (bookmark: StructureBookmark, replace?: boolean) => boolean;
  hideTests: boolean;
  siteCleared: boolean;
  definition?: string;
  sourceSelected: boolean;
  drawer?: string;
  onProperties: () => void;
  onOutside: () => void;
  onOutsideCount: (count: number) => void;
  onSource: (
    location: Location | { file: string },
    intent?: "site" | "neighbor" | "open",
  ) => void;
  onDefinition: (key: string, location: Location) => void;
}) {
  const { messages, formatNumber, text } = useDisplay();
  const copy = shellCopy[useContext(DisplayLocale)];
  const labels = messages.structure;
  const edgeDirection =
    mapDirection === "right" ? labels.edgeDirectionRight : labels.edgeDirection;
  const [loaded, setLoaded] = useState<Loaded>();
  const [problem, setProblem] = useState<Problem>();
  const [selectedCard, setSelectedCard] = useState<number>();
  const [minimum, setMinimum] = useState(0);
  const mapArea = useRef<HTMLDivElement>(null);
  const focusMap = useRef(false);
  const [trunk, setTrunk] = useState<number[]>([]);
  const [sites, setSites] = useState<{
    request: string;
    edge: string;
    role?: StructureRole;
    offset: number;
    result: Sites;
  }>();
  const [panel, setPanel] = useState<Panel>();
  const [offset, setOffset] = useState(0);
  const [incoming, setIncoming] = useState(false);
  const [neighbor, setNeighbor] = useState<string>();
  const [detail, setDetail] = useState<{
    request: string;
    result: StructureReply;
  }>();
  const [detailProblem, setDetailProblem] = useState<Problem>();
  const [cleared, setCleared] = useState(false);
  const [retry, setRetry] = useState(0);
  const openSelectedSite = useRef(!!bookmark.edge && !sourceSelected);
  const revision = useRef(0);
  const hint = useRef<number | undefined>(undefined);
  const source = useRef(onSource);
  source.current = onSource;
  const updateBookmark = useRef(onBookmark);
  updateBookmark.current = onBookmark;
  const scopeRequest = JSON.stringify({
    scope: bookmark.scope,
    groups: bookmark.groups,
    hideTests,
    retry,
  });
  const selection = useRef(bookmark);
  selection.current = bookmark;
  const view = loaded?.view;
  const viewReady = loaded?.request === scopeRequest;
  const loadingView = !viewReady && !problem;
  const role = bookmark.role;
  const roleMatches = useMemo(
    () =>
      role &&
      view &&
      new Map(
        view.edges.map(({ id, role_counts }) => [
          id,
          role_counts.find((entry) => entry.role === role)?.counts.shown ?? 0,
        ]),
      ),
    [role, view],
  );
  const shownFor = (item: StructureEdge) =>
    roleMatches?.get(item.id) ?? item.counts.shown;

  useEffect(() => {
    if (clearSelectionId === undefined) return;
    setSelectedCard(undefined);
    setTrunk([]);
    const current = selection.current;
    if (current.edge)
      updateBookmark.current({ ...current, edge: undefined, site: undefined });
  }, [clearSelectionId]);
  useEffect(() => {
    if (viewReady && focusMap.current) {
      focusMap.current = false;
      mapArea.current?.querySelector("canvas")?.focus();
    }
  }, [viewReady, scopeRequest]);

  useEffect(() => {
    let current = true;
    const nextRevision = ++revision.current;
    setProblem(undefined);
    setDetailProblem(undefined);
    setSelectedCard(undefined);
    setMinimum(0);
    setTrunk([]);
    void send({
      kind: "structure",
      query: {
        scope: bookmark.scope,
        groups: bookmark.groups,
        hint: hint.current,
        hide_tests: hideTests,
        action: { kind: "view" },
      },
    }).then(
      (reply) => {
        if (
          !current ||
          reply.kind !== "structure" ||
          reply.result.kind !== "view"
        )
          return;
        const next = reply.result.view;
        hint.current = next.scope.id;
        setLoaded({
          request: scopeRequest,
          revision: nextRevision,
          view: next,
        });
      },
      (error: unknown) => {
        if (current) setProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      current = false;
    };
  }, [send, scopeRequest]);

  const nodes = new Map<number, StructureNode>();
  for (const entry of view?.nodes ?? []) nodes.set(entry.node.id, entry.node);
  for (const node of view?.outside ?? []) nodes.set(node.id, node);
  const selectedArrow = bookmark.edge;
  const edgeKey = selectedArrow ? JSON.stringify(selectedArrow) : undefined;
  const edge =
    selectedArrow &&
    view?.edges.find((item) => {
      const from = nodes.get(item.from);
      const to = nodes.get(item.to);
      return (
        from &&
        to &&
        nodeKey(from) === selectedArrow.from &&
        nodeKey(to) === selectedArrow.to
      );
    });
  const edgeMissing = !!(viewReady && selectedArrow && !edge);
  const shownSites = edge ? shownFor(edge) : 0;
  const hasMatchingSites = role === undefined || shownSites > 0;
  const site = bookmark.site ?? 0;
  const siteOffset = Math.floor(site / 50) * 50;
  const siteRequest =
    edge && viewReady && hasMatchingSites
      ? [loaded?.revision, edge.id, role, siteOffset].join("/")
      : undefined;
  const page =
    siteRequest && sites?.request === siteRequest ? sites.result : undefined;
  const displayedSites =
    hasMatchingSites && sites?.edge === edgeKey && sites?.role === role
      ? sites
      : undefined;
  const loadingSites = !!edge && hasMatchingSites && !page && !detailProblem;
  const selectedSite =
    bookmark.site === undefined ? undefined : page?.items[site - siteOffset];

  useEffect(() => {
    if (!edgeMissing) return;
    setCleared(true);
    openSelectedSite.current = false;
    updateBookmark.current(
      {
        ...selection.current,
        edge: undefined,
        site: undefined,
      },
      true,
    );
  }, [edgeMissing]);

  useEffect(() => {
    if (!edge || !view || !siteRequest || !edgeKey) return;
    let current = true;
    setDetailProblem(undefined);
    void send({
      kind: "structure",
      query: {
        scope: view.scope.scope ?? root,
        groups: bookmark.groups,
        hint: view.scope.id,
        hide_tests: hideTests,
        action: {
          kind: "sites",
          edge: edge.id,
          from: edge.from,
          to: edge.to,
          offset: siteOffset,
          role,
        },
      },
    }).then(
      (reply) => {
        if (
          current &&
          reply.kind === "structure" &&
          reply.result.kind === "sites"
        )
          setSites({
            request: siteRequest,
            edge: edgeKey,
            role,
            offset: siteOffset,
            result: reply.result,
          });
      },
      (error: unknown) => {
        if (current) setDetailProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      current = false;
    };
  }, [send, siteRequest]);

  useEffect(() => {
    if (selectedSite && openSelectedSite.current) {
      openSelectedSite.current = false;
      source.current(selectedSite.location, "site");
    }
  }, [selectedSite]);

  const activeDefinition = definition;
  const detailRequest = JSON.stringify([
    scopeRequest,
    panel,
    offset,
    activeDefinition,
    incoming,
    neighbor,
  ]);
  useEffect(() => {
    if (
      !view ||
      !viewReady ||
      !panel ||
      (panel === "neighbors" && !activeDefinition)
    )
      return;
    let current = true;
    setDetailProblem(undefined);
    const action: StructureAction =
      panel === "neighbors" && activeDefinition
        ? neighbor
          ? {
              kind: "neighbor-sites",
              key: activeDefinition,
              neighbor,
              incoming,
              offset,
            }
          : { kind: "neighbors", key: activeDefinition, incoming, offset }
        : { kind: panel === "neighbors" ? "dependencies" : panel, offset };
    void send({
      kind: "structure",
      query: {
        scope: view.scope.scope ?? root,
        groups: bookmark.groups,
        hint: view.scope.id,
        hide_tests: hideTests,
        action,
      },
    }).then(
      (reply) => {
        if (current && reply.kind === "structure")
          setDetail({ request: detailRequest, result: reply.result });
      },
      (error: unknown) => {
        if (current) setDetailProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      current = false;
    };
  }, [send, view, viewReady, detailRequest]);

  function open(node: StructureNode) {
    if (node.scope) {
      hint.current = node.id;
      setCleared(false);
      setOffset(0);
      setNeighbor(undefined);
      if (onBookmark({ scope: node.scope, groups: bookmark.groups, role })) {
        focusMap.current = true;
      }
    } else onSource({ file: node.path });
  }

  function chooseEdge(item: StructureEdge) {
    const from = nodes.get(item.from);
    const to = nodes.get(item.to);
    if (!from || !to) return;
    setSelectedCard(undefined);
    setTrunk([]);
    setPanel(undefined);
    setCleared(false);
    if (
      selectSite({
        ...bookmark,
        scope: view?.scope.scope ?? root,
        edge: { from: nodeKey(from), to: nodeKey(to) },
        site: role === undefined || shownFor(item) > 0 ? 0 : undefined,
      })
    )
      onProperties();
  }

  function selectSite(next: StructureBookmark) {
    if (!onBookmark(next)) return false;
    if (next.site === undefined) openSelectedSite.current = false;
    else if (
      selectedSite &&
      next.edge?.from === bookmark.edge?.from &&
      next.edge?.to === bookmark.edge?.to &&
      next.site === site
    )
      source.current(selectedSite.location, "site");
    else openSelectedSite.current = true;
    return true;
  }

  function changeRole(next: StructureRole | undefined) {
    if (
      next === role ||
      !onBookmark({ ...bookmark, role: next, site: undefined })
    )
      return;
    setCleared(false);
    setDetailProblem(undefined);
    openSelectedSite.current = false;
  }

  function chooseMap(item: MapItem) {
    if (item.kind === "edge") {
      const target = view?.edges.find((candidate) => candidate.id === item.id);
      if (target) chooseEdge(target);
    } else {
      const node = nodes.get(item.id);
      if (node) chooseCard(node);
    }
  }

  function chooseCard(node: StructureNode) {
    setSelectedCard(node.id);
    setTrunk([]);
    setCleared(false);
    if (bookmark.edge)
      onBookmark({ ...bookmark, edge: undefined, site: undefined });
    if (!node.scope) onSource({ file: node.path });
    else onProperties();
  }

  function toggleGroup(owner: string) {
    const applied = bookmark.groups.includes(owner);
    const groups = applied
      ? bookmark.groups.filter((item) => item !== owner)
      : [...bookmark.groups, owner].sort();
    const currentScope = bookmark.scope;
    const scope =
      applied && currentScope.kind === "group" && currentScope.owner === owner
        ? (view?.breadcrumbs.at(-1)?.scope ?? root)
        : currentScope;
    if (!onBookmark({ scope, groups, role })) return;
    setCleared(false);
    setOffset(0);
  }

  const currentPanel =
    detail?.request === detailRequest ? detail.result : undefined;
  const nextPage =
    currentPanel && "next" in currentPanel ? currentPanel.next : undefined;
  const card = view?.nodes.find((item) => item.node.id === selectedCard);
  const counts = card?.counts ?? view?.counts;
  const directions = view?.edges ?? [];
  const thresholds = [
    ...new Set([0, minimum, ...directions.map(shownFor)]),
  ].sort((a, b) => a - b);
  const hidden = new Set(
    directions
      .filter((item) => shownFor(item) < minimum)
      .map((item) => item.id),
  );
  const visible = directions.filter((item) => !hidden.has(item.id));
  const incomingDirections = visible.filter((item) => item.incoming);
  const outgoingDirections = visible.filter((item) => item.outgoing);
  const roleTotals = role
    ? visible.reduce(
        (total, item) => {
          const shown = shownFor(item);
          total.shown += shown;
          total.mismatched += item.counts.shown - shown;
          total.tests += item.counts.hidden;
          if (shown === 0) {
            if (item.incoming || item.outgoing) total.dimmedOutside++;
            else total.dimmedMap++;
          }
          return total;
        },
        { shown: 0, mismatched: 0, tests: 0, dimmedMap: 0, dimmedOutside: 0 },
      )
    : undefined;
  const outsideCount = incomingDirections.length + outgoingDirections.length;
  useEffect(() => onOutsideCount(outsideCount), [onOutsideCount, outsideCount]);
  const boundary = (edges: StructureEdge[], atStart: boolean) => {
    if (!edges.length) return null;
    const totals = new Map<number, number>();
    for (const edge of edges) {
      const target = atStart ? edge.from : edge.to;
      totals.set(target, (totals.get(target) ?? 0) + shownFor(edge));
    }
    const names = [...totals].sort(
      ([a, left], [b, right]) => right - left || a - b,
    );
    return (
      <button
        className={
          "quiet structure-boundary-summary map-workspace-boundary " +
          (atStart ? "structure-inputs" : "structure-outputs")
        }
        onClick={onOutside}
        aria-expanded={drawer === "outside"}
        aria-controls="structure-panel-outside"
      >
        <strong>{atStart ? labels.inputs : labels.outputs}</strong>
        <span>{labels.directionCount(edges.length)}</span>
        {names.slice(0, 3).map(([id, shown]) => {
          const target = nodes.get(id);
          return (
            <span
              className="structure-outside-name"
              data-role-context={role && shown === 0 ? "" : undefined}
              key={id}
              title={target?.path}
            >
              {target?.name.split(/(?<=[/_.-])/u).map((part, index) => (
                <Fragment key={index}>
                  {index > 0 && <wbr />}
                  {part}
                </Fragment>
              ))}
            </span>
          );
        })}
        {names.length > 3 && (
          <span>{labels.outsideMore(names.length - 3)}</span>
        )}
      </button>
    );
  };
  const list = (edges: StructureEdge[], label: string, side = false) => (
    <section className={side ? "structure-boundary" : ""} aria-label={label}>
      {side && <h3>{label}</h3>}
      <ul className="structure-edges">
        {edges.map((item) => {
          const from = nodes.get(item.from);
          const to = nodes.get(item.to);
          if (!from || !to) return null;
          return (
            <li key={item.id}>
              <button
                className="text-button structure-edge"
                aria-pressed={edge?.id === item.id}
                title={from.path + " → " + to.path}
                data-role-context={
                  role && shownFor(item) === 0 ? "" : undefined
                }
                onClick={() => chooseEdge(item)}
              >
                <span>
                  {from.name} → {to.name}
                </span>{" "}
                <data>{formatNumber(shownFor(item))}</data>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
  const hasRelationFacts = ({
    calls,
    implements: implementations,
  }: StructureRelationFactCounts) =>
    calls.shown +
      calls.hidden +
      implementations.shown +
      implementations.hidden >
    0;
  const relationFactCounts = ({
    calls,
    implements: implementations,
  }: StructureRelationFactCounts) =>
    (
      [
        ["call", calls],
        ["implements", implementations],
      ] as const
    )
      .filter(([, count]) => count.shown + count.hidden > 0)
      .map(([kind, count]) => (
        <div key={kind}>
          <dt>{labels.relationKinds[kind]}</dt>
          <dd>{labels.counts(count.shown, count.hidden)}</dd>
        </div>
      ));
  const siteButton = (
    { location, target, roles, provenance }: StructureSite,
    index: number,
  ) => {
    const line = ":" + (location.line + 1) + ":" + ((location.column ?? 0) + 1);
    const address = location.file + line;
    return (
      <li key={index}>
        <button
          className="text-button"
          title={address}
          aria-label={address}
          aria-current={
            bookmark.site === index && !!page ? "location" : undefined
          }
          onClick={() => {
            if (bookmark.site === index) source.current(location, "site");
            else selectSite({ ...bookmark, site: index });
          }}
        >
          <span className="structure-site-address">
            <PathLabel path={location.file} />
            <wbr />
            <span>{line}</span>
          </span>
        </button>
        {target && (
          <button className="quiet" onClick={() => source.current(target)}>
            {labels.target}
          </button>
        )}
        <div className="structure-site-evidence">
          <span>
            {roles?.length
              ? [...new Set(roles)]
                  .map((item) => labels.roles[item])
                  .join(" · ")
              : labels.roles.roleless}
          </span>
          {" · "}
          <code title={provenance}>{provenance}</code>
        </div>
      </li>
    );
  };
  const referenceTotals = { type: 0, constant: 0, other: 0 };
  let callsOnMap = 0;
  let implementationsOnMap = 0;
  for (const route of view?.edges ?? []) {
    if (route.incoming || route.outgoing || hidden.has(route.id)) continue;
    callsOnMap += route.independent_facts.calls.shown;
    implementationsOnMap += route.independent_facts.implements.shown;
    for (const { kind, counts } of route.reference_kinds)
      referenceTotals[kind] += counts.shown;
  }
  const referenceTotal = Object.values(referenceTotals).reduce(
    (total, count) => total + count,
    0,
  );
  return (
    <section
      className="panel structure-inspector"
      aria-labelledby="structure-map-title"
    >
      <h1 className="visually-hidden" id="structure-map-title">
        {labels.map}
      </h1>
      {problem && (
        <>
          <ProblemNotice problem={problem} />
          <button className="quiet" onClick={() => setRetry(retry + 1)}>
            {labels.retry}
          </button>
        </>
      )}
      {loadingView && (
        <p className="structure-progress" role="status">
          {labels.loading}
        </p>
      )}
      {view && loaded && (
        <div
          className="structure-data"
          aria-busy={loadingView}
          inert={!viewReady}
        >
          <div className="structure-map-top">
            <nav
              className="structure-breadcrumbs map-workspace-scope"
              aria-label={labels.breadcrumb}
            >
              {view.breadcrumbs.map((node) => (
                <button
                  className="text-button"
                  key={node.id}
                  title={node.path || labels.root}
                  onClick={() => open(node)}
                >
                  {node.name || labels.root}
                </button>
              ))}
              <strong aria-current="location" title={view.scope.path}>
                {view.scope.name || labels.root}
              </strong>
            </nav>
            {view.scope_unavailable && (
              <p role="status">{labels.missingScope}</p>
            )}
            {!!view.missing_groups.length && (
              <p role="status">
                {labels.missingGroups(view.missing_groups.length)}
              </p>
            )}
            {boundary(incomingDirections, true)}
            <div className="structure-scene" ref={mapArea}>
              <StructureMap
                labels={labels}
                showCounts={showCounts}
                formatNumber={formatNumber}
                widthLabels={widthLabels}
                filterIcon={<AtlasIcon name="filter" />}
                zoomControlLabel={copy.mapZoom}
                directionControl={
                  <button
                    className="quiet shell-map-direction"
                    aria-label={copy.mapDirection}
                    aria-keyshortcuts="D"
                    aria-pressed={mapDirection === "right"}
                    title={edgeDirection + " (D)"}
                    onClick={toggleDirection}
                  >
                    <AtlasIcon name="forward" />
                  </button>
                }
                view={view}
                revision={loaded.revision}
                mapDirection={mapDirection}
                hiddenEdges={hidden}
                roleMatches={roleMatches}
                roleStatus={
                  roleTotals &&
                  labels.roleFilterCounts(
                    roleTotals.shown,
                    roleTotals.mismatched,
                    roleTotals.tests,
                    {
                      map: roleTotals.dimmedMap,
                      outside: roleTotals.dimmedOutside,
                    },
                  )
                }
                roleControl={
                  <select
                    className="structure-role-filter"
                    aria-label={labels.roleFilter}
                    value={role ?? ""}
                    onChange={(event) =>
                      changeRole(
                        structureRoles.find(
                          (item) => item === event.currentTarget.value,
                        ),
                      )
                    }
                  >
                    <option value="">{labels.allRoles}</option>
                    {structureRoles.map((item) => (
                      <option key={item} value={item}>
                        {labels.roles[item]}
                      </option>
                    ))}
                  </select>
                }
                action={
                  <>
                    <label className="structure-threshold">
                      <span>{labels.threshold}</span>
                      <input
                        type="range"
                        min={0}
                        max={Math.max(1, thresholds.length - 1)}
                        value={Math.max(0, thresholds.indexOf(minimum))}
                        aria-valuetext={
                          minimum ? formatNumber(minimum) : labels.thresholdAll
                        }
                        disabled={thresholds.length <= 1}
                        onInput={(event) =>
                          setMinimum(
                            thresholds[event.currentTarget.valueAsNumber] ?? 0,
                          )
                        }
                      />
                      <output>
                        {minimum ? formatNumber(minimum) : labels.thresholdAll}
                      </output>
                    </label>
                    <output
                      className="structure-hidden-directions"
                      data-active={hidden.size > 0}
                    >
                      {labels.hiddenDirections(hidden.size)}
                    </output>
                  </>
                }
                selection={
                  edge && !edge.incoming && !edge.outgoing
                    ? { kind: "edge", id: edge.id }
                    : card
                      ? { kind: "card", id: card.node.id }
                      : undefined
                }
                onSelect={chooseMap}
                onTrunk={(matches) => {
                  setTrunk(matches);
                  onProperties();
                }}
                onOpen={(item) => {
                  const node = nodes.get(item.id);
                  if (node && item.kind === "card") open(node);
                }}
              />
            </div>
            {!!view.nodes.length && (
              <section className="structure-legend" aria-label={labels.legend}>
                <span title={edgeDirection}>
                  {mapDirection === "right"
                    ? labels.legendDirectionRight
                    : labels.legendDirection}
                </span>
                <span className="legend-cycle">{labels.legendCycle}</span>
                <span className="legend-shared" title={labels.legendTrunk}>
                  {labels.legendShared}
                </span>
                <span title={labels.legendCounts}>
                  {labels.legendReferenceCount}
                </span>
                <span>{labels.references(referenceTotal)}</span>
                {(["type", "constant", "other"] as const).map((kind) => (
                  <span key={kind} data-kind={kind}>
                    {labels.relationKinds[kind]}{" "}
                    {formatNumber(referenceTotals[kind])}
                  </span>
                ))}
                <span data-kind="mixed">{labels.legendMixed}</span>
                <span title={labels.kindCountsNote}>
                  {view.call_facts.observed_call_rows
                    ? labels.callCount(callsOnMap)
                    : labels.callFacts.absent}
                </span>
                <span title={labels.kindCountsNote}>
                  {labels.implementationCount(implementationsOnMap)}
                </span>
                {view.call_facts.status === "partial" && (
                  <span>{labels.callFacts.partial}</span>
                )}
              </section>
            )}
            {boundary(outgoingDirections, false)}
          </div>
          <div
            className="panel structure-outside-pane"
            id="structure-panel-outside"
            data-map-drawer="outside"
            hidden={drawer !== "outside"}
          >
            {list(incomingDirections, labels.inputs, true)}
            {list(outgoingDirections, labels.outputs, true)}
          </div>
          <div
            className="panel structure-properties-pane"
            id="structure-panel-properties"
            data-map-drawer="properties"
            hidden={drawer !== "properties"}
          >
            <p className="muted">{edgeDirection}</p>
            {trunk.length > 1 &&
              list(
                visible.filter((item) => trunk.includes(item.id)),
                labels.trunkDirections,
                true,
              )}
            {!view.edges.length && <p className="empty">{labels.noEdges}</p>}
            {(cleared || siteCleared) && (
              <p role="status">
                {cleared ? labels.selectionCleared : labels.siteCleared}
              </p>
            )}
            {edge && (
              <section className="structure-evidence" aria-label={labels.sites}>
                <h3>{labels.sites}</h3>
                <p>
                  {role
                    ? labels.roleFilterCounts(
                        shownSites,
                        page?.unmatched_by_role ??
                          edge.counts.shown - shownSites,
                        edge.counts.hidden,
                      )
                    : labels.counts(edge.counts.shown, edge.counts.hidden)}
                </p>
                <details className="structure-role-evidence">
                  <summary>{labels.recordedRoleEvidence}</summary>
                  <p>{labels.roleCountExplanation}</p>
                  <h4>{labels.roleCounts}</h4>
                  <dl className="structure-counts">
                    {edge.role_counts.map(({ role: item, counts }) => (
                      <div key={item}>
                        <dt>{labels.roles[item]}</dt>
                        <dd>{labels.counts(counts.shown, counts.hidden)}</dd>
                      </div>
                    ))}
                  </dl>
                  <h4>{labels.provenanceCounts}</h4>
                  <dl className="structure-counts">
                    {edge.provenance_counts.map(({ provenance, counts }) => (
                      <div key={provenance}>
                        <dt>
                          <code>{provenance}</code>
                        </dt>
                        <dd>{labels.counts(counts.shown, counts.hidden)}</dd>
                      </div>
                    ))}
                  </dl>
                </details>
                <details className="structure-index">
                  <summary>{labels.kindCounts}</summary>
                  <p>{labels.references(edge.counts.shown)}</p>
                  <dl className="structure-counts">
                    {edge.reference_kinds.map(
                      ({ kind, counts, recorded_kinds }) => (
                        <div key={kind}>
                          <dt>{labels.relationKinds[kind]}</dt>
                          <dd>
                            {labels.counts(counts.shown, counts.hidden)}
                            {!!recorded_kinds.length && (
                              <>
                                {" "}
                                · <code>{recorded_kinds.join(", ")}</code>
                              </>
                            )}
                          </dd>
                        </div>
                      ),
                    )}
                  </dl>
                  <dl className="structure-counts">
                    {relationFactCounts(edge.independent_facts)}
                  </dl>
                  {!view.call_facts.observed_call_rows && (
                    <p>{labels.callFacts.absent}</p>
                  )}
                  <p className="muted">{labels.kindCountsNote}</p>
                </details>
                {!hasMatchingSites && (
                  <p className="muted">
                    {labels.noRoleSites}{" "}
                    <button
                      className="quiet"
                      onClick={() => changeRole(undefined)}
                    >
                      {labels.allRoles}
                    </button>
                  </p>
                )}
                {hasMatchingSites && (
                  <div className="detail-actions structure-site-controls">
                    <button
                      className="quiet"
                      aria-label={labels.earlier}
                      aria-keyshortcuts="["
                      data-map-shortcut="previous-site"
                      title={labels.earlier + " ([)"}
                      disabled={
                        site === 0 || !page || bookmark.site === undefined
                      }
                      onClick={() =>
                        selectSite({ ...bookmark, site: site - 1 })
                      }
                    >
                      ‹ {labels.siteShort}
                    </button>
                    <button
                      className="quiet"
                      aria-label={labels.later}
                      aria-keyshortcuts="]"
                      data-map-shortcut="next-site"
                      title={labels.later + " (])"}
                      disabled={
                        !page ||
                        (bookmark.site !== undefined && site + 1 >= shownSites)
                      }
                      onClick={() =>
                        selectSite({
                          ...bookmark,
                          site: bookmark.site === undefined ? 0 : site + 1,
                        })
                      }
                    >
                      {labels.siteShort} ›
                    </button>
                    <button
                      className="quiet"
                      aria-label={labels.earlierPage}
                      title={labels.earlierPage}
                      disabled={!page || siteOffset === 0}
                      onClick={() =>
                        selectSite({
                          ...bookmark,
                          site: Math.max(0, siteOffset - 50),
                        })
                      }
                    >
                      {labels.earlierPage}
                    </button>
                    <span>
                      {labels.sitePage(
                        Math.floor(siteOffset / 50) + 1,
                        Math.ceil(shownSites / 50),
                      )}
                    </span>
                    <button
                      className="quiet"
                      aria-label={labels.nextPage}
                      title={labels.nextPage}
                      disabled={page?.next == null}
                      onClick={() =>
                        selectSite({ ...bookmark, site: siteOffset + 50 })
                      }
                    >
                      {labels.nextPage}
                    </button>
                  </div>
                )}
                {loadingSites && (
                  <p className="structure-progress" role="status">
                    {labels.loadingSites}
                  </p>
                )}
                {displayedSites && (
                  <ol
                    className="structure-edges structure-site-list"
                    start={displayedSites.offset + 1}
                    aria-busy={loadingSites}
                    inert={!page}
                  >
                    {displayedSites.result.items.map((item, index) =>
                      siteButton(item, displayedSites.offset + index),
                    )}
                  </ol>
                )}
              </section>
            )}
            <div className="structure-properties">
              {card && <h3 title={card.node.path}>{card.node.name}</h3>}
              {card?.node.scope && (
                <button className="quiet" onClick={() => open(card.node)}>
                  {labels.open}
                </button>
              )}
              {counts && (
                <dl className="structure-counts">
                  <div>
                    <dt>{labels.files}</dt>
                    <dd>
                      {labels.counts(counts.files.shown, counts.files.hidden)}
                    </dd>
                  </div>
                  <div>
                    <dt>{labels.inside}</dt>
                    <dd>
                      {labels.counts(
                        counts.internal.shown,
                        counts.internal.hidden,
                      )}
                    </dd>
                  </div>
                  <div>
                    <dt>{labels.inputs}</dt>
                    <dd>
                      {labels.counts(
                        counts.incoming.shown,
                        counts.incoming.hidden,
                      )}
                    </dd>
                  </div>
                  <div>
                    <dt>{labels.outputs}</dt>
                    <dd>
                      {labels.counts(
                        counts.outgoing.shown,
                        counts.outgoing.hidden,
                      )}
                    </dd>
                  </div>
                </dl>
              )}
              <details className="structure-index">
                <summary>{labels.kindCounts}</summary>
                <p>{labels.callFacts[view.call_facts.status]}</p>
                {!!view.call_facts.limitations && (
                  <p>{labels.callCoverageGaps(view.call_facts.limitations)}</p>
                )}
                <ul className="structure-edges">
                  {view.call_facts.layers.map(({ scope, layer, state }) => (
                    <li key={scope + ":" + layer}>
                      <code>{scope}</code> · <code>{layer}</code> ·{" "}
                      <code>{state}</code>
                    </li>
                  ))}
                </ul>
                {hasRelationFacts(view.internal_relation_facts) && (
                  <>
                    <h3>{labels.foldedFacts}</h3>
                    <dl className="structure-counts">
                      {relationFactCounts(view.internal_relation_facts)}
                    </dl>
                  </>
                )}
                {(["without_references", "reference_edge_hidden"] as const).map(
                  (reason) => {
                    const group = view.unmapped_relation_directions[reason];
                    if (!group.directions.shown && !group.directions.hidden)
                      return null;
                    return (
                      <section key={reason}>
                        <h3>{labels.unmappedFacts[reason]}</h3>
                        <p>
                          {labels.counts(
                            group.directions.shown,
                            group.directions.hidden,
                          )}
                        </p>
                        <dl className="structure-counts">
                          {relationFactCounts(group)}
                        </dl>
                      </section>
                    );
                  },
                )}
                {hasRelationFacts(view.external_relation_facts) && (
                  <>
                    <h3>{labels["external-relations"]}</h3>
                    <dl className="structure-counts">
                      {relationFactCounts(view.external_relation_facts)}
                    </dl>
                  </>
                )}
                {(["source", "target", "root"] as const).some((placement) =>
                  hasRelationFacts(view.unplaced_relation_facts[placement]),
                ) && (
                  <>
                    <h3>{labels.unplacedFacts}</h3>
                    {(["source", "target", "root"] as const)
                      .filter((placement) =>
                        hasRelationFacts(
                          view.unplaced_relation_facts[placement],
                        ),
                      )
                      .map((placement) => (
                        <section
                          key={placement}
                          aria-label={labels.unplacedAttribution[placement]}
                        >
                          <p>{labels.unplacedAttribution[placement]}</p>
                          <dl className="structure-counts">
                            {relationFactCounts(
                              view.unplaced_relation_facts[placement],
                            )}
                          </dl>
                        </section>
                      ))}
                  </>
                )}
              </details>
              <details className="structure-index">
                <summary>
                  {labels.coverage}:{" "}
                  {labels.coverageStatus[view.coverage.status]}
                </summary>
                <p>
                  {labels.external}:{" "}
                  {labels.counts(view.external.shown, view.external.hidden)}
                </p>
                <p>
                  {labels.unassigned}:{" "}
                  {labels.counts(view.unassigned.shown, view.unassigned.hidden)}
                </p>
                {view.coverage.notes.map((note, index) => (
                  <p key={index}>{text(note)}</p>
                ))}
              </details>
            </div>
            <details className="structure-index structure-scroll-list">
              <summary>{labels.allEdges}</summary>
              {list(
                visible.filter((item) => !item.incoming && !item.outgoing),
                labels.allEdges,
              )}
            </details>
            <details className="structure-index structure-scroll-list" open>
              <summary>{labels.files}</summary>
              <ul
                className="structure-edges"
                aria-label={messages.directorySummary}
              >
                {view.nodes.map(({ node }) => (
                  <li key={node.id}>
                    <button
                      className="text-button"
                      title={node.path}
                      aria-pressed={card?.node.id === node.id}
                      onClick={() => open(node)}
                    >
                      {node.scope ? node.name : node.path}
                    </button>
                  </li>
                ))}
              </ul>
            </details>
            <div className="detail-actions">
              {(
                [
                  "dependencies",
                  "suggestions",
                  "neighbors",
                  "external-relations",
                ] as const
              )
                .filter(
                  (kind) =>
                    kind !== "external-relations" ||
                    hasRelationFacts(view.external_relation_facts),
                )
                .map((kind) => (
                  <button
                    className="quiet"
                    key={kind}
                    aria-pressed={panel === kind}
                    disabled={kind === "neighbors" && !activeDefinition}
                    onClick={() => {
                      setPanel(panel === kind ? undefined : kind);
                      setOffset(0);
                      setNeighbor(undefined);
                    }}
                  >
                    {labels[kind]}
                  </button>
                ))}
            </div>
            {detailProblem && <ProblemNotice problem={detailProblem} />}
            {panel === "neighbors" && (
              <div className="detail-actions">
                <button
                  className="quiet"
                  aria-pressed={incoming}
                  onClick={() => {
                    setIncoming(true);
                    setNeighbor(undefined);
                    setOffset(0);
                  }}
                >
                  {labels.inputs}
                </button>
                <button
                  className="quiet"
                  aria-pressed={!incoming}
                  onClick={() => {
                    setIncoming(false);
                    setNeighbor(undefined);
                    setOffset(0);
                  }}
                >
                  {labels.outputs}
                </button>
                {neighbor && (
                  <button
                    className="quiet"
                    onClick={() => {
                      setNeighbor(undefined);
                      setOffset(0);
                    }}
                  >
                    {messages.back}
                  </button>
                )}
              </div>
            )}
            {currentPanel?.kind === "suggestions" && (
              <section aria-label={labels.suggestions}>
                <p>{labels.groupsWithheld(currentPanel.withheld)}</p>
                <ul className="structure-edges">
                  {currentPanel.items.map((item) => {
                    const scope = view.scope.scope ?? root;
                    const locations = [item.owner, ...item.members];
                    const outside =
                      scope.kind === "group"
                        ? item.owner.location.file !== scope.owner
                        : !!scope.path &&
                          locations.some(
                            ({ location }) =>
                              !location.file.startsWith(scope.path + "/"),
                          );
                    return (
                      <li key={item.owner.location.file}>
                        <button
                          className="text-button"
                          title={item.owner.location.file}
                          onClick={() => onSource(item.owner.location)}
                        >
                          <span>{item.owner.name}</span>
                          <span className="structure-group-path">
                            {item.owner.location.file}
                          </span>
                        </button>
                        {outside && (
                          <span className="muted">{labels.outsideScope}</span>
                        )}
                        <ul className="structure-edges">
                          {item.members.map((member) => (
                            <li key={member.location.file}>
                              <button
                                className="text-button"
                                title={member.location.file}
                                onClick={() => onSource(member.location)}
                              >
                                <span>{member.name}</span>
                                <span className="structure-group-path">
                                  {member.location.file}
                                </span>
                              </button>
                            </li>
                          ))}
                        </ul>
                        <button
                          className="quiet"
                          onClick={() => toggleGroup(item.owner.location.file)}
                        >
                          {bookmark.groups.includes(item.owner.location.file)
                            ? labels.removeGroup
                            : labels.applyGroup}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </section>
            )}
            {(currentPanel?.kind === "dependencies" ||
              currentPanel?.kind === "neighbors") && (
              <section aria-label={labels[currentPanel.kind]}>
                {currentPanel.kind === "dependencies" && (
                  <p>
                    {labels.unknown}:{" "}
                    {labels.counts(
                      currentPanel.unknown.shown,
                      currentPanel.unknown.hidden,
                    )}
                  </p>
                )}
                <ul className="structure-edges">
                  {currentPanel.items.map(({ key, location, name, sites }) => (
                    <li key={key}>
                      {location ? (
                        <button
                          className="text-button"
                          title={key}
                          onClick={() => onDefinition(key, location)}
                        >
                          {name}
                        </button>
                      ) : (
                        <span title={key}>{name}</span>
                      )}{" "}
                      {labels.counts(sites.shown, sites.hidden)}
                      {currentPanel.kind === "neighbors" && (
                        <button
                          className="quiet"
                          onClick={() => {
                            setNeighbor(key);
                            setOffset(0);
                          }}
                        >
                          {labels.sites}
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {currentPanel?.kind === "external-relations" && (
              <section aria-label={labels["external-relations"]}>
                <ul className="structure-edges">
                  {currentPanel.items.map(
                    ({ key, symbol, package: dependency, facts }) => (
                      <li key={key}>
                        <code className="structure-group-path">{symbol}</code>
                        <span>
                          {dependency.manager} · {dependency.name} ·{" "}
                          {dependency.version}
                        </span>
                        <dl className="structure-counts">
                          {relationFactCounts(facts)}
                        </dl>
                      </li>
                    ),
                  )}
                </ul>
              </section>
            )}
            {currentPanel?.kind === "neighbor-sites" && (
              <ol className="structure-edges">
                {currentPanel.items.map(
                  ({ location, from, to, provenance }, index) => (
                    <li key={offset + index}>
                      {location ? (
                        <button
                          className="text-button"
                          onClick={() => onSource(location, "neighbor")}
                        >
                          {location.file}:{location.line + 1}
                        </button>
                      ) : (
                        <span>{labels.noPosition}</span>
                      )}
                      <div className="muted">
                        {labels.originalEndpoints}: {from} → {to}
                      </div>
                      <code>{provenance}</code>
                    </li>
                  ),
                )}
              </ol>
            )}
            {currentPanel && "items" in currentPanel && (
              <>
                {!currentPanel.items.length && (
                  <p className="empty">{labels.noRows}</p>
                )}
                <div className="detail-actions">
                  {!!offset && (
                    <button
                      className="quiet"
                      onClick={() => setOffset(Math.max(0, offset - 50))}
                    >
                      {labels.earlierPage}
                    </button>
                  )}
                  {nextPage != null && (
                    <button
                      className="quiet"
                      onClick={() => setOffset(nextPage)}
                    >
                      {labels.more}
                    </button>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
