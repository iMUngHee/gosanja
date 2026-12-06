import type { ReactNode } from "react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type {
  CompareAnchor,
  CompareEdge,
  CompareImpact,
  CompareLocation,
  CompareModule,
  CompareOverview,
  CompareReference,
  CompareRow,
  CompareTile,
  PairedMapReply,
} from "../../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { MapWorkspace } from "../../ui/map-workspace.tsx";
import {
  locateRow,
  resolveCompareBookmark,
  type CompareBookmark,
  type CompareHistoryAccess,
  type CompareHistoryEntry,
  type CompareNavigation,
  type ComparePane,
} from "../../data/compare/navigation.ts";
import {
  ChangesPane,
  DirectionSites,
  EntityEvidence,
  impactGroups,
} from "./changes.tsx";
import { EvidenceAttachment, type EvidenceSummary } from "./evidence.tsx";
import { CompareMap } from "../../map/compare-map.tsx";
import { useCompareText } from "../../i18n/compare-messages.ts";
import {
  comparePage,
  comparePages,
  type CompareFilter,
  type CompareSend,
} from "../../data/compare/request.ts";
import { CompareSource, type SourceFocus } from "./source.tsx";
import { CompareTreemap } from "./treemap.tsx";
import type {
  ByteRange,
  RevisionIds,
  Side,
} from "../../data/compare/commit-evidence.ts";
import "./style.css";

const layerLabels = [
  "baseLayer",
  "syntaxLayer",
  "callsLayer",
  "buildLayer",
] as const;
const states = {
  present: "present",
  absent: "absent",
  failed: "failed",
  "not-requested": "notRequested",
  unknown: "unknown",
} as const;
type SourceSelection = Partial<Record<Side, SourceFocus>>;
type CandidateLocations = Partial<Record<Side, CompareLocation[]>>;
type Competitor = [old: string, after: string];
const splitDrawers = "(min-width: 1001px)";
type SavedSelection = {
  bundle: string;
  selection?: CompareRow;
  source: SourceSelection;
  locations: CandidateLocations;
  competitor?: Competitor;
  targets?: CompareBookmark["targets"];
  reference?: CompareReference;
};
function savedSelection(
  bundle: string,
  state: unknown,
): SavedSelection | undefined {
  if (!state || typeof state !== "object" || !("gosanjaCompare" in state))
    return undefined;
  const saved = state.gosanjaCompare;
  if (
    !saved ||
    typeof saved !== "object" ||
    !("bundle" in saved) ||
    saved.bundle !== bundle
  )
    return undefined;
  return saved as SavedSelection;
}
const languageNames = {
  rust: "Rust",
  go: "Go",
  typescript: "TypeScript",
  javascript: "JavaScript",
};
const languageName = (name: string) =>
  languageNames[name as keyof typeof languageNames] ?? name;

export function CompareScreen({
  overview,
  send,
  theme,
  controls,
  revisions,
  bundle,
  visible,
  onOpenAnother,
  addressHistory,
}: {
  overview: CompareOverview;
  send: CompareSend;
  theme: string;
  controls?: ReactNode;
  revisions?: RevisionIds;
  bundle: string;
  visible: boolean;
  onOpenAnother: () => void;
  addressHistory: CompareHistoryAccess;
}) {
  const { labels, number, locale } = useCompareText();
  const screen = useRef<HTMLElement>(null);
  const mapOptions = useRef<HTMLLabelElement>(null);
  const summaryPanel = useRef<HTMLElement>(null);
  const [{ address: initial, receipt }] = useState(addressHistory.read);
  const [saved] = useState(() => savedSelection(bundle, receipt));
  const bookmarkForBundle = (bookmark?: CompareBookmark) =>
    bookmark && (!bookmark.bundle || bookmark.bundle === bundle)
      ? bookmark
      : undefined;
  const [restoring, setRestoring] = useState(() =>
    saved ? undefined : bookmarkForBundle(initial.bookmark),
  );
  const [bookmarkMissing, setBookmarkMissing] = useState(
    () => !saved && !!initial.bookmark && !bookmarkForBundle(initial.bookmark),
  );
  const [state, setState] = useState(initial.navigation);
  const historyPush = useRef(false);
  const select = (value: Partial<CompareNavigation>) => {
    historyPush.current = true;
    setState((previous) => ({ ...previous, ...value }));
  };
  const [pane, setPane] = useState<ComparePane>(initial.pane);
  const [wide, setWide] = useState(() => matchMedia(splitDrawers).matches);
  useEffect(() => {
    const media = matchMedia(splitDrawers);
    const update = () => setWide(media.matches);
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);
  const changesOpen = pane === "changes" || (wide && pane === "both");
  const sourceOpen = pane === "source" || pane === "both";
  const inspecting = changesOpen || sourceOpen;
  const [mapKind, setMapKind] = useState(initial.mapKind);
  const showMap = mapKind === "map" && !bookmarkMissing;
  const mapFirst = showMap && pane === "map";
  const mapLayout = showMap && (wide || mapFirst);
  useLayoutEffect(() => {
    screen.current?.scrollIntoView({ block: "start", inline: "nearest" });
  }, [mapLayout]);
  const [report, setReport] = useState(overview);
  const [modules, setModules] = useState<CompareModule[]>([]);
  const [edges, setEdges] = useState<CompareEdge[]>([]);
  const [selection, setSelection] = useState(saved?.selection);
  const [selectedSource, setSelectedSource] = useState<SourceSelection>(
    saved?.source ?? {},
  );
  const [options, setOptions] = useState<CandidateLocations>(
    saved?.locations ?? {},
  );
  const [competitor, setCompetitor] = useState(saved?.competitor);
  const [targets, setTargets] = useState(saved?.targets);
  const [reference, setReference] = useState(saved?.reference);
  const contextSides = useMemo(
    () =>
      (["old", "new"] as const).filter((side) => options[side]?.length === 0),
    [options],
  );
  const [summary, setSummary] = useState<EvidenceSummary>();
  const [problem, setProblem] = useState<Problem>();
  const [totals, setTotals] = useState<Partial<Record<CompareImpact, number>>>(
    {},
  );
  const sourceGeneration = useRef(0);

  useEffect(() => {
    function restore({ address, receipt }: CompareHistoryEntry) {
      const saved = savedSelection(bundle, receipt);
      historyPush.current = false;
      sourceGeneration.current++;
      setState(address.navigation);
      setPane(address.pane);
      setMapKind(address.mapKind);
      setSelection(saved?.selection);
      setSelectedSource(saved?.source ?? {});
      setOptions(saved?.locations ?? {});
      setCompetitor(saved?.competitor);
      setTargets(saved?.targets);
      setReference(saved?.reference);
      const bookmark = saved ? undefined : bookmarkForBundle(address.bookmark);
      setBookmarkMissing(!saved && !!address.bookmark && !bookmark);
      setRestoring(bookmark);
    }
    return addressHistory.onRestore(restore);
  }, [addressHistory, bundle]);

  useLayoutEffect(() => {
    if (!visible || restoring) return;
    const item = selection && locateRow(selection);
    const sources = (["old", "new"] as const).flatMap(
      (side): [Side, string, ByteRange][] => {
        const source = selectedSource[side];
        return source ? [[side, source.path, source.range]] : [];
      },
    );
    const locator =
      item || sources.length || targets
        ? { bundle, item, sources, targets, reference }
        : undefined;
    addressHistory.write(
      state,
      pane,
      mapKind,
      locator,
      {
        bundle,
        selection,
        source: selectedSource,
        locations: options,
        competitor,
        targets,
        reference,
      } satisfies SavedSelection,
      historyPush.current,
    );
    historyPush.current = false;
  }, [
    bundle,
    state,
    pane,
    mapKind,
    selection,
    selectedSource,
    options,
    competitor,
    targets,
    reference,
    restoring,
    visible,
  ]);

  const index = useMemo(
    () => new Map(modules.map((module) => [module.id, module])),
    [modules],
  );
  const visibility = useMemo(
    () => ({ hide_tests: state.hideTests }),
    [state.hideTests],
  );
  const filter = useMemo<CompareFilter>(
    () => ({
      ...visibility,
      module: state.module,
      exclude_held_candidates: state.hideHeld,
      exclude_lines_outline_only: state.hideLines,
    }),
    [visibility, state.module, state.hideHeld, state.hideLines],
  );

  useEffect(() => {
    if (!restoring) return;
    const request = new AbortController();
    const bookmark = restoring;
    void resolveCompareBookmark(
      send,
      state.group,
      filter,
      bookmark,
      request.signal,
    )
      .then(async ({ row, reference }) => {
        if (request.signal.aborted) return;
        setBookmarkMissing(
          (!!bookmark.item && !row) || (!!bookmark.reference && !reference),
        );
        setSelection(row);
        if (reference)
          await openLocations(referenceTargets(reference), reference, bookmark);
        else if (
          !bookmark.reference &&
          (bookmark.targets?.old || bookmark.targets?.new)
        ) {
          const { old, new: after } = bookmark.targets;
          if (
            row?.kind === "candidate" &&
            old &&
            after &&
            (old !== row.old["key"] || after !== row.new["key"])
          )
            setCompetitor([old, after]);
          await openLocations(bookmark.targets, undefined, bookmark);
        } else if (row && row.kind !== "edge") {
          showRowLocations(row, bookmark);
        }
      })
      .catch((error: unknown) => {
        if (!request.signal.aborted)
          setProblem(problemFrom(error, "requestFailed"));
      })
      .finally(() => {
        if (!request.signal.aborted) setRestoring(undefined);
      });
    return () => request.abort();
  }, [restoring, state.group, filter, send]);

  useEffect(() => {
    const controller = new AbortController();
    setProblem(undefined);
    void Promise.all([
      send({
        kind: "compareQuery",
        query: {
          route: { kind: "overview" },
          filter: visibility,
          limit: undefined,
        },
      }),
      comparePages(send, { kind: "modules" }, visibility, controller.signal),
      comparePages(send, { kind: "edges" }, visibility, controller.signal),
    ]).then(
      ([reply, nodes, connections]) => {
        if (
          controller.signal.aborted ||
          reply.kind !== "compareResult" ||
          reply.view.kind !== "overview"
        )
          return;
        setReport(reply.view.overview);
        setModules(nodes);
        setEdges(connections);
      },
      (error: unknown) => {
        if (!controller.signal.aborted)
          setProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => controller.abort();
  }, [send, visibility]);

  useEffect(() => {
    let current = true;
    setTotals({});
    void Promise.all(
      impactGroups.map(
        async (group) =>
          [
            group,
            (await comparePage(send, { kind: "impact", group }, filter, 0, 1))
              .visibility.matching,
          ] as const,
      ),
    ).then(
      (values) => {
        if (current) setTotals(Object.fromEntries(values));
      },
      (error: unknown) => {
        if (current) setProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      current = false;
    };
  }, [filter, send]);

  function clearSelection() {
    sourceGeneration.current++;
    setSelection(undefined);
    setOptions({});
    setCompetitor(undefined);
    setSelectedSource({});
    setTargets(undefined);
    setReference(undefined);
    setRestoring(undefined);
    setBookmarkMissing(false);
  }

  function movePane(next: ComparePane) {
    historyPush.current = pane !== next;
    setPane(next);
  }

  function chooseMap(kind: typeof mapKind) {
    historyPush.current = mapKind !== kind || (!wide && inspecting);
    setMapKind(kind);
    if (!wide) setPane("map");
  }

  function chooseModule(id: number) {
    clearSelection();
    select({ module: id < 0 ? undefined : id });
  }

  function chooseRow(row: CompareRow) {
    historyPush.current = true;
    clearSelection();
    setSelection(row);
    if (row.kind === "edge") {
      setPane("changes");
      return;
    }
    showRowLocations(row);
    setPane(wide && changesOpen ? "both" : "source");
  }

  function showRowLocations(
    row: Exclude<CompareRow, { kind: "edge" }>,
    bookmark?: CompareBookmark,
  ) {
    const options = {
      old: row.old?.anchors.map(location) ?? [],
      new: row.new?.anchors.map(location) ?? [],
    };
    setOptions(options);
    setSelectedSource({
      old: pickLocation(options.old, "old", bookmark),
      new: pickLocation(options.new, "new", bookmark),
    });
  }

  async function openLocations(
    ids: Partial<Record<Side, string>>,
    reference?: CompareReference,
    bookmark?: CompareBookmark,
  ) {
    if (!bookmark) {
      historyPush.current = true;
      setRestoring(undefined);
      setPane(
        wide && changesOpen && (selection || reference) ? "both" : "source",
      );
    }
    const request = ++sourceGeneration.current;
    setTargets(ids);
    setReference(reference);
    const picked: SourceSelection = reference
      ? {
          [reference.side]: {
            path: reference.path,
            range: reference.range,
            kind: "reference",
          },
        }
      : {};
    setSelectedSource(picked);
    setOptions({});
    try {
      const reply = await send({ kind: "compareLocations", ...ids });
      if (
        request !== sourceGeneration.current ||
        reply.kind !== "compareLocationsResult"
      )
        return;
      const choices = { old: reply.old, new: reply.new };
      const paired: SourceSelection = { ...picked };
      for (const side of ["old", "new"] as const) {
        const locations = choices[side];
        if (reference?.side === side) {
          const body = locations.find(
            (candidate) =>
              candidate.path === reference.path &&
              inside(reference.range, candidate.body),
          )?.body;
          if (body)
            paired[side] = {
              path: reference.path,
              range: reference.range,
              body,
              kind: "reference",
            };
          choices[side] = [];
        } else paired[side] = pickLocation(locations, side, bookmark);
      }
      setOptions(choices);
      setSelectedSource(paired);
    } catch (error) {
      if (request === sourceGeneration.current)
        setProblem(problemFrom(error, "requestFailed"));
    }
  }

  const activeModule =
    state.module === undefined ? undefined : index.get(state.module);
  const activePath = activeModule?.path;
  const pairedRef = useRef<number>(0);
  const [paired, setPaired] = useState<PairedMapReply>();
  useEffect(() => {
    if (!visible) return;
    const revision = ++pairedRef.current;
    setPaired(undefined);
    void send({
      kind: "comparePairedMap",
      request: {
        scope: activePath
          ? { kind: "directory", path: activePath }
          : { kind: "snapshot" },
        hide_tests: state.hideTests,
      },
    })
      .then((reply) => {
        if (
          revision === pairedRef.current &&
          reply.kind === "comparePairedMapResult"
        )
          setPaired(reply.map);
      })
      .catch(() => {});
    return () => {
      pairedRef.current++;
    };
  }, [activePath, send, state.hideTests, visible]);
  const added = number.format(report.selected.added);
  const removed = number.format(report.selected.removed);
  const changed = number.format(report.selected.changed);
  const directions = number.format(report.changed_edges);
  const verdict =
    locale === "ko"
      ? `정의 ${added}개 추가, ${removed}개 삭제, ${changed}개 수정. 의존 방향 ${directions}개가 바뀌었습니다.`
      : `${added} definitions added, ${removed} removed, ${changed} changed. ${directions} dependency directions changed.`;
  const activeFilters = (
    [
      [state.hideTests, labels.testChanges, report.entities.test_only],
      [
        state.hideLines,
        labels.outlineOnlyChanges,
        report.entities.lines_outline_only,
      ],
      [state.hideHeld, labels.heldCandidates, report.held_candidates],
    ] as const
  ).filter(([enabled]) => enabled);
  const controlsKey = JSON.stringify(filter);
  const languageCoverage = new Set(report.languages.flat());
  const outsideLanguages =
    summary?.outsideLanguages.filter(
      (language) => !languageCoverage.has(language),
    ) ?? [];
  const revisionIds = revisions ?? summary?.revisions;
  return (
    <main
      className="compare-screen"
      data-map-first={mapLayout || undefined}
      data-inspecting={inspecting || undefined}
      data-reader-open={sourceOpen || undefined}
      ref={screen}
    >
      <MapWorkspace
        className="map-workspace map-workspace-toolbar compare-map-workspace"
        drawer={changesOpen ? "changes" : undefined}
        sourceOpen={sourceOpen}
        dismissDrawer={() => movePane(sourceOpen ? "source" : "map")}
        dismissSource={() => movePane(changesOpen ? "changes" : "map")}
      >
        <nav className="map-workspace-actions" aria-label={labels.map}>
          <button
            className="quiet"
            type="button"
            aria-label={labels.map}
            aria-pressed={mapKind === "map" && (wide || !inspecting)}
            onClick={() => chooseMap("map")}
          >
            {labels.shortMap}
          </button>
          <button
            className="quiet"
            type="button"
            aria-pressed={mapKind === "treemap" && (wide || !inspecting)}
            onClick={() => chooseMap("treemap")}
          >
            {labels.treemap}
          </button>
          <button
            className="quiet"
            type="button"
            data-map-toggle="changes"
            aria-expanded={changesOpen}
            onClick={() =>
              movePane(
                changesOpen
                  ? sourceOpen
                    ? "source"
                    : "map"
                  : wide && sourceOpen
                    ? "both"
                    : "changes",
              )
            }
          >
            {labels.changes}
          </button>
          <button
            className="quiet"
            type="button"
            data-map-toggle="source"
            aria-expanded={sourceOpen}
            onClick={() =>
              movePane(
                sourceOpen
                  ? changesOpen
                    ? "changes"
                    : "map"
                  : wide && changesOpen
                    ? "both"
                    : "source",
              )
            }
          >
            {labels.source}
          </button>
          <button
            type="button"
            className="quiet"
            aria-label={labels.summaryAndOptions}
            onClick={() => {
              const target = mapFirst
                ? mapOptions.current
                : summaryPanel.current;
              const focus = mapFirst
                ? mapOptions.current?.querySelector("select")
                : target;
              focus?.focus({ preventScroll: true });
              target?.scrollIntoView({ block: "start", inline: "nearest" });
            }}
          >
            {labels.summaryShort}
          </button>
        </nav>
        <div className="compare-quick-status">
          <p title={verdict} role="status" aria-label={verdict}>
            {labels.compactVerdict(added, removed, changed, directions)}
          </p>
          {activeFilters.length > 0 && (
            <p className="compare-active-filters">
              {labels.hiddenFilters} ·{" "}
              {activeFilters
                .map(([, label, count]) => label + " " + number.format(count))
                .join(" · ")}
            </p>
          )}
          {problem && <ProblemNotice problem={problem} />}
          {bookmarkMissing && (
            <p role="status">{labels.bookmarkSelectionMissing}</p>
          )}
        </div>
        <label
          className="compare-map-scope map-workspace-scope"
          ref={mapOptions}
        >
          {labels.moduleScope}
          <select
            value={state.module ?? ""}
            onChange={(event) =>
              chooseModule(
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
        <section className="compare-graph-pane" aria-label={labels.map}>
          <div hidden={mapKind !== "map"} className="compare-map-view">
            <CompareMap
              labels={labels}
              number={number}
              modules={modules}
              edges={edges}
              theme={theme}
              wide={wide}
              activeModule={state.module}
              activeEdge={
                selection?.kind === "edge" ? selection.edge : undefined
              }
              onModule={chooseModule}
              onEdge={(edge) => {
                select({ group: "moduleDependencies" });
                chooseRow({ kind: "edge", edge });
              }}
            />
          </div>
          <div hidden={mapKind !== "treemap"} className="compare-treemap-view">
            <CompareTreemap
              key={controlsKey}
              send={send}
              modules={modules}
              selected={activeModule}
              filter={filter}
              onModule={chooseModule}
              onTile={(tile: CompareTile) => {
                clearSelection();
                void openLocations({ old: tile.old, new: tile.new });
              }}
            />
          </div>
        </section>
        <section
          className="compare-change-pane"
          aria-label={labels.changes}
          hidden={!changesOpen}
          data-map-drawer="changes"
        >
          <h2>{labels.changes}</h2>
          <nav aria-label={labels.changes}>
            {impactGroups.map((group) => (
              <button
                type="button"
                key={group}
                aria-pressed={state.group === group}
                onClick={() => {
                  clearSelection();
                  select({ group });
                }}
              >
                {labels[group]}{" "}
                {totals[group] !== undefined && (
                  <span>{number.format(totals[group]!)}</span>
                )}
              </button>
            ))}
          </nav>
          <ChangesPane
            key={controlsKey + state.group}
            group={state.group}
            filter={filter}
            modules={index}
            selected={selection}
            send={send}
            summary={summary}
            onSelect={chooseRow}
          />
          {selection?.kind === "edge" && (
            <DirectionSites
              key={
                controlsKey +
                "/" +
                selection.edge.from +
                "/" +
                selection.edge.to
              }
              edge={selection.edge}
              filter={filter}
              modules={index}
              send={send}
              summary={summary}
              onReference={(site) => {
                void openLocations(referenceTargets(site), site);
              }}
            />
          )}
          {selection && selection.kind !== "edge" && (
            <EntityEvidence
              selected={selection}
              competitor={competitor}
              send={send}
              summary={summary}
              onCompetitor={(old, after) => {
                setCompetitor(
                  old === selection.old?.["key"] &&
                    after === selection.new?.["key"]
                    ? undefined
                    : [old, after],
                );
                void openLocations({ old, new: after });
              }}
            />
          )}
        </section>
        <div
          className="compare-source-pane"
          hidden={!sourceOpen}
          data-map-drawer="source"
        >
          {(["old", "new"] as const).map((side) => {
            const list = options[side];
            if (!list || list.length <= 1) return null;
            return (
              <label key={side}>
                {labels[side]} · {labels.source}
                <select
                  value={
                    selectedSource[side]
                      ? JSON.stringify([
                          selectedSource[side]?.path,
                          selectedSource[side]?.range,
                        ])
                      : ""
                  }
                  onChange={(event) => {
                    const picked = list.find(
                      (item) =>
                        JSON.stringify([item.path, item.range]) ===
                        event.currentTarget.value,
                    );
                    historyPush.current = true;
                    setSelectedSource((previous) => ({
                      ...previous,
                      [side]: picked ? focus(picked) : undefined,
                    }));
                  }}
                >
                  <option value="">{labels.selectSource}</option>
                  {list.map((item) => (
                    <option
                      key={JSON.stringify([item.path, item.range])}
                      value={JSON.stringify([item.path, item.range])}
                    >
                      {item.path}:{item.range[0] + 1}
                    </option>
                  ))}
                </select>
              </label>
            );
          })}
          <CompareSource
            selection={selectedSource}
            contextSides={contextSides}
            send={send}
          />
        </div>
      </MapWorkspace>
      <header className="compare-heading" ref={summaryPanel} tabIndex={-1}>
        <div className="compare-heading-title">
          <h1>{labels.title}</h1>
          {controls}
          <button type="button" onClick={onOpenAnother}>
            {labels.openAnother}
          </button>
        </div>
        <h2 className="compare-verdict">{verdict}</h2>
        <p>
          {labels.scope} · {report.sides[0].project} → {report.sides[1].project}
          {report.sides[1].adapter && <> · {report.sides[1].adapter}</>}
          {activeModule && (
            <>
              {" "}
              · <code>{activeModule.path}</code>
            </>
          )}
        </p>
        {paired && (
          <dl>
            {(
              [
                [labels.scopeItems, paired.item_counts],
                [labels.scopeDirections, paired.direction_counts],
              ] as const
            ).map(([label, counts]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd>
                  {counts.previous === undefined || counts.current === undefined
                    ? labels.scopeEvidenceUnavailable
                    : `${number.format(counts.previous)} → ${number.format(counts.current)}`}
                  {counts.added !== undefined &&
                    counts.removed !== undefined &&
                    ` · +${number.format(counts.added)} / −${number.format(counts.removed)}`}
                </dd>
              </div>
            ))}
          </dl>
        )}
        <div className="compare-context">
          <div className="compare-options">
            <label>
              <input
                type="checkbox"
                checked={state.hideTests}
                onChange={(event) => {
                  clearSelection();
                  select({ hideTests: event.currentTarget.checked });
                }}
              />{" "}
              {labels.hideTests} · {number.format(report.entities.test_only)}
            </label>
          </div>
          <details className="compare-coverage">
            <summary>{labels.comparisonDetails}</summary>
            <div className="compare-options">
              <label>
                <input
                  type="checkbox"
                  checked={state.hideLines}
                  onChange={(event) => {
                    clearSelection();
                    select({ hideLines: event.currentTarget.checked });
                  }}
                />{" "}
                {labels.hideLinesOnly} ·{" "}
                {number.format(report.entities.lines_outline_only)}
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={state.hideHeld}
                  onChange={(event) => {
                    clearSelection();
                    select({ hideHeld: event.currentTarget.checked });
                  }}
                />{" "}
                {labels.hideHeld} · {number.format(report.held_candidates)}
              </label>
            </div>
            <p>
              {labels.revisions}
              {" · "}
              {revisionIds ? (
                <>
                  <code title={revisionIds.old}>
                    {revisionIds.old.slice(0, 12)}
                  </code>
                  {" → "}
                  <code title={revisionIds.new}>
                    {revisionIds.new.slice(0, 12)}
                  </code>
                  {summary && (
                    <>
                      {" "}
                      ·{" "}
                      {revisions
                        ? labels.inputRevision
                        : labels.attachmentRevision}
                    </>
                  )}
                </>
              ) : (
                labels.missingRevisions
              )}
            </p>
            {languageCoverage.size > 0 && (
              <p>
                {labels.languageCoverage} ·{" "}
                {[...languageCoverage].map(languageName).join(", ")}
              </p>
            )}
            {outsideLanguages.length > 0 && (
              <p>
                {labels.outsideLanguageCoverage} ·{" "}
                {outsideLanguages.map(languageName).join(", ")}
              </p>
            )}
            <h3>{labels.coverage}</h3>
            {report.sides.map((side, i) => (
              <div key={i}>
                <strong>{i === 0 ? labels.old : labels.new}</strong>
                {side.layers.map((layer, n) => (
                  <span key={n}>
                    {" "}
                    · {labels[layerLabels[n]!]}{" "}
                    {labels[states[layer as keyof typeof states] ?? "unknown"]}
                  </span>
                ))}
                {side.gaps.length > 0 && (
                  <div>
                    {labels.gapDetails} ·{" "}
                    {side.gaps
                      .map(
                        ([reason, value]) =>
                          reason + " " + number.format(BigInt(value)),
                      )
                      .join(" · ")}
                  </div>
                )}
              </div>
            ))}
            {report.not_compared.length > 0 && (
              <p>
                {labels.notCompared} ·{" "}
                {report.not_compared
                  .map(
                    (layer) =>
                      labels[
                        (
                          {
                            build: "buildLayer",
                            calls: "callsLayer",
                            syntax: "syntaxLayer",
                            test: "testLayer",
                          } as const
                        )[layer as "build" | "calls" | "syntax" | "test"] ??
                          "unknown"
                      ],
                  )
                  .join(" · ")}
              </p>
            )}
            {report.sides.some((side) => side.missing_test_build_evidence) && (
              <p>{labels.missingTestEvidence}</p>
            )}
            <p>
              {labels.unassigned} ·{" "}
              {report.unassigned_references.map(number.format).join(" → ")}
            </p>
            {report.packages && (
              <p>
                {labels.packages} · +{report.packages[0].length} / −
                {report.packages[1].length}
              </p>
            )}
          </details>
          <EvidenceAttachment
            send={send}
            summary={summary}
            onChange={setSummary}
          />
        </div>
      </header>
    </main>
  );
}

function inside(range: ByteRange, body?: ByteRange) {
  if (!body) return false;
  const [a, b, c, d] = range;
  const [x, y, end, col] = body;
  return (a > x || (a === x && b >= y)) && (c < end || (c === end && d <= col));
}

function location(anchor: CompareAnchor): CompareLocation {
  return { path: anchor.path, range: anchor.name, body: anchor.body };
}

function referenceTargets(
  reference: CompareReference,
): Partial<Record<Side, string>> {
  const otherSide = reference.side === "old" ? "new" : "old";
  return {
    [reference.side]: reference.from,
    [otherSide]: reference.counterpart_from,
  };
}

function pickLocation(
  options: readonly CompareLocation[],
  side: Side,
  bookmark?: CompareBookmark,
): SourceFocus | undefined {
  const preferred = bookmark?.sources?.find(
    ([sourceSide]) => sourceSide === side,
  );
  const choice = preferred
    ? options.find(
        ({ path, range }) =>
          path === preferred[1] &&
          range.every((value, index) => value === preferred[2][index]),
      )
    : options.length === 1
      ? options[0]
      : undefined;
  return choice && focus(choice);
}

function focus({ path, range, body }: CompareLocation): SourceFocus {
  return { path, range, body, kind: "definition" };
}
