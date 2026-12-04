import type { NoticeLabel, Problem } from "./input.ts";
import type {
  Command,
  Payload,
  Reply,
  SnapshotCommand,
  SnapshotReply,
} from "./worker.ts";

import type { CompareSend } from "./compare/request.ts";
import type { CompareReply } from "./compare/worker.ts";

type SnapshotResult = Exclude<SnapshotReply, { kind: "progress" | "error" }>;
type CompareResult = Awaited<ReturnType<CompareSend>>;
type Result = SnapshotResult | CompareResult;
export type Send = (
  command: Payload<SnapshotCommand>,
) => Promise<SnapshotResult>;
export type Progress = Extract<Reply, { kind: "progress" }>;
export type CompareProgress = Extract<
  CompareReply,
  { kind: "compareProgress" }
>;

export class BrowserWorker {
  private worker: Worker;
  private sequence = 0;
  private closed?: Problem;
  private pending = new Map<
    number,
    {
      resolve: (reply: Result) => void;
      reject: (problem: Problem) => void;
    }
  >();

  constructor(
    worker: Worker,
    progress: (reply: Progress) => void,
    compareProgress?: (reply: CompareProgress) => void,
  ) {
    this.worker = worker;
    this.worker.onmessage = ({ data }: MessageEvent<Reply>) => {
      const request = this.pending.get(data.id);
      if (!request) return;
      if (data.kind === "progress") {
        progress(data);
        return;
      }
      if (data.kind === "compareProgress") {
        compareProgress?.(data);
        return;
      }
      this.pending.delete(data.id);
      if (data.kind === "error" || data.kind === "compareError")
        request.reject(data.problem);
      else request.resolve(data);
    };
    this.worker.onerror = () => this.close("workerFailed");
    this.worker.onmessageerror = () => this.close("workerUnreadable");
  }

  send: Send = (command) => this.transmit(command) as Promise<SnapshotResult>;
  compare: CompareSend = (command) =>
    this.transmit(command) as Promise<CompareResult>;

  private transmit(command: Payload<Command>): Promise<Result> {
    if (this.closed) return Promise.reject(this.closed);
    const id = ++this.sequence;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.worker.postMessage({ ...command, id });
      } catch {
        this.pending.delete(id);
        reject({
          kind: "worker",
          message: { label: "workerTransferFailed" },
        } satisfies Problem);
      }
    });
  }

  close(label: NoticeLabel = "requestCancelled") {
    if (this.closed) return;
    this.closed = { kind: "worker", message: { label } };
    this.worker.terminate();
    for (const request of this.pending.values()) request.reject(this.closed);
    this.pending.clear();
  }
}
