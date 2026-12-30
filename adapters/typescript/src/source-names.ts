import { readFileSync } from "node:fs";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import ts from "typescript";
import { relative } from "./paths.ts";

// An import can use a different directory spelling than a project reference.
// A later project may own that exact path, so consider the entire selected graph
// before joining an alias to a unique document.
const input = process.env.GOSANJA_SELECTED_SOURCES;
if (!input) throw new Error("missing selected sources");
const paths: unknown = JSON.parse(readFileSync(input, "utf8"));
if (!Array.isArray(paths) || !paths.every((name): name is string => typeof name === "string")) {
  throw new Error("invalid selected sources");
}
const cwd = process.cwd();
const configured = new Set<string>(paths);
let byPhysicalPath: Map<string, string | undefined> | undefined;
function selectedSource(file: string): string {
  if (configured.has(file) || relative(cwd, file) === undefined) return file;
  const real = ts.sys.realpath?.(file) ?? file;
  if (relative(cwd, real) === undefined) return file;
  if (!byPhysicalPath) {
    byPhysicalPath = new Map();
    for (const name of configured) {
      const key = ts.sys.realpath?.(name) ?? name;
      byPhysicalPath.set(key, byPhysicalPath.has(key) ? undefined : name);
    }
  }
  return byPhysicalPath.get(real) ?? file;
}

const indexProject = ProjectIndexer.prototype.index;
ProjectIndexer.prototype.index = function () {
  if (this.config.projectReferences?.length) this.packages.selectedSource = selectedSource;
  indexProject.call(this);
};
