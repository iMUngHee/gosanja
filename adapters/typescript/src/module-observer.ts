// Observe the pinned indexer's own Program in the child, including for base-only runs.

import { writeFileSync } from "node:fs";
import * as path from "node:path";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import ts from "typescript";
import type { Site } from "./contract.ts";

const output = process.env.GOSANJA_UNRESOLVED_MODULES;
if (output === undefined) throw new Error("the module observation output path is required");

const sites: Site[] = [];
let observationFailed = false;
const indexProject = ProjectIndexer.prototype.index;

ProjectIndexer.prototype.index = function () {
  const files = this.config.fileNames.filter((file) => !this.indexedFiles.has(file));
  indexProject.call(this);
  if (observationFailed) return;

  try {
    for (const file of files) {
      if (!this.indexedFiles.has(file) || file.endsWith(".svelte")) continue;
      const source = this.program.getSourceFile(file);
      if (source === undefined) continue;
      const rel = path.relative(this.options.cwd, file);
      const starts = new Set<number>();
      for (const specifier of source.imports) {
        if (specifier.pos < 0) continue;
        const { parent } = specifier;
        if (
          ts.isCallExpression(parent) &&
          ts.isIdentifier(parent.expression) &&
          parent.expression.text === "require" &&
          this.checker
            .getSymbolAtLocation(parent.expression)
            ?.declarations?.some((decl) => decl.getSourceFile() === source)
        )
          continue;
        // The cache has physical resolutions and their exact import/require modes. The
        // checker also knows ambient modules, including wildcard declarations.
        if (
          this.program.getResolvedModuleFromModuleSpecifier(specifier, source)?.resolvedModule !==
            undefined ||
          this.checker.getSymbolAtLocation(specifier) !== undefined
        )
          continue;
        const start = specifier.getStart(source);
        if (starts.has(start)) continue;
        starts.add(start);
        const from = source.getLineAndCharacterOfPosition(start);
        const to = source.getLineAndCharacterOfPosition(specifier.end);
        sites.push([rel, from.line, from.character, to.line, to.character]);
      }
    }
  } catch (error) {
    observationFailed = true;
    console.error(
      `gosanja-adapter-typescript: module resolution observation failed: ${String(error)}`,
    );
  }
};

process.once("exit", () => {
  if (observationFailed) return;
  try {
    writeFileSync(output, JSON.stringify(sites));
  } catch (error) {
    console.error(`gosanja-adapter-typescript: module resolution output failed: ${String(error)}`);
  }
});
