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
  SourceEvidence,
  StructureReply,
  StructureRequest,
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
import type { Tokens } from "./source-syntax.js";
import {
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

export type Payload<T> = T extends { id: number } ? Omit<T, "id"> : never;

export type SnapshotCommand = { id: number } & (
  | { kind: "open"; input: SnapshotInput }
  | { kind: "query"; query: Request }
  | { kind: "structure"; query: StructureRequest }
  | { kind: "map"; query: MapRequest }
  | { kind: "attach"; path: string; file: File; source: SourceRequest }
  | { kind: "source"; source: SourceRequest }
  | { kind: "open-source"; path: string; source: SourceRequest }
  | { kind: "markers"; hideTests: boolean }
  | { kind: "source-lines"; path: string; file?: File; lines: number[] }
  | { kind: "syntax"; revision: number; start: number; lines: number }
  | { kind: "detach" }
);

export type SnapshotReply = { id: number } & (
  | {
      kind: "progress";
      file: string;
      index: number;
      count: number;
      bytes: number;
    }
  | {
      kind: "progress";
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
      policy: PolicyState;
    }
  | { kind: "result"; view: View }
  | { kind: "structure"; result: StructureReply }
  | { kind: "map"; result: MapReply }
  | {
      kind: "source";
      evidence: SourceEvidence;
      attachment?: { revision: number; text: string };
    }
  | { kind: "source-unavailable" }
  | { kind: "syntax"; tokens: Tokens }
  | { kind: "markers"; rows: Row[] }
  | { kind: "source-lines"; snippets: string[] }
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

let active:
  | { session: Session; bundle?: BundleFile; originals?: OriginalReader }
  | undefined;
let syntax: { revision: number; source: SourceSyntax } | undefined;
let queue = Promise.resolve();
self.addEventListener("message", ({ data }: MessageEvent<Command>) => {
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

async function dispatch(command: Command) {
  const send = (message: Payload<Reply>) =>
    self.postMessage({ ...message, id: command.id });
  if (comparisonCommand(command)) {
    await comparison.dispatch(command, command.id, send);
    return;
  }
  try {
    if (command.kind === "open") {
      const instance = await init();
      const candidate = new Session();
      let bundle: BundleFile | undefined;
      try {
        const limits = admission();
        const input =
          "bundleUrl" in command.input
            ? await downloadBundle(
                command.input.bundleUrl,
                limits.bundle_bytes,
                (file, bytes, total) =>
                  send({
                    kind: "progress",
                    file,
                    bytes,
                    download: true,
                    total,
                  }),
              )
            : command.input;
        bundle = await openBundle(input, limits, BundleDirectory);
        let policyProblem: PolicyState | undefined;
        const report = await policyAttachment(input, bundle, limits).catch(
          (error: unknown) => {
            const problem = problemFrom(error, "sourceOpenFailed");
            policyProblem = {
              kind: "unavailable",
              reason: problem.diagnostic ?? problem.kind,
            };
            return undefined;
          },
        );
        const memberDigests: [string, number[]][] = [];
        const bytes = await readSnapshot(
          input,
          report ? { ...limits, files: limits.report_graph_files } : limits,
          async (name, content) => {
            if (name !== "manifest.json") candidate.read_table(name, content);
            else if (report) candidate.begin_reported(content);
            else candidate.begin(content);
            if (globalThis.crypto?.subtle) {
              const bytes =
                content.buffer instanceof ArrayBuffer
                  ? new Uint8Array(
                      content.buffer,
                      content.byteOffset,
                      content.byteLength,
                    )
                  : Uint8Array.from(content);
              const hash = await crypto.subtle.digest("SHA-256", bytes);
              memberDigests.push([name, [...new Uint8Array(hash)]]);
            }
          },
          (file, index, count, loaded) =>
            send({ kind: "progress", file, index, count, bytes: loaded }),
          bundle?.member,
        );
        if (report)
          candidate.finish_reported(
            report.descriptor,
            report.report,
            report.policy,
          );
        else candidate.finish();
        const view = candidate.query({
          route: { kind: "overview" },
          offset: 0,
          target: undefined,
          hide_tests: false,
        });
        const identity = memberDigests.length
          ? Array.from(
              new Uint8Array(
                await crypto.subtle.digest(
                  "SHA-256",
                  new TextEncoder().encode(
                    JSON.stringify(memberDigests.sort()),
                  ),
                ),
              ),
              (byte) => byte.toString(16).padStart(2, "0"),
            ).join("")
          : undefined;
        let originals: OriginalReader | undefined;
        try {
          originals = await originalReader(input, bundle, candidate, limits);
        } catch (error) {
          originals = async () => {
            throw error;
          };
        }
        cancelSyntax();
        active?.session.free();
        active?.bundle?.close();
        active = { session: candidate, bundle, originals };
        send({
          kind: "loaded",
          view,
          bytes,
          hasOriginals: Boolean(originals),
          identity,
          policy: policyProblem ?? candidate.policy_state(),
          linear_bytes: instance.memory.buffer.byteLength,
        });
      } catch (error) {
        candidate.free();
        bundle?.close();
        throw error;
      }
      return;
    }
    const session = active?.session;
    if (!session)
      throw {
        kind: "snapshot",
        message: { label: "snapshotRequired" },
      } satisfies Problem;
    switch (command.kind) {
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
          snippets: session.source_lines(path, bytes, Uint32Array.from(lines)),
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
