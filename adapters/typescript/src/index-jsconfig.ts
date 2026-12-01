// scip-typescript's command-line driver overrides explicit jsconfig options. Index the
// validated graph with the same ProjectIndexer and SCIP output, using the compiler's
// defaults for the original config names.
import * as fs from "node:fs";
import * as path from "node:path";
import { pathToFileURL } from "node:url";
import { create, toBinary } from "@bufbuild/protobuf";
import { type Index, IndexSchema, TextEncoding } from "@scip-code/scip";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import pkg from "@sourcegraph/scip-typescript/package.json" with { type: "json" };
import { parseProject } from "./project.ts";

const [output, maxBytes, ...configs] = process.argv.slice(2);
if (output === undefined || maxBytes === undefined) throw new Error("missing indexer arguments");

const cwd = process.cwd();
const cache = {
  sources: new Map(),
  parsedCommandLines: new Map(),
  indexedFiles: new Set<string>(),
  sourceInfos: new Map(),
};
const fd = fs.openSync(output, "w");
let documents = 0;
const writeIndex = (index: Index): void => {
  fs.writeSync(fd, toBinary(IndexSchema, index));
  documents += index.documents.length;
};
try {
  writeIndex(
    create(IndexSchema, {
      metadata: {
        projectRoot: pathToFileURL(cwd).toString(),
        textDocumentEncoding: TextEncoding.UTF8,
        toolInfo: { name: "scip-typescript", version: pkg.version },
      },
    }),
  );
  for (const config of configs) {
    const rel = path.relative(cwd, config);
    const parsed = parseProject(config, rel, true);
    if (parsed.fileNames.length === 0) continue;
    if (parsed.fileNames.some((file) => file.endsWith(".svelte"))) {
      Object.assign(parsed.options, { allowNonTsExtensions: true, allowJs: true });
    }
    new ProjectIndexer(
      parsed,
      {
        cwd,
        projectRoot: config,
        projectDisplayName: rel,
        progressBar: false,
        globalCaches: true,
        maxFileByteSizeNumber: Number(maxBytes),
        writeIndex,
      },
      cache,
    ).index();
  }
} finally {
  fs.closeSync(fd);
}
if (documents === 0) {
  console.error("error: no files got indexed");
  process.exitCode = 1;
}
