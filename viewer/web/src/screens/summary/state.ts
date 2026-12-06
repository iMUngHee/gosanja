import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type {
  PolicyState,
  SummaryReply,
} from "../../../bindings/gosanja_web.js";
import type { Send } from "../../data/browser-worker.js";
import type { Problem, SnapshotInput } from "../../data/input.js";
import { problemFrom } from "../../data/input.js";

type Previous = {
  input: SnapshotInput;
  revision: number;
  policy: PolicyState;
  identity?: string;
};
const firstPage = { offset: 0, limit: 8 };

export function useSummary(send: Send | undefined, visible: boolean) {
  const [projection, setProjection] = useState<{
    owner: Send;
    revision?: number;
    result: SummaryReply;
  }>();
  const [previous, setPrevious] = useState<Previous>();
  const [problem, setProblem] = useState<Problem>();
  const [loading, setLoading] = useState(false);
  const [rule, setRule] = useState<string>();
  const [page, setPage] = useState(firstPage);
  const owner = useRef(send);
  const intent = useRef(0);

  useLayoutEffect(() => {
    owner.current = send;
    intent.current++;
    setProjection(undefined);
    setPrevious(undefined);
    setProblem(undefined);
    setLoading(false);
    setRule(undefined);
    setPage(firstPage);
  }, [send]);

  const choosePrevious = useCallback(
    async (input: SnapshotInput) => {
      if (!send) return false;
      const choice = ++intent.current;
      setLoading(true);
      setProblem(undefined);
      try {
        const reply = await send({ kind: "summary-previous-open", input });
        if (
          owner.current !== send ||
          choice !== intent.current ||
          reply.kind !== "summary-previous-ready"
        )
          return false;
        setPrevious({
          input,
          revision: reply.revision,
          policy: reply.policy,
          identity: reply.identity,
        });
        setPage(firstPage);
        return true;
      } catch (error) {
        if (owner.current === send && choice === intent.current)
          setProblem(problemFrom(error, "snapshotFailed"));
        return false;
      } finally {
        if (owner.current === send && choice === intent.current)
          setLoading(false);
      }
    },
    [send],
  );

  const clearPrevious = useCallback(
    (cancel = false) => {
      intent.current++;
      setLoading(false);
      setProblem(undefined);
      if (cancel) {
        void send?.({ kind: "summary-previous-cancel" }).catch(() => {});
      } else {
        setPrevious(undefined);
        setPage(firstPage);
        void send?.({ kind: "summary-previous-clear" }).catch(() => {});
      }
    },
    [send],
  );

  useEffect(() => {
    if (!visible || !send) return;
    let live = true;
    void send({
      kind: "summary",
      query: { rule, offset: page.offset, limit: page.limit },
      previousRevision: previous?.revision,
    }).then(
      (reply) => {
        if (live && reply.kind === "summary")
          setProjection({
            owner: send,
            revision: previous?.revision,
            result: reply.result,
          });
      },
      (error: unknown) => {
        if (live) setProblem(problemFrom(error, "snapshotFailed"));
      },
    );
    return () => {
      live = false;
    };
  }, [send, visible, previous?.revision, rule, page]);

  return {
    current:
      projection &&
      projection.owner === send &&
      projection.revision === previous?.revision
        ? projection.result
        : undefined,
    previous,
    loading,
    problem,
    choosePrevious,
    clearPrevious,
    chooseRule: (rule: string) => {
      setRule(rule);
      setPage(firstPage);
    },
    showMore: (displayed: number) => {
      setPage((before) =>
        before.limit < 60
          ? { ...before, limit: Math.min(60, before.limit + 12) }
          : { offset: before.offset + displayed, limit: before.limit },
      );
    },
    previousPage: () =>
      setPage((before) => ({
        ...before,
        offset: Math.max(0, before.offset - before.limit),
      })),
    pageOffset: page.offset,
  };
}
