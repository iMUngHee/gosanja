// The TypeScript adapter of gosanja: it answers `describe` and `index` as
// spec/adapter-contract.md (version 0.8) defines them.

import * as fs from "node:fs";
import * as path from "node:path";
import { runBase } from "./base.ts";
import { buildLayer } from "./build.ts";
import {
  BASE,
  BUILD,
  CONTRACT,
  failed,
  type LayerName,
  type Manifest,
  OFFERED,
  type Result,
  SYNTAX,
} from "./contract.ts";
import { inside } from "./paths.ts";
import { syntaxLayer } from "./syntax/layer.ts";
import pkg from "../package.json" with { type: "json" };

const USAGE =
  "usage: gosanja-adapter-typescript describe | index --root <dir> --out <dir> [--layers <names>]";

export const NODE_FLOOR = "22.23.4";

export function manifest(): Manifest {
  return {
    contract: CONTRACT,
    name: "typescript",
    version: pkg.version,
    languages: ["typescript", "javascript"],
    position_encoding: "utf-16",
    layers: [...OFFERED],
    requires: [{ tool: "node", version: `>=${NODE_FLOOR}` }],
    markers: ["tsconfig.json", "jsconfig.json", "pnpm-workspace.yaml"],
  };
}

export interface Dependencies {
  /** The indexer's entry script. The installed adapter passes the pinned scip-typescript; tests
   * pass a stub. */
  indexer: string;
  cwd: string;
  stdout: (text: string) => void;
  stderr: (text: string) => void;
}

/** An invocation the adapter refuses without writing anything. */
class Invalid extends Error {}

/** Runs one command and returns the exit status. */
export function run(args: string[], deps: Dependencies): number {
  if (args.length === 1 && args[0] === "describe") {
    deps.stdout(`${JSON.stringify(manifest())}\n`);
    return 0;
  }
  if (args[0] === "index") {
    try {
      index(args.slice(1), deps);
      return 0;
    } catch (error) {
      if (error instanceof Invalid) {
        deps.stderr(`${error.message}\n${USAGE}\n`);
        return 2;
      }
      deps.stderr(
        `gosanja-adapter-typescript: ${error instanceof Error ? (error.stack ?? error.message) : String(error)}\n`,
      );
      return 1;
    }
  }
  deps.stderr(`${USAGE}\n`);
  return 2;
}

interface Options {
  root: string;
  out: string;
  layers: Set<LayerName>;
}

export function parse(args: string[]): Options {
  const values = new Map<string, string>();
  for (const [i, name] of args.entries()) {
    if (i % 2 === 1) continue;
    if (name !== "--root" && name !== "--out" && name !== "--layers") {
      throw new Invalid(`unknown option ${JSON.stringify(name)}`);
    }
    if (values.has(name)) throw new Invalid(`${name} given twice`);
    const value = args[i + 1];
    if (value === undefined) throw new Invalid(`${name} needs a value`);
    values.set(name, value);
  }
  const root = values.get("--root");
  const out = values.get("--out");
  if (root === undefined || out === undefined) throw new Invalid("--root and --out are required");
  const list = values.get("--layers");
  return { root, out, layers: list === undefined ? new Set(OFFERED) : parseLayers(list) };
}

function parseLayers(list: string): Set<LayerName> {
  const layers = new Set<LayerName>();
  for (const name of list.split(",")) {
    const layer = OFFERED.find((offered) => offered === name);
    if (layer === undefined) {
      throw new Invalid(
        `--layers names ${JSON.stringify(name)}, which is not a layer the adapter offers`,
      );
    }
    if (layers.has(layer)) throw new Invalid(`--layers names ${name} twice`);
    layers.add(layer);
  }
  if (!layers.has(BASE)) throw new Invalid("--layers must name base");
  return layers;
}

// locations resolves --root and --out: the root an existing directory, the output an existing
// empty directory outside it, both with links followed.
function locations(options: Options, cwd: string): { root: string; out: string } {
  const resolve = (flag: string, given: string): string => {
    try {
      const real = fs.realpathSync(path.resolve(cwd, given));
      if (!fs.statSync(real).isDirectory())
        throw new Invalid(`${flag} ${given} is not a directory`);
      return real;
    } catch (error) {
      if (error instanceof Invalid) throw error;
      throw new Invalid(
        `${flag} ${given}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  };
  const root = resolve("--root", options.root);
  const out = resolve("--out", options.out);
  if (fs.readdirSync(out).length > 0)
    throw new Invalid(`--out ${options.out} is not an empty directory`);
  if (out === root || inside(root, out))
    throw new Invalid(`--out ${options.out} lies in the root ${options.root}`);
  return { root, out };
}

function index(args: string[], deps: Dependencies): void {
  const options = parse(args);
  const { root, out } = locations(options, deps.cwd);
  const log = (line: string): void => deps.stderr(`${line}\n`);
  const base = runBase(
    { root, out, indexer: deps.indexer, collectRenderValues: options.layers.has(SYNTAX) },
    log,
  );
  const result: Result = { contract: CONTRACT, layers: { [BASE]: base.entry } };
  const baseOk = base.entry.status === "ok";
  if (options.layers.has(SYNTAX)) {
    if (!baseOk) {
      result.layers[SYNTAX] = failed("base-failed");
    } else if (base.renderValues === undefined) {
      result.layers[SYNTAX] = failed("adapter-invariant");
    } else {
      const syntax = syntaxLayer(base.documents, base.renderValues);
      if (syntax.problem !== undefined) log(`gosanja-adapter-typescript: ${syntax.problem}`);
      result.layers[SYNTAX] = syntax.entry;
      if (syntax.entry.status === "ok") {
        fs.writeFileSync(
          path.join(out, "syntax.jsonl"),
          syntax.rows.map((row) => `${JSON.stringify(row)}\n`).join(""),
        );
      }
    }
  }
  if (options.layers.has(BUILD)) {
    if (!baseOk) {
      result.layers[BUILD] = failed("base-failed");
    } else {
      const build = buildLayer(root, base.projects, base.documents);
      result.layers[BUILD] = build.entry;
      if (build.entry.status === "ok") {
        fs.writeFileSync(
          path.join(out, "build.jsonl"),
          build.rows.map((row) => `${JSON.stringify(row)}\n`).join(""),
        );
      }
    }
  }
  if (base.tools.length > 0) result.tools = base.tools;
  if (base.unresolvedModules !== undefined) result.unresolved_modules = base.unresolvedModules;
  fs.writeFileSync(path.join(out, "result.json"), `${JSON.stringify(result)}\n`);
}
