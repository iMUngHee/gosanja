import type { LayoutReply, LayoutRequest } from "./compound-layout.ts";
import { loadMap } from "./structure-map.tsx";

void loadMap().catch(() => {});

self.addEventListener(
  "message",
  async ({ data }: MessageEvent<LayoutRequest>) => {
    try {
      const { CompoundMapScene } = await loadMap();
      const { input, alternate } = data;
      const other = input.flow === "down" ? "right" : "down";
      const flows = alternate ? ([input.flow, other] as const) : [input.flow];
      const layouts = flows.map((flow) => {
        const map = new CompoundMapScene({ ...input, flow });
        try {
          return map.layout_bytes();
        } finally {
          map.free();
        }
      });
      self.postMessage({ layouts } satisfies LayoutReply, {
        transfer: layouts.map(({ buffer }) => buffer),
      });
    } catch (error) {
      self.postMessage({ error: String(error) } satisfies LayoutReply);
    }
  },
);
