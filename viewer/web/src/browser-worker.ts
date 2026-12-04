import type { Problem } from "../bindings/gosanja_web.js";
import { messages } from "./messages.ts";
import type { Command, Payload, Reply } from "./worker.ts";

export type Send = (
  command: Payload<Command>,
) => Promise<Exclude<Reply, { kind: "progress" | "error" }>>;
export type Progress = Extract<Reply, { kind: "progress" }>;

export class BrowserWorker {
  private worker: Worker;
  private sequence = 0;
  private closed?: Problem;
  private pending = new Map<
    number,
    {
      resolve: (reply: Awaited<ReturnType<Send>>) => void;
      reject: (problem: Problem) => void;
    }
  >();

  constructor(worker: Worker, progress: (reply: Progress) => void) {
    this.worker = worker;
    this.worker.onmessage = ({ data }: MessageEvent<Reply>) => {
      const request = this.pending.get(data.id);
      if (!request) return;
      if (data.kind === "progress") {
        progress(data);
        return;
      }
      this.pending.delete(data.id);
      if (data.kind === "error") request.reject(data.problem);
      else request.resolve(data);
    };
    this.worker.onerror = () => this.close(messages.workerFailed);
    this.worker.onmessageerror = () => this.close(messages.workerUnreadable);
  }

  send: Send = (command) => {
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
          message: messages.workerTransferFailed,
        } satisfies Problem);
      }
    });
  };

  close(message = messages.requestCancelled) {
    if (this.closed) return;
    this.closed = { kind: "worker", message };
    this.worker.terminate();
    for (const request of this.pending.values()) request.reject(this.closed);
    this.pending.clear();
  }
}
