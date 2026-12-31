// The selected configurations and their references, read before the indexer runs.

import * as fs from "node:fs";
import * as path from "node:path";
import ts from "typescript";
import { inside, portable, relative, representative } from "./paths.ts";
import { flatten, loadableExtensions, parseProject } from "./project/config.ts";
import { Refusal } from "./project/refusal.ts";
import { selectRoots } from "./project/roots.ts";

export { parseProject } from "./project/config.ts";

/** One project the indexer indexes. */
export interface Project {
  /** The config file, absolute, as the indexer names it. */
  config: string;
  /** The config file relative to the root. */
  rel: string;
  /** The project's configured files, absolute, in the compiler's spelling. */
  fileNames: string[];
  extensions: string[];
  outputs: string[];
  references?: boolean;
}

export type Graph =
  | {
      ok: true;
      roots?: string[];
      projects: Project[];
      diagnostics: string[];
      linkedProjects: boolean;
    }
  | { ok: false; code: string; message: string };

/** Reads the configuration graph of the canonical `root`. */
export function readGraph(root: string): Graph {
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
  try {
    const initial = readProjects(root, roots, new Map());
    const pathsByConfig = new Map<string, string[]>();
    let linkedProjects = false;
    for (const { config } of initial.projects) {
      const real = fs.realpathSync(config);
      if (config !== real) linkedProjects = true;
      const paths = pathsByConfig.get(real) ?? [];
      paths.push(config);
      pathsByConfig.set(real, paths);
    }
    const aliases = new Map<string, string>();
    for (const [real, paths] of pathsByConfig) {
      const chosen = paths.reduce((previous, candidate) =>
        representative(real, candidate, previous),
      );
      for (const config of paths) {
        if (config !== chosen) aliases.set(config, chosen);
      }
    }
    // Traverse the selected spellings so their relative references determine the graph.
    const { projects, diagnostics } =
      aliases.size > 0 ? readProjects(root, roots, aliases) : initial;
    if (linkedProjects) {
      // References precede their callers. A shared file keeps the first project's path
      // even if the caller spells it differently.
      const namesByFile = new Map<string, string>();
      for (const project of projects) {
        const names = project.fileNames.map((file) => {
          const real = ts.sys.realpath?.(file) ?? file;
          if (relative(root, real) === undefined) return file;
          const chosen = namesByFile.get(real) ?? file;
          namesByFile.set(real, chosen);
          return chosen;
        });
        project.fileNames = [...new Set(names)];
      }
    }
    if (projects.every((project) => project.fileNames.length === 0)) {
      return {
        ok: false,
        code: "config-empty",
        message: "the configuration graph selects no file",
      };
    }
    return {
      ok: true,
      ...(roots === undefined ? {} : { roots }),
      projects,
      diagnostics,
      linkedProjects,
    };
  } catch (error) {
    if (error instanceof Refusal) return { ok: false, code: error.code, message: error.message };
    throw error;
  }
}

interface Walk {
  root: string;
  roots: string[] | undefined;
  aliases: ReadonlyMap<string, string>;
  visited: Set<string>;
  projects: Project[];
  diagnostics: string[];
}

function readProjects(
  root: string,
  roots: string[] | undefined,
  aliases: ReadonlyMap<string, string>,
) {
  const walk: Walk = { root, roots, aliases, visited: new Set(), projects: [], diagnostics: [] };
  for (const projectRoot of roots ?? ["."]) visit(walk, projectRoot);
  return { projects: walk.projects, diagnostics: walk.diagnostics };
}

// References precede the referring project. A config with errors and its references are skipped.
function visit(walk: Walk, projectRoot: string): void {
  const { root, roots, aliases, visited, projects, diagnostics } = walk;
  const projectPath = path.resolve(root, projectRoot);
  const written = ts.sys.directoryExists(projectPath)
    ? path.join(projectPath, "tsconfig.json")
    : projectPath;
  const config = aliases.get(written) ?? written;
  if (visited.has(config)) return;
  visited.add(config);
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
    if (projectRoot === "." || roots?.includes(written)) {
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
  projects.push({
    config,
    rel,
    fileNames,
    extensions: loadable,
    outputs: [parsed.options.outDir, parsed.options.declarationDir].filter(
      (dir) => dir !== undefined,
    ),
    ...(parsed.projectReferences?.length && { references: true }),
  });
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
