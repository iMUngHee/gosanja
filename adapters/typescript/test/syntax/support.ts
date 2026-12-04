import * as path from "node:path";
import { readJsonl, scratch, writeTree } from "../support/world.ts";

const PACKAGE = '{"name":"probe","version":"1.0.0"}';

export function project(t: Parameters<typeof scratch>[0], files: Record<string, string>): string {
  const root = path.join(scratch(t), "root");
  writeTree(root, {
    "package.json": PACKAGE,
    "tsconfig.json": JSON.stringify({ compilerOptions: { allowJs: true }, include: ["src"] }),
    ...files,
  });
  return root;
}

export function rows(out: string): Record<string, unknown>[] {
  return readJsonl(path.join(out, "syntax.jsonl"));
}

export function rowAt(out: string, line: number, col: number): Record<string, unknown> | undefined {
  return rows(out).find((row) => {
    const anchor = row.anchor as { line: number; col: number };
    return anchor.line === line && anchor.col === col;
  });
}
