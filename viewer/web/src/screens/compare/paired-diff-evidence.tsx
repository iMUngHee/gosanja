import { useEffect, useMemo, useRef, useState } from "react";
import type {
  CompareEntity,
  CompareImpact,
  CompareModule,
  CompareReference,
  CompareRow,
  Location,
} from "../../../bindings/gosanja_web.js";
import type { Side } from "../../data/compare/commit-evidence.ts";
import {
  locateRow,
  resolveCompareBookmark,
  type CompareAddress,
  type DiffBookmark,
} from "../../data/compare/navigation.ts";
import { comparePages, type CompareSend } from "../../data/compare/request.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { ChangesPane, DirectionSites, EntityEvidence } from "./changes.tsx";
import { EvidenceAttachment, type EvidenceSummary } from "./evidence.tsx";
import type { SourceTarget } from "./paired-source.tsx";

const groups: CompareImpact[] = [
  "internal",
  "publicSurface",
  "renameCandidates",
  "moduleDependencies",
];
const sides: Side[] = ["old", "new"];
type Sources = Partial<Record<Side, SourceTarget>>;

function location(
  file: string,
  range: [number, number, number, number],
  kind: Location["kind"],
): Location {
  const [line, column, endLine, endColumn] = range;
  return { file, line, column, end: [endLine, endColumn], kind };
}

export function PairedDiffEvidence({
  send,
  hideTests,
  path,
  onSources,
  earlierAddress,
  bundle,
  bookmark,
  summary,
  onEvidence,
  onBookmark,
  openSide,
}: {
  send: CompareSend;
  hideTests: boolean;
  path?: string;
  onSources: (sources?: Sources) => void;
  earlierAddress: CompareAddress;
  bundle: string;
  bookmark?: DiffBookmark;
  summary?: EvidenceSummary;
  onEvidence: (summary?: EvidenceSummary) => void;
  onBookmark: (value?: DiffBookmark) => void;
  openSide?: (side: Side, target?: SourceTarget) => Promise<void>;
}) {
  const { labels } = useCompareText();
  const [open, setOpen] = useState(!!bookmark);
  const [group, setGroup] = useState<CompareImpact | undefined>(
    bookmark?.group,
  );
  const [selection, setSelection] = useState<CompareRow>();
  const [competitor, setCompetitor] = useState<[string, string]>();
  const [missing, setMissing] = useState(false);
  const [modules, setModules] = useState(new Map<number, CompareModule>());
  const [problem, setProblem] = useState<Problem>();
  const request = useRef(0);
  const [restoring] = useState(() =>
    earlierAddress.bookmark?.bundle === bundle ? earlierAddress : undefined,
  );
  const filter = useMemo(() => ({ hide_tests: hideTests }), [hideTests]);
  useEffect(() => {
    const group = bookmark?.group ?? restoring?.navigation.group;
    const saved = bookmark?.selection ?? restoring?.bookmark;
    if (!group || !saved?.item || saved.bundle !== bundle) return;
    const abort = new AbortController();
    const navigation = restoring?.navigation;
    void resolveCompareBookmark(
      send,
      group,
      {
        module: navigation?.module,
        hide_tests: navigation?.hideTests ?? hideTests,
        exclude_held_candidates: navigation?.hideHeld ?? false,
        exclude_lines_outline_only: navigation?.hideLines ?? false,
      },
      saved,
      abort.signal,
    )
      .then((result) => {
        if (abort.signal.aborted) return;
        setOpen(true);
        setGroup(group);
        setSelection(result.row);
        if (!result.row || (saved.reference && !result.reference)) {
          setMissing(true);
          onSources();
          return;
        }
        if (!bookmark && result.reference)
          void showReference(result.reference, group, result.row);
        else if (!bookmark) void reveal(result.row);
      })
      .catch((error) => {
        if (!abort.signal.aborted)
          setProblem(problemFrom(error, "requestFailed"));
      });
    return () => abort.abort();
  }, [restoring, send]);
  useEffect(() => {
    if (group !== "moduleDependencies") return;
    const abort = new AbortController();
    void comparePages(send, { kind: "modules" }, filter, abort.signal)
      .then((rows) => {
        if (!abort.signal.aborted)
          setModules(new Map(rows.map((row) => [row.id, row])));
      })
      .catch((error) => {
        if (!abort.signal.aborted)
          setProblem(problemFrom(error, "requestFailed"));
      });
    return () => abort.abort();
  }, [group, send, filter]);

  function choose(row: CompareRow) {
    setSelection(row);
    setCompetitor(undefined);
    setMissing(false);
    onBookmark({ group, selection: { bundle, item: locateRow(row) } });
    void reveal(row);
  }

  function openDefinitionMap(
    side: Side,
    entity: CompareEntity,
    row?: CompareRow,
  ) {
    if (row && row !== selection) choose(row);
    const anchor =
      entity.map_anchor ??
      (entity.anchors.length === 1 ? entity.anchors[0] : undefined);
    const target = anchor
      ? {
          path: anchor.path,
          focus: location(
            anchor.path,
            anchor.body ?? anchor.name,
            "definition",
          ),
          definitionKey: entity.map_anchor?.definition_key,
        }
      : undefined;
    void openSide?.(side, target).catch((error) =>
      setProblem(problemFrom(error, "requestFailed")),
    );
  }

  async function reveal(row: CompareRow) {
    const generation = ++request.current;
    if (row.kind === "edge") return;
    const sources: Sources = Object.fromEntries(
      sides.map((side) => {
        const entity = row[side];
        const anchors = entity?.anchors;
        const anchor =
          anchors?.find((entry) => entry.path === path) ?? anchors?.[0];
        return [
          side,
          anchor
            ? {
                path: anchor.path,
                focus: location(anchor.path, anchor.name, "definition"),
                definitionKey:
                  anchor.path === entity?.map_anchor?.path &&
                  anchor.definition_key === entity?.map_anchor?.definition_key
                    ? anchor.definition_key
                    : undefined,
              }
            : undefined,
        ];
      }),
    );
    const [present, missing] = sources.old
      ? (["old", "new"] as const)
      : (["new", "old"] as const);
    const otherPath = sources[present]?.path;
    try {
      if (otherPath && !sources[missing]) {
        const reply = await send({
          kind: "compareHasFile",
          side: missing,
          path: otherPath,
        });
        if (reply.kind === "compareHasFileResult" && reply.recorded)
          sources[missing] = { path: otherPath };
      }
      if (generation === request.current) onSources(sources);
    } catch (error) {
      if (generation === request.current)
        setProblem(problemFrom(error, "requestFailed"));
    }
  }

  async function showEntities(ids: Partial<Record<Side, string>>) {
    const generation = ++request.current;
    try {
      const reply = await send({ kind: "compareLocations", ...ids });
      if (
        generation !== request.current ||
        reply.kind !== "compareLocationsResult"
      )
        return;
      onSources(
        Object.fromEntries(
          sides.map((side) => {
            const anchor =
              reply[side].find((entry) => entry.path === path) ??
              reply[side][0];
            return [
              side,
              anchor
                ? {
                    path: anchor.path,
                    focus: location(anchor.path, anchor.range, "definition"),
                  }
                : undefined,
            ];
          }),
        ),
      );
    } catch (error) {
      if (generation === request.current)
        setProblem(problemFrom(error, "requestFailed"));
    }
  }

  async function showReference(
    reference: CompareReference,
    activeGroup = group,
    row = selection,
  ) {
    const generation = ++request.current;
    const focus = location(reference.path, reference.range, "reference");
    const sources: Sources = { [reference.side]: { path: focus.file, focus } };
    const other = reference.side === "old" ? "new" : "old";
    try {
      if (reference.counterpart_from) {
        const reply = await send({
          kind: "compareLocations",
          [other]: reference.counterpart_from,
        });
        if (reply.kind === "compareLocationsResult") {
          const anchor =
            reply[other].find((entry) => entry.path === focus.file) ??
            reply[other][0];
          if (anchor)
            sources[other] = {
              path: anchor.path,
              focus: location(anchor.path, anchor.range, "definition"),
            };
        }
      }
      if (!sources[other]) {
        const reply = await send({
          kind: "compareHasFile",
          side: other,
          path: focus.file,
        });
        if (reply.kind === "compareHasFileResult" && reply.recorded)
          sources[other] = { path: focus.file };
      }
      if (generation !== request.current) return;
      const { side, from, to, path, roles, range } = reference;
      if (row)
        onBookmark({
          group: activeGroup,
          selection: {
            bundle,
            item: locateRow(row),
            reference: { side, from, to, path, roles, range },
          },
        });
      onSources(sources);
    } catch (error) {
      if (generation === request.current)
        setProblem(problemFrom(error, "requestFailed"));
    }
  }

  return (
    <section className="paired-diff-evidence">
      <button
        type="button"
        className="paired-disclosure disclosure-chevron"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
          ++request.current;
          onBookmark(open ? undefined : { group });
        }}
      >
        {labels.evidence}
      </button>
      {open && (
        <>
          <EvidenceAttachment
            send={send}
            summary={summary}
            onChange={onEvidence}
          />
          {problem && <ProblemNotice problem={problem} />}
          {missing && <p role="status">{labels.bookmarkSelectionMissing}</p>}
          <div className="map-evidence-grouping">
            {groups.map((kind) => (
              <button
                type="button"
                key={kind}
                aria-pressed={kind === group}
                onClick={() => {
                  ++request.current;
                  setGroup(kind === group ? undefined : kind);
                  setSelection(undefined);
                  setMissing(false);
                  setCompetitor(undefined);
                  onBookmark({ group: kind === group ? undefined : kind });
                }}
              >
                {labels[kind]}
              </button>
            ))}
          </div>
          {group && (
            <ChangesPane
              key={group + (path ?? "")}
              path={path}
              send={send}
              group={group}
              filter={filter}
              modules={modules}
              selected={selection}
              summary={summary}
              onSelect={choose}
              openDefinitionMap={openSide ? openDefinitionMap : undefined}
            />
          )}
          {selection?.kind === "edge" && (
            <DirectionSites
              key={selection.edge.from + "/" + selection.edge.to}
              edge={selection.edge}
              send={send}
              filter={filter}
              modules={modules}
              summary={summary}
              onReference={(reference) => void showReference(reference)}
            />
          )}
          {selection && selection.kind !== "edge" && (
            <EntityEvidence
              selected={selection}
              competitor={competitor}
              summary={summary}
              send={send}
              openDefinitionMap={openSide ? openDefinitionMap : undefined}
              onCompetitor={(old, current) => {
                setCompetitor([old, current]);
                void showEntities({ old, new: current });
              }}
            />
          )}
        </>
      )}
    </section>
  );
}
