import assert from "node:assert/strict";
import test from "node:test";
import {
  autoOpenSnapshot,
  baseUrl,
  bundleFiles,
  downloadBundle,
  readSnapshot,
  remoteSnapshotInput,
} from "../src/data/input.ts";

const manifest = {
  path: "saved/manifest.json",
  file: new File(["{}"], "manifest.json"),
};
const table = { path: "saved/files.jsonl", file: new File([], "files.jsonl") };
const names = ["manifest.json", "files.jsonl"];

test("bundle URLs preserve the filename and only auto-open on their own origin", () => {
  const origin = "https://viewer.example";
  assert.deepEqual(remoteSnapshotInput("/archive.GJ", origin), {
    bundleUrl: origin + "/archive.GJ",
  });
  assert.deepEqual(remoteSnapshotInput("/tables", origin), {
    base: origin + "/tables/",
  });
  assert.equal(
    autoOpenSnapshot("/archive.gj", origin, origin),
    origin + "/archive.gj",
  );
  assert.equal(
    autoOpenSnapshot("https://elsewhere.example/archive.gj", origin, origin),
    undefined,
  );
});

test("bundle progress handles an understated length and enforces the limit on streamed bytes", async (t) => {
  const progress: [number, number | undefined][] = [];
  const payload = () =>
    new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new Uint8Array([1, 2]));
        controller.enqueue(new Uint8Array([3, 4]));
        controller.close();
      },
    });
  t.mock.method(globalThis, "fetch", async (_url, options: RequestInit) => {
    assert.equal(options.redirect, "error");
    return new Response(payload(), { headers: { "Content-Length": "2" } });
  });
  const address = "https://viewer.example/archive.gj";
  const loaded = await downloadBundle(address, 4, (_file, received, total) =>
    progress.push([received, total]),
  );
  assert.deepEqual(progress, [
    [2, 2],
    [4, undefined],
  ]);
  assert.deepEqual(
    Array.from(new Uint8Array(await loaded.files[0].file.arrayBuffer())),
    [1, 2, 3, 4],
  );
  await assert.rejects(
    downloadBundle(address, 3, () => {}),
    {
      kind: "bundle",
      file: "archive.gj",
      diagnostic: "Bundle exceeds 3 bytes (received at least 4)",
    },
  );
});

test("normalizes a readable base and rejects credentials, signing queries and unsupported origins", () => {
  assert.equal(
    baseUrl("https://store.example/snap", "https://viewer.example").href,
    "https://store.example/snap/",
  );
  assert.equal(
    baseUrl("/snap", "http://127.0.0.1:4110/app").href,
    "http://127.0.0.1:4110/snap/",
  );
  for (const url of [
    "",
    "file:///snap",
    "http://example.com/snap",
    "https://a:b@example.com",
    "https://s3.example/item?X-Amz-Signature=1",
    "/snap?",
    "/snap#anchor",
    "/snap#",
  ]) {
    assert.throws(() => baseUrl(url, "https://viewer.example/"));
  }
});

test("accepts one complete bundle including empty tables", () => {
  const extra = {
    path: "saved/.DS_Store",
    file: new File(["folder metadata"], ".DS_Store"),
  };
  assert.deepEqual(
    [...bundleFiles([extra, manifest, table], names).values()],
    [manifest.file, table.file],
  );
  assert.throws(() => bundleFiles([manifest, manifest], names), {
    kind: "duplicate-file",
  });
  assert.throws(() => bundleFiles([manifest], names), {
    kind: "missing-file",
    file: "files.jsonl",
  });
  assert.throws(
    () =>
      bundleFiles([manifest, { ...table, path: "other/files.jsonl" }], names),
    { kind: "mixed-root" },
  );
  assert.throws(
    () =>
      bundleFiles(
        [manifest, { ...table, path: "saved/nested/files.jsonl" }],
        names,
      ),
    { kind: "mixed-root" },
  );
});

test("reports the violated decoded byte limit and exact overage for a local bundle", async () => {
  const limits = {
    files: names,
    snapshot_bytes: 4,
    table_bytes: 3,
    record_bytes: 3,
    records: 2,
    source_bytes: 2,
  };
  const read: string[] = [];
  const actual = { ...table, file: new File(["xyz"], "files.jsonl") };
  await assert.rejects(
    readSnapshot(
      { files: [manifest, actual] },
      limits,
      (name) => read.push(name),
      () => {},
    ),
    {
      kind: "limit",
      file: "files.jsonl",
      limit: {
        name: "snapshotBytes",
        maximum: "4",
        observed: "5",
        excess: "1",
        at_least: false,
      },
    },
  );
  assert.deepEqual(read, ["manifest.json"]);
  await assert.rejects(
    readSnapshot(
      { files: [manifest, actual] },
      { ...limits, table_bytes: 2 },
      () => {},
      () => {},
    ),
    {
      kind: "limit",
      limit: {
        name: "tableBytes",
        maximum: "2",
        observed: "3",
        excess: "1",
        at_least: false,
      },
    },
  );
});
