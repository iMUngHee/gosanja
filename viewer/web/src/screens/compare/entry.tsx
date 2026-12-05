import type { CompareHistoryAccess } from "../../data/compare/navigation.ts";
import type { ReactNode } from "react";
import { useRef, useState } from "react";
import type {
  CompareOverview,
  CompareProfile,
} from "../../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../../data/input.ts";
import type {
  ComparisonInput,
  ComparisonProgress,
} from "../../data/compare/input.ts";
import { CompareOpen } from "./open.tsx";
import { CompareScreen } from "./screen.tsx";
import type { CompareSend } from "../../data/compare/request.ts";
import type { RevisionIds } from "../../data/compare/commit-evidence.ts";

export function CompareEntry({
  send,
  progress,
  theme,
  visible,
  controls,
  addressHistory,
}: {
  send: CompareSend;
  progress?: ComparisonProgress;
  theme: string;
  visible: boolean;
  controls?: ReactNode;
  addressHistory: CompareHistoryAccess;
}) {
  const [comparison, setComparison] = useState<{
    view: CompareOverview;
    revision: number;
    bundle: string;
    revisions?: RevisionIds;
  }>();
  const nextRevision = useRef(0);
  const [choosing, setChoosing] = useState(true);
  const [problem, setProblem] = useState<Problem>();
  async function submit(
    input: ComparisonInput,
    profile?: CompareProfile,
    revisions?: RevisionIds,
  ) {
    setProblem(undefined);
    try {
      const reply = await send({
        kind: "compareOpen",
        input,
        profile,
        revisions,
      });
      if (reply.kind === "compareLoaded" && reply.view.kind === "overview") {
        setComparison({
          view: reply.view.overview,
          revision: ++nextRevision.current,
          revisions,
          bundle: reply.bundle,
        });
        setChoosing(false);
      }
    } catch (error) {
      setProblem(problemFrom(error, "requestFailed"));
    }
  }

  return (
    <>
      {choosing && (
        <CompareOpen
          submit={submit}
          progress={progress}
          problem={problem}
          onCancel={comparison ? () => setChoosing(false) : undefined}
        />
      )}
      {comparison && (
        <div hidden={choosing} className="compare-entry-screen">
          <CompareScreen
            key={comparison.revision}
            overview={comparison.view}
            send={send}
            theme={theme}
            revisions={comparison.revisions}
            bundle={comparison.bundle}
            visible={visible && !choosing}
            controls={controls}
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
