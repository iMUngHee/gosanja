import init, { admission, CompareSession } from "../../bindings/gosanja_web.js";
import type {
  CompareAnchor,
  CompareLocation,
  CompareProfile,
  CompareRequest,
  CompareView,
  SourceEvidence,
  SourceRequest,
} from "../../bindings/gosanja_web.js";
import { beyondLimit, problemFrom, type Problem } from "../input.ts";
import { SourceSyntax, type Tokens } from "../source-syntax.ts";
import {
  definitionEvidence,
  EvidenceError,
  evidenceByteLimit,
  intervalFileEvidence,
  readCommitEvidence,
  unindexedHistory,
  type BundleDigests,
  type CommitEvidence,
  type Evidence,
  type IntervalCommit,
  type RevisionIds,
  type Side,
} from "./commit-evidence.ts";
import {
  readComparison,
  type ComparisonInput,
  type ComparisonProgress,
} from "./input.ts";

type SourcePath = { side: Side; path: string };
type Direction = { from: number; to: number; hideTests: boolean };
type EvidenceTarget = { side: Side; entity: string; anchors: CompareAnchor[] };
type SourceAttachment = SourcePath & {
  revision: number;
  text: string;
  evidence: SourceEvidence;
};

export type CompareCommand =
  | {
      kind: "compareOpen";
      input: ComparisonInput;
      profile?: CompareProfile;
      revisions?: RevisionIds;
    }
  | { kind: "compareQuery"; query: CompareRequest }
  | { kind: "compareAttachEvidence"; file: File }
  | { kind: "compareDetachEvidence" }
  | { kind: "compareOutside"; offset: number }
  | {
      kind: "compareEvidence";
      definitions: EvidenceTarget[];
      paths: SourcePath[];
      directions?: Direction[];
    }
  | { kind: "compareLocations"; old?: string; new?: string }
  | (SourcePath & { kind: "compareSource"; file: File; source: SourceRequest })
  | {
      kind: "compareSyntax";
      side: Side;
      revision: number;
      start: number;
      lines: number;
    }
  | { kind: "compareDetachSource"; side: Side };

type EvidenceSummary = Pick<
  CommitEvidence,
  "revisions" | "revisionSource" | "history"
> & {
  coverage: CommitEvidence["interval"]["coverage"];
  reasons: CommitEvidence["interval"]["reasons"];
  entries: [number, number];
  intervalCommits: number;
  outsidePaths: number;
};

export type CompareReply =
  | (ComparisonProgress & { kind: "compareProgress" })
  | { kind: "compareLoaded"; view: CompareView; bytes: number }
  | { kind: "compareResult"; view: CompareView }
  | { kind: "compareEvidenceAttached"; summary: EvidenceSummary }
  | { kind: "compareEvidenceDetached" }
  | {
      kind: "compareOutsideResult";
      paths: ReturnType<typeof unindexedHistory>;
      next?: number;
    }
  | { kind: "compareEvidenceRejected"; code: EvidenceError["code"] }
  | {
      kind: "compareEvidenceResult";
      definitions: Evidence[];
      files: readonly IntervalCommit[];
      directions: Evidence[];
    }
  | {
      kind: "compareLocationsResult";
      old: CompareLocation[];
      new: CompareLocation[];
    }
  | { kind: "compareSourceResult"; attachment: SourceAttachment }
  | { kind: "compareSyntaxResult"; tokens: Tokens }
  | { kind: "compareSourceDetached"; side: Side }
  | { kind: "compareError"; problem: Problem };

type ActiveComparison = {
  session: CompareSession;
  digests: BundleDigests;
  revisions?: RevisionIds;
  evidence?: CommitEvidence;
  outside?: ReturnType<typeof unindexedHistory>;
};

export class CompareWorker {
  private active?: ActiveComparison;
  private sources: Partial<
    Record<Side, { revision: number; syntax: SourceSyntax }>
  > = {};

  async dispatch(
    command: CompareCommand,
    id: number,
    send: (reply: CompareReply) => void,
  ) {
    try {
      if (command.kind === "compareOpen") {
        await init();
        const session = new CompareSession();
        try {
          const { digests, bytes } = await readComparison(
            command.input,
            admission(),
            CompareSession.diff_files(),
            (role, file, content) => session.read(role, file, content),
            (progress) => send({ kind: "compareProgress", ...progress }),
          );
          session.finish(command.profile);
          const view = session.query({
            route: { kind: "overview" },
            limit: undefined,
          });
          this.active?.session.free();
          this.detachSource("old");
          this.detachSource("new");
          this.active = { session, digests, revisions: command.revisions };
          send({ kind: "compareLoaded", view, bytes });
        } catch (error) {
          session.free();
          throw error;
        }
        return;
      }
      const active = this.active;
      if (!active)
        throw {
          kind: "comparison",
          message: { label: "snapshotRequired" },
        } satisfies Problem;
      switch (command.kind) {
        case "compareQuery":
          send({
            kind: "compareResult",
            view: active.session.query(command.query),
          });
          break;
        case "compareAttachEvidence": {
          if (command.file.size > evidenceByteLimit)
            throw new EvidenceError("attachmentTooLarge");
          const evidence = readCommitEvidence(
            new Uint8Array(await command.file.arrayBuffer()),
            active.digests,
            (side, entity, anchor) =>
              active.session.verify_evidence_anchor(
                side,
                entity,
                anchor
                  ? { ...anchor, body: anchor.body ?? undefined }
                  : undefined,
              ),
            active.revisions,
          );
          const outside = unindexedHistory(evidence, (side, path) =>
            active.session.has_file(side, path),
          );
          active.evidence = evidence;
          active.outside = outside;
          send({
            kind: "compareEvidenceAttached",
            summary: {
              revisions: evidence.revisions,
              revisionSource: evidence.revisionSource,
              history: evidence.history,
              coverage: evidence.interval.coverage,
              reasons: evidence.interval.reasons,
              entries: [evidence.entries.old.size, evidence.entries.new.size],
              intervalCommits: evidence.interval.items.length,
              outsidePaths: outside.length,
            },
          });
          break;
        }
        case "compareDetachEvidence":
          active.evidence = undefined;
          active.outside = undefined;
          send({ kind: "compareEvidenceDetached" });
          break;
        case "compareOutside": {
          const paths = active.outside ?? [];
          const end = command.offset + 64;
          send({
            kind: "compareOutsideResult",
            paths: paths.slice(command.offset, end),
            next: end < paths.length ? end : undefined,
          });
          break;
        }
        case "compareEvidence":
          send({
            kind: "compareEvidenceResult",
            definitions: command.definitions.map(({ side, entity, anchors }) =>
              definitionEvidence(
                active.evidence,
                side,
                entity,
                anchors.map((anchor) => ({
                  ...anchor,
                  body: anchor.body ?? null,
                })),
              ),
            ),
            files: intervalFileEvidence(active.evidence, command.paths),
            directions: (command.directions ?? []).map(
              ({ from, to, hideTests }) => {
                if (!active.evidence) return { kind: "none" };
                const view = active.session.query({
                  route: { kind: "directionPaths", from, to },
                  filter: { hide_tests: hideTests },
                  limit: undefined,
                });
                if (view.kind !== "directionPaths") return { kind: "none" };
                const [old, next] = view.paths;
                const commits = intervalFileEvidence(active.evidence, [
                  ...old.map((path) => ({ side: "old", path }) as const),
                  ...next.map((path) => ({ side: "new", path }) as const),
                ]);
                return commits.length
                  ? {
                      kind: "file",
                      commits: commits.map(({ oid, subject }) => ({
                        oid,
                        subject,
                      })),
                    }
                  : { kind: "none" };
              },
            ),
          });
          break;
        case "compareLocations": {
          const candidates = (side: Side) => {
            const entity = command[side];
            return entity
              ? active.session.source_candidates(side, entity).items
              : [];
          };
          send({
            kind: "compareLocationsResult",
            old: candidates("old"),
            new: candidates("new"),
          });
          break;
        }
        case "compareSource": {
          const { source, side, path, file } = command;
          const maximum = admission().source_bytes;
          if (file.size > maximum)
            throw beyondLimit(path, "sourceBytes", maximum, file.size);
          const bytes = new Uint8Array(await file.arrayBuffer());
          const evidence = active.session.verify_source(
            side,
            path,
            bytes,
            source,
          );
          const text = new TextDecoder("utf-8", {
            fatal: true,
            ignoreBOM: true,
          }).decode(bytes);
          this.detachSource(side);
          this.sources[side] = {
            revision: id,
            syntax: new SourceSyntax(path, text),
          };
          send({
            kind: "compareSourceResult",
            attachment: { side, path, revision: id, text, evidence },
          });
          break;
        }
        case "compareSyntax": {
          const source = this.sources[command.side];
          if (source?.revision !== command.revision) {
            send({ kind: "compareSyntaxResult", tokens: [] });
            break;
          }
          void source.syntax.window(command.start, command.lines).then(
            (tokens) => send({ kind: "compareSyntaxResult", tokens }),
            () => send({ kind: "compareSyntaxResult", tokens: [] }),
          );
          break;
        }
        case "compareDetachSource":
          this.detachSource(command.side);
          send({ kind: "compareSourceDetached", side: command.side });
          break;
      }
    } catch (error) {
      if (error instanceof EvidenceError)
        send({ kind: "compareEvidenceRejected", code: error.code });
      else
        send({
          kind: "compareError",
          problem: problemFrom(error, "requestFailed"),
        });
    }
  }

  private detachSource(side: Side) {
    this.sources[side]?.syntax.cancel();
    delete this.sources[side];
  }
}
