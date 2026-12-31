// The base layer: the configuration graph is read first, the pinned scip-typescript indexes the
// root in a child process, and its index is admitted document by document. Admission only
// drops documents; every byte of what it keeps is the indexer's.

import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import ts from "typescript";
import { admit } from "./base/admission.ts";
import {
  compareBytes,
  type Entry,
  failed,
  ok,
  type Site,
  type Skipped,
  type Tool,
} from "./contract.ts";
import { componentFormat } from "./components.ts";
import { childEnvironment } from "./env.ts";
import { INDEXER_VERSION } from "./indexer.ts";
import { configuredFiles, type Project, readGraph } from "./project.ts";
import { unobservedSources } from "./project/inventory.ts";
import { type Admitted, readStream, writeStream } from "./scip.ts";
import type { RenderSite, RenderValues } from "./syntax/renders.ts";

export { hasMachinePath } from "./base/admission.ts";

export const INDEXER_NAME = "scip-typescript";

/** The size limit passed to the indexer, and the indexer's reading of it: bytes of the text
 * after a leading byte order mark, strictly more than 1,000,000 (parseHumanByteSizeIntoNumber.js,
 * FileIndexer.js). */
const SIZE_FLAG = "1mb";
const SIZE_LIMIT = 1_000_000;

export interface BaseInput {
  root: string;
  out: string;
  /** The indexer's entry script, run with this Node. */
  indexer: string;
  collectRenderValues?: boolean;
}

export interface BaseOutcome {
  entry: Entry;
  tools: Tool[];
  documents: Admitted[];
  projects: Project[];
  renderValues?: RenderValues;
  unresolvedModules?: Site[];
}

const failure = (code: string, tools: Tool[] = []): BaseOutcome => ({
  entry: failed(code),
  tools,
  documents: [],
  projects: [],
});

export function runBase(input: BaseInput, log: (line: string) => void): BaseOutcome {
  const { root, out } = input;
  const graph = readGraph(root);
  if (!graph.ok) {
    log(`gosanja-adapter-typescript: ${graph.message}`);
    return failure(graph.code);
  }

  const work = path.join(out, "work");
  const staged = path.join(work, "index.scip");
  // The native command applies the JavaScript defaults over explicit options, and only
  // when compilerOptions is present. Use the same indexer with the compiler's config
  // loader when the discovered graph contains JavaScript configs.
  const javascript =
    graph.roots !== undefined &&
    graph.projects.some((project) => path.basename(project.config) === "jsconfig.json");
  try {
    const renderOutput = path.join(work, "render-values.json");
    const moduleOutput = path.join(work, "unresolved-modules.json");
    const env = childEnvironment(work);
    const nodeArgs = ["--import", new URL("./module-observer.ts", import.meta.url).href];
    env.GOSANJA_UNRESOLVED_MODULES = moduleOutput;
    if (input.collectRenderValues) {
      nodeArgs.push("--import", new URL("./syntax/render-observer.ts", import.meta.url).href);
      env.GOSANJA_RENDER_VALUES = renderOutput;
    }
    const formats = new Set(
      graph.projects.flatMap(({ fileNames }) =>
        fileNames.flatMap((file) => componentFormat(file) ?? []),
      ),
    );
    const componentOutput = path.join(work, "components.json");
    if (formats.size > 0) {
      nodeArgs.push("--import", new URL("./components/observer.ts", import.meta.url).href);
      env.GOSANJA_COMPONENTS = componentOutput;
      for (const { indexerModule } of formats) {
        if (indexerModule !== undefined) nodeArgs.push("--import", indexerModule);
      }
    }
    let indexerArgs: string[];
    if (graph.projects.some((project) => project.references)) {
      const sources = path.join(work, "selected-sources.json");
      fs.writeFileSync(
        sources,
        JSON.stringify(graph.projects.flatMap((project) => project.fileNames)),
      );
      env.GOSANJA_SELECTED_SOURCES = sources;
      nodeArgs.push("--import", new URL("./source-names.ts", import.meta.url).href);
    }
    if (javascript || graph.linkedProjects) {
      const projectGraph = path.join(work, "project-graph.json");
      fs.writeFileSync(projectGraph, JSON.stringify(graph));
      indexerArgs = [
        path.join(import.meta.dirname, "index-projects.ts"),
        staged,
        String(SIZE_LIMIT),
        projectGraph,
      ];
    } else {
      indexerArgs = [
        input.indexer,
        "index",
        "--no-progress-bar",
        "--max-file-byte-size",
        SIZE_FLAG,
        "--output",
        staged,
        ...(graph.roots ?? []),
      ];
    }
    const child = spawnSync(process.execPath, [...nodeArgs, ...indexerArgs], {
      cwd: root,
      env,
      stdio: ["ignore", "inherit", "inherit"],
      shell: false,
    });
    if (child.error !== undefined || child.status !== 0) {
      log(
        `gosanja-adapter-typescript: the indexer ended with ${child.error?.message ?? child.signal ?? `status ${child.status}`}`,
      );
      return failure("indexer-failed");
    }
    const tools: Tool[] = [];
    let data: Uint8Array;
    try {
      if (!fs.lstatSync(staged).isFile()) return failure("index-unreadable");
      data = fs.readFileSync(staged);
    } catch {
      return failure("index-unreadable");
    }
    let stream: ReturnType<typeof readStream>;
    try {
      stream = readStream(data);
    } catch (error) {
      log(`gosanja-adapter-typescript: the index does not decode: ${String(error)}`);
      return failure("index-invalid");
    }
    const info = stream.metadata[0]?.toolInfo;
    if (
      stream.metadata.length !== 1 ||
      info?.name !== INDEXER_NAME ||
      info.version !== INDEXER_VERSION
    ) {
      return failure("index-invalid");
    }
    tools.push(
      { name: INDEXER_NAME, version: info.version },
      { name: "typescript", version: ts.version },
      ...[...formats].map((format) => format.transformer()),
    );
    const documents = stream.fields.filter((field) => field.document !== undefined);
    if (documents.length === 0) return failure("index-empty", tools);

    const admission = admit(root, stream.fields);
    if (typeof admission === "string") return failure(admission, tools);
    fs.writeFileSync(
      path.join(out, "index.scip"),
      writeStream(stream.fields, (field) => !admission.dropped.has(field)),
    );

    const emitted = new Set(
      stream.fields.flatMap((field) => (field.document ? [field.document.relativePath] : [])),
    );
    const diagnostics = [...graph.diagnostics];
    const components =
      formats.size > 0
        ? readObservation(componentOutput, "components", (skips: Skipped[]) => skips, log)
        : [];
    if (components === undefined) diagnostics.push("component-report-unavailable");
    const skipped = [
      ...admission.skipped,
      ...(components ?? []),
      ...omissions(
        root,
        graph.projects,
        new Set([...emitted, ...(components ?? []).map(({ file }) => file)]),
      ),
    ];
    const inventory = unobservedSources(
      root,
      graph.projects,
      new Set([...emitted, ...skipped.map((skip) => skip.file)]),
    );
    for (const file of inventory.sources) skipped.push({ file, code: "unobserved-source" });
    if (inventory.incomplete) diagnostics.push("source-inventory-incomplete");
    const unresolvedModules = readObservation(
      moduleOutput,
      "unresolved module sites",
      (reported: Site[]) => {
        const admitted = new Set(admission.kept.map(({ rel }) => rel));
        return reported
          .filter(([file]) => admitted.has(file))
          .sort(
            (
              [file, line, col, endLine, endCol],
              [otherFile, otherLine, otherCol, otherEndLine, otherEndCol],
            ) =>
              compareBytes(file, otherFile) ||
              line - otherLine ||
              col - otherCol ||
              endLine - otherEndLine ||
              endCol - otherEndCol,
          );
      },
      log,
    );
    if (unresolvedModules === undefined) diagnostics.push("module-resolution-unavailable");
    const renderValues = input.collectRenderValues
      ? readObservation(
          renderOutput,
          "render values",
          (sites: [string, RenderSite[]][]) => new Map(sites),
          log,
        )
      : undefined;
    return {
      entry: ok(skipped, diagnostics),
      tools,
      documents: admission.kept,
      projects: graph.projects,
      ...(renderValues === undefined ? {} : { renderValues }),
      ...(unresolvedModules?.length ? { unresolvedModules } : {}),
    };
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

function readObservation<Input, Output>(
  file: string,
  name: string,
  decode: (input: Input) => Output,
  log: (line: string) => void,
): Output | undefined {
  try {
    return decode(JSON.parse(fs.readFileSync(file, "utf8")));
  } catch (error) {
    log(`gosanja-adapter-typescript: ${name} could not be read: ${String(error)}`);
  }
}

// omissions lists the configured files the indexer wrote no document for.
function omissions(root: string, projects: Project[], emitted: Set<string>): Skipped[] {
  const skipped: Skipped[] = [];
  for (const [rel, abs] of configuredFiles(root, projects)) {
    if (emitted.has(rel)) continue;
    skipped.push({
      file: rel,
      code: textSize(abs) > SIZE_LIMIT ? "source-too-large" : "configured-source-omitted",
    });
  }
  return skipped;
}

function textSize(abs: string): number {
  try {
    const bytes = fs.readFileSync(abs);
    const bom = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;
    return bytes.length - (bom ? 3 : 0);
  } catch {
    return 0;
  }
}
