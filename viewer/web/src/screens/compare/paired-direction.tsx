import { useEffect, useState } from "react";
import type {
  Location,
  MapDependencyGroupKey,
  MapDirectionKey,
  MapEvidenceGrouping,
  PairedDirectionEvidence,
  PairedMapRequest,
} from "../../../bindings/gosanja_web.js";
import type { Send } from "../../data/browser-worker.ts";
import type { Side } from "../../data/compare/commit-evidence.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { useDisplay } from "../../i18n/display-text.ts";
import { MapDependencyEvidence } from "../../panels/map-dependency-evidence.tsx";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import type { ReaderSide } from "./paired-source.tsx";

export function PairedDirectionPanel({
  map,
  direction,
  side,
  title,
  send,
  sideSend,
  reader,
  openSource,
  summaryDirectory,
}: {
  map: PairedMapRequest;
  direction: MapDirectionKey;
  side: Side;
  title: string;
  send: CompareSend;
  sideSend: Send;
  reader: ReaderSide;
  openSource: (side: Side, location: Location) => void;
  summaryDirectory?: boolean;
}) {
  const { labels } = useCompareText();
  const { messages } = useDisplay();
  const [grouping, setGrouping] =
    useState<MapEvidenceGrouping>("depending-file");
  const [group, setGroup] = useState<MapDependencyGroupKey>();
  const [offset, setOffset] = useState(0);
  const [selected, setSelected] = useState<number>();
  const [evidence, setEvidence] =
    useState<PairedDirectionEvidence["evidence"]>();
  const [problem, setProblem] = useState<Problem>();
  useEffect(() => {
    let present = true;
    setProblem(undefined);
    setEvidence(undefined);
    void send({
      kind: "comparePairedDirection",
      request: {
        map,
        side,
        direction,
        grouping,
        group,
        offset,
        summary_directory: summaryDirectory ?? false,
      },
    })
      .then((reply) => {
        if (present && reply.kind === "comparePairedDirectionResult")
          setEvidence(reply.direction.evidence);
      })
      .catch((error) => {
        if (present) setProblem(problemFrom(error, "requestFailed"));
      });
    return () => {
      present = false;
    };
  }, [map, direction, side, grouping, group, offset, send, summaryDirectory]);
  const detail = evidence?.kind === "value" ? evidence.value : undefined;
  const next =
    detail?.kind === "sites" || detail?.kind === "dependencies"
      ? detail.next
      : undefined;

  return (
    <section aria-label={title} className="paired-direction-side">
      <h3>{title}</h3>
      {problem && <ProblemNotice problem={problem} />}
      {evidence?.kind === "absent" ? (
        <p>{labels.paired.absentDirection}</p>
      ) : (
        <MapDependencyEvidence
          detail={detail}
          unavailable={evidence?.kind === "unavailable"}
          drawnDirection
          filesOnly={false}
          grouping={grouping}
          setGrouping={(value) => {
            setGrouping(value);
            setGroup(undefined);
            setOffset(0);
          }}
          offset={offset}
          paging={
            offset > 0 || next !== undefined ? (
              <nav className="map-evidence-grouping">
                <button
                  type="button"
                  disabled={!offset}
                  onClick={() => setOffset(Math.max(0, offset - 50))}
                >
                  {messages.previousPaths}
                </button>
                <button
                  type="button"
                  disabled={next === undefined}
                  onClick={() => setOffset(next ?? 0)}
                >
                  {messages.morePaths}
                </button>
              </nav>
            ) : undefined
          }
          selectedSite={selected}
          sourceRevision={reader.revision}
          sourceFolder={reader.folder}
          cachedSource={reader.cache}
          send={sideSend}
          changeGroup={(value) => {
            setGroup(value);
            setOffset(0);
            setSelected(undefined);
          }}
          chooseSite={(site, index) => {
            setSelected(index);
            if (site.location) openSource(side, site.location);
          }}
          openTarget={(location) => openSource(side, location)}
        />
      )}
    </section>
  );
}
