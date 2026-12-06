import { directionLabel } from "../../data/compare/labels.ts";
import { useEffect, useRef, useState } from "react";
import type {
  CompareEdge,
  CompareEntity,
  CompareImpact,
  CompareModule,
  ComparePage,
  ComparePeer,
  CompareReference,
  CompareRow,
} from "../../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import type { Evidence, Side } from "../../data/compare/commit-evidence.ts";
import {
  EvidenceDetails,
  EvidenceMark,
  type EvidenceSummary,
} from "./evidence.tsx";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { AtlasIcon } from "../../icons/icons.tsx";
import {
  comparePage,
  type CompareFilter,
  type CompareSend,
} from "../../data/compare/request.ts";

export const impactGroups: CompareImpact[] = [
  "publicSurface",
  "moduleDependencies",
  "renameCandidates",
  "internal",
];
const sides = ["old", "new"] as const;
const evidenceOrder: Record<Evidence["kind"], number> = {
  definitionLine: 4,
  referenceLine: 4,
  direction: 4,
  file: 3,
  fileContext: 3,
  ambiguous: 2,
  unavailable: 1,
  noAttachment: 0,
  noRecord: 0,
  pending: 0,
  failed: 0,
  competitor: 0,
};

function entityLabel(entity: CompareEntity | undefined) {
  return [entity?.parent, entity?.name].filter((part) => part).join(" › ");
}

function rowId(row: CompareRow) {
  if (row.kind === "candidate") return "candidate/" + row.id;
  if (row.kind === "edge") return row.edge.from + "/" + row.edge.to;
  const { old, new: after } = row;
  return JSON.stringify([old?.["key"], after?.["key"]]);
}

function DefinitionMapButton({
  entity,
  side,
  open,
  tabIndex,
  icon = false,
}: {
  entity: CompareEntity;
  side: Side;
  open: () => void;
  tabIndex?: number;
  icon?: boolean;
}) {
  const copy = useMapCopy();
  const { labels } = useCompareText();
  const text = entity.map_anchor
    ? copy.enterDefinition
    : copy.openDefinitionSide(side);
  const description = entity.map_anchor
    ? `${text} · ${labels[side]} · ${entity.name}`
    : `${text} · ${entity.name}`;
  return (
    <button
      type="button"
      className="compare-definition-map"
      title={text}
      aria-label={description}
      tabIndex={tabIndex}
      onClick={open}
    >
      {icon ? <AtlasIcon name="definition" /> : text}
    </button>
  );
}

export function ChangesPane({
  send,
  group,
  filter,
  selected,
  modules,
  summary,
  onSelect,
  openDefinitionMap,
  path,
}: {
  send: CompareSend;
  group: CompareImpact;
  filter: CompareFilter;
  selected?: CompareRow;
  modules: ReadonlyMap<number, CompareModule>;
  summary?: EvidenceSummary;
  onSelect: (row: CompareRow) => void;
  openDefinitionMap?: (
    side: Side,
    entity: CompareEntity,
    row: CompareRow,
  ) => void;
  path?: string;
}) {
  const { labels, number, score } = useCompareText();
  const [page, setPage] = useState<ComparePage<CompareRow>>();
  const [problem, setProblem] = useState<Problem>();
  const [search, setSearch] = useState("");
  const [focused, setFocused] = useState<string>();
  const [proof, setProof] = useState(new Map<string, Evidence>());
  const [proofFailed, setProofFailed] = useState(false);
  const [offset, setOffset] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const titleModules = search.trim() ? modules : undefined;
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
        const items =
          query || path
            ? next.items.filter((row) => {
                if (
                  path &&
                  row.kind !== "edge" &&
                  ![row.old, row.new].some((entity) =>
                    entity?.anchors.some((anchor) => anchor.path === path),
                  )
                )
                  return false;
                const title =
                  row.kind === "edge"
                    ? directionLabel(row.edge, titleModules ?? modules)
                    : entityLabel(row.old) + " " + entityLabel(row.new);
                return title.toLocaleLowerCase().includes(query);
              })
            : next.items;
        if (
          items.length ||
          next.next_offset === undefined ||
          (!query && !path)
        ) {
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
  }, [group, filter, send, offset, search, titleModules, path]);
  useEffect(() => {
    setProof(new Map());
    setProofFailed(false);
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
        directions,
      }).then(
        (reply) => {
          if (!active) return;
          if (reply.kind !== "compareEvidenceResult") {
            setProofFailed(true);
            return;
          }
          const mark = new Map<string, Evidence>();
          definitions.forEach(({ row }, i) => {
            const evidence = reply.definitions[i];
            const earlier = mark.get(row);
            if (
              evidence &&
              (!earlier ||
                evidenceOrder[evidence.kind] > evidenceOrder[earlier.kind])
            )
              mark.set(row, evidence);
          });
          directions.forEach(({ row }, i) => {
            const evidence = reply.directions[i];
            if (evidence) mark.set(row, evidence);
          });
          setProof(mark);
        },
        () => {
          if (active) setProofFailed(true);
        },
      );
    return () => {
      active = false;
    };
  }, [page, send, summary, filter.hide_tests]);

  const rows = page?.items ?? [];
  const activeRow = selected ? rowId(selected) : undefined;
  const tabRow = rows.some((row) => rowId(row) === focused)
    ? focused
    : rows.some((row) => rowId(row) === activeRow)
      ? activeRow
      : rows[0] && rowId(rows[0]);
  useEffect(() => {
    const viewport = list.current;
    const selected = viewport?.querySelector("[aria-current=true]");
    if (!viewport || !selected) return;
    const bounds = viewport.getBoundingClientRect();
    const row = selected.getBoundingClientRect();
    if (row.top < bounds.top) viewport.scrollTop += row.top - bounds.top;
    else if (row.bottom > bounds.bottom)
      viewport.scrollTop += row.bottom - bounds.bottom;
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
        className="compare-change-list"
        onKeyDown={(event) => {
          const { key: pressed } = event;
          if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(pressed))
            return;
          const buttons = [
            ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
              "[data-compare-select]",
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
                  score(row.score)
                : labels[row.change];
          const target = row.kind === "edge" ? undefined : (row.new ?? row.old);
          const side = row.kind !== "edge" && row.new ? "new" : "old";
          return (
            <li
              key={id}
              className={
                target && openDefinitionMap
                  ? "compare-definition-row"
                  : undefined
              }
            >
              <button
                type="button"
                data-compare-select
                tabIndex={id === tabRow ? 0 : -1}
                aria-current={id === activeRow ? "true" : undefined}
                onFocus={() => setFocused(id)}
                onClick={() => onSelect(row)}
              >
                <strong title={title}>{title}</strong>
                <span>{detail}</span>
                <EvidenceMark
                  evidence={
                    proof.get(id) ?? {
                      kind: !summary
                        ? "noAttachment"
                        : proofFailed
                          ? "failed"
                          : "pending",
                    }
                  }
                />
              </button>
              {target && openDefinitionMap && (
                <DefinitionMapButton
                  entity={target}
                  side={side}
                  icon
                  tabIndex={id === tabRow ? 0 : -1}
                  open={() => openDefinitionMap(side, target, row)}
                />
              )}
            </li>
          );
        })}
      </ul>
      {page?.next_offset !== undefined && (
        <button type="button" onClick={() => setOffset(page.next_offset!)}>
          {labels.displayMore}
          {!search.trim() && (
            <> · {number.format(page.visibility.matching - page.next_offset)}</>
          )}
        </button>
      )}
    </>
  );
}

export function EntityEvidence({
  selected,
  competitor,
  summary,
  send,
  onCompetitor,
  openDefinitionMap,
}: {
  selected: Exclude<CompareRow, { kind: "edge" }>;
  competitor?: [old: string, after: string];
  summary?: EvidenceSummary;
  send: CompareSend;
  onCompetitor: (previous: string, next: string) => void;
  openDefinitionMap?: (side: Side, entity: CompareEntity) => void;
}) {
  const { labels, number, score } = useCompareText();
  const [proof, setProof] = useState<Partial<Record<Side, Evidence>>>({});
  const [proofFailed, setProofFailed] = useState(false);
  const [competitorProblem, setCompetitorProblem] = useState<Problem>();
  const [competitors, setCompetitors] = useState<ComparePage<ComparePeer>>();
  const [competitorOffset, setCompetitorOffset] = useState(0);
  useEffect(() => {
    setProof({});
    setProofFailed(false);
    let active = true;
    if (summary) {
      const definitions = sides.flatMap((side) => {
        const entity = selected[side];
        return entity
          ? [{ side, entity: entity["key"], anchors: entity.anchors }]
          : [];
      });
      void send({ kind: "compareEvidence", definitions }).then(
        (reply) => {
          if (!active) return;
          if (reply.kind === "compareEvidenceResult")
            setProof(
              Object.fromEntries(
                definitions.map(({ side }, i) => [side, reply.definitions[i]]),
              ),
            );
          else setProofFailed(true);
        },
        () => {
          if (active) setProofFailed(true);
        },
      );
    }
    return () => {
      active = false;
    };
  }, [selected, send, summary]);
  useEffect(() => {
    setCompetitors(undefined);
    setCompetitorOffset(0);
    setCompetitorProblem(undefined);
  }, [selected]);
  useEffect(() => {
    if (selected.kind !== "candidate") return;
    let active = true;
    void comparePage(
      send,
      {
        kind: "competitors",
        candidate: selected.id,
      },
      undefined,
      competitorOffset,
    ).then(
      (page) => {
        if (active)
          setCompetitors((prior) => ({
            ...page,
            items:
              competitorOffset && prior
                ? [...prior.items, ...page.items]
                : page.items,
          }));
      },
      (error: unknown) => {
        if (active) setCompetitorProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      active = false;
    };
  }, [selected, send, competitorOffset]);

  return (
    <section className="compare-row-detail">
      <h3>
        {selected.kind === "candidate" ? labels.candidate : labels.evidence}
      </h3>
      {selected.kind === "candidate" && (
        <>
          <p>
            {entityLabel(selected.old)} → {entityLabel(selected.new)}
            {" · "}
            {labels.rank} {number.format(selected.rank)}
            {" · "}
            {labels.score} {score(selected.score)}
            {selected.held.length !== 0 && <> · {labels.candidateHeld}</>}
          </p>
          {selected.held.length > 0 && (
            <ul>
              {selected.held.map((reason) => (
                <li key={reason}>
                  {
                    labels.candidateReasons[
                      reason as keyof typeof labels.candidateReasons
                    ]
                  }
                </li>
              ))}
            </ul>
          )}
          {competitorProblem && <ProblemNotice problem={competitorProblem} />}
          {competitors && competitors.items.length > 0 && (
            <details>
              <summary>
                {labels.competitors} ·{" "}
                {number.format(competitors.visibility.matching)}
              </summary>
              <ul>
                {competitors.items.map((peer) => (
                  <li key={JSON.stringify([peer.old, peer.new])}>
                    <button
                      type="button"
                      aria-pressed={
                        peer.old === competitor?.[0] &&
                        peer.new === competitor?.[1]
                      }
                      onClick={() => {
                        onCompetitor(peer.old, peer.new);
                      }}
                    >
                      {peer.old_name} → {peer.new_name} · {labels.rank}{" "}
                      {number.format(peer.rank)} · {score(peer.score)}
                    </button>
                  </li>
                ))}
              </ul>
              {competitor && (
                <button
                  type="button"
                  onClick={() => {
                    onCompetitor(selected.old["key"], selected.new["key"]);
                  }}
                >
                  {labels.originalCandidate}
                </button>
              )}
              {competitors.next_offset !== undefined && (
                <button
                  type="button"
                  onClick={() => setCompetitorOffset(competitors.next_offset!)}
                >
                  {labels.displayMore} ·{" "}
                  {number.format(
                    competitors.visibility.matching - competitors.next_offset,
                  )}
                </button>
              )}
            </details>
          )}
        </>
      )}
      <div className="compare-proof-sides">
        {sides.map((side) => {
          const entity = selected[side];
          return (
            <div key={side}>
              <strong>{labels[side]}</strong>
              {entity && openDefinitionMap && (
                <DefinitionMapButton
                  entity={entity}
                  side={side}
                  open={() => openDefinitionMap(side, entity)}
                />
              )}
              <EvidenceDetails
                evidence={
                  competitor &&
                  competitor[side === "old" ? 0 : 1] !== selected[side]?.["key"]
                    ? { kind: "competitor" }
                    : (proof[side] ?? {
                        kind: !summary
                          ? "noAttachment"
                          : !selected[side]
                            ? "noRecord"
                            : proofFailed
                              ? "failed"
                              : "pending",
                      })
                }
              />
            </div>
          );
        })}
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
  const [directionProof, setDirectionProof] = useState<Evidence>();
  const [siteProofs, setSiteProofs] = useState<readonly Evidence[]>([]);
  const [siteProofFailed, setSiteProofFailed] = useState(false);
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
    setDirectionProof(undefined);
    if (!summary) return;
    void send({
      kind: "compareEvidence",
      definitions: [],
      directions: [
        { from: edge.from, to: edge.to, hideTests: filter.hide_tests ?? false },
      ],
    }).then(
      (reply) => {
        if (active)
          setDirectionProof(
            reply.kind === "compareEvidenceResult"
              ? (reply.directions[0] ?? { kind: "failed" })
              : { kind: "failed" },
          );
      },
      () => {
        if (active) setDirectionProof({ kind: "failed" });
      },
    );
    return () => {
      active = false;
    };
  }, [edge.from, edge.to, filter.hide_tests, send, summary]);
  useEffect(() => {
    let active = true;
    setSiteProofs([]);
    setSiteProofFailed(false);
    if (!summary || !page?.items.length) return;
    void send({
      kind: "compareEvidence",
      definitions: [],
      sites: page.items,
    }).then(
      (reply) => {
        if (!active) return;
        if (reply.kind === "compareEvidenceResult") setSiteProofs(reply.sites);
        else setSiteProofFailed(true);
      },
      () => {
        if (active) setSiteProofFailed(true);
      },
    );
    return () => {
      active = false;
    };
  }, [page, send, summary]);
  return (
    <section className="compare-row-detail">
      <h3>{directionLabel(edge, modules)}</h3>
      <EvidenceDetails
        evidence={
          directionProof ?? { kind: summary ? "pending" : "noAttachment" }
        }
      />
      <div className="compare-site-sides">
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
      {siteProofFailed && <p role="alert">{labels.failedEvidence}</p>}
      {page?.items.length === 0 && <p>{labels.noReferences}</p>}
      <ul className="compare-reference-list">
        {page?.items.map((site, i) => (
          <li
            key={JSON.stringify([site.from, site.to, site.path, site.range, i])}
          >
            <button type="button" onClick={() => onReference(site)}>
              <code title={site.path}>
                {site.path}:{site.range[0] + 1}:{site.range[1] + 1}
              </code>
              <span>
                {site.retained == null
                  ? labels.unconfirmedReference
                  : site.retained
                    ? labels.retained
                    : side === "new"
                      ? labels.addedReference
                      : labels.removedReference}
              </span>
              {siteProofs[i] && siteProofs[i]?.kind !== "noRecord" && (
                <EvidenceMark evidence={siteProofs[i]} />
              )}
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
          {labels.displayMore} ·{" "}
          {number.format(page.visibility.matching - page.next_offset)}
        </button>
      )}
    </section>
  );
}
