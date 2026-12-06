import { useEffect, useState } from "react";
import { Button, Disclosure, DisclosurePanel } from "react-aria-components";
import { problemFrom, type Problem } from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import {
  directionGroups,
  leadingReferenceCommit,
  type DirectionGroup,
  type DirectionReferenceStatus,
  type Evidence,
  type ReferenceCommit,
} from "../../data/compare/commit-evidence.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import type { CompareReply } from "../../data/compare/worker.ts";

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
  const { labels, number } = useCompareText();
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
    <div className="compare-attachment">
      <label className="file-button">
        {labels.attachEvidence}
        <input
          type="file"
          aria-label={labels.attachEvidence}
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
        <Disclosure className="compare-attachment-details">
          <Button slot="trigger">
            {labels.evidence}
            {summary.coverage !== "complete" && (
              <>
                {" · "}
                {summary.history === "unsupported-interval"
                  ? labels.unsupportedHistory
                  : labels.partialHistory}
                {" · "}
                {labels.commitCount(summary.intervalCommits)}
              </>
            )}
            {summary.referenceCoverage === "truncated" && (
              <> · {labels.partialReferenceHistory}</>
            )}
            {summary.referenceCoverage === "unavailable" && (
              <> · {labels.unavailableReferenceHistory}</>
            )}
            {!!summary.omittedReferenceSites && (
              <>
                {" · "}
                <span>
                  {labels.omittedAttachmentSites} ·{" "}
                  {number.format(summary.omittedReferenceSites)}
                </span>
              </>
            )}
          </Button>
          <DisclosurePanel>
            <button
              type="button"
              disabled={pending}
              onClick={() => void update()}
            >
              {labels.detachEvidence}
            </button>
            <OutsideHistory
              key={attachmentRevision}
              send={send}
              summary={summary}
            />
          </DisclosurePanel>
        </Disclosure>
      ) : null}
      {pending && <span role="status">{labels.pending}</span>}
      {rejected && <p role="alert">{labels[rejected]}</p>}
      {problem && <ProblemNotice problem={problem} />}
    </div>
  );
}

export function EvidenceMark({
  evidence = { kind: "noRecord" },
}: {
  evidence?: Evidence;
}) {
  const { labels } = useCompareText();
  const { kind } = evidence;
  if (kind === "direction")
    return (
      <span className="compare-direction-proof">
        {directionGroups.map((group) => {
          const commits = evidence.groups[group];
          return (
            commits && (
              <DirectionMark key={group} group={group} commits={commits} />
            )
          );
        })}
        <ReferenceCoverage coverage={evidence.referenceCoverage} />
        <ReferenceStatus status={evidence.referenceStatus} />
      </span>
    );
  if (kind === "fileContext")
    return (
      <span className="compare-proof" data-kind={kind}>
        <span>
          {labels.contextCount(evidence.commitsCount, evidence.pathsCount)}
        </span>
        {evidence.partial && <span>{labels.partialHistory}</span>}
        <ReferenceCoverage coverage={evidence.referenceCoverage} />
        <ReferenceStatus status={evidence.referenceStatus} />
      </span>
    );
  const label =
    kind === "file"
      ? labels.fileEvidence
      : kind === "failed"
        ? labels.failedEvidence
        : labels[kind];
  const commit = "commits" in evidence ? evidence.commits[0] : undefined;
  return (
    <span className="compare-proof" data-kind={kind}>
      <span>{label}</span>
      {kind === "noRecord" && (
        <>
          <ReferenceCoverage coverage={evidence.referenceCoverage} />
          <ReferenceStatus status={evidence.referenceStatus} />
        </>
      )}
      {"reason" in evidence && (
        <span>{labels.evidenceReasons[evidence.reason]}</span>
      )}
      {kind === "referenceLine" && (
        <span>
          {labels.siteCount(
            evidence.commits.reduce((total, item) => total + item.sites, 0),
          )}
        </span>
      )}
      {commit && (
        <>
          <code title={commit.oid}>{commit.oid.slice(0, 7)}</code>
          <span title={commit.subject}>{commit.subject}</span>
        </>
      )}
    </span>
  );
}

function ReferenceStatus({ status }: { status?: DirectionReferenceStatus }) {
  const { labels, number } = useCompareText();
  if (!status) return;
  const entries: [string, number][] = (
    [
      [labels.ambiguousSites, status.ambiguous],
      [labels.unavailableSites, status.unavailable],
    ] satisfies [string, number][]
  ).filter(([, count]) => count > 0);
  if (status.exact)
    entries.push(
      [
        labels.unchangedSites,
        status.exact.old.unchanged + status.exact.new.unchanged,
      ],
      [
        labels.omittedSites,
        status.exact.old.omitted + status.exact.new.omitted,
      ],
    );
  if (!entries.length && !status.unrecorded) return;
  return (
    <span className="compare-reference-status">
      {entries.map(([label, count]) => (
        <span key={label}>
          {label} · {number.format(count)}
        </span>
      ))}
      {status.unrecorded > 0 && (
        <span>{labels.unrecordedSites(status.unrecorded)}</span>
      )}
    </span>
  );
}

function ReferenceCoverage({
  coverage,
}: {
  coverage?: EvidenceSummary["referenceCoverage"];
}) {
  const { labels } = useCompareText();
  if (coverage === "truncated")
    return <span>{labels.partialReferenceHistory}</span>;
  if (coverage === "unavailable")
    return <span>{labels.unavailableReferenceHistory}</span>;
}

function DirectionMark({
  group,
  commits,
}: {
  group: DirectionGroup;
  commits: readonly ReferenceCommit[];
}) {
  const { labels } = useCompareText();
  const leading = leadingReferenceCommit(commits);
  const sites = commits.reduce((total, commit) => total + commit.sites, 0);
  return (
    <span className="compare-direction-group" data-kind="referenceLine">
      <span>{labels.directionProof[group]}</span>
      <span>
        {labels.siteCount(sites)} · {labels.commitCount(commits.length)}
      </span>
      {leading && (
        <span className="compare-leading-proof">
          <code title={leading.oid}>{leading.oid.slice(0, 7)}</code>
          <span>{labels.siteCount(leading.sites)}</span>
          {commits.length > 1 && (
            <span>+{labels.commitCount(commits.length - 1)}</span>
          )}
          <span title={leading.subject}>{leading.subject}</span>
        </span>
      )}
    </span>
  );
}

export function EvidenceDetails({ evidence }: { evidence?: Evidence }) {
  const { labels, number } = useCompareText();
  if (evidence?.kind === "direction")
    return (
      <div className="compare-direction-evidence">
        {directionGroups.map((group) => {
          const commits = evidence.groups[group];
          return (
            commits && (
              <Disclosure className="compare-commit-list" key={group}>
                <Button slot="trigger">
                  <DirectionMark group={group} commits={commits} />
                </Button>
                <DisclosurePanel>
                  <ul>
                    {commits.map((commit) => (
                      <li key={commit.oid}>
                        <code title={commit.oid}>{commit.oid.slice(0, 7)}</code>{" "}
                        {commit.subject} · {labels.siteCount(commit.sites)}
                      </li>
                    ))}
                  </ul>
                </DisclosurePanel>
              </Disclosure>
            )
          );
        })}
        <ReferenceCoverage coverage={evidence.referenceCoverage} />
        <ReferenceStatus status={evidence.referenceStatus} />
      </div>
    );
  if (!evidence || !("commits" in evidence) || evidence.commits.length === 0)
    return <EvidenceMark evidence={evidence} />;
  return (
    <Disclosure className="compare-commit-list">
      <Button slot="trigger">
        <EvidenceMark evidence={evidence} />{" "}
        <span>{labels.commitCount(evidence.commits.length)}</span>
      </Button>
      <DisclosurePanel>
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
              {"sites" in commit && <> · {labels.siteCount(commit.sites)}</>}
            </li>
          ))}
        </ul>
      </DisclosurePanel>
    </Disclosure>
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
    <Disclosure
      className="compare-outside"
      onExpandedChange={(expanded) => {
        if (expanded && offset === undefined && summary.outsidePaths > 0)
          setOffset(0);
      }}
    >
      <Button slot="trigger">
        {labels.outsidePaths} · {number.format(summary.outsidePaths)}
      </Button>
      <DisclosurePanel>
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
      </DisclosurePanel>
    </Disclosure>
  );
}
