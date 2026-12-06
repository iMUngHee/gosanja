import type { CompoundMapInput } from "../../bindings/gosanja_map.js";

export type LayoutRequest = { input: CompoundMapInput; alternate: boolean };
export type LayoutReply = { layouts: Uint8Array[] } | { error: string };

type Job = {
  request: LayoutRequest;
  resolve: (layouts: Uint8Array[]) => void;
  reject: (error: Error) => void;
};

export class CompoundLayoutWorker {
  private worker?: Worker;
  private running?: Job;
  private waiting?: Job;

  warm() {
    if (this.worker) return this.worker;
    const worker = new Worker(
      new URL("./compound-layout-worker.ts", import.meta.url),
      { type: "module" },
    );
    worker.onmessage = ({ data }: MessageEvent<LayoutReply>) => {
      const finished = this.running;
      this.running = undefined;
      if ("error" in data) finished?.reject(new Error(data.error));
      else finished?.resolve(data.layouts);
      this.start();
    };
    worker.onerror = () => this.close(new Error("Map layout worker failed"));
    worker.onmessageerror = () =>
      this.close(new Error("Map layout could not be transferred"));
    this.worker = worker;
    return worker;
  }

  layout(request: LayoutRequest) {
    return new Promise<Uint8Array[]>((resolve, reject) => {
      this.waiting?.reject(new Error("Map layout superseded"));
      this.waiting = { request, resolve, reject };
      this.start();
    });
  }

  close(error = new Error("Map layout closed")) {
    this.worker?.terminate();
    this.worker = undefined;
    this.running?.reject(error);
    this.waiting?.reject(error);
    this.running = undefined;
    this.waiting = undefined;
  }

  private start() {
    if (this.running || !this.waiting) return;
    const job = this.waiting;
    this.running = job;
    this.waiting = undefined;
    try {
      this.warm().postMessage(job.request);
    } catch (error) {
      this.close(error instanceof Error ? error : new Error(String(error)));
    }
  }
}
