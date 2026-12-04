import init, { admission, Session } from "../bindings/gosanja_web.js";
import type {
  Row,
  Request,
  SourceRequest,
  SourceEvidence,
  StructureReply,
  StructureRequest,
  View,
} from "../bindings/gosanja_web.js";
import { beyondLimit, problemFrom, readSnapshot } from "./input.js";
import type { Input, Problem } from "./input.js";
import { SourceSyntax } from "./source-syntax.js";
import type { Tokens } from "./source-syntax.js";

import {
  CompareWorker,
  type CompareCommand,
  type CompareReply,
} from "./compare/worker.ts";

export type Payload<T> = T extends { id: number } ? Omit<T, "id"> : never;

export type SnapshotCommand = { id: number } & (
  | { kind: "open"; input: Input }
  | { kind: "query"; query: Request }
  | { kind: "structure"; query: StructureRequest }
  | { kind: "attach"; path: string; file: File; source: SourceRequest }
  | { kind: "source"; source: SourceRequest }
  | { kind: "markers"; hideTests: boolean }
  | { kind: "source-lines"; path: string; file: File; lines: number[] }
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
  | { kind: "loaded"; view: View; bytes: number; linear_bytes: number }
  | { kind: "result"; view: View }
  | { kind: "structure"; result: StructureReply }
  | {
      kind: "source";
      evidence: SourceEvidence;
      attachment?: { revision: number; text: string };
    }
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

let session: Session | undefined;
let syntax: { revision: number; source: SourceSyntax } | undefined;
let queue = Promise.resolve();
self.addEventListener("message", ({ data }: MessageEvent<Command>) => {
  queue = queue.then(() => dispatch(data));
});

function cancelSyntax() {
  syntax?.source.cancel();
  syntax = undefined;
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
      cancelSyntax();
      const instance = await init();
      const candidate = new Session();
      try {
        const bytes = await readSnapshot(
          command.input,
          admission(),
          (name, content) => {
            if (name === "manifest.json") candidate.begin(content);
            else candidate.read_table(name, content);
          },
          (file, index, count, loaded) =>
            send({ kind: "progress", file, index, count, bytes: loaded }),
        );
        candidate.finish();
        const view = candidate.query({
          route: { kind: "overview" },
          offset: 0,
          target: undefined,
          hide_tests: false,
        });
        session?.free();
        session = candidate;
        send({
          kind: "loaded",
          view,
          bytes,
          linear_bytes: instance.memory.buffer.byteLength,
        });
      } catch (error) {
        candidate.free();
        throw error;
      }
      return;
    }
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
        session.attach_source(command.path, bytes);
        const evidence = session.source_evidence(command.source);
        const text = new TextDecoder("utf-8", {
          fatal: true,
          ignoreBOM: true,
        }).decode(bytes);
        syntax = {
          revision: command.id,
          source: new SourceSyntax(command.path, text),
        };
        send({
          kind: "source",
          evidence,
          attachment: { revision: command.id, text },
        });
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
        if (file.size > maximum)
          throw beyondLimit(path, "sourceBytes", maximum, file.size);
        const bytes = new Uint8Array(await file.arrayBuffer());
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
