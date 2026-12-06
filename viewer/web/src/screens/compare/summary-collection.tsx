import { useEffect, useState } from "react";
import type {
  SummaryDirection,
  SummaryRows,
} from "../../../bindings/gosanja_web.js";
import { directoryChangeBookmark } from "../../data/compare/navigation.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";

export function useSummaryCollection(
  send: CompareSend,
  collection: "added" | "removed" | undefined,
  rule: string | undefined,
) {
  const [result, setResult] = useState<{
    collection: "added" | "removed";
    page?: SummaryRows<SummaryDirection>;
    problem?: Problem;
  }>();
  const [offset, setOffset] = useState(0);
  useEffect(() => {
    if (!collection) return;
    let current = true;
    void send({ kind: "compareSummary", request: { rule, offset, limit: 30 } })
      .then((reply) => {
        if (!current || reply.kind !== "compareSummaryResult") return;
        const pair = reply.summary.comparison;
        setResult({
          collection,
          page:
            collection === "added"
              ? pair?.directories_added
              : pair?.directories_removed,
        });
      })
      .catch((error) => {
        if (current)
          setResult({
            collection,
            problem: problemFrom(error, "requestFailed"),
          });
      });
    return () => {
      current = false;
    };
  }, [collection, rule, offset, send]);
  return {
    result: result?.collection === collection ? result : undefined,
    offset,
    setOffset,
  };
}

export function SummaryCollection({
  collection,
  query,
  placed,
  openChange,
  close,
}: {
  collection: "added" | "removed";
  query: ReturnType<typeof useSummaryCollection>;
  placed: ReadonlySet<string>;
  openChange: (row: SummaryDirection) => void;
  close: () => void;
}) {
  const { labels } = useCompareText();
  const copy = useMapCopy();
  const { formatNumber, messages } = useDisplay();
  const page = query.result?.page;
  return (
    <section data-change={collection}>
      <h3>
        {collection === "added"
          ? labels.paired.addedDirections
          : labels.paired.removedDirections}
        {page && " · " + formatNumber(page.total)}
      </h3>
      <button type="button" onClick={close}>
        {labels.paired.backToScope}
      </button>
      {query.result?.problem && (
        <ProblemNotice problem={query.result.problem} />
      )}
      {!query.result && <p role="status">{copy.loadingScope}</p>}
      {query.result && !page && !query.result.problem && (
        <p>{labels.paired.notComparable}</p>
      )}
      {page && (
        <ul>
          {page.items.map((row) => {
            const direction = directoryChangeBookmark(row, false).selection
              .direction;
            const key = JSON.stringify(direction);
            return (
              <li key={key}>
                <button type="button" onClick={() => openChange(row)}>
                  <span>
                    {row.from} → {row.to}
                  </span>
                  {!placed.has(key) && (
                    <small>{labels.paired.noSeparateMapLine}</small>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {query.offset > 0 && (
        <button
          type="button"
          onClick={() => query.setOffset(Math.max(0, query.offset - 30))}
        >
          {messages.previousPaths}
        </button>
      )}
      {page?.next !== undefined && (
        <button type="button" onClick={() => query.setOffset(page.next ?? 0)}>
          {messages.morePaths}
        </button>
      )}
    </section>
  );
}
