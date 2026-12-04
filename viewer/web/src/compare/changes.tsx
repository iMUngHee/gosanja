import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type {
  CompareEdge,
  CompareEntity,
  CompareImpact,
  CompareModule,
  ComparePage,
  CompareReference,
  CompareRow,
} from "../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../input.ts";
import { ProblemNotice } from "../notice.tsx";
import type { Evidence, IntervalCommit, Side } from "./commit-evidence.ts";
import {
  EvidenceDetails,
  EvidenceMark,
  FileHistory,
  type EvidenceSummary,
} from "./evidence.tsx";
import { useCompareText } from "./messages.ts";
import {
  comparePage,
  type CompareFilter,
  type CompareSend,
} from "./request.ts";

export const impactGroups: CompareImpact[] = [
  "publicSurface",
  "moduleDependencies",
  "renameCandidates",
  "internal",
];
const sides = ["old", "new"] as const;

export function directionLabel(
  edge: CompareEdge,
  modules: ReadonlyMap<number, CompareModule>,
) {
  return (
    (modules.get(edge.from)?.path ?? String(edge.from)) +
    " → " +
    (modules.get(edge.to)?.path ?? String(edge.to))
  );
}

function entityLabel(entity: CompareEntity | undefined) {
  return [entity?.parent, entity?.name].filter((part) => part).join(" › ");
}

function rowId(row: CompareRow) {
  if (row.kind === "candidate") return "candidate/" + row.id;
  if (row.kind === "edge") return row.edge.from + "/" + row.edge.to;
  const { old, new: after } = row;
  return JSON.stringify([old?.["key"], after?.["key"]]);
}

function magnitude({ counts: [old, next] }: CompareEdge) {
  return Math.abs(next - old);
}

export function ChangesPane({
  send,
  group,
  filter,
  selected,
  modules,
  summary,
  onSelect,
}: {
  send: CompareSend;
  group: CompareImpact;
  filter: CompareFilter;
  selected?: CompareRow;
  modules: ReadonlyMap<number, CompareModule>;
  summary?: EvidenceSummary;
  onSelect: (row: CompareRow) => void;
}) {
  const { labels, number } = useCompareText();
  const [page, setPage] = useState<ComparePage<CompareRow>>();
  const [problem, setProblem] = useState<Problem>();
  const [search, setSearch] = useState("");
  const [focused, setFocused] = useState<string>();
  const [proof, setProof] = useState(new Map<string, Evidence>());
  const [offset, setOffset] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    let active = true;
    setProblem(undefined);
    const query = search.toLocaleLowerCase().trim();
    async function loadPage() {
      let at = offset;
      while (active) {
        const next = await comparePage(
          send,
          { kind: "impact", group },
          filter,
          at,
        );
        const items = query
          ? next.items.filter((row) => {
              const title =
                row.kind === "edge"
                  ? directionLabel(row.edge, modules)
                  : entityLabel(row.old) + " " + entityLabel(row.new);
              return title.toLocaleLowerCase().includes(query);
            })
          : next.items;
        if (items.length || next.next_offset === undefined || !query) {
          if (active)
            setPage((prior) => ({
              ...next,
              items: offset > 0 && prior ? [...prior.items, ...items] : items,
            }));
          return;
        }
        at = next.next_offset;
      }
    }
    void loadPage().catch((error: unknown) => {
      if (active) setProblem(problemFrom(error, "requestFailed"));
    });
    return () => {
      active = false;
    };
  }, [group, filter, send, offset, search, modules]);
  useEffect(() => {
    setProof(new Map());
    if (!page || !summary) return;
    let active = true;
    const definitions = page.items.flatMap((row) => {
      if (row.kind === "edge") return [];
      return sides.flatMap((side) => {
        const entity = row[side];
        return entity
          ? [
              {
                side,
                entity: entity["key"],
                anchors: entity.anchors,
                row: rowId(row),
              },
            ]
          : [];
      });
    });
    const directions = page.items.flatMap((row) =>
      row.kind === "edge"
        ? [
            {
              from: row.edge.from,
              to: row.edge.to,
              hideTests: filter.hide_tests ?? false,
              row: rowId(row),
            },
          ]
        : [],
    );
    if (definitions.length || directions.length)
      void send({
        kind: "compareEvidence",
        definitions,
        paths: [],
        directions,
      }).then(
        (reply) => {
          if (!active || reply.kind !== "compareEvidenceResult") return;
          const mark = new Map<string, Evidence>();
          definitions.forEach(({ row }, i) => {
            const evidence = reply.definitions[i];
            const earlier = mark.get(row);
            if (
              evidence &&
              (!earlier ||
                earlier.kind === "none" ||
                (earlier.kind !== "definitionLine" &&
                  evidence.kind === "definitionLine"))
            )
              mark.set(row, evidence);
          });
          directions.forEach(({ row }, i) => {
            const evidence = reply.directions[i];
            if (evidence) mark.set(row, evidence);
          });
          setProof(mark);
        },
        () => {},
      );
    return () => {
      active = false;
    };
  }, [page, send, summary, filter.hide_tests]);

  const rows = useMemo(
    () =>
      (page?.items ?? []).toSorted((left, right) => {
        if (left.kind === "edge" && right.kind === "edge")
          return magnitude(right.edge) - magnitude(left.edge);
        if (left.kind !== "edge" && right.kind !== "edge")
          return Number(left.test_only) - Number(right.test_only);
        return 0;
      }),
    [page],
  );
  const activeRow = selected ? rowId(selected) : undefined;
  const tabRow = rows.some((row) => rowId(row) === focused)
    ? focused
    : rows.some((row) => rowId(row) === activeRow)
      ? activeRow
      : rows[0] && rowId(rows[0]);
  useEffect(() => {
    list.current
      ?.querySelector("[aria-current=true]")
      ?.scrollIntoView({ block: "nearest" });
  }, [activeRow]);

  return (
    <>
      <input
        type="search"
        aria-label={labels.search}
        placeholder={labels.search}
        value={search}
        onInput={(event) => {
          setOffset(0);
          setPage(undefined);
          setSearch(event.currentTarget.value);
        }}
      />
      {problem && <ProblemNotice problem={problem} />}
      {page && rows.length === 0 && <p>{labels.noMatches}</p>}
      <ul
        ref={list}
        class="compare-change-list"
        onKeyDown={(event) => {
          const { key: pressed } = event;
          if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(pressed))
            return;
          const buttons = [
            ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
              "button",
            ),
          ];
          const index = buttons.findIndex(
            (button) => button === document.activeElement,
          );
          if (index < 0) return;
          const next =
            pressed === "Home"
              ? 0
              : pressed === "End"
                ? buttons.length - 1
                : Math.min(
                    buttons.length - 1,
                    Math.max(0, index + (pressed === "ArrowDown" ? 1 : -1)),
                  );
          event.preventDefault();
          buttons[next]?.focus();
        }}
      >
        {rows.map((row) => {
          const id = rowId(row);
          const title =
            row.kind === "edge"
              ? directionLabel(row.edge, modules)
              : entityLabel(row.new ?? row.old);
          const detail =
            row.kind === "edge"
              ? row.edge.counts.map((count) => number.format(count)).join(" → ")
              : row.kind === "candidate"
                ? labels.rank +
                  " " +
                  number.format(row.rank) +
                  " · " +
                  labels.score +
                  " " +
                  number.format(row.score / 10_000) +
                  "%"
                : labels[row.change];
          return (
            <li key={id}>
              <button
                type="button"
                tabIndex={id === tabRow ? 0 : -1}
                aria-current={id === activeRow ? "true" : undefined}
                onFocus={() => setFocused(id)}
                onClick={() => onSelect(row)}
              >
                <strong title={title}>{title}</strong>
                <span>{detail}</span>
                <EvidenceMark evidence={proof.get(id)} />
              </button>
            </li>
          );
        })}
      </ul>
      {page?.next_offset !== undefined && (
        <button type="button" onClick={() => setOffset(page.next_offset!)}>
          {labels.displayMore}
        </button>
      )}
    </>
  );
}

export function EntityEvidence({
  selected,
  summary,
  send,
  onCompetitor,
}: {
  selected: Exclude<CompareRow, { kind: "edge" }>;
  summary?: EvidenceSummary;
  send: CompareSend;
  onCompetitor: (previous: string, next: string) => void;
}) {
  const { labels, number } = useCompareText();
  const [selectedPeer, setPeer] = useState<string>();
  const [proof, setProof] = useState<Partial<Record<Side, Evidence>>>({});
  const [competitors, setCompetitors] = useState<
    readonly { old: string; rank: number; score: number }[]
  >([]);
  useEffect(() => {
    setProof({});
    setPeer(undefined);
    setCompetitors([]);
    let active = true;
    if (summary) {
      const definitions = sides.flatMap((side) => {
        const entity = selected[side];
        return entity
          ? [{ side, entity: entity["key"], anchors: entity.anchors }]
          : [];
      });
      void send({ kind: "compareEvidence", definitions, paths: [] }).then(
        (reply) => {
          if (active && reply.kind === "compareEvidenceResult")
            setProof(
              Object.fromEntries(
                definitions.map(({ side }, i) => [side, reply.definitions[i]]),
              ),
            );
        },
        () => {},
      );
    }
    if (selected.kind === "candidate")
      void comparePage(send, {
        kind: "competitors",
        candidate: selected.id,
      }).then(
        (page) => {
          if (active) setCompetitors(page.items);
        },
        () => {},
      );
    return () => {
      active = false;
    };
  }, [selected, send, summary]);

  return (
    <section class="compare-row-detail">
      <h3>
        {selected.kind === "candidate" ? labels.candidate : labels.evidence}
      </h3>
      {selected.kind === "candidate" && (
        <>
          <p>
            {entityLabel(selected.old)} → {entityLabel(selected.new)}
            {selected.held.length !== 0 && <> · {labels.candidateHeld}</>}
          </p>
          {competitors.length > 0 && (
            <details>
              <summary>
                {labels.competitors} · {number.format(competitors.length)}
              </summary>
              <ul>
                {competitors.map((peer) => (
                  <li key={peer.old}>
                    <button
                      type="button"
                      aria-pressed={peer.old === selectedPeer}
                      onClick={() => {
                        setPeer(peer.old);
                        onCompetitor(peer.old, selected.new["key"]);
                      }}
                    >
                      <code>{peer.old}</code> · {labels.rank}{" "}
                      {number.format(peer.rank)} ·{" "}
                      {number.format(peer.score / 10_000)}%
                    </button>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </>
      )}
      <div class="compare-proof-sides">
        {sides.map((side) => (
          <div key={side}>
            <strong>{labels[side]}</strong>
            <EvidenceDetails
              evidence={
                side === "old" && selectedPeer ? undefined : proof[side]
              }
            />
          </div>
        ))}
      </div>
    </section>
  );
}

export function DirectionSites({
  edge,
  send,
  filter,
  modules,
  summary,
  onReference,
}: {
  edge: CompareEdge;
  send: CompareSend;
  filter: CompareFilter;
  modules: ReadonlyMap<number, CompareModule>;
  summary?: EvidenceSummary;
  onReference: (site: CompareReference) => void;
}) {
  const { labels, number } = useCompareText();
  const [side, setSide] = useState<Side>(edge.counts[1] > 0 ? "new" : "old");
  const [page, setPage] = useState<ComparePage<CompareReference>>();
  const [offset, setOffset] = useState(0);
  const [history, setHistory] = useState<readonly IntervalCommit[]>([]);
  const [problem, setProblem] = useState<Problem>();
  useEffect(() => {
    let active = true;
    setProblem(undefined);
    setPage(undefined);
    void comparePage(
      send,
      { kind: "sites", side, from: edge.from, to: edge.to },
      filter,
      offset,
    ).then(
      (next) => {
        if (active) setPage(next);
      },
      (error: unknown) => {
        if (active) setProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      active = false;
    };
  }, [side, edge.from, edge.to, send, filter, offset]);
  useEffect(() => {
    let active = true;
    setHistory([]);
    if (!summary || !page) return;
    const paths = Array.from(
      new Set(page.items.map((item) => item.path)),
      (path) => ({ side, path }),
    );
    void send({ kind: "compareEvidence", definitions: [], paths }).then(
      (reply) => {
        if (active && reply.kind === "compareEvidenceResult")
          setHistory(reply.files);
      },
      () => {},
    );
    return () => {
      active = false;
    };
  }, [side, page, send, summary]);
  return (
    <section class="compare-row-detail">
      <h3>{directionLabel(edge, modules)}</h3>
      <div class="compare-site-sides">
        {sides.map((value, i) => (
          <button
            type="button"
            key={value}
            aria-pressed={side === value}
            onClick={() => {
              setSide(value);
              setOffset(0);
            }}
          >
            {labels[value]} · {number.format(edge.counts[i]!)}
          </button>
        ))}
      </div>
      <h4>{labels.references}</h4>
      {problem && <ProblemNotice problem={problem} />}
      {page?.items.length === 0 && <p>{labels.noReferences}</p>}
      <ul class="compare-reference-list">
        {page?.items.map((site, i) => (
          <li
            key={JSON.stringify([site.from, site.to, site.path, site.range, i])}
          >
            <button type="button" onClick={() => onReference(site)}>
              <code title={site.path}>
                {site.path}:{site.range[0] + 1}:{site.range[1] + 1}
              </code>
              <span>
                {site.retained
                  ? labels.retained
                  : side === "new"
                    ? labels.addedReference
                    : labels.removedReference}
              </span>
            </button>
          </li>
        ))}
      </ul>
      {offset > 0 && (
        <button
          type="button"
          onClick={() => setOffset(Math.max(0, offset - 64))}
        >
          {labels.previousLines}
        </button>
      )}
      {page?.next_offset !== undefined && (
        <button type="button" onClick={() => setOffset(page.next_offset!)}>
          {labels.displayMore}
        </button>
      )}
      <FileHistory items={history} />
    </section>
  );
}
