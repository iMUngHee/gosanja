import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import * as fs from "node:fs";
import * as path from "node:path";
import { env, execPath } from "node:process";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { promisify } from "node:util";
import { copyFixture, FIXTURES, scratch } from "./support/fixtures.ts";

const run = promisify(execFile);

test(
  "indexing read-only ts-flow writes neither to the project nor to HOME",
  { timeout: 30_000 },
  async (t) => {
    const bin = env.GOSANJA_BIN;
    const adapter = env.GOSANJA_TS_PACKAGE;
    assert.ok(bin && adapter, "run this test with scripts/check-live.sh ts-live");

    const dir = scratch(t, "gosanja-ts-live-");
    const root = path.join(dir, "ts-flow");
    const home = path.join(dir, "home");
    const control = path.join(dir, "control");
    const marker = path.join(control, "finished");
    const snapshot = path.join(dir, "snapshot");
    copyFixture("ts-flow", root);
    fs.mkdirSync(home);
    fs.mkdirSync(control);

    const directories = [root];
    try {
      for (const entry of fs.readdirSync(root, { recursive: true, withFileTypes: true })) {
        const file = path.join(entry.parentPath, entry.name);
        if (entry.isDirectory()) directories.push(file);
        else fs.chmodSync(file, 0o444);
      }
      for (const directory of directories) fs.chmodSync(directory, 0o555);

      const watcher = spawn(
        "inotifywait",
        [
          "--monitor",
          "--recursive",
          "--event",
          "modify,close_write,attrib,create,delete,moved_from,moved_to,move_self,delete_self",
          "--format",
          "%w%f %e",
          root,
          home,
          control,
        ],
        {
          env: { PATH: env.PATH, LC_ALL: "C" },
          signal: t.signal,
          stdio: ["ignore", "pipe", "pipe"],
        },
      );
      const stopped = once(watcher, "close").catch((error: unknown) => [String(error)]);
      try {
        const setup: string[] = [];
        for await (const line of createInterface({ input: watcher.stderr })) {
          setup.push(line);
          if (line === "Watches established.") break;
        }
        if (setup.at(-1) !== "Watches established.") {
          assert.fail(
            `inotifywait did not establish its watches (${await stopped}): ${setup.join("\n")}`,
          );
        }

        // The control event comes after indexing and drains earlier events from the same queue.
        const events = (async () => {
          const writes: string[] = [];
          for await (const line of createInterface({ input: watcher.stdout })) {
            if (line.startsWith(`${marker} `)) return writes;
            writes.push(line);
          }
          assert.fail("inotifywait stopped before the control event");
        })();
        const indexed = run(
          path.join(bin, "gosanja"),
          [
            "index",
            "--without-sources",
            "--root",
            root,
            "--out",
            snapshot,
            "--adapter",
            path.join(adapter, "bin", "gosanja-adapter-typescript"),
          ],
          {
            env: {
              PATH: `${path.dirname(execPath)}:/usr/bin:/bin`,
              HOME: home,
              // The engine stages adapter output outside both observed locations.
              XDG_CACHE_HOME: path.join(dir, "cache"),
            },
            signal: t.signal,
          },
        ).then(() => fs.mkdirSync(marker));
        const [writes] = await Promise.all([events, indexed]);
        assert.deepEqual(writes, [], "writes under the project or HOME");
      } finally {
        watcher.kill();
        await stopped;
      }
    } finally {
      for (const directory of directories) fs.chmodSync(directory, 0o755);
    }

    const expected = path.join(FIXTURES, "ts-flow", "expected");
    const files = fs.readdirSync(expected).sort();
    assert.deepEqual(fs.readdirSync(snapshot).sort(), files);
    for (const file of files) {
      assert.deepEqual(
        fs.readFileSync(path.join(snapshot, file)),
        fs.readFileSync(path.join(expected, file)),
        `${file} differs from fixtures/ts-flow/expected`,
      );
    }
  },
);
