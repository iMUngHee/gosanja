// Index the adapter's selected graph with the same ProjectIndexer and SCIP output.
// This preserves the adapter's config paths, file paths and explicit jsconfig options.
import * as fs from "node:fs";
import * as path from "node:path";
import { pathToFileURL } from "node:url";
import { create, toBinary } from "@bufbuild/protobuf";
import { type Index, IndexSchema, TextEncoding } from "@scip-code/scip";
import { ProjectIndexer } from "@sourcegraph/scip-typescript/dist/src/ProjectIndexer.js";
import ts from "typescript";
import { INDEXER_VERSION } from "./indexer.ts";
import { relative, representative } from "./paths.ts";
import { type Graph, parseProject } from "./project.ts";

const [output, maxBytes, projectGraph] = process.argv.slice(2);
if (output === undefined || maxBytes === undefined || projectGraph === undefined) {
  throw new Error("missing indexer arguments");
}

const cwd = process.cwd();
const graph = JSON.parse(fs.readFileSync(projectGraph, "utf8")) as Extract<Graph, { ok: true }>;
const selectedConfigs = new Map<string, string>();
const selectedDirectories = new Map<string, string>();
if (graph.linkedProjects) {
  for (const { config } of graph.projects) {
    selectedConfigs.set(fs.realpathSync(config), config);
    const dir = path.dirname(config);
    const real = fs.realpathSync(dir);
    selectedDirectories.set(real, representative(real, dir, selectedDirectories.get(real)));
  }
}

function selectReferences(parsed: ts.ParsedCommandLine): void {
  if (parsed.projectReferences === undefined) return;
  parsed.projectReferences = parsed.projectReferences.map((reference) => {
    const written = ts.resolveProjectReferencePath(reference);
    const selected = selectedConfigs.get(ts.sys.realpath?.(written) ?? written);
    return selected === undefined || selected === written
      ? reference
      : { ...reference, path: selected };
  });
}

function configureHost(host: ts.CompilerHost): void {
  const realpath = host.realpath;
  if (realpath !== undefined) {
    host.realpath = (file) => {
      const real = realpath(file);
      // TypeScript also realpaths the installed package directory when an output does
      // not exist yet. Its virtual declaration lookup uses this same directory spelling.
      for (let dir = real; ; dir = path.dirname(dir)) {
        const selected = selectedDirectories.get(dir);
        if (selected !== undefined) return path.join(selected, path.relative(dir, real));
        if (dir === cwd || path.dirname(dir) === dir) return real;
      }
    };
  }
  host.getParsedCommandLine = (config) => {
    const parsed = ts.getParsedCommandLineOfConfigFile(config, undefined, {
      ...ts.sys,
      onUnRecoverableConfigFileDiagnostic: () => {},
    });
    if (parsed === undefined) return;
    selectReferences(parsed);

    // Different configs can share a package directory. Module resolution uses one
    // spelling for that directory, including for its not-yet-emitted declarations.
    const directory = path.dirname(config);
    const physical = fs.realpathSync(directory);
    const selected = selectedDirectories.get(physical);
    if (selected === undefined) return parsed;
    const { options } = parsed;
    if (
      directory !== selected &&
      options.outDir === undefined &&
      options.declarationDir === undefined &&
      options.outFile === undefined &&
      parsed.fileNames.every((file) => relative(directory, file) !== undefined)
    ) {
      // Adjacent declaration paths use each source's position within the package.
      options.rootDir = directory;
      options.declarationDir = selected;
      return parsed;
    }
    for (const option of ["outDir", "declarationDir", "outFile"] as const) {
      const output = options[option];
      if (output === undefined) continue;
      const rel =
        output === directory || output === physical
          ? ""
          : (relative(directory, output) ?? relative(physical, output));
      if (rel !== undefined) options[option] = path.join(selected, rel);
    }
    return parsed;
  };
}

// An import can use a different directory spelling than a project reference.
// A later project may own that exact path, so consider the entire selected graph
// before joining an alias to a unique document.
const configured = new Set(graph.projects.flatMap((project) => project.fileNames));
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
  for (const { config, rel, fileNames } of graph.projects) {
    if (fileNames.length === 0) continue;
    const parsed = parseProject(config, rel, graph.roots !== undefined);
    parsed.fileNames = fileNames;
    const sourceRedirect =
      graph.linkedProjects &&
      !!parsed.projectReferences?.length &&
      !parsed.options.disableSourceOfProjectReferenceRedirect;
    if (sourceRedirect) selectReferences(parsed);
    if (fileNames.some((file) => file.endsWith(".svelte"))) {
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
        ...(sourceRedirect && { configureHost }),
        ...(parsed.projectReferences?.length && { selectedSource }),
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
