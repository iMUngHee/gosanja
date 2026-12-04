import * as fs from "node:fs";
import * as path from "node:path";
import { inside } from "../paths.ts";
import { readWorkspace } from "../workspace.ts";
import { Refusal } from "./refusal.ts";

// Leave the invocation of the conventional root tsconfig on the indexer's native path.
export function selectRoots(root: string): string[] | undefined {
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
