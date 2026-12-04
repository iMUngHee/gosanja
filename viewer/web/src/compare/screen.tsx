import type { ComponentChild } from "preact";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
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
} from "../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../input.ts";
import { ProblemNotice } from "../notice.tsx";
import {
  ChangesPane,
  DirectionSites,
  EntityEvidence,
  impactGroups,
} from "./changes.tsx";
import { EvidenceAttachment, type EvidenceSummary } from "./evidence.tsx";
import { CompareMap } from "./map.tsx";
import { useCompareText } from "./messages.ts";
import {
  comparePage,
  comparePages,
  type CompareFilter,
  type CompareSend,
} from "./request.ts";
import { CompareSource, type SourceFocus } from "./source.tsx";
import { CompareTreemap } from "./treemap.tsx";
import type { ByteRange, Side } from "./commit-evidence.ts";
import "./style.css";

type CompareNavigation = {
  group: CompareImpact;
  module?: number;
  hideTests: boolean;
  hideLines: boolean;
  hideHeld: boolean;
};

const initialNavigation: CompareNavigation = {
  group: "publicSurface",
  hideTests: false,
  hideLines: false,
  hideHeld: false,
};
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
const panes = ["map", "changes", "source"] as const;
type Pane = (typeof panes)[number];
type SourceSelection = Partial<Record<Side, SourceFocus>>;
type CandidateLocations = Partial<Record<Side, CompareLocation[]>>;

export function CompareScreen({
  overview,
  send,
  theme,
  controls,
  onOpenAnother,
}: {
  overview: CompareOverview;
  send: CompareSend;
  theme: string;
  controls?: ComponentChild;
  onOpenAnother: () => void;
}) {
  const { labels, number, locale } = useCompareText();
  const [state, setState] = useState(initialNavigation);
  const select = (value: Partial<CompareNavigation>) =>
    setState((previous) => ({ ...previous, ...value }));
  const [pane, setPane] = useState<Pane>("map");
  const [mapKind, setMapKind] = useState<"map" | "treemap">("map");
  const [report, setReport] = useState(overview);
  const [modules, setModules] = useState<CompareModule[]>([]);
  const [edges, setEdges] = useState<CompareEdge[]>([]);
  const [selection, setSelection] = useState<CompareRow>();
  const [selectedSource, setSelectedSource] = useState<SourceSelection>({});
  const [options, setOptions] = useState<CandidateLocations>({});
  const [summary, setSummary] = useState<EvidenceSummary>();
  const [problem, setProblem] = useState<Problem>();
  const [totals, setTotals] = useState<Partial<Record<CompareImpact, number>>>(
    {},
  );
  const sourceGeneration = useRef(0);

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
      () => {},
    );
    return () => {
      current = false;
    };
  }, [filter, send]);

  function clearSelection() {
    sourceGeneration.current++;
    setSelection(undefined);
    setOptions({});
    setSelectedSource({});
  }

  function chooseModule(id: number) {
    clearSelection();
    select({ module: id < 0 ? undefined : id });
  }

  function chooseRow(row: CompareRow) {
    clearSelection();
    setSelection(row);
    if (row.kind === "edge") {
      setPane("changes");
      return;
    }
    const before = row.old?.anchors ?? [];
    const after = row.new?.anchors ?? [];
    setOptions({ old: before.map(location), new: after.map(location) });
    setSelectedSource({
      old: before.length === 1 ? focus(location(before[0]!)) : undefined,
      new: after.length === 1 ? focus(location(after[0]!)) : undefined,
    });
    setPane("source");
  }

  async function openLocations(
    ids: Partial<Record<Side, string>>,
    reference?: CompareReference,
  ) {
    const request = ++sourceGeneration.current;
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
    setPane("source");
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
        } else if (locations.length === 1) paired[side] = focus(locations[0]!);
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
  const verdict =
    locale === "ko"
      ? `정의 ${number.format(report.selected.added)}개 추가, ${number.format(report.selected.removed)}개 삭제, ${number.format(report.selected.changed)}개 수정. 의존 방향 ${number.format(report.changed_edges)}개가 바뀌었습니다.`
      : `${number.format(report.selected.added)} definitions added, ${number.format(report.selected.removed)} removed, ${number.format(report.selected.changed)} changed. ${number.format(report.changed_edges)} dependency directions changed.`;
  const controlsKey = JSON.stringify(filter);
  return (
    <main class="compare-screen" data-pane={pane}>
      <header class="compare-heading">
        <h1>{labels.title}</h1>
        {controls}
        <button type="button" onClick={onOpenAnother}>
          {labels.openAnother}
        </button>
        <h2 class="compare-verdict">{verdict}</h2>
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
        <div class="compare-options">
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
          <label>
            <input
              type="checkbox"
              checked={state.hideLines}
              onChange={(event) => {
                clearSelection();
                select({ hideLines: event.currentTarget.checked });
              }}
            />{" "}
            {labels.hideLinesOnly}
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
        <details class="compare-coverage">
          <summary>{labels.coverage}</summary>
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
        {problem && <ProblemNotice problem={problem} />}
      </header>
      <nav class="compare-panes" aria-label={labels.title}>
        {panes.map((name) => (
          <button
            type="button"
            key={name}
            aria-pressed={pane === name}
            onClick={() => setPane(name)}
          >
            {labels[name]}
          </button>
        ))}
      </nav>
      <div class="compare-columns">
        <section class="compare-graph-pane" aria-label={labels.map}>
          <header>
            <button
              type="button"
              aria-pressed={mapKind === "map"}
              onClick={() => setMapKind("map")}
            >
              {labels.map}
            </button>
            <button
              type="button"
              aria-pressed={mapKind === "treemap"}
              onClick={() => setMapKind("treemap")}
            >
              {labels.treemap}
            </button>
            <button
              type="button"
              disabled={state.module === undefined}
              onClick={() => chooseModule(-1)}
            >
              {labels.allModules}
            </button>
          </header>
          {mapKind === "map" ? (
            <CompareMap
              modules={modules}
              edges={edges}
              theme={theme}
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
          ) : (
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
          )}
        </section>
        <section class="compare-change-pane" aria-label={labels.changes}>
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
                const otherSide = site.side === "old" ? "new" : "old";
                void openLocations(
                  {
                    [site.side]: site.from,
                    [otherSide]: site.counterpart_from,
                  },
                  site,
                );
              }}
            />
          )}
          {selection && selection.kind !== "edge" && (
            <EntityEvidence
              selected={selection}
              send={send}
              summary={summary}
              onCompetitor={(old, after) =>
                void openLocations({ old, new: after })
              }
            />
          )}
        </section>
        <div class="compare-source-pane">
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
          <CompareSource selection={selectedSource} send={send} />
        </div>
      </div>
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

function focus({ path, range, body }: CompareLocation): SourceFocus {
  return { path, range, body, kind: "definition" };
}
