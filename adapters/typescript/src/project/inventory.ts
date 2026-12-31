// Account for source paths beside the selected projects without reading their contents.
import * as fs from "node:fs";
import * as path from "node:path";
import ignore from "ignore";
import { portable, relative } from "../paths.ts";
import type { Project } from "../project.ts";

const excluded = new Set([
  ".git",
  "node_modules",
  "vendor",
  "target",
  "dist",
  "coverage",
  "generated",
  "__generated__",
]);

interface Rules {
  directory: string;
  patterns: ignore.Ignore;
}

function ignored(rules: Rules[], absolute: string, directory: boolean): boolean {
  for (const rule of rules) {
    const name = path.relative(rule.directory, absolute).split(path.sep).join("/");
    const match = rule.patterns.test(directory ? name + "/" : name);
    if (match.ignored || match.unignored) return match.ignored;
  }
  return false;
}

/** Count a package only when a selected configuration belongs to it. A root without a
 * package.json still owns its sources. A referenced package has its own compiler options. */
export function unobservedSources(
  root: string,
  projects: Project[],
  accounted: ReadonlySet<string>,
) {
  const packages = new Map<string, Set<string>>();
  const ancestors = new Set<string>();
  const outputs = new Set<string>();
  const inputDirectories = new Set<string>();
  const sources: string[] = [];
  let incomplete = false;
  const known = new Set(accounted);
  function physical(file: string): string | undefined {
    try {
      return relative(root, fs.realpathSync(file));
    } catch {
      incomplete = true;
      return undefined;
    }
  }

  function addParents(file: string, parents: Set<string>) {
    for (let parent = file; parent !== root;) {
      parent = path.dirname(parent);
      if (parents.has(parent)) break;
      parents.add(parent);
    }
  }

  for (const project of projects) {
    const config = physical(project.config);
    if (!config) continue;
    let directory = path.dirname(path.join(root, config));
    while (directory !== root && !fs.existsSync(path.join(directory, "package.json"))) {
      directory = path.dirname(directory);
    }
    const extensions = packages.get(directory) ?? new Set<string>();
    for (const ext of project.extensions) if (ext !== ".json") extensions.add(ext);
    packages.set(directory, extensions);
    addParents(directory, ancestors);
    for (const out of project.outputs) {
      if (out === root) outputs.add(root);
      if (!relative(root, out) || !fs.existsSync(out)) continue;
      const name = physical(out);
      if (name) outputs.add(path.join(root, name));
    }
    // A project reached through a link may have emitted only the linked spelling.
    for (const file of project.fileNames) {
      const rel = relative(root, file);
      if (!rel || !accounted.has(rel)) continue;
      const name = physical(file);
      if (name) {
        known.add(name);
        addParents(path.join(root, name), inputDirectories);
      }
    }
  }

  function visit(
    directory: string,
    inherited: Rules[],
    inOutput: boolean,
    extensions?: Set<string>,
  ) {
    let rules = inherited;
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(directory, { withFileTypes: true });
      if (entries.some((entry) => entry.name === ".gitignore" && entry.isFile())) {
        const patterns = ignore({ ignoreCase: false }).add(
          fs.readFileSync(path.join(directory, ".gitignore"), "utf8"),
        );
        rules = [{ directory, patterns }, ...inherited];
      }
    } catch {
      incomplete = true;
      return;
    }
    if (entries.some((entry) => entry.name === "package.json")) extensions = undefined;
    const selected = packages.get(directory) ?? extensions;
    if (!selected && !ancestors.has(directory)) return;
    for (const entry of entries) {
      const absolute = path.join(directory, entry.name);
      const rel = relative(root, absolute);
      if (!rel || !portable(rel)) continue;
      if (entry.isDirectory()) {
        const leadsToPackage = packages.has(absolute) || ancestors.has(absolute);
        const outputOnly = outputs.has(absolute) && !inputDirectories.has(absolute);
        if (!leadsToPackage && (!selected || outputOnly)) continue;
        if (excluded.has(entry.name) || ignored(rules, absolute, true)) continue;
        visit(
          absolute,
          rules,
          inOutput || outputs.has(absolute),
          outputOnly ? undefined : selected,
        );
      } else if (
        entry.isFile() &&
        selected?.has(path.extname(entry.name)) &&
        // The compiler can emit declarations and JavaScript beside selected inputs.
        !(inOutput && /(?:\.d\.[cm]?ts|\.[cm]?jsx?)$/.test(entry.name)) &&
        !known.has(rel) &&
        !ignored(rules, absolute, false)
      ) {
        sources.push(rel);
      }
    }
  }
  visit(root, [], outputs.has(root));
  return { sources, incomplete };
}
