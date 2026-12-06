import init, {
  admission,
  BundleDirectory,
  CompareSession,
} from "../../../bindings/gosanja_web.js";
import type {
  CompareAnchor,
  CompareLocation,
  CompareProfile,
  CompareReference,
  CompareRequest,
  CompareView,
  PairedDirectionEvidence,
  PairedDirectionEvidenceRequest,
  PairedMapReply,
  PairedMapRequest,
  SourceEvidence,
  SourceRequest,
} from "../../../bindings/gosanja_web.js";
import { beyondLimit, problemFrom, type Problem } from "../input.ts";
import { SourceSyntax, type Tokens } from "../source-syntax.ts";
import type { BundleFile, OriginalReader } from "../source-input.ts";
import { readComparisonArchive } from "./archive.ts";
import {
  definitionEvidence,
  EvidenceError,
  evidenceByteLimit,
  intervalFileEvidence,
  readCommitEvidence,
  referenceEvidence,
  summarizeDirectionReferences,
  unindexedHistory,
  type BundleDigests,
  type CommitEvidence,
  type Evidence,
  type RevisionIds,
  type Side,
} from "./commit-evidence.ts";
import {
  comparisonHash,
  readComparison,
  type ComparisonFile,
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
      input: ComparisonInput | ComparisonFile;
      profile?: CompareProfile;
      revisions?: RevisionIds;
    }
  | { kind: "comparePairedMap"; request: PairedMapRequest }
  | { kind: "comparePairedDirection"; request: PairedDirectionEvidenceRequest }
  | { kind: "compareQuery"; query: CompareRequest }
  | { kind: "compareAttachEvidence"; file: File }
  | { kind: "compareDetachEvidence" }
  | { kind: "compareOutside"; offset: number }
  | {
      kind: "compareEvidence";
      definitions: EvidenceTarget[];
      directions?: Direction[];
      sites?: CompareReference[];
    }
  | (SourcePath & { kind: "compareHasFile" })
  | { kind: "compareLocations"; old?: string; new?: string }
  | (SourcePath & { kind: "compareSource"; file?: File; source: SourceRequest })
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
  referenceCoverage?: NonNullable<CommitEvidence["referenceSites"]>["coverage"];
  omittedReferenceSites?: number;
  reasons: CommitEvidence["interval"]["reasons"];
  entries: [number, number];
  intervalCommits: number;
  outsidePaths: number;
  outsideLanguages: string[];
};

export type CompareOpenMetrics = {
  elapsedMs: number;
  peakWasmBytes: number;
  milestones: Record<string, number>;
};

export type CompareReply =
  | (ComparisonProgress & { kind: "compareProgress" })
  | {
      kind: "compareLoaded";
      view: CompareView;
      bytes: number;
      bundle: string;
      fromArchive: boolean;
      metrics: CompareOpenMetrics;
    }
  | { kind: "comparePairedMapResult"; map: PairedMapReply }
  | { kind: "comparePairedDirectionResult"; direction: PairedDirectionEvidence }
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
      directions: Evidence[];
      sites: Evidence[];
    }
  | {
      kind: "compareLocationsResult";
      old: CompareLocation[];
      new: CompareLocation[];
    }
  | { kind: "compareHasFileResult"; recorded: boolean }
  | { kind: "compareSourceResult"; attachment: SourceAttachment }
  | { kind: "compareSourceUnavailable" }
  | { kind: "compareSyntaxResult"; tokens: Tokens }
  | { kind: "compareSourceDetached"; side: Side }
  | { kind: "compareError"; problem: Problem };

type ActiveComparison = {
  session: CompareSession;
  digests: BundleDigests;
  archive?: BundleFile;
  originals?: Partial<Record<Side, OriginalReader>>;
  revisions?: RevisionIds;
  evidence?: CommitEvidence;
  outside?: ReturnType<typeof unindexedHistory>;
  directions: Map<string, Evidence>;
};

function directionEvidence(
  { evidence, session, directions }: ActiveComparison,
  { from, to, hideTests }: Direction,
): Evidence {
  if (!evidence) return { kind: "noAttachment" };
  const key = JSON.stringify([from, to, hideTests]);
  const cached = directions.get(key);
  if (cached) return cached;
  const filter = { hide_tests: hideTests };
  let result: Evidence;
  const referenceCoverage = evidence.referenceSites?.coverage;
  const reference = referenceCoverage
    ? summarizeDirectionReferences(evidence, (side, offset) => {
        const view = session.query({
          route: { kind: "sites", side, from, to },
          filter,
          offset,
          limit: 200,
        });
        if (view.kind !== "sites") throw new Error("Unexpected reference page");
        return {
          items: view.page.items,
          matching: view.page.visibility.matching,
          next: view.page.next_offset,
        };
      })
    : undefined;
  const referenceStatus = reference?.status;
  if (reference && referenceCoverage && Object.keys(reference.groups).length) {
    result = {
      kind: "direction",
      groups: reference.groups,
      referenceCoverage,
      referenceStatus: reference.status,
    };
  } else {
    const view = session.query({
      route: { kind: "directionPaths", from, to },
      filter,
      limit: undefined,
    });
    if (view.kind !== "directionPaths")
      throw new Error("Unexpected direction paths");
    const [old, next] = view.paths;
    const touched = intervalFileEvidence(evidence, [
      ...old.map((path) => ({ side: "old", path }) as const),
      ...next.map((path) => ({ side: "new", path }) as const),
    ]);
    const partial =
      evidence.interval.coverage !== "complete" ||
      touched.some((commit) => commit.path_coverage !== "complete");
    result = touched.length
      ? {
          kind: "fileContext",
          commitsCount: touched.length,
          pathsCount: new Set([...old, ...next]).size,
          partial,
          referenceCoverage,
          referenceStatus,
        }
      : {
          kind: "noRecord",
          referenceCoverage,
          referenceStatus,
        };
  }
  // Limit cached directions for comparisons with many modules.
  if (directions.size >= 512) directions.clear();
  directions.set(key, result);
  return result;
}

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
        const start = performance.now();
        const instance = await init();
        const session = new CompareSession();
        let archive: BundleFile | undefined;
        const milestones: Record<string, number> = {};
        let peakWasmBytes = instance.memory.buffer.byteLength;
        const measure = (phase: string) => {
          milestones[phase] = performance.now() - start;
          peakWasmBytes = Math.max(
            peakWasmBytes,
            instance.memory.buffer.byteLength,
          );
        };
        const progress = (state: ComparisonProgress) =>
          send({ kind: "compareProgress", ...state });
        try {
          const diffFiles = CompareSession.diff_files();
          const limits = admission();
          let parsed: { digests: BundleDigests; bytes: number };
          let originals: Partial<Record<Side, OriginalReader>> | undefined;
          if ("old" in command.input) {
            parsed = await readComparison(
              command.input,
              limits,
              diffFiles,
              (role, file, content) => session.read(role, file, content),
              progress,
            );
            session.finish(command.profile);
            measure("diff ready");
          } else {
            const opened = await readComparisonArchive(
              command.input,
              limits,
              BundleDirectory,
              session,
              diffFiles,
              command.profile,
              progress,
              measure,
            );
            archive = opened.archive;
            originals = opened.originals;
            parsed = opened;
          }
          const { digests, bytes } = parsed;
          const view = session.query({
            route: { kind: "overview" },
            limit: undefined,
          });
          const bundle = await comparisonHash(
            new TextEncoder().encode(
              JSON.stringify([digests, command.profile]),
            ),
          );
          this.active?.session.free();
          this.active?.archive?.close();
          this.detachSource("old");
          this.detachSource("new");
          this.active = {
            session,
            digests,
            archive,
            originals,
            revisions: command.revisions,
            directions: new Map(),
          };
          measure("overview");
          send({
            kind: "compareLoaded",
            view,
            bytes,
            bundle,
            fromArchive: archive !== undefined,
            metrics: {
              elapsedMs: performance.now() - start,
              peakWasmBytes,
              milestones,
            },
          });
        } catch (error) {
          archive?.close();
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
        case "comparePairedMap":
          send({
            kind: "comparePairedMapResult",
            map: active.session.paired_map(command.request),
          });
          break;
        case "comparePairedDirection":
          send({
            kind: "comparePairedDirectionResult",
            direction: active.session.paired_direction_evidence(
              command.request,
            ),
          });
          break;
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
                anchor?.anchor_scope ?? undefined,
              ),
            active.revisions,
            {
              count: (side) => active.session.reference_site_count(side),
              find: (site) =>
                active.session.reference_site_ordinal({
                  ...site,
                  roles: [...site.roles],
                }),
            },
          );
          const outside = unindexedHistory(evidence, (side, path) =>
            active.session.has_file(side, path),
          );
          active.evidence = evidence;
          active.outside = outside;
          active.directions.clear();
          const outsideLanguages = new Set<string>();
          for (const { path } of outside) {
            const extension = path.split(".").at(-1);
            if (extension === "go") outsideLanguages.add("go");
            if (extension && ["ts", "tsx", "mts", "cts"].includes(extension))
              outsideLanguages.add("typescript");
          }
          send({
            kind: "compareEvidenceAttached",
            summary: {
              revisions: evidence.revisions,
              revisionSource: evidence.revisionSource,
              history: evidence.history,
              coverage: evidence.interval.coverage,
              referenceCoverage: evidence.referenceSites?.coverage,
              omittedReferenceSites: evidence.referenceSites?.omitted,
              reasons: evidence.interval.reasons,
              entries: [evidence.entries.old.size, evidence.entries.new.size],
              intervalCommits: evidence.interval.items.length,
              outsidePaths: outside.length,
              outsideLanguages: [...outsideLanguages].sort(),
            },
          });
          break;
        }
        case "compareDetachEvidence":
          active.evidence = undefined;
          active.outside = undefined;
          active.directions.clear();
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
            directions: (command.directions ?? []).map((direction) =>
              directionEvidence(active, direction),
            ),
            sites: (command.sites ?? []).map((site) =>
              referenceEvidence(active.evidence, site),
            ),
          });
          break;
        case "compareHasFile":
          send({
            kind: "compareHasFileResult",
            recorded: active.session.has_file(command.side, command.path),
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
          if (file && file.size > maximum)
            throw beyondLimit(path, "sourceBytes", maximum, file.size);
          const bytes = file
            ? new Uint8Array(await file.arrayBuffer())
            : await active.originals?.[side]?.(path);
          if (!bytes) {
            send({ kind: "compareSourceUnavailable" });
            break;
          }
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
            (error: unknown) =>
              send({
                kind: "compareError",
                problem: problemFrom(error, "requestFailed"),
              }),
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
