import type {
  CompareAddress,
  PairedBookmark,
  PairedHistoryAccess,
  PairedHistoryReceipt,
} from "../../data/compare/navigation.ts";
import type { Ref } from "react";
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
import type { EvidenceSummary } from "./evidence.tsx";
import { CompareOpen } from "./open.tsx";
import { PairedWorkspace, type PairedStatus } from "./paired-workspace.tsx";
import type { SourceTarget } from "./paired-source.tsx";
import { createCompareWorker } from "../../data/compare/request.ts";
import type {
  SnapshotPair,
  SnapshotReceipt,
} from "../../data/compare/snapshot-pair.ts";
import type { Side } from "../../data/compare/commit-evidence.ts";
import type { RevisionIds } from "../../data/compare/commit-evidence.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import "./style.css";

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
  earlierAddress,
  pairedHistory,
  launchRef,
  choosePrevious,
  currentSnapshotName,
  openSide,
  onStatus,
}: {
  theme: string;
  visible: boolean;
  earlierAddress: () => CompareAddress;
  pairedHistory: PairedHistoryAccess;
  launchRef?: Ref<CompareEntryHandle>;
  onStatus: (status?: PairedStatus) => void;
  choosePrevious?: () => void;
  currentSnapshotName?: string;
  openSide?: (
    input: SnapshotInput,
    identity: string,
    target: SourceTarget | undefined,
    hideTests: boolean,
    definition?: string,
  ) => Promise<void>;
}) {
  const { labels } = useCompareText();
  const current = useRef<BrowserWorker>(undefined);
  const revision = useRef(0);
  const nextReceipt = useRef(0);
  const inputs = useRef(new Map<number, ComparisonReceipt>());
  const candidate = useRef<BrowserWorker>(undefined);
  const sideRequest = useRef(0);
  const [comparison, setComparison] = useState<
    PairedHistoryReceipt & {
      worker: BrowserWorker;
      revision: number;
      bookmarkRevision?: number;
      view?: CompareOverview;
      fromArchive: boolean;
      hasOriginals: Record<Side, boolean>;
      receipts?: Record<Side, SnapshotReceipt>;
      sideIdentity: Partial<Record<Side, string>>;
      bookmark?: PairedBookmark;
      evidence?: EvidenceSummary;
    }
  >();
  const [choosing, setChoosing] = useState(true);
  const [problem, setProblem] = useState<Problem>();
  const [progress, setProgress] = useState<ComparisonProgress>();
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

  useEffect(() => {
    if (!visible) sideRequest.current++;
  }, [visible]);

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
    sideRequest.current++;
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
        hasOriginals: reply.hasOriginals,
        receipts: reply.receipts,
        sideIdentity: reply.sideIdentity,
        bookmark,
      });
      performance.mark("gosanja.compare.admitted", { detail: reply.metrics });
      setChoosing(false);
      setReselect(undefined);
      if (visible && restoring === undefined)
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
      cancel();
      sideRequest.current++;
      setComparison({
        ...comparison,
        bookmark: saved.bookmark,
        bookmarkRevision: (comparison.bookmarkRevision ?? 0) + 1,
      });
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

  const oldTitle =
    comparison?.receipts?.old.label ?? comparison?.view?.sides[0].project;
  const newTitle =
    comparison?.receipts?.new.label ?? comparison?.view?.sides[1].project;
  const names = {
    old: oldTitle ?? labels.oldSnapshot,
    new: newTitle ?? labels.newSnapshot,
  };
  if (oldTitle && oldTitle === newTitle) {
    for (const side of ["old", "new"] as const) {
      const identity = comparison?.sideIdentity[side];
      const shortId = identity?.replace(/^sha256:/, "").slice(0, 8);
      names[side] =
        shortId && comparison?.sideIdentity.old !== comparison?.sideIdentity.new
          ? `${oldTitle} · ${shortId}`
          : `${oldTitle} · ${labels[side]}`;
    }
  }

  return (
    <>
      {choosing && (
        <CompareOpen
          choosePrevious={choosePrevious}
          currentSnapshotName={currentSnapshotName}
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
      {comparison && (
        <div hidden={choosing} className="compare-entry-screen">
          <PairedWorkspace
            key={comparison.revision}
            title={names}
            send={comparison.worker.compare}
            theme={theme}
            bookmark={comparison.bookmark}
            bookmarkRevision={comparison.bookmarkRevision}
            archiveVerified={comparison.fromArchive}
            hasOriginals={comparison.hasOriginals}
            onStatus={onStatus}
            evidence={comparison.evidence}
            onEvidence={(evidence) =>
              setComparison((active) =>
                active?.worker === comparison.worker
                  ? { ...active, evidence }
                  : active,
              )
            }
            onNavigation={(bookmark, push) =>
              pairedHistory.write(bookmark, comparison, push)
            }
            visible={visible && !choosing}
            openSide={
              openSide &&
              (async (side, target, hideTests) => {
                const { worker } = comparison;
                const request = ++sideRequest.current;
                const isCurrent = () =>
                  request === sideRequest.current && current.current === worker;
                const receipt = await worker.compare({
                  kind: "compareSideInput",
                  side,
                });
                if (!isCurrent()) return;
                if (
                  receipt.kind !== "compareSideInputResult" ||
                  !receipt.identity
                ) {
                  setChoosing(true);
                  return;
                }
                let definition: string | undefined;
                if (target?.definitionKey) {
                  try {
                    const reply = await worker.compare({
                      kind: "compareSnapshot",
                      side,
                      request: {
                        kind: "map",
                        query: {
                          scope: { kind: "snapshot" },
                          action: {
                            kind: "definition-identity",
                            path: target.path,
                            key: target.definitionKey,
                          },
                        },
                      },
                    });
                    if (
                      reply.kind === "compareSnapshotResult" &&
                      reply.reply.kind === "map" &&
                      reply.reply.result.kind === "definition-identity"
                    ) {
                      const recorded = reply.reply.result.definition;
                      target = {
                        path: recorded.location.file,
                        focus: recorded.location,
                      };
                      definition = recorded.token;
                    }
                  } catch (error) {
                    if (problemFrom(error, "requestFailed").kind !== "request")
                      throw error;
                  }
                }
                if (isCurrent())
                  await openSide(
                    receipt.input,
                    receipt.identity,
                    target,
                    hideTests,
                    definition,
                  );
              })
            }
            onOpenAnother={() => {
              setProblem(undefined);
              setChoosing(true);
            }}
            hasDiff={!!comparison.view}
            earlierAddress={earlierAddress()}
            bundle={comparison.bundle}
          />
        </div>
      )}
    </>
  );
}
