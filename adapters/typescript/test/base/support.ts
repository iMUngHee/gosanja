import * as path from "node:path";
import { index, scratch, writeTree } from "../support/world.ts";

export const TSCONFIG = JSON.stringify({
  compilerOptions: { strict: true, allowJs: true },
  include: ["src"],
});

export function project(
  t: Parameters<typeof scratch>[0],
  files: Record<string, string | Uint8Array>,
): string {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": '{"name":"probe","version":"1.0.0"}',
    "tsconfig.json": TSCONFIG,
    ...files,
  });
  return root;
}

export const base = (indexed: ReturnType<typeof index>) => indexed.result.layers.base!;
