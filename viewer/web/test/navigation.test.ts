import assert from "node:assert/strict";
import test from "node:test";
import {
  readAddress,
  writeLanguage,
  writeMapDirection,
} from "../src/app/address.ts";
import { BrowserWorker } from "../src/data/browser-worker.ts";
import { autoOpenSnapshot, sourceFolderFiles } from "../src/data/input.ts";
import { positionLabel, SourceText } from "../src/data/source-text.ts";

test("opens same-origin bookmarks automatically and leaves other origins to the form", () => {
  const origin = "https://viewer.example";
  const base = origin + "/viewer/";
  assert.equal(autoOpenSnapshot("/snap", base, origin), origin + "/snap/");
  assert.equal(
    autoOpenSnapshot("https://elsewhere.example/snap", base, origin),
    undefined,
  );
  assert.equal(
    autoOpenSnapshot("https://viewer.example:444/snap", base, origin),
    undefined,
  );
  assert.throws(() => autoOpenSnapshot("javascript:alert(1)", base, origin));
});

test("decodes typed route ancestry and excludes bookmark display labels", () => {
  const query = new URLSearchParams({
    theme: "Dracula",
    snapshot: "/snap/",
    view: JSON.stringify({
      section: "Structure",
      directory: "src",
      route: { kind: "related-sites", key: "item", incoming: true },
      owner: { kind: "entity", key: "item" },
      parent: {
        route: { kind: "relationships", key: "item", incoming: true },
        offset: 5,
      },
      site: { route: { kind: "sites", id: 2 }, offset: 7, total: 7 },
      target: { id: "target", label: "forged" },
      relationship: "forged",
      focus: { file: "src/lib.rs", line: 5, column: -1 },
    }),
  });
  const address = readAddress(query.toString());
  assert.equal(address.theme, "Dracula");
  assert.equal(address.snapshot, "/snap/");
  assert.equal(address.navigation?.target, "target");
  assert.equal(
    (address.navigation as Record<string, unknown>)?.relationship,
    undefined,
  );
  assert.equal(address.navigation?.site, undefined);
  assert.equal(address.navigation?.focus?.column, undefined);
  assert.deepEqual(address.navigation?.owner, { kind: "entity", key: "item" });
  assert.equal(address.navigation?.parent?.offset, 5);
  assert.equal(readAddress("view=%7B").navigation, undefined);
});

test("changing display preferences preserves the snapshot route and history entry", (t) => {
  const state = { input: 3, documentId: "document" };
  const current = {
    href: "https://example.com/viewer/?snapshot=%2Fsnap%2F&theme=Dracula#anchor",
  };
  const original = current.href;
  Object.defineProperty(globalThis, "location", {
    configurable: true,
    value: current,
  });
  Object.defineProperty(globalThis, "history", {
    configurable: true,
    value: {
      state,
      replaceState(saved: unknown, _: string, url: URL) {
        assert.equal(saved, state);
        current.href = url.href;
      },
    },
  });
  t.after(() => {
    Reflect.deleteProperty(globalThis, "location");
    Reflect.deleteProperty(globalThis, "history");
  });
  writeLanguage("ko");
  const bookmark = readAddress(new URL(current.href).search);
  assert.equal(bookmark.language, "ko");
  assert.equal(bookmark.snapshot, "/snap/");
  assert.equal(bookmark.theme, "Dracula");
  assert.equal(new URL(current.href).hash, "#anchor");
  writeMapDirection("right");
  assert.equal(readAddress(new URL(current.href).search).mapDirection, "right");
  assert.equal(new URL(current.href).searchParams.get("lang"), "ko");
  writeLanguage(undefined);
  assert.equal(readAddress(new URL(current.href).search).mapDirection, "right");
  writeMapDirection("down");
  assert.equal(current.href, original);
  assert.equal(readAddress("").mapDirection, "down");
  assert.equal(readAddress("map-direction=left").mapDirection, "down");
});

test("structure bookmarks restore a site only in its recorded role selection", () => {
  const saved = {
    section: "Structure",
    directory: "src",
    route: { kind: "files", directory: "src" },
    structure: {
      scope: { kind: "directory", path: "src" },
      groups: [],
      edge: { from: "path:src/a.rs", to: "path:src/b.rs" },
      site: 51,
      role: "write",
    },
  };
  const address = () =>
    readAddress(new URLSearchParams({ view: JSON.stringify(saved) }).toString())
      .navigation?.structure;
  assert.equal(address()?.role, "write");
  assert.equal(address()?.site, 51);
  saved.structure.role = "arbitrary";
  assert.equal(address()?.role, undefined);
  assert.equal(address()?.site, undefined);
});

test("closing the worker rejects pending and later requests with the same reason", async () => {
  let terminated = 0;
  let sent = 0;
  const worker = {
    postMessage() {
      sent++;
    },
    terminate() {
      terminated++;
    },
  };
  const connection = new BrowserWorker(worker as Worker, () => {});
  const pending = connection.send({ kind: "detach" });
  connection.close("requestCancelled");
  connection.close("workerFailed");
  await assert.rejects(pending, {
    kind: "worker",
    message: { label: "requestCancelled" },
  });
  await assert.rejects(connection.send({ kind: "detach" }), {
    kind: "worker",
    message: { label: "requestCancelled" },
  });
  assert.equal(sent, 1);
  assert.equal(terminated, 1);
});

test("source row indexes include empty and trailing lines and restore CRLF after selection", () => {
  const source = new SourceText("x🦀\r\n\r\nz\n");
  assert.deepEqual(source.starts, [0, 5, 7, 9]);
  assert.deepEqual(
    source.starts.map((_, index) => source.line(index)),
    ["x🦀", "", "z", ""],
  );
  assert.equal(source.lineAt(source.text.length), 3);
  assert.equal(source.previewLine(1), "");
  assert.equal(source.previewLine(3), "");
  assert.equal(source.previewLine(4), undefined);
  assert.deepEqual(new SourceText("").starts, [0]);
  assert.equal(source.copiedSelection(0, 4), "x🦀\r\n");
  assert.equal(source.copiedSelection(4, 6), "\r\nz");
  assert.equal(source.copiedSelection(0, 7), source.text);
});

test("folder inputs preserve nested relative paths without taking the selected root name", () => {
  const file = (path: string) =>
    Object.defineProperty(
      new File(["text"], path.split("/").at(-1)!),
      "webkitRelativePath",
      { value: path },
    );
  const nested = file("project/src/nested/lib.rs");
  const top = file("project/lib.rs");
  assert.deepEqual(
    [...sourceFolderFiles([nested, top, file("standalone")])],
    [
      ["src/nested/lib.rs", nested],
      ["lib.rs", top],
    ],
  );
});

test("source positions keep four-digit line numbers free of grouping marks", () => {
  assert.equal(
    positionLabel({ file: "src/main.rs", line: 1233, column: 4 }),
    "src/main.rs:1234:5",
  );
  assert.equal(
    positionLabel({ file: "src/main.rs", line: 1233 }),
    "src/main.rs:1234",
  );
});
