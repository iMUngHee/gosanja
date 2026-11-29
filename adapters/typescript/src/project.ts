// The configuration graph of a scope: the root tsconfig.json and the projects it references,
// read the way scip-typescript 0.6.2 reads them (dist/src/main.js, `indexSingleProject` and
// `loadConfigFile`), so that the adapter knows which files the indexer was asked to index
// before it runs.

import * as fs from "node:fs";
import * as path from "node:path";
import ts from "typescript";
import { inside, portable, relative } from "./paths.ts";

/** One project the indexer indexes. */
export interface Project {
  /** The config file, absolute, as the indexer names it. */
  config: string;
  /** The config file relative to the root. */
  rel: string;
  /** The project's configured files, absolute, in the compiler's spelling. */
  fileNames: string[];
}

export type Graph =
  | { ok: true; projects: Project[]; diagnostics: string[] }
  | { ok: false; code: string; message: string };

// scip-typescript passes this to parseJsonConfigFileContent (dist/src/Svelte.js).
const SVELTE: ts.FileExtensionInfo = {
  extension: ".svelte",
  isMixedContent: true,
  scriptKind: ts.ScriptKind.Deferred,
};

class Refusal extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

/** Reads the configuration graph of the canonical `root`. */
export function readGraph(root: string): Graph {
  const marker = path.join(root, "tsconfig.json");
  let stat: fs.Stats | undefined;
  try {
    stat = fs.statSync(marker);
  } catch {
    return { ok: false, code: "config-missing", message: `no tsconfig.json in ${root}` };
  }
  if (!stat.isFile() || !inside(root, marker)) {
    return {
      ok: false,
      code: "config-invalid",
      message: `${marker} is not a file inside the root`,
    };
  }
  const projects: Project[] = [];
  const diagnostics: string[] = [];
  const visited = new Set<string>();
  try {
    visit(root, ".", true, visited, projects, diagnostics);
  } catch (error) {
    if (error instanceof Refusal) return { ok: false, code: error.code, message: error.message };
    throw error;
  }
  if (projects.every((project) => project.fileNames.length === 0)) {
    return { ok: false, code: "config-empty", message: "the configuration graph selects no file" };
  }
  return { ok: true, projects, diagnostics };
}

// visit mirrors indexSingleProject: a project is keyed by the string it was named by, its
// references are visited before its own files, and a config with errors is skipped together
// with its references.
function visit(
  root: string,
  projectRoot: string,
  isRoot: boolean,
  visited: Set<string>,
  projects: Project[],
  diagnostics: string[],
): void {
  if (visited.has(projectRoot)) return;
  visited.add(projectRoot);
  const projectPath = path.resolve(root, projectRoot);
  const config = ts.sys.directoryExists(projectPath)
    ? path.join(projectPath, "tsconfig.json")
    : projectPath;
  const rel = relative(root, config);
  if (rel === undefined || !inside(root, config) || !portable(rel)) {
    throw new Refusal("config-invalid", `${config} lies outside the root`);
  }
  if (!ts.sys.fileExists(config)) {
    // The indexer prints "(missing tsconfig.json)" and goes on.
    diagnostics.push("reference-config-invalid");
    return;
  }
  const read = ts.readConfigFile(config, (file) => ts.sys.readFile(file));
  if (read.error) {
    // The indexer throws here and exits 1, losing every project.
    throw new Refusal("config-invalid", `${rel}: ${flatten(read.error)}`);
  }
  // readConfigFile types the parsed JSON as `any`; the adapter reads one property of it.
  const raw = read.config as { compilerOptions?: Record<string, unknown> };
  if (raw.compilerOptions !== undefined) {
    raw.compilerOptions = { ...raw.compilerOptions, ...jsconfigDefaults(config) };
  }
  const parsed = ts.parseJsonConfigFileContent(
    raw,
    ts.sys,
    path.dirname(config),
    undefined,
    undefined,
    undefined,
    [SVELTE],
  );
  const errors = parsed.errors.filter((error) => error.code !== 18003);
  if (errors.length > 0) {
    if (isRoot) {
      throw new Refusal("config-invalid", `${rel}: ${errors.map(flatten).join("; ")}`);
    }
    diagnostics.push("reference-config-invalid");
    return;
  }
  for (const reference of parsed.projectReferences ?? []) {
    visit(root, reference.path, false, visited, projects, diagnostics);
  }
  const fileNames: string[] = [];
  for (const file of parsed.fileNames) {
    // A file spelled outside the root would become a `../` document. One spelled inside it
    // that is a link leading out is the engine's to judge, per document.
    if (relative(root, file) === undefined) {
      throw new Refusal("config-invalid", `${rel} selects ${file}, outside the root`);
    }
    fileNames.push(file);
  }
  const loadable = loadableExtensions(parsed);
  const indexable = (file: string): boolean =>
    ts.sys.fileExists(file) && loadable.some((extension) => file.endsWith(extension));
  if (fileNames.length > 0 && !fileNames.some(indexable)) {
    // The indexer throws "no indexable files in project" and exits 1, losing every project.
    throw new Refusal("config-invalid", `${rel} lists no file the compiler can load`);
  }
  // The walk is keyed by spelling, as the indexer's; one config reached by several spellings
  // is one project.
  if (!projects.some((project) => project.config === config)) {
    projects.push({ config, rel, fileNames });
  }
}

// The extensions the compiler loads as program sources under a project's options, as the
// indexer runs it: JavaScript with allowJs, which the indexer turns on when a Svelte file is
// selected, and JSON with resolveJsonModule. (TypeScript's own list is not public API.)
function loadableExtensions(parsed: ts.ParsedCommandLine): string[] {
  const svelte = parsed.fileNames.some((file) => file.endsWith(".svelte"));
  const extensions = [".ts", ".tsx", ".mts", ".cts"];
  if (parsed.options.allowJs === true || svelte) extensions.push(".js", ".jsx", ".mjs", ".cjs");
  if (svelte) extensions.push(".svelte");
  if (parsed.options.resolveJsonModule === true) extensions.push(".json");
  return extensions;
}

// The defaults scip-typescript merges into a jsconfig.json's compilerOptions, and only when the
// file has a compilerOptions object (dist/src/main.js, `defaultCompilerOptions`).
function jsconfigDefaults(config: string): Record<string, unknown> {
  if (path.basename(config) !== "jsconfig.json") return {};
  return {
    allowJs: true,
    maxNodeModuleJsDepth: 2,
    allowSyntheticDefaultImports: true,
    skipLibCheck: true,
    noEmit: true,
  };
}

function flatten(diagnostic: ts.Diagnostic): string {
  return ts.flattenDiagnosticMessageText(diagnostic.messageText, " ");
}

/** The files the graph configures, relative to the root, each once. A file that does not
 * exist is left out, since the indexer cannot see it either, and so is one that leads out of
 * the root through a link, which the engine judges. */
export function configuredFiles(root: string, projects: Project[]): Map<string, string> {
  const files = new Map<string, string>();
  for (const project of projects) {
    for (const file of project.fileNames) {
      const rel = relative(root, file);
      if (rel !== undefined && portable(rel) && ts.sys.fileExists(file) && inside(root, file)) {
        files.set(rel, file);
      }
    }
  }
  return files;
}
