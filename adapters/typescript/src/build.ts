// The build layer: each project of the configuration graph is a target, and each
// published document lists the projects whose configured files include it. Test file marks
// come from the default runner paths.

import { compareBytes, type Entry, failed, ok, type Skipped } from "./contract.ts";
import { relative } from "./paths.ts";
import type { Project } from "./project.ts";
import type { Admitted } from "./scip.ts";

export interface TargetRow {
  row: "target";
  key: string;
  kind: "project";
  name: string;
}

export interface FileRow {
  row: "file";
  file: string;
  targets?: string[];
  test?: "file";
}

const MAX_KEY_BYTES = 1024;
const TEST_FILE = /(?:^|\/)__tests__\/|\.(?:test|spec)\.[cm]?[jt]sx?$/;

/** A target key: `tsconfig:` and the config's path, with `%`, whitespace, control characters
 * and the byte order mark escaped as `%XX` per UTF-8 byte (spec/adapter-contract.md, build). */
export function targetKey(rel: string): string {
  let key = "";
  for (const char of `tsconfig:${rel}`) {
    if (/[%\s\p{Cc}\uFEFF]/u.test(char)) {
      for (const byte of Buffer.from(char, "utf8"))
        key += `%${byte.toString(16).toUpperCase().padStart(2, "0")}`;
    } else {
      key += char;
    }
  }
  return key;
}

export function buildLayer(
  root: string,
  projects: Pick<Project, "rel" | "fileNames" | "config">[],
  documents: Admitted[],
): { entry: Entry; rows: (TargetRow | FileRow)[] } {
  const targets = projects.map((project) => ({ project, key: targetKey(project.rel) }));
  if (targets.some(({ key }) => Buffer.byteLength(key, "utf8") > MAX_KEY_BYTES)) {
    return { entry: failed("target-key-invalid"), rows: [] };
  }
  const rows: (TargetRow | FileRow)[] = targets
    .map(({ project, key }): TargetRow => ({
      row: "target",
      key,
      kind: "project",
      name: project.rel,
    }))
    .sort((a, b) => compareBytes(a.key, b.key));
  const members = new Map<string, Set<string>>();
  for (const { project, key } of targets) {
    for (const file of project.fileNames) {
      const rel = relative(root, file);
      if (rel === undefined) continue;
      const set = members.get(rel) ?? new Set<string>();
      set.add(key);
      members.set(rel, set);
    }
  }
  const skipped: Skipped[] = [];
  for (const document of [...documents].sort((a, b) => compareBytes(a.rel, b.rel))) {
    const keys = members.get(document.rel);
    const test = TEST_FILE.test(document.rel) ? "file" : undefined;
    if (keys === undefined) {
      skipped.push({ file: document.rel, code: "target-unknown" });
    }
    if (keys === undefined && test === undefined) continue;
    rows.push({
      row: "file",
      file: document.rel,
      ...(keys !== undefined ? { targets: [...keys].sort(compareBytes) } : {}),
      ...(test !== undefined ? { test } : {}),
    });
  }
  return { entry: ok(skipped), rows };
}
