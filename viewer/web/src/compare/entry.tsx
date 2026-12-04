import type { ComponentChild } from "preact";
import { useRef, useState } from "preact/hooks";
import type {
  CompareOverview,
  CompareProfile,
} from "../../bindings/gosanja_web.js";
import { problemFrom, type Problem } from "../input.ts";
import type { ComparisonInput, ComparisonProgress } from "./input.ts";
import { CompareOpen } from "./open.tsx";
import { CompareScreen } from "./screen.tsx";
import type { CompareSend } from "./request.ts";
import type { RevisionIds } from "./commit-evidence.ts";

export function CompareEntry({
  send,
  progress,
  theme,
  controls,
}: {
  send: CompareSend;
  progress?: ComparisonProgress;
  theme: string;
  controls?: ComponentChild;
}) {
  const [comparison, setComparison] = useState<{
    view: CompareOverview;
    revision: number;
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
        <div hidden={choosing} class="compare-entry-screen">
          <CompareScreen
            key={comparison.revision}
            overview={comparison.view}
            send={send}
            theme={theme}
            controls={controls}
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
