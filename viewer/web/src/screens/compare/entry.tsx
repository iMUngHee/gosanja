import type {
  CompareHistoryAccess,
  PairedBookmark,
  PairedHistoryAccess,
  PairedHistoryReceipt,
} from "../../data/compare/navigation.ts";
import type { ReactNode, Ref } from "react";
import {
  useEffect,
  useEffectEvent,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import type {
  CompareOverview,
  CompareProfile,
} from "../../../bindings/gosanja_web.js";
import type { BrowserWorker } from "../../data/browser-worker.ts";
import {
  problemFrom,
  type Problem,
  type SnapshotInput,
} from "../../data/input.ts";
import type {
  ComparisonFile,
  ComparisonInput,
  ComparisonProgress,
} from "../../data/compare/input.ts";
import { CompareOpen } from "./open.tsx";
import { CompareScreen } from "./screen.tsx";
import { PairedWorkspace } from "./paired-workspace.tsx";
import type { SourceTarget } from "./paired-source.tsx";
import { createCompareWorker } from "../../data/compare/request.ts";
import type {
  SnapshotPair,
  SnapshotReceipt,
} from "../../data/compare/snapshot-pair.ts";
import type { Side } from "../../data/compare/commit-evidence.ts";
import type { RevisionIds } from "../../data/compare/commit-evidence.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";

type ComparisonReceipt = {
  input: ComparisonFile | ComparisonInput | SnapshotPair;
  profile?: CompareProfile;
  revisions?: RevisionIds;
};
type CompareOpenOptions = Omit<ComparisonReceipt, "input"> & {
  external?: boolean;
  bookmark?: PairedBookmark;
  restoring?: number;
  expectedBundle?: string;
};
const comparisonRoot: PairedBookmark = { scope: { kind: "snapshot" } };

export type CompareEntryHandle = {
  launch: (
    input: ComparisonFile | SnapshotPair,
    bookmark?: PairedBookmark,
  ) => Promise<boolean>;
  cancelPending: () => void;
  restore: () => void;
};

export function CompareEntry({
  theme,
  visible,
  controls,
  addressHistory,
  pairedHistory,
  launchRef,
  choosePrevious,
  openSide,
}: {
  theme: string;
  visible: boolean;
  controls?: ReactNode;
  addressHistory: CompareHistoryAccess;
  pairedHistory: PairedHistoryAccess;
  launchRef?: Ref<CompareEntryHandle>;
  choosePrevious?: () => void;
  openSide?: (
    input: SnapshotInput,
    identity: string,
    target: SourceTarget,
    hideTests: boolean,
  ) => void;
}) {
  const { labels } = useCompareText();
  const current = useRef<BrowserWorker>(undefined);
  const revision = useRef(0);
  const nextReceipt = useRef(0);
  const inputs = useRef(new Map<number, ComparisonReceipt>());
  const candidate = useRef<BrowserWorker>(undefined);
  const [comparison, setComparison] = useState<
    PairedHistoryReceipt & {
      worker: BrowserWorker;
      revision: number;
      view?: CompareOverview;
      fromArchive: boolean;
      revisions?: RevisionIds;
      receipts?: Record<Side, SnapshotReceipt>;
      bookmark?: PairedBookmark;
    }
  >();
  const [choosing, setChoosing] = useState(true);
  const [problem, setProblem] = useState<Problem>();
  const [progress, setProgress] = useState<ComparisonProgress>();
  const [legacy, setLegacy] = useState(false);
  const [reselect, setReselect] = useState<{
    bookmark?: PairedBookmark;
    bundle?: string;
  }>();

  useEffect(
    () => () => {
      candidate.current?.close();
      current.current?.close();
    },
    [],
  );

  async function submit(
    input: ComparisonReceipt["input"],
    {
      profile,
      revisions,
      external,
      bookmark,
      restoring,
      expectedBundle,
    }: CompareOpenOptions = {},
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
      if (candidate.current !== worker) return false;
      if (
        reply.kind !== "compareLoaded" ||
        (reply.view && reply.view.kind !== "overview")
      )
        throw new Error("Unexpected comparison open response");
      if (expectedBundle && expectedBundle !== reply.bundle) {
        throw {
          kind: "comparison-bundle",
          message: { label: "requestFailed" },
          diagnostic: "These inputs do not match the saved comparison.",
        } satisfies Problem;
      }

      current.current?.close();
      current.current = worker;
      candidate.current = undefined;
      const id = restoring ?? ++nextReceipt.current;
      const snapshotInput = reply.receipts
        ? { snapshots: reply.receipts }
        : (reply.archiveInput ?? input);
      inputs.current.set(id, { input: snapshotInput, profile, revisions });
      const receipt = {
        id,
        input: "old" in snapshotInput ? undefined : snapshotInput,
        bundle: reply.bundle,
      };
      setComparison({
        worker,
        revision: ++revision.current,
        ...receipt,
        view: reply.view?.overview,
        fromArchive: reply.fromArchive,
        revisions,
        receipts: reply.receipts,
        bookmark,
      });
      performance.mark("gosanja.compare.admitted", { detail: reply.metrics });
      setChoosing(false);
      setLegacy(!reply.fromArchive && !reply.receipts);
      setReselect(undefined);
      if (
        visible &&
        restoring === undefined &&
        (reply.fromArchive || reply.receipts)
      )
        pairedHistory.write(
          bookmark ?? comparisonRoot,
          receipt,
          comparison !== undefined,
        );
      return true;
    } catch (error) {
      if (candidate.current === worker) {
        candidate.current = undefined;
        worker.close();
        setProblem(problemFrom(error, "requestFailed"));
        if (external) throw error;
      }
      return false;
    }
  }

  function cancel() {
    candidate.current?.close();
    candidate.current = undefined;
    setProgress(undefined);
    setProblem(undefined);
    if (comparison) setChoosing(false);
  }

  function restore() {
    const saved = pairedHistory.read();
    if (saved.id !== undefined && comparison?.id === saved.id) {
      setComparison({
        ...comparison,
        bookmark: saved.bookmark,
        revision: ++revision.current,
      });
      setChoosing(false);
      setLegacy(false);
      return;
    }
    const receipt =
      saved.id === undefined ? undefined : inputs.current.get(saved.id);
    if (receipt) {
      void submit(receipt.input, {
        profile: receipt.profile,
        revisions: receipt.revisions,
        bookmark: saved.bookmark,
        restoring: saved.id,
        expectedBundle: saved.bundle,
      });
    } else if (saved.input) {
      void submit(saved.input, {
        bookmark: saved.bookmark,
        expectedBundle: saved.bundle,
      });
    } else if (saved.needsInput) {
      setReselect({ bookmark: saved.bookmark, bundle: saved.bundle });
      setChoosing(true);
    }
  }

  const restoreOnMount = useEffectEvent(restore);
  useEffect(() => {
    if (new URLSearchParams(location.search).get("mode") === "compare")
      restoreOnMount();
  }, []);

  useImperativeHandle(launchRef, () => ({
    launch: (input, bookmark) => submit(input, { external: true, bookmark }),
    cancelPending: () => {
      candidate.current?.close();
      candidate.current = undefined;
    },
    restore,
  }));

  return (
    <>
      {choosing && (
        <CompareOpen
          choosePrevious={choosePrevious}
          needsInput={!!reselect}
          submit={async (input, profile, revisions) => {
            await submit(input, {
              profile,
              revisions,
              bookmark: reselect?.bookmark,
              expectedBundle: reselect?.bundle,
            });
          }}
          progress={progress}
          problem={problem}
          onCancel={cancel}
          canReturn={comparison !== undefined}
        />
      )}
      {comparison && (comparison.fromArchive || comparison.receipts) && (
        <div
          hidden={choosing || (legacy && !!comparison.view)}
          className="compare-entry-screen"
        >
          <PairedWorkspace
            key={comparison.revision}
            title={{
              old:
                comparison.view?.sides[0].project ??
                comparison.receipts?.old.label ??
                labels.oldSnapshot,
              new:
                comparison.view?.sides[1].project ??
                comparison.receipts?.new.label ??
                labels.newSnapshot,
            }}
            send={comparison.worker.compare}
            theme={theme}
            bookmark={comparison.bookmark}
            archiveVerified={comparison.fromArchive}
            onNavigation={(bookmark, push) =>
              pairedHistory.write(bookmark, comparison, push)
            }
            visible={visible && !choosing && !legacy}
            controls={controls}
            openSide={
              openSide &&
              (async (side, target, hideTests) => {
                const reply = await comparison.worker.compare({
                  kind: "compareSideInput",
                  side,
                });
                if (reply.kind === "compareSideInputResult" && reply.identity)
                  openSide(reply.input, reply.identity, target, hideTests);
              })
            }
            onOpenAnother={() => {
              setProblem(undefined);
              setChoosing(true);
            }}
            diffEvidence={
              comparison.view && (
                <button type="button" onClick={() => setLegacy(true)}>
                  {labels.evidence}
                </button>
              )
            }
          />
        </div>
      )}
      {legacy && comparison?.view && (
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
                  <button type="button" onClick={() => setLegacy(false)}>
                    {labels.paired.backToScope}
                  </button>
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
