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
import {
  beyondLimit,
  problemFrom,
  type Problem,
  type SnapshotInput,
} from "../input.ts";
import {
  readSnapshotPair,
  type SnapshotPair,
  type SnapshotReceipt,
} from "./snapshot-pair.ts";
import { SourceSyntax, type Tokens } from "../source-syntax.ts";
import { snapshotIdentity } from "../snapshot-identity.ts";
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

import type { Send } from "../browser-worker.ts";
import type { Payload } from "../worker.ts";

type SideRequest = Extract<
  Parameters<Send>[0],
  {
    kind:
      | "query"
      | "map"
      | "attach"
      | "open-source"
      | "source"
      | "markers"
      | "source-lines"
      | "syntax"
      | "detach";
  }
>;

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
      input: ComparisonInput | ComparisonFile | SnapshotPair;
      profile?: CompareProfile;
      revisions?: RevisionIds;
    }
  | { kind: "compareSnapshot"; side: Side; request: SideRequest }
  | {
      kind: "compareTree";
      request: Extract<SideRequest, { kind: "query" }>["query"];
    }
  | { kind: "compareSideInput"; side: Side }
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
      view?: CompareView;
      receipts?: Record<Side, SnapshotReceipt>;
      archiveInput?: ComparisonFile;
      bytes: number;
      bundle: string;
      fromArchive: boolean;
      metrics: CompareOpenMetrics;
    }
  | { kind: "compareSnapshotResult"; reply: Awaited<ReturnType<Send>> }
  | { kind: "compareSideInputResult"; input: SnapshotInput; identity?: string }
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
  archives: BundleFile[];
  sideInput: (side: Side) => SnapshotInput;
  sideIdentity: Partial<Record<Side, string>>;
  carriesDiff: boolean;
  originals?: Partial<Record<Side, OriginalReader>>;
  revisions?: RevisionIds;
  evidence?: CommitEvidence;
  outside?: ReturnType<typeof unindexedHistory>;
  directions: Map<string, Evidence>;
};

function identityFromDigests(digests: BundleDigests[Side]) {
  return snapshotIdentity(
    digests.map(([name, digest]) => {
      const bytes = [];
      for (let i = 0; i < digest.length; i += 2)
        bytes.push(Number.parseInt(digest.slice(i, i + 2), 16));
      return [name, bytes];
    }),
  );
}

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
        const archives: BundleFile[] = [];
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
          let receipts: Record<Side, SnapshotReceipt> | undefined;
          let archiveInput: ComparisonFile | undefined;
          let sideInput: (side: Side) => SnapshotInput;
          let fromArchive = false;
          if ("snapshots" in command.input) {
            const result = await readSnapshotPair(
              command.input,
              limits,
              BundleDirectory,
              session,
              progress,
            );
            archives.push(...result.bundles);
            originals = result.originals;
            receipts = result.receipts;
            parsed = {
              bytes: result.bytes,
              digests: { old: [], new: [], diff: [] },
            };
            sideInput = (side) => result.receipts[side].input;
            measure("pair ready");
          } else if ("old" in command.input) {
            const inputs = command.input;
            sideInput = (side) => inputs[side];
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
            archives.push(opened.archive);
            sideInput = opened.snapshot;
            archiveInput = opened.input;
            fromArchive = true;
            originals = opened.originals;
            parsed = opened;
          }
          const { digests, bytes } = parsed;
          const view = receipts
            ? undefined
            : session.query({
                route: { kind: "overview" },
                limit: undefined,
              });
          const bundle = await comparisonHash(
            new TextEncoder().encode(
              JSON.stringify([
                receipts
                  ? [receipts.old.identity, receipts.new.identity]
                  : digests,
                command.profile,
              ]),
            ),
          );
          const sideIdentity = receipts
            ? { old: receipts.old.identity, new: receipts.new.identity }
            : {
                old: await identityFromDigests(digests.old),
                new: await identityFromDigests(digests.new),
              };
          this.active?.session.free();
          for (const file of this.active?.archives ?? []) file.close();
          this.detachSource("old");
          this.detachSource("new");
          this.active = {
            session,
            digests,
            archives,
            sideInput,
            sideIdentity,
            carriesDiff: !receipts,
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
            fromArchive,
            receipts,
            archiveInput,
            metrics: {
              elapsedMs: performance.now() - start,
              peakWasmBytes,
              milestones,
            },
          });
        } catch (error) {
          for (const file of archives) file.close();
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
        case "compareTree":
          send({
            kind: "compareSnapshotResult",
            reply: {
              id,
              kind: "result",
              view: active.session.snapshot_tree(command.request),
            },
          });
          break;
        case "compareSnapshot":
          send({
            kind: "compareSnapshotResult",
            reply: {
              id,
              ...(await this.snapshot(
                active,
                command.side,
                command.request,
                id,
              )),
            },
          });
          break;
        case "compareSideInput":
          send({
            kind: "compareSideInputResult",
            input: active.sideInput(command.side),
            identity: active.sideIdentity[command.side],
          });
          break;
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
          if (!active.carriesDiff) {
            throw {
              kind: "comparison",
              message: { label: "requestFailed" },
              diagnostic: "Commit evidence needs the included diff.",
            } satisfies Problem;
          }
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
          const { side, path, file, source } = command;
          const attachment = await this.attach(
            active,
            { side, path, file, source },
            id,
          );
          send(
            attachment
              ? { kind: "compareSourceResult", attachment }
              : { kind: "compareSourceUnavailable" },
          );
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

  private async bytes(
    active: ActiveComparison,
    { side, path, file }: SourcePath & { file?: File },
  ) {
    const maximum = admission().source_bytes;
    if (file && file.size > maximum)
      throw beyondLimit(path, "sourceBytes", maximum, file.size);
    return file
      ? new Uint8Array(await file.arrayBuffer())
      : active.originals?.[side]?.(path);
  }

  private async attach(
    active: ActiveComparison,
    {
      side,
      path,
      file,
      source,
    }: SourcePath & { file?: File; source: SourceRequest },
    revision: number,
  ): Promise<SourceAttachment | undefined> {
    this.detachSource(side);
    active.session.detach_side_source(side);
    const bytes = await this.bytes(active, { side, path, file });
    if (!bytes) return undefined;
    const evidence = active.session.attach_side_source(
      side,
      path,
      bytes,
      source,
    );
    const text = new TextDecoder("utf-8", {
      fatal: true,
      ignoreBOM: true,
    }).decode(bytes);
    this.sources[side] = { revision, syntax: new SourceSyntax(path, text) };
    return { side, path, revision, text, evidence };
  }

  private async snapshot(
    active: ActiveComparison,
    side: Side,
    request: SideRequest,
    revision: number,
  ): Promise<Payload<Awaited<ReturnType<Send>>>> {
    const { session } = active;
    switch (request.kind) {
      case "query":
        return {
          kind: "result",
          view: session.snapshot_query(side, request.query),
        };
      case "map":
        return {
          kind: "map",
          result: session.snapshot_map(side, request.query),
        };
      case "attach":
      case "open-source": {
        const attached = await this.attach(
          active,
          {
            side,
            path: request.path,
            source: request.source,
            file: request.kind === "attach" ? request.file : undefined,
          },
          revision,
        );
        if (!attached) return { kind: "source-unavailable" };
        const { evidence, text } = attached;
        return { kind: "source", evidence, attachment: { revision, text } };
      }
      case "source":
        return {
          kind: "source",
          evidence: session.side_source(side, request.source),
        };
      case "markers":
        return {
          kind: "markers",
          rows: session.side_source_markers(side, request.hideTests).rows,
        };
      case "source-lines": {
        const bytes = await this.bytes(active, { ...request, side });
        return bytes
          ? {
              kind: "source-lines",
              snippets: session.side_source_lines(
                side,
                request.path,
                bytes,
                Uint32Array.from(request.lines),
              ),
            }
          : { kind: "source-unavailable" };
      }
      case "syntax": {
        const attached = this.sources[side];
        const tokens =
          attached?.revision === request.revision
            ? await attached.syntax.window(request.start, request.lines)
            : [];
        return { kind: "syntax", tokens };
      }
      case "detach":
        this.detachSource(side);
        session.detach_side_source(side);
        return { kind: "detached" };
    }
  }

  private detachSource(side: Side) {
    this.sources[side]?.syntax.cancel();
    delete this.sources[side];
  }
}
