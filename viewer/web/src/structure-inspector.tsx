import { useEffect, useRef, useState } from "preact/hooks";
import type {
  Location,
  StructureAction,
  StructureEdge,
  StructureMapView,
  StructureNode,
  StructureReply,
  StructureScope,
  StructureSite,
} from "../bindings/gosanja_web.js";
import type { StructureBookmark } from "./address.js";
import type { Send } from "./browser-worker.js";
import { useDisplay } from "./display-text.js";
import { problemFrom } from "./input.js";
import type { Problem } from "./input.js";
import { ProblemNotice } from "./notice.js";
import { StructureMap } from "./structure-map.js";
import type { MapItem } from "./map-painter.js";

type Loaded = { request: string; revision: number; view: StructureMapView };
type Panel = "dependencies" | "suggestions" | "neighbors" | undefined;
type Sites = Extract<StructureReply, { kind: "sites" }>;
const root: StructureScope = { kind: "directory", path: "" };

function nodeKey(node: StructureNode) {
  return node.scope?.kind === "group"
    ? "group:" + node.scope.owner
    : "path:" + node.path;
}

export function StructureInspector({
  send,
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
  const labels = messages.structure;
  const [loaded, setLoaded] = useState<Loaded>();
  const [problem, setProblem] = useState<Problem>();
  const [selectedCard, setSelectedCard] = useState<number>();
  const [minimum, setMinimum] = useState(0);
  const [legend, setLegend] = useState(false);
  const mapArea = useRef<HTMLDivElement>(null);
  const focusMap = useRef(false);
  const [trunk, setTrunk] = useState<number[]>([]);
  const [sites, setSites] = useState<{
    request: string;
    edge: string;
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
  const site = bookmark.site ?? 0;
  const siteOffset = Math.floor(site / 50) * 50;
  const siteRequest =
    edge && viewReady
      ? [loaded?.revision, edge.id, siteOffset].join("/")
      : undefined;
  const page =
    siteRequest && sites?.request === siteRequest ? sites.result : undefined;
  const displayedSites = sites?.edge === edgeKey ? sites : undefined;
  const loadingSites = !!edge && !page && !detailProblem;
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
        : panel === "suggestions"
          ? { kind: "suggestions", offset }
          : { kind: "dependencies", offset };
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
      if (onBookmark({ scope: node.scope, groups: bookmark.groups })) {
        focusMap.current = true;
        setLegend(false);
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
        site: 0,
      })
    )
      onProperties();
  }

  function selectSite(next: StructureBookmark) {
    if (!onBookmark(next)) return false;
    if (
      selectedSite &&
      next.edge?.from === bookmark.edge?.from &&
      next.edge?.to === bookmark.edge?.to &&
      next.site === site
    )
      source.current(selectedSite.location, "site");
    else openSelectedSite.current = true;
    return true;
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
    if (!onBookmark({ scope, groups })) return;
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
    ...new Set([0, ...directions.map((item) => item.counts.shown)]),
  ].sort((a, b) => a - b);
  const hidden = new Set(
    directions
      .filter((item) => item.counts.shown < minimum)
      .map((item) => item.id),
  );
  const visible = directions.filter((item) => !hidden.has(item.id));
  const incomingDirections = visible.filter((item) => item.incoming);
  const outgoingDirections = visible.filter((item) => item.outgoing);
  const outsideCount = incomingDirections.length + outgoingDirections.length;
  useEffect(() => onOutsideCount(outsideCount), [onOutsideCount, outsideCount]);
  const boundary = (edges: StructureEdge[], atStart: boolean) => {
    if (!edges.length) return null;
    const totals = new Map<number, number>();
    for (const edge of edges) {
      const target = atStart ? edge.from : edge.to;
      totals.set(target, (totals.get(target) ?? 0) + edge.counts.shown);
    }
    const names = [...totals].sort(
      ([a, left], [b, right]) => right - left || a - b,
    );
    return (
      <button
        class={
          "quiet structure-boundary-summary map-workspace-boundary " +
          (atStart ? "structure-inputs" : "structure-outputs")
        }
        onClick={onOutside}
        aria-expanded={drawer === "outside"}
        aria-controls="structure-panel-outside"
      >
        <strong>{atStart ? labels.inputs : labels.outputs}</strong>
        <span>{labels.directionCount(edges.length)}</span>
        {names.slice(0, 3).map(([id]) => {
          const target = nodes.get(id);
          return (
            <span class="structure-outside-name" key={id} title={target?.path}>
              {target?.name}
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
    <section class={side ? "structure-boundary" : ""} aria-label={label}>
      {side && <h3>{label}</h3>}
      <ul class="structure-edges">
        {edges.map((item) => {
          const from = nodes.get(item.from);
          const to = nodes.get(item.to);
          if (!from || !to) return null;
          return (
            <li key={item.id}>
              <button
                class="text-button structure-edge"
                aria-pressed={edge?.id === item.id}
                title={from.path + " → " + to.path}
                onClick={() => chooseEdge(item)}
              >
                <span>
                  {from.name} → {to.name}
                </span>{" "}
                <data>{formatNumber(item.counts.shown)}</data>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
  const siteButton = ({ location, target }: StructureSite, index: number) => (
    <li key={index}>
      <button
        class="text-button"
        title={
          location.file +
          ":" +
          (location.line + 1) +
          ":" +
          ((location.column ?? 0) + 1)
        }
        aria-current={
          bookmark.site === index && !!page ? "location" : undefined
        }
        onClick={() => {
          if (bookmark.site === index) source.current(location, "site");
          else selectSite({ ...bookmark, site: index });
        }}
      >
        {location.file}:{location.line + 1}:{(location.column ?? 0) + 1}
      </button>
      {target && (
        <button class="quiet" onClick={() => source.current(target)}>
          {labels.target}
        </button>
      )}
    </li>
  );
  return (
    <section
      class="panel structure-inspector"
      aria-labelledby="structure-map-title"
    >
      <h1 class="visually-hidden" id="structure-map-title">
        {labels.map}
      </h1>
      {problem && (
        <>
          <ProblemNotice problem={problem} />
          <button class="quiet" onClick={() => setRetry(retry + 1)}>
            {labels.retry}
          </button>
        </>
      )}
      {loadingView && (
        <p class="structure-progress" role="status">
          {labels.loading}
        </p>
      )}
      {view && loaded && (
        <div class="structure-data" aria-busy={loadingView} inert={!viewReady}>
          <div class="structure-map-top">
            <nav
              class="structure-breadcrumbs map-workspace-scope"
              aria-label={labels.breadcrumb}
            >
              {view.breadcrumbs.map((node) => (
                <button
                  class="text-button"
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
            <div class="structure-scene" ref={mapArea}>
              <StructureMap
                view={view}
                revision={loaded.revision}
                hiddenEdges={hidden}
                action={
                  <>
                    <label class="structure-threshold">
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
                      class="structure-hidden-directions"
                      data-active={hidden.size > 0}
                    >
                      {labels.hiddenDirections(hidden.size)}
                    </output>
                    <button
                      class="quiet"
                      type="button"
                      aria-expanded={legend}
                      aria-controls="structure-legend"
                      onClick={() => setLegend(!legend)}
                    >
                      {labels.legend}
                    </button>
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
            {legend && (
              <section
                class="structure-legend"
                id="structure-legend"
                aria-label={labels.legend}
              >
                <p>{labels.edgeDirection}</p>
                <p>{labels.legendTrunk}</p>
                <p>{labels.legendCounts}</p>
              </section>
            )}
            {boundary(outgoingDirections, false)}
          </div>
          <div
            class="panel structure-outside-pane"
            id="structure-panel-outside"
            data-map-drawer="outside"
            hidden={drawer !== "outside"}
          >
            {list(incomingDirections, labels.inputs, true)}
            {list(outgoingDirections, labels.outputs, true)}
          </div>
          <div
            class="panel structure-properties-pane"
            id="structure-panel-properties"
            data-map-drawer="properties"
            hidden={drawer !== "properties"}
          >
            <p class="muted">
              {labels.edgeDirection} {labels.allKinds}
            </p>
            {trunk.length > 1 &&
              list(
                visible.filter((item) => trunk.includes(item.id)),
                labels.trunkDirections,
                true,
              )}
            {!view.edges.length && <p class="empty">{labels.noEdges}</p>}
            {(cleared || siteCleared) && (
              <p role="status">
                {cleared ? labels.selectionCleared : labels.siteCleared}
              </p>
            )}
            {edge && (
              <section class="structure-evidence" aria-label={labels.sites}>
                <h3>{labels.sites}</h3>
                <p>{labels.counts(edge.counts.shown, edge.counts.hidden)}</p>
                <div class="detail-actions structure-site-controls">
                  <button
                    class="quiet"
                    aria-label={labels.earlier}
                    title={labels.earlier}
                    disabled={
                      site === 0 || !page || bookmark.site === undefined
                    }
                    onClick={() => selectSite({ ...bookmark, site: site - 1 })}
                  >
                    ‹ {labels.siteShort}
                  </button>
                  <button
                    class="quiet"
                    aria-label={labels.later}
                    title={labels.later}
                    disabled={
                      !page ||
                      (bookmark.site !== undefined &&
                        site + 1 >= edge.counts.shown)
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
                    class="quiet"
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
                      Math.ceil(edge.counts.shown / 50),
                    )}
                  </span>
                  <button
                    class="quiet"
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
                {loadingSites && (
                  <p class="structure-progress" role="status">
                    {labels.loadingSites}
                  </p>
                )}
                {displayedSites && (
                  <ol
                    class="structure-edges structure-site-list"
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
            <div class="structure-properties">
              {card && <h3 title={card.node.path}>{card.node.name}</h3>}
              {card?.node.scope && (
                <button class="quiet" onClick={() => open(card.node)}>
                  {labels.open}
                </button>
              )}
              {counts && (
                <dl class="structure-counts">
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
              <details class="structure-index">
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
            <details class="structure-index structure-scroll-list">
              <summary>{labels.allEdges}</summary>
              {list(
                visible.filter((item) => !item.incoming && !item.outgoing),
                labels.allEdges,
              )}
            </details>
            <details class="structure-index structure-scroll-list" open>
              <summary>{labels.files}</summary>
              <ul
                class="structure-edges"
                aria-label={messages.directorySummary}
              >
                {view.nodes.map(({ node }) => (
                  <li key={node.id}>
                    <button
                      class="text-button"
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
            <div class="detail-actions">
              {(["dependencies", "suggestions", "neighbors"] as const).map(
                (kind) => (
                  <button
                    class="quiet"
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
                ),
              )}
            </div>
            {detailProblem && <ProblemNotice problem={detailProblem} />}
            {panel === "neighbors" && (
              <div class="detail-actions">
                <button
                  class="quiet"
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
                  class="quiet"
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
                    class="quiet"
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
                <ul class="structure-edges">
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
                          class="text-button"
                          title={item.owner.location.file}
                          onClick={() => onSource(item.owner.location)}
                        >
                          <span>{item.owner.name}</span>
                          <span class="structure-group-path">
                            {item.owner.location.file}
                          </span>
                        </button>
                        {outside && (
                          <span class="muted">{labels.outsideScope}</span>
                        )}
                        <ul class="structure-edges">
                          {item.members.map((member) => (
                            <li key={member.location.file}>
                              <button
                                class="text-button"
                                title={member.location.file}
                                onClick={() => onSource(member.location)}
                              >
                                <span>{member.name}</span>
                                <span class="structure-group-path">
                                  {member.location.file}
                                </span>
                              </button>
                            </li>
                          ))}
                        </ul>
                        <button
                          class="quiet"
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
                <ul class="structure-edges">
                  {currentPanel.items.map(({ key, location, name, sites }) => (
                    <li key={key}>
                      {location ? (
                        <button
                          class="text-button"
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
                          class="quiet"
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
            {currentPanel?.kind === "neighbor-sites" && (
              <ol class="structure-edges">
                {currentPanel.items.map(
                  ({ location, from, to, provenance }, index) => (
                    <li key={offset + index}>
                      {location ? (
                        <button
                          class="text-button"
                          onClick={() => onSource(location, "neighbor")}
                        >
                          {location.file}:{location.line + 1}
                        </button>
                      ) : (
                        <span>{labels.noPosition}</span>
                      )}
                      <div class="muted">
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
                  <p class="empty">{labels.noRows}</p>
                )}
                <div class="detail-actions">
                  {!!offset && (
                    <button
                      class="quiet"
                      onClick={() => setOffset(Math.max(0, offset - 50))}
                    >
                      {labels.earlierPage}
                    </button>
                  )}
                  {nextPage != null && (
                    <button class="quiet" onClick={() => setOffset(nextPage)}>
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
