// The base layer: the configuration graph is read first, the pinned scip-typescript indexes the
// root in a child process, and its index is admitted document by document. Admission only
// drops documents; every byte of what it keeps is the indexer's.

import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { type Document, type SymbolInformation, SymbolRole } from "@scip-code/scip";
import { Packages } from "@sourcegraph/scip-typescript/dist/src/Packages.js";
import ts from "typescript";
import {
  compareBytes,
  type Entry,
  failed,
  ok,
  type Site,
  type Skipped,
  type Tool,
} from "./contract.ts";
import { childEnvironment } from "./env.ts";
import { INDEXER_VERSION } from "./indexer.ts";
import { hasControl, inside, wellFormed } from "./paths.ts";
import { configuredFiles, type Project, readGraph } from "./project.ts";
import { type Field, readStream, writeStream } from "./scip.ts";
import { readSource } from "./source.ts";
import type { RenderValues } from "./syntax/renders.ts";

export const INDEXER_NAME = "scip-typescript";

/** The size limit passed to the indexer, and the indexer's reading of it: bytes of the text
 * after a leading byte order mark, strictly more than 1,000,000 (parseHumanByteSizeIntoNumber.js,
 * FileIndexer.js). */
const SIZE_FLAG = "1mb";
const SIZE_LIMIT = 1_000_000;

/** The extensions of the documents the adapter publishes. */
export const EXTENSIONS = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];

export interface BaseInput {
  root: string;
  out: string;
  /** The indexer's entry script, run with this Node. */
  indexer: string;
  collectRenderValues?: boolean;
}

/** A document the base layer publishes, with the text its positions count in. */
export interface Admitted {
  rel: string;
  abs: string;
  text: string;
  document: Document;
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
    const indexerArgs =
      javascript || graph.explicitProjects
        ? [
            path.join(import.meta.dirname, "index-projects.ts"),
            staged,
            String(SIZE_LIMIT),
            graph.roots === undefined ? "native" : "discovered",
            ...graph.projects.map((project) => project.config),
          ]
        : [
            input.indexer,
            "index",
            "--no-progress-bar",
            "--max-file-byte-size",
            SIZE_FLAG,
            "--output",
            staged,
            ...(graph.roots ?? []),
          ];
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
    const skipped = [...admission.skipped, ...omissions(root, graph.projects, emitted)];
    const diagnostics = [...graph.diagnostics];
    let unresolvedModules: Site[] = [];
    try {
      // The pinned indexer child writes these sites before the work directory is removed.
      const reported: Site[] = JSON.parse(fs.readFileSync(moduleOutput, "utf8"));
      const admitted = new Set(admission.kept.map(({ rel }) => rel));
      unresolvedModules = reported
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
    } catch (error) {
      log(
        `gosanja-adapter-typescript: unresolved module sites could not be read: ${String(error)}`,
      );
      diagnostics.push("module-resolution-unavailable");
    }
    let renderValues: RenderValues | undefined;
    if (input.collectRenderValues) {
      try {
        // The pinned Node child writes this file from the adapter's own preload.
        renderValues = new Map(JSON.parse(fs.readFileSync(renderOutput, "utf8")));
      } catch (error) {
        log(`gosanja-adapter-typescript: render values could not be read: ${String(error)}`);
      }
    }
    return {
      entry: ok(skipped, diagnostics),
      tools,
      documents: admission.kept,
      projects: graph.projects,
      ...(renderValues === undefined ? {} : { renderValues }),
      ...(unresolvedModules.length === 0 ? {} : { unresolvedModules }),
    };
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

interface Admission {
  kept: Admitted[];
  dropped: Set<Field>;
  skipped: Skipped[];
}

// admit judges each document. It returns a failure code when the index as a whole cannot be
// published.
function admit(root: string, fields: Field[]): Admission | string {
  const packages = new Packages(root);
  const kept: Admitted[] = [];
  const dropped = new Set<Field>();
  const skipped: Skipped[] = [];
  const symbols: string[] = [];
  for (const field of fields) {
    if (field.external !== undefined) {
      symbols.push(...informationSymbols(field.external));
      continue;
    }
    const document = field.document;
    if (document === undefined) continue;
    const rel = document.relativePath;
    const abs = path.join(root, rel);
    if (!wellFormed(rel)) return "index-invalid-document";
    if (hasControl(rel)) {
      dropped.add(field);
      skipped.push({ file: rel, code: "path-unsupported" });
      continue;
    }
    // A document that leads out of the root through a link is published for the engine to
    // judge (its document-outside-root gap); the adapter reads nothing of it.
    if (!inside(root, abs)) continue;
    if (!EXTENSIONS.includes(path.extname(rel))) {
      dropped.add(field);
      skipped.push({ file: rel, code: "unsupported-document" });
      continue;
    }
    let bytes: Uint8Array;
    try {
      bytes = fs.readFileSync(abs);
    } catch {
      return "index-invalid-document";
    }
    const source = readSource(bytes);
    if (!source.ok) {
      dropped.add(field);
      skipped.push({ file: rel, code: source.code });
      continue;
    }
    const module = document.occurrences.find(
      (occurrence) =>
        (occurrence.symbolRoles & SymbolRole.Definition) !== 0 &&
        occurrence.range.length === 3 &&
        occurrence.range.every((n) => n === 0) &&
        occurrence.symbol.endsWith("/"),
    );
    if (module !== undefined && module.symbol !== packages.symbol(abs).value) {
      skipped.push({ file: rel, code: "identity-split" });
    }
    kept.push({ rel, abs, text: source.text, document });
    symbols.push(...documentSymbols(document));
  }
  if (symbols.some(hasMachinePath)) return "identity-has-path";
  return { kept, dropped, skipped };
}

function documentSymbols(document: Document): string[] {
  return [
    ...document.occurrences.map((occurrence) => occurrence.symbol),
    ...document.symbols.flatMap(informationSymbols),
  ];
}

function informationSymbols(information: SymbolInformation): string[] {
  return [
    information.symbol,
    ...information.relationships.map((relationship) => relationship.symbol),
  ];
}

/** Whether a global symbol's package or version field names a place on a machine, which a
 * snapshot must not hold: a rooted path, a drive, a file URI or a home-relative path. */
export function hasMachinePath(symbol: string): boolean {
  if (symbol === "" || symbol.startsWith("local ")) return false;
  const fields = symbolHeader(symbol);
  return fields.slice(2, 4).some((field) => /^(?:[/\\]|[A-Za-z]:|file:|~[/\\])/i.test(field));
}

// symbolHeader splits the four space-separated fields of a symbol's header, where a field's own
// space is written twice (the SCIP symbol grammar).
function symbolHeader(symbol: string): string[] {
  const fields: string[] = [];
  let current = "";
  let i = 0;
  while (i < symbol.length && fields.length < 4) {
    const c = symbol.charAt(i);
    if (c === " ") {
      if (symbol[i + 1] === " ") {
        current += " ";
        i += 2;
        continue;
      }
      fields.push(current);
      current = "";
    } else {
      current += c;
    }
    i++;
  }
  return fields;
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
