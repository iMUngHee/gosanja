import * as fs from "node:fs";
import * as path from "node:path";
import { parse } from "yaml";
import { compareBytes } from "./contract.ts";
import { inside, relative } from "./paths.ts";

/** The package directories selected by a root workspace manifest. */
export interface Workspace {
  manifest: string;
  members: string[];
}

export function readWorkspace(root: string): Workspace | undefined {
  const pnpm = "pnpm-workspace.yaml";
  if (fs.statSync(path.join(root, pnpm), { throwIfNoEntry: false }) !== undefined) {
    const data = readManifest(root, pnpm, parse);
    const packages = data?.packages;
    return discover(root, pnpm, packages === undefined ? [] : packages);
  }

  const npm = "package.json";
  if (fs.statSync(path.join(root, npm), { throwIfNoEntry: false }) === undefined) return;
  const data = readManifest(root, npm, JSON.parse);
  if (data?.workspaces === undefined) return;
  const workspaces = data.workspaces;
  return discover(root, npm, object(workspaces)?.packages ?? workspaces);
}

function readManifest(
  root: string,
  name: string,
  decode: (text: string) => unknown,
): Record<string, unknown> | undefined {
  const manifest = path.join(root, name);
  if (!inside(root, manifest) || !fs.statSync(manifest).isFile()) {
    throw new Error(`${name} is not a file inside the root`);
  }
  try {
    const data = decode(fs.readFileSync(manifest, "utf8"));
    if (data === null && name === "pnpm-workspace.yaml") return;
    const entry = object(data);
    if (entry === undefined) throw new Error("expected a mapping");
    return entry;
  } catch (error) {
    throw new Error(`${name}: ${error instanceof Error ? error.message : String(error)}`);
  }
}

function object(value: unknown): Record<string, unknown> | undefined {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return;
  return value as Record<string, unknown>;
}

function discover(root: string, manifest: string, patterns: unknown): Workspace {
  if (!Array.isArray(patterns) || !patterns.every((pattern) => typeof pattern === "string")) {
    throw new Error(`${manifest}: expected an array of package globs`);
  }
  const include: string[] = [];
  const exclude = ["**/node_modules", "**/.git"];
  for (const pattern of patterns) {
    const negative = pattern.startsWith("!");
    const glob = (negative ? pattern.slice(1) : pattern).replace(/^(?:\.\/)+|\/+$/g, "");
    if (glob === "" || /^(?:\/|[A-Za-z]:)|\\|(?:^|\/)\.\.(?:\/|$)/.test(glob)) {
      throw new Error(`${manifest}: invalid package glob ${JSON.stringify(pattern)}`);
    }
    if (negative) exclude.push(glob);
    else include.push(glob);
  }

  // Match the directory itself so a wildcard can end at a symbolic link.
  const candidates = fs
    .globSync(include, { cwd: root, exclude, withFileTypes: true })
    .filter((entry) => entry.isDirectory() || entry.isSymbolicLink())
    .map((entry) => path.join(entry.parentPath, entry.name))
    .sort(compareBytes);
  const members = new Map<string, string>();
  for (const member of candidates) {
    let real: string;
    try {
      real = fs.realpathSync(member);
      if (relative(root, real) === undefined) continue;
      const pkg = fs.lstatSync(path.join(real, "package.json"), { throwIfNoEntry: false });
      if (!pkg?.isFile()) continue;
    } catch {
      continue;
    }
    if (!members.has(real) || real === member) members.set(real, member);
  }
  return { manifest, members: [...members.values()].sort(compareBytes) };
}
