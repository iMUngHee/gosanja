// The environment of the one process the adapter starts: a fixed locale and time zone, and a
// home, temporary and XDG directories of the adapter's own under its output directory. Nothing
// of the caller's environment reaches the child, so neither a Node option nor a tool setting
// of the caller can change what the indexer observes or where it writes.

import * as fs from "node:fs";
import * as path from "node:path";

/** Creates the child's directories under `work` and returns its environment. */
export function childEnvironment(work: string): Record<string, string> {
  const dir = (name: string): string => {
    const target = path.join(work, name);
    fs.mkdirSync(target, { recursive: true, mode: 0o700 });
    return target;
  };
  const tmp = dir("tmp");
  return {
    LANG: "C",
    LC_ALL: "C",
    TZ: "UTC",
    HOME: dir("home"),
    TMPDIR: tmp,
    TMP: tmp,
    TEMP: tmp,
    XDG_CACHE_HOME: dir("cache"),
    XDG_CONFIG_HOME: dir("config"),
    XDG_DATA_HOME: dir("data"),
    XDG_STATE_HOME: dir("state"),
    XDG_RUNTIME_DIR: dir("runtime"),
  };
}
