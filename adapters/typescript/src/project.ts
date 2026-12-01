// The selected configurations and their references, read before the indexer runs.

import * as fs from "node:fs";
import * as path from "node:path";
import ts from "typescript";
import { inside, portable, relative } from "./paths.ts";
import { readWorkspace } from "./workspace.ts";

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
  | { ok: true; roots?: string[]; projects: Project[]; diagnostics: string[] }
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
  const projects: Project[] = [];
  const diagnostics: string[] = [];
  const visited = new Set<string>();
  let roots: string[] | undefined;
  try {
    roots = selectRoots(root);
  } catch (error) {
    return {
      ok: false,
      code: error instanceof Refusal ? error.code : "config-invalid",
      message: error instanceof Error ? error.message : String(error),
    };
  }
  const walk = { root, roots, visited, projects, diagnostics };
  try {
    for (const projectRoot of roots ?? ["."]) visit(walk, projectRoot);
  } catch (error) {
    if (error instanceof Refusal) return { ok: false, code: error.code, message: error.message };
    throw error;
  }
  if (projects.every((project) => project.fileNames.length === 0)) {
    return { ok: false, code: "config-empty", message: "the configuration graph selects no file" };
  }
  return { ok: true, ...(roots === undefined ? {} : { roots }), projects, diagnostics };
}

// Leave the invocation of the conventional root tsconfig on the indexer's native path.
function selectRoots(root: string): string[] | undefined {
  if (configFile(root, root, "tsconfig.json") !== undefined) return;
  const javascript = configFile(root, root, "jsconfig.json");
  if (javascript !== undefined) return [javascript];
  const workspace = readWorkspace(root);
  if (workspace === undefined) {
    throw new Refusal(
      "config-missing",
      `no tsconfig.json in ${root} and no jsconfig.json or workspace`,
    );
  }
  if (workspace.members.length === 0) {
    throw new Refusal("config-missing", `${workspace.manifest} matches no workspace packages`);
  }
  const configs = workspace.members.flatMap((member) => {
    const config =
      configFile(root, member, "tsconfig.json") ?? configFile(root, member, "jsconfig.json");
    return config === undefined ? [] : [config];
  });
  if (configs.length === 0) {
    throw new Refusal(
      "config-missing",
      `${workspace.manifest} matches no packages with a tsconfig.json or jsconfig.json`,
    );
  }
  return configs;
}

function configFile(root: string, directory: string, name: string): string | undefined {
  const file = path.join(directory, name);
  const stat = fs.statSync(file, { throwIfNoEntry: false });
  if (stat === undefined) return;
  if (!stat.isFile() || !inside(root, file)) {
    throw new Refusal("config-invalid", `${file} is not a file inside the root`);
  }
  return file;
}

interface Walk {
  root: string;
  roots: string[] | undefined;
  visited: Set<string>;
  projects: Project[];
  diagnostics: string[];
}

// visit mirrors indexSingleProject: a project is keyed by the string it was named by, its
// references are visited before its own files, and a config with errors is skipped together
// with its references.
function visit(walk: Walk, projectRoot: string): void {
  const { root, roots, visited, projects, diagnostics } = walk;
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
  const parsed = parseProject(config, rel, roots !== undefined);
  const errors = parsed.errors.filter((error) => error.code !== 18003);
  if (errors.length > 0) {
    if (projectRoot === "." || roots?.includes(config)) {
      throw new Refusal("config-invalid", `${rel}: ${errors.map(flatten).join("; ")}`);
    }
    diagnostics.push("reference-config-invalid");
    return;
  }
  for (const reference of parsed.projectReferences ?? []) {
    visit(walk, reference.path);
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

/** Reads a config with scip-typescript's file extensions. For the native tsconfig path,
 * mirror its loader, including the treatment of a referenced jsconfig. Discovered JavaScript
 * projects use TypeScript's defaults for the original config name. */
export function parseProject(
  config: string,
  rel: string,
  discovered: boolean,
): ts.ParsedCommandLine {
  const read = ts.readConfigFile(config, (file) => ts.sys.readFile(file));
  if (read.error) {
    // The indexer throws here and exits 1, losing every project.
    throw new Refusal("config-invalid", `${rel}: ${flatten(read.error)}`);
  }
  const javascript = path.basename(config) === "jsconfig.json";
  const directory = path.dirname(config);
  if (discovered && javascript) {
    // Use the same typed config parser as tsc. The preliminary read above also
    // rejects malformed JSON that the source-file parser recovers from.
    return ts.parseJsonSourceFileConfigFileContent(
      ts.readJsonConfigFile(config, ts.sys.readFile),
      ts.sys,
      directory,
      undefined,
      config,
      undefined,
      [SVELTE],
    );
  }
  // readConfigFile types the parsed JSON as `any`; the adapter reads one property of it.
  const raw = read.config as { compilerOptions?: Record<string, unknown> };
  if (raw.compilerOptions !== undefined) {
    raw.compilerOptions = { ...raw.compilerOptions, ...(javascript ? jsconfigDefaults() : {}) };
  }
  return ts.parseJsonConfigFileContent(raw, ts.sys, directory, undefined, undefined, undefined, [
    SVELTE,
  ]);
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
function jsconfigDefaults(): Record<string, unknown> {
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
