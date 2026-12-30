import init, {
  admission,
  BundleDirectory,
  Session,
} from "../../bindings/gosanja_web.js";
import type {
  Row,
  PolicyState,
  MapReply,
  MapRequest,
  Request,
  SourceRequest,
  SourceLinePreviews,
  SourceEvidence,
  StructureReply,
  StructureRequest,
  SummaryReply,
  SummaryRequest,
  View,
} from "../../bindings/gosanja_web.js";
import {
  beyondLimit,
  downloadBundle,
  problemFrom,
  readSnapshot,
} from "./input.js";
import type { Problem, SnapshotInput } from "./input.js";
import { SourceSyntax } from "./source-syntax.js";
import {
  snapshotIdentity,
  snapshotMemberDigest,
  type MemberDigest,
} from "./snapshot-identity.ts";
import type { Tokens } from "./source-syntax.js";
import {
  comparisonFile,
  openBundle,
  originalReader,
  policyAttachment,
} from "./source-input.ts";
import type { BundleFile, OriginalReader } from "./source-input.ts";

import {
  CompareWorker,
  type CompareCommand,
  type CompareReply,
} from "./compare/worker.ts";

let initializing: ReturnType<typeof init> | undefined;
function initialize() {
  initializing ??= init().catch((error: unknown) => {
    initializing = undefined;
    throw error;
  });
  return initializing;
}

void initialize().catch(() => {});

export type Payload<T> = T extends { id: number } ? Omit<T, "id"> : never;

export type SnapshotCommand = { id: number } & (
  | { kind: "open"; input: SnapshotInput; inspectComparison?: boolean }
  | { kind: "query"; query: Request }
  | { kind: "structure"; query: StructureRequest }
  | { kind: "map"; query: MapRequest }
  | { kind: "summary"; query: SummaryRequest; previousRevision?: number }
  | { kind: "summary-previous-open"; input: SnapshotInput }
  | { kind: "summary-previous-cancel" }
  | { kind: "summary-previous-clear" }
  | { kind: "attach"; path: string; file: File; source: SourceRequest }
  | { kind: "source"; source: SourceRequest }
  | { kind: "open-source"; path: string; source: SourceRequest }
  | { kind: "markers"; hideTests: boolean }
  | { kind: "source-lines"; path: string; file?: File; lines: number[] }
  | { kind: "syntax"; revision: number; start: number; lines: number }
  | { kind: "detach" }
);

export type SnapshotPolicy = PolicyState & { attachmentFile?: string };

export type SnapshotReply = { id: number } & (
  | { kind: "comparison-file"; file: File }
  | {
      kind: "progress";
      slot?: "previous";
      file: string;
      index: number;
      count: number;
      bytes: number;
    }
  | {
      kind: "progress";
      slot?: "previous";
      file: string;
      bytes: number;
      download: true;
      total?: number;
    }
  | {
      kind: "loaded";
      view: View;
      bytes: number;
      linear_bytes: number;
      hasOriginals: boolean;
      identity?: string;
      policy: SnapshotPolicy;
    }
  | { kind: "result"; view: View }
  | { kind: "structure"; result: StructureReply }
  | { kind: "map"; result: MapReply }
  | { kind: "summary"; result: SummaryReply }
  | {
      kind: "summary-previous-ready";
      revision: number;
      policy: SnapshotPolicy;
      identity?: string;
    }
  | { kind: "summary-previous-cleared" }
  | {
      kind: "source";
      evidence: SourceEvidence;
      attachment?: { revision: number; text: string };
    }
  | { kind: "source-unavailable" }
  | { kind: "syntax"; tokens: Tokens }
  | { kind: "markers"; rows: Row[] }
  | { kind: "source-lines"; snippets: SourceLinePreviews["snippets"] }
  | { kind: "detached" }
  | { kind: "error"; problem: Problem }
);

export type Command = SnapshotCommand | (CompareCommand & { id: number });
export type Reply = SnapshotReply | (CompareReply & { id: number });
const comparison = new CompareWorker();

function comparisonCommand(
  command: Command,
): command is CompareCommand & { id: number } {
  return command.kind.startsWith("compare");
}

type SnapshotHandle = {
  session: Session;
  bundle?: BundleFile;
  originals?: OriginalReader;
};
type Progress = Payload<Extract<SnapshotReply, { kind: "progress" }>>;
type PreviousOpen = Extract<SnapshotCommand, { kind: "summary-previous-open" }>;

let active: SnapshotHandle | undefined;
let previous: { session: Session; revision: number } | undefined;
let previousQueued: PreviousOpen | undefined;
let previousAbort: AbortController | undefined;
let previousWork: Promise<void> | undefined;
let openingCurrent = false;
let syntax: { revision: number; source: SourceSyntax } | undefined;
let queue = Promise.resolve();

const post = (id: number, message: Payload<Reply>) =>
  self.postMessage({ ...message, id });

const cancelled = {
  kind: "worker",
  message: { label: "requestCancelled" },
} satisfies Problem;

function stopPreviousCandidate() {
  previousAbort?.abort();
  if (previousQueued)
    post(previousQueued.id, { kind: "error", problem: cancelled });
  previousQueued = undefined;
}

function clearPrevious() {
  stopPreviousCandidate();
  previous?.session.free();
  previous = undefined;
}

async function drainPrevious() {
  while (previousQueued) {
    const request = previousQueued;
    previousQueued = undefined;
    const abort = new AbortController();
    previousAbort = abort;
    try {
      const loaded = await loadSnapshot(
        request.input,
        (progress) => post(request.id, { ...progress, slot: "previous" }),
        abort.signal,
      );
      loaded.bundle?.close();
      if (abort.signal.aborted) {
        loaded.session.free();
        post(request.id, { kind: "error", problem: cancelled });
        continue;
      }
      previous?.session.free();
      previous = { session: loaded.session, revision: request.id };
      post(request.id, {
        kind: "summary-previous-ready",
        revision: request.id,
        policy: loaded.policy,
        identity: loaded.identity,
      });
    } catch (error) {
      post(request.id, {
        kind: "error",
        problem: abort.signal.aborted
          ? cancelled
          : problemFrom(error, "snapshotFailed"),
      });
    } finally {
      previousAbort = undefined;
    }
  }
}

self.addEventListener("message", ({ data }: MessageEvent<Command>) => {
  if (data.kind === "summary-previous-open") {
    if (openingCurrent) {
      post(data.id, { kind: "error", problem: cancelled });
      return;
    }
    if (!active) {
      post(data.id, {
        kind: "error",
        problem: { kind: "snapshot", message: { label: "snapshotRequired" } },
      });
      return;
    }
    stopPreviousCandidate();
    previousQueued = data;
    previousWork ??= drainPrevious().finally(() => {
      previousWork = undefined;
    });
    return;
  }
  if (data.kind === "summary-previous-clear") {
    clearPrevious();
    post(data.id, { kind: "summary-previous-cleared" });
    return;
  }
  if (data.kind === "summary-previous-cancel") {
    stopPreviousCandidate();
    post(data.id, { kind: "summary-previous-cleared" });
    return;
  }
  queue = queue.then(() => dispatch(data));
});

function cancelSyntax() {
  syntax?.source.cancel();
  syntax = undefined;
}

function attach(
  session: Session,
  path: string,
  bytes: Uint8Array,
  source: SourceRequest,
  revision: number,
): Payload<SnapshotReply> {
  session.attach_source(path, bytes);
  const evidence = session.source_evidence(source);
  const text = new TextDecoder("utf-8", {
    fatal: true,
    ignoreBOM: true,
  }).decode(bytes);
  syntax = { revision, source: new SourceSyntax(path, text) };
  return { kind: "source", evidence, attachment: { revision, text } };
}

async function loadSnapshot(
  source: SnapshotInput,
  progress: (reply: Progress) => void,
  signal?: AbortSignal,
) {
  const instance = await initialize();
  signal?.throwIfAborted();
  const session = new Session();
  let bundle: BundleFile | undefined;
  try {
    const limits = admission();
    const input = await localSnapshotInput(source, progress, signal);
    bundle = await openBundle(input, limits, BundleDirectory, signal);
    let policyProblem: SnapshotPolicy | undefined;
    const report = await policyAttachment(input, bundle, limits, signal).catch(
      (error: unknown) => {
        signal?.throwIfAborted();
        const problem = problemFrom(error, "sourceOpenFailed");
        policyProblem = {
          kind: "unavailable",
          reason: "AttachmentRead",
          attachmentFile:
            problem.file && limits.structure_files.includes(problem.file)
              ? problem.file
              : undefined,
        };
        return undefined;
      },
    );
    const memberDigests: MemberDigest[] = [];
    const bytes = await readSnapshot(
      input,
      report ? { ...limits, files: limits.report_graph_files } : limits,
      async (name, content) => {
        if (name !== "manifest.json") session.read_table(name, content);
        else if (report) session.begin_reported(content);
        else session.begin(content);
        if (globalThis.crypto?.subtle) {
          memberDigests.push(await snapshotMemberDigest(name, content));
        }
      },
      (file, index, count, loaded) =>
        progress({ kind: "progress", file, index, count, bytes: loaded }),
      bundle?.member,
      signal,
    );
    if (report) {
      session.finish_reported(report.descriptor, report.report, report.policy);
      const members = [report.descriptor, report.report, report.policy];
      const missing = limits.structure_files.filter(
        (_, index) => !members[index],
      );
      if (missing.length) {
        policyProblem = {
          kind: "unavailable",
          reason: "PartialAttachment",
          attachmentFile: missing.join(", "),
        };
      }
    } else {
      session.finish();
    }
    signal?.throwIfAborted();
    const view = session.query({
      route: { kind: "overview" },
      offset: 0,
      target: undefined,
      hide_tests: false,
    });
    const identity = await snapshotIdentity(memberDigests);
    let originals: OriginalReader | undefined;
    // The previous slot answers model queries. A link that opens that input
    // as the active snapshot obtains its source reader through the same loader.
    if (!signal) {
      try {
        originals = await originalReader(input, bundle, session, limits);
      } catch (error) {
        originals = async () => {
          throw error;
        };
      }
    }
    return {
      session,
      bundle,
      originals,
      view,
      bytes,
      identity,
      policy: policyProblem ?? session.policy_state(),
      linearBytes: instance.memory.buffer.byteLength,
    };
  } catch (error) {
    session.free();
    bundle?.close();
    throw error;
  }
}

async function localSnapshotInput(
  source: SnapshotInput,
  progress: (reply: Progress) => void,
  signal?: AbortSignal,
) {
  if (!("bundleUrl" in source)) return source;
  return downloadBundle(
    source.bundleUrl,
    admission().bundle_bytes,
    (file, bytes, total) =>
      progress({ kind: "progress", file, bytes, download: true, total }),
    signal,
  );
}

async function dispatch(
  command: Exclude<
    Command,
    {
      kind:
        | "summary-previous-open"
        | "summary-previous-clear"
        | "summary-previous-cancel";
    }
  >,
) {
  const send = (message: Payload<Reply>) =>
    self.postMessage({ ...message, id: command.id });
  if (comparisonCommand(command)) {
    await comparison.dispatch(command, command.id, send);
    return;
  }
  try {
    if (command.kind === "open") {
      openingCurrent = true;
      const accepted = await (async () => {
        try {
          stopPreviousCandidate();
          await previousWork;
          if (!command.inspectComparison)
            return await loadSnapshot(command.input, send);
          await initialize();
          const source = await localSnapshotInput(command.input, send);
          const file = await comparisonFile(
            source,
            admission(),
            BundleDirectory,
          );
          if (file) {
            send({ kind: "comparison-file", file });
            return;
          }
          return await loadSnapshot(source, send);
        } finally {
          openingCurrent = false;
        }
      })();
      if (!accepted) return;
      cancelSyntax();
      clearPrevious();
      active?.session.free();
      active?.bundle?.close();
      active = accepted;
      send({
        kind: "loaded",
        view: accepted.view,
        bytes: accepted.bytes,
        hasOriginals: Boolean(accepted.originals),
        identity: accepted.identity,
        policy: accepted.policy,
        linear_bytes: accepted.linearBytes,
      });
      return;
    }
    const session = active?.session;
    if (!session)
      throw {
        kind: "snapshot",
        message: { label: "snapshotRequired" },
      } satisfies Problem;
    switch (command.kind) {
      case "summary": {
        const revision = command.previousRevision;
        if (revision !== undefined && previous?.revision !== revision) {
          throw cancelled;
        }
        send({
          kind: "summary",
          result:
            revision !== undefined && previous
              ? session.summary_compare(previous.session, command.query)
              : session.summary(command.query),
        });
        break;
      }
      case "query":
        send({ kind: "result", view: session.query(command.query) });
        break;
      case "structure":
        send({ kind: "structure", result: session.structure(command.query) });
        break;
      case "map":
        send({ kind: "map", result: session.map(command.query) });
        break;
      case "attach": {
        cancelSyntax();
        const maximum = admission().source_bytes;
        session.detach_source();
        if (command.file.size > maximum) {
          throw beyondLimit(
            command.path,
            "sourceBytes",
            maximum,
            command.file.size,
          );
        }
        const bytes = new Uint8Array(await command.file.arrayBuffer());
        send(attach(session, command.path, bytes, command.source, command.id));
        break;
      }
      case "open-source": {
        const originals = active?.originals;
        if (!originals) {
          send({ kind: "source-unavailable" });
          break;
        }
        cancelSyntax();
        session.detach_source();
        const bytes = await originals(command.path);
        send(
          bytes
            ? attach(session, command.path, bytes, command.source, command.id)
            : { kind: "source-unavailable" },
        );
        break;
      }
      case "source":
        send({
          kind: "source",
          evidence: session.source_evidence(command.source),
        });
        break;
      case "markers":
        send({
          kind: "markers",
          rows: session.source_markers(command.hideTests).rows,
        });
        break;
      case "source-lines": {
        const { path, file, lines } = command;
        const maximum = admission().source_bytes;
        if (file && file.size > maximum)
          throw beyondLimit(path, "sourceBytes", maximum, file.size);
        const bytes = file
          ? new Uint8Array(await file.arrayBuffer())
          : await active?.originals?.(path);
        if (!bytes) {
          send({ kind: "source-unavailable" });
          break;
        }
        send({
          kind: "source-lines",
          snippets: session.source_line_previews(
            path,
            bytes,
            Uint32Array.from(lines),
          ).snippets,
        });
        break;
      }
      case "syntax":
        if (syntax?.revision !== command.revision) {
          send({ kind: "syntax", tokens: [] });
          break;
        }
        // A long parse must not block navigation or a replacement attachment.
        void syntax.source.window(command.start, command.lines).then(
          (tokens) => send({ kind: "syntax", tokens }),
          () => send({ kind: "syntax", tokens: [] }),
        );
        break;
      case "detach":
        cancelSyntax();
        session.detach_source();
        send({ kind: "detached" });
        break;
    }
  } catch (error) {
    send({
      kind: "error",
      problem: problemFrom(error, "requestFailed"),
    });
  }
}
