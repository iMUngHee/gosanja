// What the tests share: the repository's paths, scratch directories, the adapter run in-process
// with a chosen indexer, the engine built once and run as a process in an environment the test
// makes, and the specification's schemas.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import type { TestContext } from "node:test";
import { Ajv2020 } from "ajv/dist/2020.js";
import { run } from "../../src/main.ts";
import type { Site } from "../../src/contract.ts";

export const PACKAGE = path.resolve(import.meta.dirname, "../..");
export const REPO = path.resolve(PACKAGE, "../..");
export const FIXTURES = path.join(REPO, "fixtures");
export const LAUNCHER = path.join(PACKAGE, "bin", "gosanja-adapter-typescript");

const require = createRequire(import.meta.url);
/** The pinned indexer's entry script, the one the installed adapter runs. */
export const PINNED_INDEXER = path.join(
  path.dirname(require.resolve("@sourcegraph/scip-typescript/package.json")),
  "dist/src/main.js",
);

/** A new empty directory, removed when the test ends. Its path has no link in it, so that a
 * comparison of paths the adapter canonicalised holds. */
export function scratch(t: TestContext, prefix = "gosanja-ts-"): string {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/** Writes `files`, relative path to content, under `dir`. */
export function writeTree(dir: string, files: Record<string, string | Uint8Array>): void {
  for (const [rel, content] of Object.entries(files)) {
    const target = path.join(dir, rel);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, content);
  }
}

/** Copies a fixture's project, without its index and snapshot, to `dest`, writable. */
export function copyFixture(name: string, dest: string): void {
  const from = path.join(FIXTURES, name);
  fs.cpSync(from, dest, {
    recursive: true,
    filter: (src) => {
      const rel = path.relative(from, src);
      return rel !== "index.scip" && rel !== "expected" && !rel.startsWith(`expected${path.sep}`);
    },
  });
  // The copy keeps a read-only checkout's modes, the copied root's own included.
  fs.chmodSync(dest, 0o755);
  for (const entry of fs.readdirSync(dest, { recursive: true, withFileTypes: true })) {
    const target = path.join(entry.parentPath, entry.name);
    fs.chmodSync(target, entry.isDirectory() ? 0o755 : 0o644);
  }
}

/** Every file under `dir` with the SHA-256 of its bytes, and every directory, so that a test
 * can see that nothing was created, changed or deleted. */
export function treeHash(dir: string): Map<string, string> {
  const hashes = new Map<string, string>();
  for (const entry of fs.readdirSync(dir, { recursive: true, withFileTypes: true })) {
    const target = path.join(entry.parentPath, entry.name);
    const rel = path.relative(dir, target);
    hashes.set(
      rel,
      entry.isFile()
        ? createHash("sha256").update(fs.readFileSync(target)).digest("hex")
        : entry.isDirectory()
          ? "dir"
          : "other",
    );
  }
  return hashes;
}

export interface AdapterRun {
  status: number;
  stdout: string;
  stderr: string;
}

/** Runs the adapter in-process with `indexer` in place of the pinned one. */
export function adapter(args: string[], indexer = PINNED_INDEXER): AdapterRun {
  let stdout = "";
  let stderr = "";
  const status = run(args, {
    indexer,
    cwd: process.cwd(),
    stdout: (text) => (stdout += text),
    stderr: (text) => (stderr += text),
  });
  return { status, stdout, stderr };
}

/** Runs `index` on `root` into a new output directory and reads what it wrote. */
export function index(t: TestContext, root: string, layers?: string, indexer?: string): Indexed {
  const out = path.join(scratch(t, "gosanja-ts-out-"), "out");
  fs.mkdirSync(out);
  const args = ["index", "--root", root, "--out", out];
  if (layers !== undefined) args.push("--layers", layers);
  const outcome = adapter(args, indexer);
  return { ...outcome, out, result: readJson(path.join(out, "result.json")) as AdapterResult };
}

export interface Indexed extends AdapterRun {
  out: string;
  result: AdapterResult;
}

export interface AdapterResult {
  contract: string;
  layers: Record<
    string,
    { status: string; diagnostics?: { code: string }[]; skipped?: { file: string; code: string }[] }
  >;
  tools?: { name: string; version: string }[];
  unresolved_modules?: Site[];
}

export function readJson(file: string): unknown {
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

export function readJsonl(file: string): Record<string, unknown>[] {
  return fs
    .readFileSync(file, "utf8")
    .split("\n")
    .filter((line) => line !== "")
    .map((line) => JSON.parse(line) as Record<string, unknown>);
}

/** A stub indexer: a script that records how it was started into `record`, copies
 * `index` to its --output or writes `write`, a directory or a link to `link` there, and exits
 * with `exit`. */
export function stubIndexer(
  dir: string,
  behaviour: {
    index?: string;
    exit?: number;
    record?: string;
    write?: string;
    directory?: boolean;
    link?: string;
  },
): string {
  const script = path.join(dir, `stub-indexer-${Math.random().toString(36).slice(2)}.mjs`);
  fs.writeFileSync(
    script,
    `import * as fs from "node:fs";
const behaviour = ${JSON.stringify(behaviour)};
const out = process.argv[process.argv.indexOf("--output") + 1];
if (behaviour.record) fs.writeFileSync(behaviour.record, JSON.stringify({ argv: process.argv.slice(2), cwd: process.cwd(), env: process.env }));
if (behaviour.index) fs.copyFileSync(behaviour.index, out);
if (behaviour.write !== undefined) fs.writeFileSync(out, behaviour.write);
if (behaviour.directory) fs.mkdirSync(out);
if (behaviour.link) fs.symlinkSync(behaviour.link, out);
process.exit(behaviour.exit ?? 0);
`,
  );
  return script;
}

let engineBinary: string | undefined;

/** The engine, built once per test process in the workspace's target directory. */
export function engine(): string {
  if (engineBinary !== undefined) return engineBinary;
  const build = spawnSync(
    "cargo",
    ["build", "--locked", "-p", "gosanja", "--bin", "gosanja", "--message-format=json"],
    {
      cwd: REPO,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "inherit"],
      maxBuffer: 64 * 1024 * 1024,
    },
  );
  if (build.status !== 0) throw new Error(`cargo build failed with ${build.status}`);
  for (const line of build.stdout.split("\n")) {
    try {
      const message = JSON.parse(line) as {
        reason?: string;
        executable?: string;
        target?: { name?: string };
      };
      if (
        message.reason === "compiler-artifact" &&
        message.target?.name === "gosanja" &&
        message.executable
      ) {
        engineBinary = message.executable;
      }
    } catch {
      // cargo prints only JSON lines with --message-format=json; a partial line is not one.
    }
  }
  if (engineBinary === undefined) throw new Error("cargo build named no gosanja executable");
  return engineBinary;
}

/** A directory holding a link to the launcher, as an installed adapter. */
export function installed(t: TestContext): string {
  const dir = scratch(t, "gosanja-ts-adapters-");
  fs.symlinkSync(LAUNCHER, path.join(dir, "gosanja-adapter-typescript"));
  return dir;
}

/** Runs the engine with an environment of the test's alone: Node first on PATH, a home of its
 * own and the installed adapter. */
export function runEngine(t: TestContext, args: string[], adapters: string): AdapterRun {
  const home = scratch(t, "gosanja-ts-home-");
  const child = spawnSync(engine(), args, {
    encoding: "utf8",
    env: {
      PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin`,
      HOME: home,
      GOSANJA_ADAPTER_PATH: adapters,
    },
  });
  return { status: child.status ?? -1, stdout: child.stdout, stderr: child.stderr };
}

let ajv: Ajv2020 | undefined;

/** Checks `value` against the specification's schema `name` and returns the errors. */
export function schemaErrors(name: string, value: unknown): string[] {
  if (ajv === undefined) {
    ajv = new Ajv2020({ allErrors: true, strict: false });
    const dir = path.join(REPO, "spec", "schema");
    for (const file of fs.readdirSync(dir)) {
      if (file.endsWith(".json")) ajv.addSchema(readJson(path.join(dir, file)) as object);
    }
  }
  const validate = ajv.getSchema(name);
  if (validate === undefined) throw new Error(`no schema ${name}`);
  return validate(value)
    ? []
    : (validate.errors ?? []).map((error) => `${error.instancePath} ${error.message ?? ""}`);
}
