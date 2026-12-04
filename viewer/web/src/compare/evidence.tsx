import { useEffect, useState } from "preact/hooks";
import { problemFrom, type Problem } from "../input.ts";
import { ProblemNotice } from "../notice.tsx";
import type { Evidence, IntervalCommit } from "./commit-evidence.ts";
import { useCompareText } from "./messages.ts";
import type { CompareSend } from "./request.ts";
import type { CompareReply } from "./worker.ts";

export type EvidenceSummary = Extract<
  CompareReply,
  { kind: "compareEvidenceAttached" }
>["summary"];
type EvidenceCode = Extract<
  CompareReply,
  { kind: "compareEvidenceRejected" }
>["code"];

export function EvidenceAttachment({
  send,
  summary,
  onChange,
}: {
  send: CompareSend;
  summary?: EvidenceSummary;
  onChange: (summary?: EvidenceSummary) => void;
}) {
  const { labels } = useCompareText();
  const [rejected, setRejected] = useState<EvidenceCode>();
  const [problem, setProblem] = useState<Problem>();
  const [pending, setPending] = useState(false);
  const [attachmentRevision, setAttachmentRevision] = useState(0);

  async function update(file?: File) {
    setPending(true);
    setProblem(undefined);
    setRejected(undefined);
    try {
      if (file) {
        const reply = await send({ kind: "compareAttachEvidence", file });
        if (reply.kind === "compareEvidenceAttached") {
          setAttachmentRevision((prior) => prior + 1);
          onChange(reply.summary);
        }
        if (reply.kind === "compareEvidenceRejected") setRejected(reply.code);
      } else {
        await send({ kind: "compareDetachEvidence" });
        onChange();
      }
    } catch (error) {
      setProblem(problemFrom(error, "requestFailed"));
    } finally {
      setPending(false);
    }
  }

  return (
    <div class="compare-attachment">
      <label>
        {labels.attachEvidence}
        <input
          type="file"
          accept=".json,application/json"
          disabled={pending}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (file) void update(file);
          }}
        />
      </label>
      {summary ? (
        <>
          <button
            type="button"
            disabled={pending}
            onClick={() => void update()}
          >
            {labels.detachEvidence}
          </button>
          <span>
            {
              labels[
                summary.revisionSource === "input"
                  ? "inputRevision"
                  : "attachmentRevision"
              ]
            }
          </span>
          <code title={summary.revisions.old}>
            {summary.revisions.old.slice(0, 12)}
          </code>
          <span aria-hidden="true">→</span>
          <code title={summary.revisions.new}>
            {summary.revisions.new.slice(0, 12)}
          </code>
          <OutsideHistory
            key={attachmentRevision}
            send={send}
            summary={summary}
          />
          {summary.coverage !== "complete" && (
            <span>
              {summary.history === "unsupported-interval"
                ? labels.unsupportedHistory
                : labels.partialHistory}
            </span>
          )}
        </>
      ) : (
        <span>{labels.evidenceAbsent}</span>
      )}
      {rejected && <p role="alert">{labels[rejected]}</p>}
      {problem && <ProblemNotice problem={problem} />}
    </div>
  );
}

export function EvidenceMark({ evidence }: { evidence?: Evidence }) {
  const { labels } = useCompareText();
  const kind = evidence?.kind ?? "none";
  const label =
    kind === "definitionLine"
      ? labels.definitionLine
      : kind === "file"
        ? labels.fileEvidence
        : kind === "ambiguous"
          ? labels.ambiguous
          : labels.noEvidence;
  const commit =
    evidence && "commits" in evidence ? evidence.commits[0] : undefined;
  return (
    <span class="compare-proof" data-kind={kind}>
      <span>{label}</span>
      {commit && (
        <>
          <code title={commit.oid}>{commit.oid.slice(0, 7)}</code>
          <span title={commit.subject}>{commit.subject}</span>
        </>
      )}
    </span>
  );
}

export function EvidenceDetails({ evidence }: { evidence?: Evidence }) {
  const { number } = useCompareText();
  if (!evidence || !("commits" in evidence) || evidence.commits.length === 0)
    return <EvidenceMark evidence={evidence} />;
  return (
    <details class="compare-commit-list">
      <summary>
        <EvidenceMark evidence={evidence} />{" "}
        <span>{number.format(evidence.commits.length)}</span>
      </summary>
      <ul>
        {evidence.commits.map((commit) => (
          <li key={commit.oid}>
            <code title={commit.oid}>{commit.oid.slice(0, 7)}</code>{" "}
            {commit.subject}
            {"added" in commit && (
              <>
                {" "}
                <span>
                  +{number.format(commit.added)} / −
                  {number.format(commit.removed)}
                </span>
              </>
            )}
          </li>
        ))}
      </ul>
    </details>
  );
}

export function FileHistory({ items }: { items: readonly IntervalCommit[] }) {
  const { labels, number } = useCompareText();
  if (items.length === 0) return <EvidenceMark />;
  return (
    <details class="compare-commit-list">
      <summary>
        <EvidenceMark evidence={{ kind: "file", commits: items }} />{" "}
        <span>{number.format(items.length)}</span>
      </summary>
      <ul>
        {items.map((commit) => (
          <li key={commit.oid}>
            <details>
              <summary>
                <code title={commit.oid}>{commit.oid.slice(0, 7)}</code>{" "}
                {commit.subject}
              </summary>
              {commit.path_coverage !== "complete" && (
                <p>{labels.partialHistory}</p>
              )}
              <ul>
                {commit.paths.map((path) => (
                  <li key={JSON.stringify([path.old_path, path.new_path])}>
                    <code>
                      {path.old_path &&
                      path.new_path &&
                      path.old_path !== path.new_path
                        ? path.old_path + " → " + path.new_path
                        : (path.new_path ?? path.old_path)}
                    </code>
                  </li>
                ))}
              </ul>
            </details>
          </li>
        ))}
      </ul>
    </details>
  );
}

function OutsideHistory({
  send,
  summary,
}: {
  send: CompareSend;
  summary: EvidenceSummary;
}) {
  const { labels, number } = useCompareText();
  const [offset, setOffset] = useState<number>();
  const [paths, setPaths] =
    useState<Extract<CompareReply, { kind: "compareOutsideResult" }>>();
  const [problem, setProblem] = useState<Problem>();
  useEffect(() => {
    if (offset === undefined) return;
    let active = true;
    void send({ kind: "compareOutside", offset }).then(
      (reply) => {
        if (active && reply.kind === "compareOutsideResult")
          setPaths((prior) =>
            offset && prior
              ? { ...reply, paths: [...prior.paths, ...reply.paths] }
              : reply,
          );
      },
      (error: unknown) => {
        if (active) setProblem(problemFrom(error, "requestFailed"));
      },
    );
    return () => {
      active = false;
    };
  }, [offset, summary, send]);
  return (
    <details
      class="compare-outside"
      onToggle={(event) => {
        if (
          event.currentTarget.open &&
          offset === undefined &&
          summary.outsidePaths > 0
        )
          setOffset(0);
      }}
    >
      <summary>
        {labels.outsidePaths} · {number.format(summary.outsidePaths)}
      </summary>
      {problem && <ProblemNotice problem={problem} />}
      {paths && (
        <ul>
          {paths.paths.map(({ path, commits }) => (
            <li key={path}>
              <code>{path}</code> · {number.format(commits)}
            </li>
          ))}
        </ul>
      )}
      {paths?.next !== undefined && (
        <button type="button" onClick={() => setOffset(paths.next)}>
          {labels.displayMore}
        </button>
      )}
    </details>
  );
}
