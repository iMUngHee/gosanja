// Loaded in the pinned indexer's process when a project selects a component. It reports the
// components that the index holds not at all or not in full.

import { writeFileSync } from "node:fs";
import * as path from "node:path";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import type { Skipped } from "../contract.ts";

const output = process.env.GOSANJA_COMPONENTS;
if (output === undefined) throw new Error("the component observation output path is required");

const skipped: Skipped[] = [];
const indexProject = ProjectIndexer.prototype.index;

ProjectIndexer.prototype.index = function () {
  indexProject.call(this);
  const selected = new Set(this.config.fileNames);
  for (const info of this.sourceInfos.values()) {
    if (!selected.has(info.fileName)) continue;
    const file = path.relative(this.options.cwd, info.fileName);
    if (info.transformFailed) skipped.push({ file, code: "component-transform-failed" });
    if (info.ambiguousMapping) skipped.push({ file, code: "component-mapping-ambiguous" });
  }
};

process.once("exit", () => {
  try {
    writeFileSync(output, JSON.stringify(skipped));
  } catch (error) {
    console.error(`gosanja-adapter-typescript: component output failed: ${String(error)}`);
  }
});
