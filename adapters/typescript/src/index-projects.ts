// Index the adapter's selected graph with the same ProjectIndexer and SCIP output.
// This lets the adapter fix the project order and preserve explicit jsconfig options.
import * as fs from "node:fs";
import * as path from "node:path";
import { pathToFileURL } from "node:url";
import { create, toBinary } from "@bufbuild/protobuf";
import { type Index, IndexSchema, TextEncoding } from "@scip-code/scip";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import { INDEXER_VERSION } from "./indexer.ts";
import { parseProject } from "./project.ts";

const [output, maxBytes, mode, ...configs] = process.argv.slice(2);
if (
  output === undefined ||
  maxBytes === undefined ||
  (mode !== "native" && mode !== "discovered")
) {
  throw new Error("missing indexer arguments");
}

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
        toolInfo: { name: "scip-typescript", version: INDEXER_VERSION },
      },
    }),
  );
  for (const config of configs) {
    const rel = path.relative(cwd, config);
    const parsed = parseProject(config, rel, mode === "discovered");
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
