import type { CompareHistoryAccess } from "../../data/compare/navigation.ts";
import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import type {
  CompareOverview,
  CompareProfile,
} from "../../../bindings/gosanja_web.js";
import type { BrowserWorker } from "../../data/browser-worker.ts";
import { problemFrom, type Problem } from "../../data/input.ts";
import type {
  ComparisonFile,
  ComparisonInput,
  ComparisonProgress,
} from "../../data/compare/input.ts";
import { CompareOpen } from "./open.tsx";
import { CompareScreen } from "./screen.tsx";
import { createCompareWorker } from "../../data/compare/request.ts";
import type { RevisionIds } from "../../data/compare/commit-evidence.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";

export function CompareEntry({
  theme,
  visible,
  controls,
  addressHistory,
}: {
  theme: string;
  visible: boolean;
  controls?: ReactNode;
  addressHistory: CompareHistoryAccess;
}) {
  const { labels } = useCompareText();
  const current = useRef<BrowserWorker>(undefined);
  const revision = useRef(0);
  const candidate = useRef<BrowserWorker>(undefined);
  const [comparison, setComparison] = useState<{
    worker: BrowserWorker;
    revision: number;
    view: CompareOverview;
    bundle: string;
    fromArchive: boolean;
    revisions?: RevisionIds;
  }>();
  const [choosing, setChoosing] = useState(true);
  const [problem, setProblem] = useState<Problem>();
  const [progress, setProgress] = useState<ComparisonProgress>();

  useEffect(
    () => () => {
      candidate.current?.close();
      current.current?.close();
    },
    [],
  );

  async function submit(
    input: ComparisonFile | ComparisonInput,
    profile?: CompareProfile,
    revisions?: RevisionIds,
  ) {
    candidate.current?.close();
    setProblem(undefined);
    setProgress(undefined);
    const worker = createCompareWorker((progress) => {
      if (candidate.current === worker) setProgress(progress);
    });
    candidate.current = worker;
    performance.clearMarks("gosanja.compare.open");
    performance.clearMarks("gosanja.compare.admitted");
    performance.mark("gosanja.compare.open");
    try {
      const reply = await worker.compare({
        kind: "compareOpen",
        input,
        profile,
        revisions,
      });
      if (candidate.current !== worker) return;
      if (reply.kind !== "compareLoaded" || reply.view.kind !== "overview")
        throw new Error("Unexpected comparison open response");

      current.current?.close();
      current.current = worker;
      candidate.current = undefined;
      setComparison({
        worker,
        revision: ++revision.current,
        view: reply.view.overview,
        bundle: reply.bundle,
        fromArchive: reply.fromArchive,
        revisions,
      });
      performance.mark("gosanja.compare.admitted", { detail: reply.metrics });
      setChoosing(false);
    } catch (error) {
      if (candidate.current === worker) {
        candidate.current = undefined;
        worker.close();
        setProblem(problemFrom(error, "requestFailed"));
      }
    }
  }

  function cancel() {
    candidate.current?.close();
    candidate.current = undefined;
    setProgress(undefined);
    setProblem(undefined);
    if (comparison) setChoosing(false);
  }

  return (
    <>
      {choosing && (
        <CompareOpen
          submit={submit}
          progress={progress}
          problem={problem}
          onCancel={cancel}
          canReturn={comparison !== undefined}
        />
      )}
      {comparison && (
        <div hidden={choosing} className="compare-entry-screen">
          <CompareScreen
            key={comparison.revision}
            overview={comparison.view}
            send={comparison.worker.compare}
            theme={theme}
            revisions={comparison.revisions}
            bundle={comparison.bundle}
            visible={visible && !choosing}
            controls={
              comparison.fromArchive ? (
                <>
                  {controls}
                  <small>{labels.comparisonTransport}</small>
                </>
              ) : (
                controls
              )
            }
            addressHistory={addressHistory}
            onOpenAnother={() => {
              setProblem(undefined);
              setChoosing(true);
            }}
          />
        </div>
      )}
    </>
  );
}
