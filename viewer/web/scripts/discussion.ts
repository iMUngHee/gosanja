// Run after the web build. Only the snapshot, static app and authored notes
// belong in the served directory. Keep the checkout outside it.
import { execFileSync } from "node:child_process";
import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { discussionFrom } from "../src/app/discussion.ts";
import {
  snapshotIdentity,
  snapshotMemberDigest,
} from "../src/data/snapshot-identity.ts";

const [input, notes, output, ...extra] = process.argv.slice(2);
if (!input || !notes || !output || extra.length)
  throw new Error("Expected SNAPSHOT_DIRECTORY NOTES.json NEW_DIRECTORY");
const members = [];
for (const name of [
  "manifest.json",
  "files.jsonl",
  "entities.jsonl",
  "externals.jsonl",
  "relations.jsonl",
  "syntax.jsonl",
  "targets.jsonl",
  "gaps.jsonl",
]) {
  members.push(
    await snapshotMemberDigest(name, await readFile(join(input, name))),
  );
}
const snapshot = await snapshotIdentity(members);
const data: unknown = JSON.parse(await readFile(notes, "utf8"));
if (
  !data ||
  typeof data !== "object" ||
  !("question" in data) ||
  !("steps" in data)
)
  throw new Error("Expected a question and steps");
const fragment = (value: unknown) =>
  "#discussion=" + encodeURIComponent(JSON.stringify(value));
const board = discussionFrom(
  fragment({ snapshot, question: data.question, steps: data.steps }),
  snapshot,
);
if (!board || typeof board === "string")
  throw new Error("Invalid discussion or link over 64 KiB");
const files = new Map<string, number>();
for (const row of (await readFile(join(input, "files.jsonl"), "utf8"))
  .trim()
  .split("\n")) {
  if (!row) continue;
  const file: unknown = JSON.parse(row);
  if (
    file &&
    typeof file === "object" &&
    "path" in file &&
    typeof file.path === "string" &&
    "lines" in file &&
    typeof file.lines === "number"
  )
    files.set(file.path, file.lines);
}
for (const { file, line } of board.steps) {
  if (line > (files.get(file) ?? 0))
    throw new Error(`No indexed line at ${file}:${line}`);
}
const first = board.steps[0];
const directory = first.file.includes("/")
  ? first.file.slice(0, first.file.lastIndexOf("/"))
  : ".";
const route = { kind: "file", path: first.file };
const view = {
  section: "Structure",
  directory,
  route,
  focus: { file: first.file, line: first.line - 1 },
  map: {
    scope: { kind: "directory", path: directory },
    selection: route,
    panel: "source",
  },
};
const query = new URLSearchParams({
  snapshot: "../snapshot.gj",
  view: JSON.stringify(view),
});
const href =
  "./viewer/?" +
  query.toString().replaceAll("&", "&amp;") +
  fragment({ snapshot, ...board });
const dest = resolve(output);
await mkdir(dest, { mode: 0o700 });
try {
  execFileSync(
    "gosanja",
    ["pack", resolve(input), "--out", join(dest, "snapshot.gj")],
    { stdio: "inherit" },
  );
  await cp(
    fileURLToPath(new URL("../dist", import.meta.url)),
    join(dest, "viewer"),
    { recursive: true },
  );
  await writeFile(
    join(dest, "index.html"),
    `<!doctype html><meta charset="utf-8"><title>Gosanja</title><meta http-equiv="refresh" content="0;url=${href}"><a href="${href}">Open discussion</a>\n`,
  );
} catch (error) {
  await rm(dest, { recursive: true, force: true });
  throw error;
}
console.log(
  "Discussion folder ready. It can contain original source code. Serve only that folder over HTTP.",
);
