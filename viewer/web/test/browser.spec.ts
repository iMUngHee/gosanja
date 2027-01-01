import {
  openSnapshotUrl,
  searchDefinition,
  showOpenProblem,
  showSummary,
  chooseSetting,
  chooseLanguage,
  openWholeSnapshotGaps,
  openGapKind,
} from "./shell-controls.ts";
import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32 } from "node:zlib";

const fixtures =
  process.env.GOSANJA_FIXTURES ||
  fileURLToPath(new URL("../../../fixtures", import.meta.url));
const capture = process.env.GOSANJA_CAPTURE_DIR;
const fixtureOrigin = "http://127.0.0.1:" + process.env.GOSANJA_FIXTURE_PORT;

const openUrl = openSnapshotUrl;

async function openExplorer(page: Page) {
  const tree = page.getByRole("treegrid", { name: "Explorer" });
  if (!(await tree.count()))
    await page.getByRole("button", { name: "Explorer", exact: true }).click();
  return tree;
}

async function openTreeFile(page: Page, path: string) {
  const tree = await openExplorer(page);
  const parts = path.split("/");
  for (const name of parts.slice(0, -1)) {
    const row = tree.getByRole("row", { name, exact: true });
    await row.waitFor();
    const expand = row.getByRole("button", { name: "Expand " + name });
    if (await expand.count()) await expand.click();
  }
  await tree.getByRole("row", { name: parts.at(-1), exact: true }).click();
}

async function chooseDefinitionRange(
  page: Page,
  name: "Definition body" | "Definition name",
) {
  await page
    .locator(".map-selection")
    .getByRole("tab", { name: "Definitions", exact: true })
    .click();
  await page.getByRole("button", { name, exact: true }).click();
}

async function localBundle(fixture: string) {
  const folder = resolve(fixtures, fixture, "expected");
  const names = await readdir(folder);
  return names
    .filter((name) => name.endsWith(".jsonl") || name === "manifest.json")
    .map((name) => resolve(folder, name));
}

test("the narrow rail keeps Map, Summary, Compare and Settings reachable in both languages", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  for (const [language, names] of [
    ["en", ["Map", "Summary", "Compare", "Settings"]],
    ["ko", ["지도", "요약", "비교", "설정"]],
  ] as const) {
    await page.goto("/viewer/?lang=" + language);
    await openUrl(page, "/snap/rust-basic/");
    await expect(page.locator("canvas[data-zoom]")).toBeVisible();
    const rail = page.locator(".shell-rail");
    await expect(rail.getByRole("button")).toHaveCount(4);
    for (const [index, name] of names.entries()) {
      await expect(rail.getByRole("button").nth(index)).toHaveAccessibleName(
        name,
      );
    }
    for (const name of [names[1], names[2], names[0]]) {
      const entry = rail.getByRole("button", { name, exact: true });
      await entry.click();
      await expect(entry).toHaveAttribute("aria-current", "page");
    }
    expect(
      await rail.evaluate(
        (element) => element.scrollWidth - element.clientWidth,
      ),
    ).toBeLessThanOrEqual(1);
    await expect(page.locator("canvas[data-zoom]")).toBeVisible();
  }
});

test("Summary tile labels and counts fit in a narrow viewer", async ({
  page,
}) => {
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/");
  await openUrl(page, "/snap/ts-flow/");
  await showSummary(page);
  for (const width of [740, 1001]) {
    await page.setViewportSize({ width, height: 480 });
    const text = page.locator(".summary-tile > :is(span:first-child, b)");
    await expect(text).toHaveCount(8);
    const wrapped = await text.evaluateAll((labels) =>
      labels.flatMap((label) => {
        const range = document.createRange();
        range.selectNodeContents(label);
        const tile = label.closest(".summary-tile")!.getBoundingClientRect();
        const rects = Array.from(range.getClientRects());
        const lineHeight = parseFloat(getComputedStyle(label).lineHeight);
        return rects.length > 0 &&
          label.getBoundingClientRect().height <= lineHeight + 1 &&
          rects.every(
            (rect) => rect.left >= tile.left && rect.right <= tile.right - 1,
          )
          ? []
          : [label.textContent];
      }),
    );
    expect(wrapped).toEqual([]);
  }
});

test("a Korean Summary gap tile opens the localized reason and full file path", async ({
  page,
}) => {
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/?lang=ko");
  await openUrl(page, "/snap/ts-flow/");
  await showSummary(page);
  await page.getByRole("link", { name: /^색인하지 못한 곳/ }).press("Enter");
  const panel = page.locator(".map-selection").getByRole("tabpanel");
  const kind = await openGapKind(page, "skipped-file");
  await expect(kind).toContainText("파일 전체 또는 일부가 색인에서 빠짐");
  const file = panel.getByRole("button", {
    name: /src\/Broken\.svelte/,
  });
  await file.click();
  await expect(panel).toContainText("src/Broken.svelte");
  await expect(panel).toContainText("TypeScript 어댑터 · 기본 계층");
  await expect(panel).toContainText("component-transform-failed");
});

test("gap descriptions fit a narrow evidence panel", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=en");
  await openUrl(page, "/snap/ts-flow/");
  await openWholeSnapshotGaps(page);
  const panel = page.locator(".map-selection");
  await expect(
    panel.getByRole("tab", { name: "Unindexed places" }),
  ).toHaveAttribute("aria-selected", "true");
  await openGapKind(page, "skipped-file");
  await expect(
    panel.getByRole("button", { name: /Broken\.svelte/ }).first(),
  ).toBeVisible();
  expect(
    await panel.evaluate(
      (element) => element.scrollWidth - element.clientWidth,
    ),
  ).toBeLessThanOrEqual(1);
  await page.setViewportSize({ width: 740, height: 480 });
  await expect(panel.getByRole("tabpanel")).toBeVisible();
  const map = (await page.locator(".compound-map-surface").boundingBox())!;
  const evidence = (await panel.boundingBox())!;
  expect(evidence.x).toBeGreaterThanOrEqual(map.x + map.width - 1);
  expect(evidence.width).toBeGreaterThan(map.width);
});

test("local chooser, drop and same- or cross-origin URLs open the deployed build", async ({
  page,
}) => {
  const network = new Set<string>();
  page.on("request", (request) => network.add(new URL(request.url()).hostname));
  await page.goto("/viewer/");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(await localBundle("rust-basic"));
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await showSummary(page);
  const tiles = page.locator(".summary-tile");
  const summary = await tiles.allInnerTexts();
  const files = await Promise.all(
    (await localBundle("rust-basic")).map(async (path) => ({
      name: path.split("/").at(-1)!,
      contents: Array.from(await readFile(path)),
    })),
  );
  const dataTransfer = await page.evaluateHandle((files) => {
    const transfer = new DataTransfer();
    for (const file of files)
      transfer.items.add(new File([new Uint8Array(file.contents)], file.name));
    return transfer;
  }, files);
  await page.locator(".shell-content").dispatchEvent("drop", { dataTransfer });
  await expect(page.locator("canvas[data-zoom]")).toBeVisible();
  await showSummary(page);
  await expect(tiles).toHaveText(summary, {
    useInnerText: true,
  });
  await openUrl(page, "/snap/rust-basic");
  await expect(page).toHaveURL(
    (url) =>
      url.searchParams.get("snapshot") ===
      new URL("/snap/rust-basic/", url).href,
  );
  await expect(page.locator("canvas[data-zoom]")).toBeVisible();
  await showSummary(page);
  await expect(tiles).toHaveText(summary, {
    useInnerText: true,
  });
  for (const fixture of ["go-basic", "ts-basic"]) {
    await openUrl(page, fixtureOrigin + "/snap/" + fixture);
    await expect(page.locator(".shell-project-name")).toBeVisible();
    await expect(page.locator(".shell-project-name")).toHaveText(fixture);
  }
  expect([...network]).toEqual(["127.0.0.1"]);
});

test("named failed loads recover and cancelled workers cannot replace a later dataset", async ({
  page,
}) => {
  await page.goto("/viewer/");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles({
      name: "manifest.json",
      mimeType: "application/json",
      buffer: Buffer.from("{}"),
    });
  await showOpenProblem(page);
  await expect(page.getByRole("alert")).toContainText("files.jsonl");
  await openUrl(page, fixtureOrigin + "/denied/rust-basic/");
  await showOpenProblem(page);
  await expect(page.getByRole("alert")).toContainText("allowed origin");
  await openUrl(page, "/snap/missing/");
  await showOpenProblem(page);
  await expect(page.getByRole("alert")).toContainText("HTTP 404");
  await openUrl(page, "/slow/rust-basic/");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await openUrl(page, "/snap/ts-basic/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await expect(page.locator(".shell-project-name")).toHaveText("ts-basic");
});

test("cross-origin bookmarks wait for confirmation and a closed worker rejects later requests", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const NativeWorker = window.Worker;
    window.Worker = class extends NativeWorker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        window.addEventListener(
          "test-close-worker",
          () => this.dispatchEvent(new ErrorEvent("error")),
          { once: true },
        );
      }
    };
  });
  const remote = fixtureOrigin + "/snap/rust-basic/";
  const requests: string[] = [];
  page.context().on("request", (request) => {
    if (request.url().startsWith(remote)) requests.push(request.url());
  });
  await page.goto("/viewer/?snapshot=" + encodeURIComponent(remote));
  await expect(page.getByRole("dialog").getByRole("textbox")).toHaveValue(
    remote,
  );
  await expect(
    page.getByRole("dialog").getByRole("button", { name: "Open", exact: true }),
  ).toBeEnabled();
  await expect(
    page.getByText(/This bookmark points to a different site/),
  ).toBeVisible();
  expect(requests).toEqual([]);
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Open", exact: true })
    .click();
  await expect(page.locator(".shell-project-name")).toBeVisible();
  expect(requests).toContain(remote + "manifest.json");

  await page.evaluate(() =>
    window.dispatchEvent(new Event("test-close-worker")),
  );
  const tree = await openExplorer(page);
  await tree.getByRole("row", { name: "src", exact: true }).press("Enter");
  await expect(
    page.getByText(
      "The snapshot worker could not start or ran out of resources. Try another input.",
    ),
  ).toBeVisible();
});

async function openRenderOriginal(page: Page) {
  await searchDefinition(page, "render");
}

function bundleMember(file: Buffer, name: string) {
  const end = file.length - 22;
  let central = file.readUInt32LE(end + 16);
  while (central < end) {
    const nameBytes = file.readUInt16LE(central + 28);
    if (
      file.toString("ascii", central + 46, central + 46 + nameBytes) === name
    ) {
      const local = file.readUInt32LE(central + 42);
      const data = local + 30 + file.readUInt16LE(local + 26);
      return { central, local, data };
    }
    central += 46 + nameBytes;
  }
  throw new Error(`Missing fixture member ${name}`);
}

test("a local .gj shows an original without a folder attachment", async ({
  page,
}) => {
  const dir = resolve(fixtures, "snapshot-bundle");
  const files = await Promise.all(
    ["src/lib.rs", "src/views.rs"].map((name) => readFile(resolve(dir, name))),
  );
  const archive = await readFile(resolve(dir, "example.gj"));
  const payloads = files.map((body) => {
    const name = "source-" + createHash("sha256").update(body).digest("hex");
    const { data } = bundleMember(archive, name);
    return [data, data + body.length];
  });
  const spans: number[][] = [];
  await page.exposeFunction(
    "recordBundleRead",
    (start: number, end: number) => {
      spans.push([start, end]);
    },
  );
  await page.addInitScript(() => {
    const NativeWorker = window.Worker;
    window.Worker = class extends NativeWorker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener("message", ({ data }) => {
          if (data.kind === "test-bundle-read")
            void Reflect.get(window, "recordBundleRead")(data.start, data.end);
        });
      }
    };
  });
  await page.route("**/assets/worker-*.js", async (route) => {
    const response = await route.fetch();
    const probe = `
const originalSlice = Blob.prototype.slice;
Blob.prototype.slice = function (start, end, type) {
  if (this instanceof File && this.name === "example.gj")
    self.postMessage({ kind: "test-bundle-read", start, end });
  return originalSlice.call(this, start, end, type);
};
`;
    await route.fulfill({ response, body: probe + (await response.text()) });
  });
  await page.goto("/viewer/");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(resolve(dir, "example.gj"));
  await expect(page.locator(".shell-project-name")).toBeVisible();
  expect(spans).not.toHaveLength(0);
  const sourceReads = () =>
    spans.filter(([start, end]) =>
      payloads.some(([left, right]) => start < right && left < end),
    );
  expect(sourceReads()).toEqual([]);
  await openRenderOriginal(page);
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark").first()).toContainText(
    "render",
  );
  expect(sourceReads()).toEqual([payloads[1]]);
});

test("a local snapshot directory attaches its declared original", async ({
  page,
}) => {
  await page.goto("/viewer/");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(resolve(fixtures, "snapshot-bundle/expected"));
  await openRenderOriginal(page);
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
});

test("a hosted snapshot fetches only the selected original", async ({
  page,
}) => {
  const bodies: string[] = [];
  page.on("request", (request) => {
    const name = new URL(request.url()).pathname.split("/").at(-1);
    if (name?.startsWith("source-")) bodies.push(name);
  });
  await page.goto("/viewer/");
  await openUrl(page, "/snap/snapshot-bundle/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  expect(bodies).toEqual([]);
  await openRenderOriginal(page);
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  const original = await readFile(
    resolve(fixtures, "snapshot-bundle/src/views.rs"),
  );
  expect(bodies).toEqual([
    "source-" + createHash("sha256").update(original).digest("hex"),
  ]);
});

test("a bundle original with a valid CRC still needs its indexed SHA-256", async ({
  page,
}) => {
  const dir = resolve(fixtures, "snapshot-bundle");
  const original = await readFile(resolve(dir, "src/views.rs"));
  const name = "source-" + createHash("sha256").update(original).digest("hex");
  const file = await readFile(resolve(dir, "example.gj"));
  const { central, local, data } = bundleMember(file, name);
  file[data] ^= 1;
  const checksum = crc32(file.subarray(data, data + original.length));
  file.writeUInt32LE(checksum, local + 14);
  file.writeUInt32LE(checksum, central + 16);
  await page.goto("/viewer/");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles({
      name: "damaged.gj",
      mimeType: "application/zip",
      buffer: file,
    });
  await openRenderOriginal(page);
  await expect(page.getByRole("alert")).toContainText("SHA-256 differs");
  await expect(page.locator(".source-code")).toHaveCount(0);
});

test("snapshot detail and verified source are keyboard reachable and preserve evidence", async ({
  page,
}) => {
  const folder = resolve(fixtures, "rust-basic");
  const entities = (
    await readFile(resolve(folder, "expected/entities.jsonl"), "utf8")
  )
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  const entity = entities.find((row) => row.name === "render");
  expect(entity).toBeTruthy();
  await page.goto("/viewer/");
  await openUrl(page, "/snap/rust-basic/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  if (capture)
    await page.screenshot({
      path: resolve(capture, "browse-wide.png"),
      fullPage: true,
    });
  await showSummary(page);
  await page
    .getByRole("button", { name: "Map items", exact: true })
    .press("Enter");
  await page
    .getByRole("navigation", { name: "Map scope" })
    .getByRole("link", { name: "lib.rs", exact: true })
    .press("Enter");
  await expect
    .poll(
      () =>
        JSON.parse(new URL(page.url()).searchParams.get("view") ?? "{}").map
          ?.scope,
    )
    .toEqual({ kind: "directory", path: "src" });
  await expect(page.locator(".shell-status-facts")).toContainText(
    "Definitions 9",
  );
  await expect(page.locator(".shell-gap-total")).toContainText("0");
  await openTreeFile(page, entity.def.file);
  await page
    .locator(".map-selection")
    .getByRole("tab", { name: "Definitions", exact: true })
    .click();
  await expect(
    page.getByRole("region", { name: "Definitions in file" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: entity.name, exact: true }),
  ).toBeVisible();
  await searchDefinition(page, entity.name);
  await expect(
    page.getByRole("heading", { name: entity.name, exact: true }),
  ).toBeVisible();
  await page
    .locator(".map-selection")
    .getByRole("tab", { name: "Outgoing", exact: true })
    .click();
  await expect(page.getByRole("tabpanel")).toContainText(
    "test and role filters",
  );
  await chooseDefinitionRange(page, "Definition name");
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toContainText(entity.def.file);
  const original = await readFile(resolve(folder, entity.def.file));
  const changed = Buffer.from(original);
  changed[0] ^= 1;
  const attach = page.getByLabel("Attach source file", { exact: true });
  await attach.setInputFiles({
    name: "altered.rs",
    mimeType: "text/plain",
    buffer: changed,
  });
  await expect(page.getByRole("alert")).toContainText("SHA-256 differs");
  await expect(page.locator(".source-code")).toHaveCount(0);
  await attach.setInputFiles({
    name: "original.rs",
    mimeType: "text/plain",
    buffer: original,
  });
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark")).toHaveText(entity.name);
  await page.setViewportSize({ width: 1480, height: 960 });
  const codeViewport = page.getByLabel("Verified source text");
  await expect
    .poll(() => codeViewport.evaluate((viewport) => viewport.clientHeight))
    .toBeGreaterThanOrEqual(120);
  await expect(
    page.locator(".compound-map-surface canvas[data-ready]"),
  ).toBeInViewport({
    ratio: 0.9,
  });
  if (capture)
    await page.screenshot({
      path: resolve(capture, "source-wide.png"),
      fullPage: true,
    });
  await page.setViewportSize({ width: 740, height: 480 });
  await expect
    .poll(() => codeViewport.evaluate((viewport) => viewport.clientHeight))
    .toBeGreaterThanOrEqual(108);
  await page.getByRole("button", { name: "Find in file" }).click();
  const findHeight = await page
    .getByLabel("Find in source")
    .evaluate((field) => field.getBoundingClientRect().height);
  const nextHeight = await page
    .getByRole("button", { name: "Next match" })
    .evaluate((button) => button.getBoundingClientRect().height);
  expect(Math.abs(findHeight - nextHeight)).toBeLessThanOrEqual(1);
  if (capture)
    await page.screenshot({
      path: resolve(capture, "source-short.png"),
      fullPage: true,
    });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(390);
  if (capture)
    await page.screenshot({
      path: resolve(capture, "source-narrow.png"),
      fullPage: true,
    });
  await page.getByRole("button", { name: "Detach", exact: true }).click();
  await expect(page.locator(".source-code")).toHaveCount(0);
  await chooseDefinitionRange(page, "Definition body");
  await attach.setInputFiles({
    name: "original.rs",
    mimeType: "text/plain",
    buffer: original,
  });
  await page.getByRole("button", { name: "Select and copy source" }).click();
  const fullSource = page.getByRole("textbox", {
    name: "Full verified source",
  });
  await expect(fullSource).toBeFocused();
  const selected = await fullSource.evaluate((field) => {
    const input = field as HTMLTextAreaElement;
    return input.value.slice(input.selectionStart, input.selectionEnd);
  });
  expect(selected).toContain("fn " + entity.name);
  expect(selected.split("\n").length).toBeGreaterThan(1);
});

test("targets, test filters, external uses and whole-snapshot gaps remain accessible", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openUrl(page, "/snap/go-flow/");
  const testStatus = page.locator(".shell-status-preferences");
  const excluding = testStatus.getByRole("button", {
    name: "Excludes test files",
    exact: true,
  });
  await expect(excluding).toBeEnabled();
  const tree = await openExplorer(page);
  await expect(
    tree.getByRole("row", { name: "flow_test.go", exact: true }),
  ).toHaveCount(0);
  await excluding.click();
  const including = testStatus.getByRole("button", {
    name: "Includes test files",
    exact: true,
  });
  await expect(including).toBeEnabled();
  await page.reload();
  await expect(including).toHaveAttribute("aria-pressed", "true");
  await openExplorer(page);
  await expect(
    tree.getByRole("row", { name: "flow_test.go", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Filter" })
    .getByRole("button", { name: "Include tests", exact: true })
    .click();
  await page.keyboard.press("Escape");
  await expect(
    tree.getByRole("row", { name: "flow_test.go", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "2 test files hidden" }),
  ).toBeVisible();
  await expect(excluding).toHaveAttribute("aria-pressed", "false");
  await excluding.click();
  await expect(
    tree.getByRole("row", { name: "flow_test.go", exact: true }),
  ).toBeVisible();
  await expect(including).toHaveAttribute("aria-pressed", "true");
  await including.click();
  await expect(excluding).toBeVisible();
  await showSummary(page);
  const summaryBasis = testStatus.getByRole("button", {
    name: "Fixed test basis in Summary",
  });
  await expect(summaryBasis).toBeDisabled();
  await expect(summaryBasis).toHaveAccessibleDescription(
    /exclude the test files/,
  );
  await page
    .getByRole("link", { name: /^Unindexed places/ })
    .first()
    .click();
  await expect(
    page
      .locator(".map-selection")
      .getByRole("tab", { name: "Unindexed places" }),
  ).toHaveAttribute("aria-selected", "true");
  await page
    .getByRole("button", { name: "Browse evidence", exact: true })
    .click();
  await page
    .getByRole("dialog", { name: "Browse evidence" })
    .getByRole("button", { name: "Externals", exact: true })
    .click();
  const external = page.locator(".map-result-rows li button").first();
  await external.click();
  await expect(page.locator(".map-result-rows")).toBeVisible();
  await page
    .getByRole("button", { name: "Browse evidence", exact: true })
    .click();
  await page
    .getByRole("dialog", { name: "Browse evidence" })
    .getByRole("button", { name: "Targets", exact: true })
    .click();
  await page
    .getByRole("button", { name: /example\.com\/goflow\/meter/ })
    .first()
    .click();
  await expect
    .poll(
      () =>
        JSON.parse(new URL(page.url()).searchParams.get("view") ?? "{}").target,
    )
    .toBeTruthy();
  await page.emulateMedia({ forcedColors: "active" });
  await openWholeSnapshotGaps(page);
  await expect(
    page
      .locator(".map-selection")
      .getByRole("tab", { name: "Unindexed places" }),
  ).toBeVisible();
});

test("CRLF source keeps anchors and syntax while search and copy reach the last line", async ({
  page,
}) => {
  const snapshot = resolve(fixtures, "rust-basic", "expected");
  const sourcePath = "src/views.rs";
  const bytes = await readFile(
    resolve(fixtures, "rust-basic", sourcePath),
    "utf8",
  );
  const prefix = "/* 🦀 */ ";
  const last = "// last verified line";
  const source = Buffer.from(
    (
      bytes.replace("pub fn render", prefix + "pub fn render") +
      "\n// pad\n".repeat(2200) +
      last
    ).replaceAll("\n", "\r\n"),
  );
  const names = await localBundle("rust-basic");
  const files = await Promise.all(
    names.map(async (absolute) => {
      const name = absolute.slice(snapshot.length + 1);
      let buffer: Buffer = await readFile(absolute);
      if (name === "files.jsonl" || name === "entities.jsonl") {
        const rows = buffer
          .toString("utf8")
          .trimEnd()
          .split("\n")
          .map((line) => JSON.parse(line));
        if (name === "files.jsonl") {
          const file = rows.find((row) => row.path === sourcePath);
          file.bytes = source.byteLength;
          file.sha256 = createHash("sha256").update(source).digest("hex");
        } else {
          const render = rows.find((row) => row.name === "render");
          const shift = Buffer.byteLength(prefix);
          render.def.name[1] += shift;
          render.def.name[3] += shift;
          render.def.body[1] += shift;
        }
        buffer = Buffer.from(
          rows.map((row) => JSON.stringify(row)).join("\n") + "\n",
        );
      }
      return { name, mimeType: "application/octet-stream", buffer };
    }),
  );

  await page.goto("/viewer/");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(files);
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page
    .locator(".shell-rail")
    .getByRole("button", { name: /^(Map|지도)$/ })
    .click();
  await searchDefinition(page, "render");
  await chooseDefinitionRange(page, "Definition name");
  await page.getByLabel("Attach source file", { exact: true }).setInputFiles({
    name: "views.rs",
    mimeType: "text/plain",
    buffer: source,
  });
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark").first()).toContainText(
    "render",
  );
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).not.toContainText("scip:rust-analyzer");
  await expect(page.locator(".source-code")).toContainText(
    prefix + "pub fn render",
  );
  await expect(
    page.locator(".source-code .token-comment", { hasText: prefix.trim() }),
  ).toBeVisible();
  const sourceView = page.getByLabel("Verified source text");
  await sourceView.evaluate((viewport) => {
    viewport.scrollTop = viewport.scrollHeight;
  });
  await expect(sourceView).toContainText(last);
  await sourceView.evaluate((viewport) => {
    viewport.scrollTop = 0;
  });
  await expect(sourceView).not.toContainText(last);
  await page.getByRole("button", { name: "Find in file" }).click();
  await page.getByLabel("Find in source").fill(last);
  await page.getByRole("button", { name: "Next match" }).click();
  await expect(page.getByText(/Match on line/)).toBeVisible();
  await expect(page.locator(".source-hit")).toHaveText(last);
  expect(await page.locator(".source-code .code-line").count()).toBeLessThan(
    100,
  );
  await expect(page.getByRole("button", { name: "More lines" })).toHaveCount(0);
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.getByRole("button", { name: "Select and copy source" }).click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe(last);
  const full = page.getByRole("textbox", { name: "Full verified source" });
  const copied = await full.evaluate((field) => {
    const input = field as HTMLTextAreaElement;
    const match = input.value.slice(input.selectionStart, input.selectionEnd);
    input.select();
    const clipboardData = new DataTransfer();
    input.dispatchEvent(
      new ClipboardEvent("copy", { clipboardData, bubbles: true }),
    );
    return { match, source: clipboardData.getData("text/plain") };
  });
  expect(copied.match).toBe(last);
  expect(copied.source).toBe(source.toString("utf8"));
});

test("verified source highlights the supported grammars offline and follows the selected palette", async ({
  page,
}) => {
  const probes = [
    ["demo.astro", "---\nconst value = 1;\n---\n<p>{value}</p>\n"],
    ["demo.go", "package demo\nconst value = 1\n"],
    ["demo.js", "const value = 'js';\n"],
    ["demo.rs", "pub const VALUE: i32 = 1;\n"],
    ["demo.svelte", "<script>let value = 1;</script>\n<p>{value}</p>\n"],
    ["demo.ts", "const value: number = 1;\n"],
    ["demo.tsx", "const view: JSX.Element = <strong>typed</strong>;\n"],
  ] as const;
  const snapshot = resolve(fixtures, "rust-basic", "expected");
  const manifest = JSON.parse(
    await readFile(resolve(snapshot, "manifest.json"), "utf8"),
  );
  manifest.project.name = "Syntax across languages";
  for (const key of Object.keys(manifest.counts)) manifest.counts[key] = 0;
  manifest.counts.files = probes.length;
  const files = probes.map(([path, source]) => {
    const bytes = Buffer.from(source);
    return JSON.stringify({
      path,
      bytes: bytes.length,
      lines: source.split("\n").length - 1,
      sha256: createHash("sha256").update(bytes).digest("hex"),
    });
  });
  let external = 0;
  await page.route("**/*", async (route) => {
    if (new URL(route.request().url()).hostname === "127.0.0.1")
      await route.continue();
    else {
      external++;
      await route.abort();
    }
  });
  await page.goto("/viewer/");
  await page.getByLabel("Choose snapshot files", { exact: true }).setInputFiles(
    (await localBundle("rust-basic")).map((absolute) => {
      const name = absolute.slice(snapshot.length + 1);
      const text =
        name === "manifest.json"
          ? JSON.stringify(manifest)
          : name === "files.jsonl"
            ? files.join("\n") + "\n"
            : "";
      return {
        name,
        mimeType: "application/octet-stream",
        buffer: Buffer.from(text),
      };
    }),
  );
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page
    .locator(".shell-rail")
    .getByRole("button", { name: /^(Map|지도)$/ })
    .click();
  for (const [name, source] of probes) {
    await openTreeFile(page, name);
    await page.getByLabel("Attach source file", { exact: true }).setInputFiles({
      name,
      mimeType: "text/plain",
      buffer: Buffer.from(source),
    });
    const keyword = page.locator(".source-code .token-keyword").first();
    await expect(keyword).toBeVisible();
    await expect(page.locator(".source-code")).toContainText(
      source.trim().split("\n").at(-1)!,
    );
    const colors = new Set();
    for (const theme of ["Tokyo Night", "Catppuccin", "Dracula"]) {
      await chooseSetting(page, theme);
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
      colors.add(await keyword.evaluate((el) => getComputedStyle(el).color));
      await expect(page.getByText("SHA-256 verified")).toBeVisible();
    }
    expect(colors.size).toBe(3);
  }
  expect(external).toBe(0);
});

test("shortcut search, file tree and reference sequence share the selected location", async ({
  page,
}) => {
  const root = resolve(fixtures, "rust-basic");
  const padding = " ".repeat(280);
  const prefix = "src/lib.rs";
  const original = await readFile(resolve(root, prefix), "utf8");
  const line = padding + "pub mod views; // complete line " + "x".repeat(280);
  const library = Buffer.from(original.replace("pub mod views;", line));
  await page.route(
    /\/snap\/rust-basic\/(?:files|relations)\.jsonl$/,
    async (route) => {
      const name = new URL(route.request().url()).pathname.split("/").at(-1)!;
      const records = (await readFile(resolve(root, "expected", name), "utf8"))
        .trim()
        .split("\n")
        .map(JSON.parse);
      if (name === "files.jsonl") {
        const file = records.find((row) => row.path === prefix);
        file.bytes = library.length;
        file.sha256 = createHash("sha256").update(library).digest("hex");
      } else {
        for (const row of records) {
          for (const site of row.sites ?? []) {
            if (site[0] === prefix && site[1] === 2) {
              site[2] += padding.length;
              site[4] += padding.length;
            }
          }
        }
      }
      await route.fulfill({
        status: 200,
        body: records.map((row) => JSON.stringify(row)).join("\n") + "\n",
      });
    },
  );
  await page.goto("/viewer/");
  await openUrl(page, "/snap/rust-basic/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Compare", exact: true }),
  ).toBeEnabled();
  await page.keyboard.press("Control+k");
  const search = page
    .getByRole("dialog", { name: "Find" })
    .getByRole("textbox");
  await expect(search).toBeFocused();
  await search.fill("lib");
  const match = page.getByRole("option", { name: /MOD lib src\/lib\.rs/ });
  await expect(match).toBeVisible();
  await search.press("Enter");
  const pane = page.locator(".map-selection");
  const source = page.getByRole("region", { name: "Source evidence" });
  await expect(source).toContainText("src/lib.rs");
  await expect(source).toContainText("Choose the project folder");
  await expect(
    page.getByRole("button", { name: "Selected definition", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Parent scope", exact: true }).click();
  const arrow = page
    .locator(".map-accessible-items")
    .getByRole("button", { name: /lib\.rs → views\.rs/ });
  await arrow.focus();
  await arrow.press("Enter");
  const evidence = pane.getByRole("tabpanel");
  await evidence.getByRole("button", { name: /src\/lib\.rs · 3/ }).click();
  await evidence
    .getByRole("button", { name: /^src\/lib\.rs:/ })
    .first()
    .click();
  await page
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles({ name: "lib.rs", mimeType: "text/plain", buffer: library });
  await expect(page.locator(".source-code mark.reference")).toHaveText("views");
  const viewport = page.getByLabel("Verified source text");
  await expect
    .poll(() => viewport.evaluate((box) => box.scrollLeft))
    .toBeGreaterThan(0);
  const visible = await viewport.evaluate((box) => {
    const token = box.querySelector("mark")!.getBoundingClientRect();
    const frame = box.getBoundingClientRect();
    return token.left >= frame.left && token.right <= frame.right;
  });
  expect(visible).toBe(true);
  const revision = await source.getAttribute("data-source-revision");
  const wrap = page.getByRole("button", { name: "Wrap lines", exact: true });
  await expect(wrap).toHaveAttribute("aria-pressed", "false");
  await wrap.click();
  await expect(page.locator(".source-code code").first()).toHaveCSS(
    "white-space",
    "pre-wrap",
  );
  await expect(page.locator(".source-code code").first()).toHaveCSS(
    "font-variant-ligatures",
    "none",
  );
  const before = await page.evaluate(() => history.length);
  await page.getByRole("button", { name: "Next site", exact: true }).click();
  await expect(source).toContainText("src/lib.rs:5:9");
  await expect(source).toHaveAttribute("data-source-revision", revision!);
  await page.keyboard.press("]");
  await expect(page.locator(".source-code mark.reference")).toHaveText(
    "render",
  );
  await page.keyboard.press("[");
  await expect(source).toContainText("src/lib.rs:5:9");
  expect(await page.evaluate(() => history.length)).toBe(before);
  await page.setViewportSize({ width: 360, height: 800 });
  await page.emulateMedia({ forcedColors: "active" });
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(360);
});

test("opening the first snapshot creates a browser entry and restores the chooser on Back", async ({
  page,
}) => {
  await page.goto("/viewer/");
  await openUrl(page, "/snap/rust-basic/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Open snapshot" }),
  ).toBeVisible();
  await page.goForward();
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page
    .getByLabel("Choose snapshot folder")
    .setInputFiles(resolve(fixtures, "rust-basic", "expected"));
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Open snapshot" }),
  ).toBeVisible();
  await page.goForward();
  await expect(page.locator(".shell-project-name")).toBeVisible();
});

test("browser history restores the correct snapshots after reloading two inputs", async ({
  page,
}) => {
  await page.goto("/viewer/");
  const selected = page.locator(".shell-project-name");
  await openUrl(page, "/snap/rust-basic/");
  await expect(selected).toHaveText("rust-basic");
  await openUrl(page, "/snap/ts-basic/");
  await expect(selected).toHaveText("ts-basic");
  await page.reload();
  await expect(selected).toHaveText("ts-basic");
  await page.goBack();
  await expect(selected).toHaveText("rust-basic");
  expect(new URL(page.url()).searchParams.get("snapshot")).toContain(
    "/snap/rust-basic/",
  );
  await page.goForward();
  await expect(selected).toHaveText("ts-basic");
});

test("file definitions page in source order without pushing down entity details", async ({
  page,
}) => {
  const root = resolve(fixtures, "rust-basic", "expected");
  const manifest = JSON.parse(
    await readFile(resolve(root, "manifest.json"), "utf8"),
  );
  const file = (await readFile(resolve(root, "files.jsonl"), "utf8"))
    .trim()
    .split("\n")[1];
  const definitions = Array.from({ length: 111 }, (_, index) => {
    const name = "sample" + String(110 - index).padStart(3, "0");
    return {
      key: "cargo:demo:lib/" + name + "().",
      kind: "rust:function",
      name,
      def: {
        file: "src/views.rs",
        name: [index % 30, index, index % 30, index + 1],
      },
      src: "test",
    };
  });
  for (const key of Object.keys(manifest.counts)) manifest.counts[key] = 0;
  manifest.counts.files = 1;
  manifest.counts.entities = definitions.length;
  const tables: Record<string, string> = {
    "manifest.json": JSON.stringify(manifest),
    "files.jsonl": file + "\n",
    "entities.jsonl":
      definitions.map((row) => JSON.stringify(row)).join("\n") + "\n",
  };
  await page.route("**/many-definitions/*", (route) =>
    route.fulfill({
      status: 200,
      body:
        tables[new URL(route.request().url()).pathname.split("/").at(-1)!] ??
        "",
    }),
  );
  await page.goto("/viewer/");
  await openUrl(page, "/many-definitions/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await openTreeFile(page, "src/views.rs");
  await page
    .locator(".map-selection")
    .getByRole("tab", { name: "Definitions", exact: true })
    .click();
  const list = page.getByRole("region", { name: "Definitions in file" });
  await expect(list.getByRole("listitem")).toHaveCount(50);
  await expect(list.getByRole("button").first()).toHaveAccessibleName(
    "sample110",
  );
  await page.getByRole("button", { name: "More results" }).click();
  await expect(list.getByRole("listitem")).toHaveCount(50);
  await page.getByRole("button", { name: "More results" }).click();
  await expect(list.getByRole("listitem")).toHaveCount(11);
  await page.reload();
  await expect(list.getByRole("listitem")).toHaveCount(11);
  await page.getByRole("button", { name: "Previous results" }).click();
  await expect(list.getByRole("listitem")).toHaveCount(50);
  await expect(
    list.getByRole("button", { name: "sample110", exact: true }),
  ).toHaveCount(0);
  await list.getByRole("listitem").last().getByRole("button").click();
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toBeVisible();
  await expect(list).toHaveCount(0);
});

test("directory input and URL bookmarks survive reload and switch in memory", async ({
  page,
}) => {
  await page.goto("/viewer/");
  const chooser = page.getByLabel("Choose snapshot folder", { exact: true });
  await expect(chooser).toHaveAttribute("webkitdirectory", "");
  expect(
    await chooser.evaluate((input: HTMLInputElement) => input.webkitdirectory),
  ).toBe(true);
  await openUrl(page, "/snap/rust-basic/");
  await expect(page.getByRole("main", { name: "Structure" })).toBeFocused();
  await chooseSetting(page, "Dracula");
  await searchDefinition(page, "render");
  await chooseDefinitionRange(page, "Definition name");
  await expect(
    page.getByRole("region", { name: "Definitions in file" }),
  ).toHaveCount(0);
  await chooseDefinitionRange(page, "Definition body");
  const sourceFolder = page.getByLabel("Choose source folder", { exact: true });
  const sourceEvidence = page.getByRole("region", { name: "Source evidence" });
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();
  await page.goBack();
  await expect
    .poll(
      () =>
        JSON.parse(new URL(page.url()).searchParams.get("view") ?? "{}").focus
          ?.column,
    )
    .toBe(7);
  await page.goForward();
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();
  await expect(sourceFolder).toHaveAttribute("webkitdirectory", "");
  await sourceFolder.setInputFiles(resolve(fixtures, "rust-basic", "src"));
  await expect(sourceEvidence.getByRole("alert")).toContainText(
    /The browser can supply only part.*without src\/views\.rs/,
  );
  await sourceFolder.setInputFiles(resolve(fixtures, "rust-basic"));
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(
    sourceEvidence.locator(".line-markers button").first(),
  ).toBeVisible();
  await page.getByRole("button", { name: "Parent scope", exact: true }).click();
  await openTreeFile(page, "src/lib.rs");
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.getByLabel("Verified source text")).toContainText(
    "pub mod views",
  );
  await expect(
    sourceEvidence.getByText("5 lines", { exact: true }),
  ).toBeVisible();
  await expect(sourceEvidence.locator('[data-line="5"]')).toHaveCount(0);
  await page
    .getByRole("button", { name: "Previous source", exact: true })
    .click();
  await expect(page.getByLabel("Verified source text")).toContainText(
    "pub fn render",
  );
  await expect(
    page
      .getByRole("region", { name: "Source evidence" })
      .locator(".source-code"),
  ).toBeVisible();
  expect(
    await page
      .locator(
        "button :is(button, a[href], input, select, textarea, [tabindex])",
      )
      .count(),
  ).toBe(0);

  await expect
    .poll(() => new URL(page.url()).searchParams.get("snapshot"))
    .toContain("/snap/rust-basic/");
  await page.reload();
  await expect(
    sourceEvidence.getByText("src/lib.rs", { exact: true }),
  ).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "Dracula");
  await expect(page.getByText("SHA-256 verified")).toHaveCount(0);

  await searchDefinition(page, "render");
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();

  await openUrl(page, "/snap/ts-basic/");
  await expect(page.locator(".shell-project-name")).toHaveText("ts-basic");
  await page.keyboard.press("Control+k");
  await page.getByRole("option", { name: /rust-basic/ }).click();
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await expect
    .poll(() => new URL(page.url()).searchParams.get("snapshot"))
    .toContain("/snap/rust-basic/");

  const local = resolve(fixtures, "rust-basic", "expected");
  await chooser.setInputFiles(local);
  await expect(page.getByRole("main", { name: "Structure" })).toBeFocused();
  await searchDefinition(page, "render");
  await chooseDefinitionRange(page, "Definition body");
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();
  await expect
    .poll(() => new URL(page.url()).searchParams.has("view"))
    .toBe(true);
  expect(new URL(page.url()).searchParams.has("snapshot")).toBe(false);
  await page.reload();
  await chooser.setInputFiles(local);
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();
});

async function expectLanguage(page: Page, locale: "en" | "ko") {
  await expect(page.locator("html")).toHaveAttribute("lang", locale);
  const foreign = await page.evaluate((language) => {
    const fixedEnglish = new Set([
      "Open a snapshot",
      "Snapshot base URL",
      "Open URL",
      "Summary",
      "Structure",
      "Confidence",
      "Switch snapshot",
      "Language",
      "Include tests",
      "File tree",
      "Browse snapshot",
      "Recorded files",
      "Recorded definitions",
      "Unindexed places",
      "Relationships",
      "Indexed scopes and layers",
      "Project files",
      "Open structure",
      "Directory summary",
      "Selection details",
      "Search definitions",
      "Recorded results",
      "Incoming relationships",
      "Outgoing relationships",
      "Reference",
      "Gaps",
      "Source evidence",
      "Attach source file",
      "SHA-256 verified",
      "Return to snapshot",
      "Copy technical diagnostic",
      "Retry last input",
    ]);
    const values: string[] = [];
    for (const node of document.querySelectorAll<HTMLElement>("body *")) {
      if (
        node.closest(
          "code, pre, option[lang], [hidden], details:not([open]) > :not(summary)",
        )
      )
        continue;
      if (!node.getClientRects().length && node.tagName !== "OPTION") continue;
      for (const name of ["title", "aria-label", "placeholder"]) {
        const value = node.getAttribute(name);
        if (value) values.push(value);
      }
      for (const child of node.childNodes) {
        if (child.nodeType === Node.TEXT_NODE && child.textContent?.trim())
          values.push(child.textContent.trim());
      }
    }
    return [
      ...new Set(
        values.filter((value) =>
          language === "en" ? /[가-힣]/.test(value) : fixedEnglish.has(value),
        ),
      ),
    ];
  }, locale);
  expect(foreign).toEqual([]);
}

for (const locale of ["en", "ko"] as const) {
  test(`uses ${locale} browser language, localizes evidence and keeps selection when switching`, async ({
    browser,
    baseURL,
  }) => {
    const ko = locale === "ko";
    const context = await browser.newContext({
      baseURL,
      locale: ko ? "ko-KR" : "en-US",
      viewport: { width: 1480, height: 960 },
    });
    try {
      const page = await context.newPage();
      await page.goto("/viewer/");
      await expect(
        page.getByRole("heading", {
          name: ko ? "스냅샷 열기" : "Open snapshot",
        }),
      ).toBeVisible();
      await expectLanguage(page, locale);
      await page.keyboard.press("Control+,");
      const settings = page.locator(".shell-modal-settings");
      await expect(
        settings.getByRole("radio", {
          name: ko ? "브라우저 설정 따르기" : "Use browser language",
        }),
      ).toBeChecked();
      await expect(
        settings.getByRole("radio", { name: "English" }),
      ).toBeVisible();
      await expect(
        settings.getByRole("radio", { name: "한국어" }),
      ).toBeVisible();
      await page.keyboard.press("Escape");
      await openUrl(page, "/snap/missing/");
      await expect(page.locator(".shell-open-page")).toContainText(/HTTP 404/);
      await expectLanguage(page, locale);
      await openUrl(page, "/snap/rust-basic/");
      await showSummary(page);
      await expect(
        page.getByText(ko ? "색인하지 못한 곳" : "Unindexed places", {
          exact: true,
        }),
      ).toBeVisible();
      await expectLanguage(page, locale);
      if (capture)
        await page.screenshot({
          path: resolve(capture, `language-${locale}-summary.png`),
        });

      await searchDefinition(page, "render");
      await expect(
        page.getByRole("heading", { name: "render", exact: true }),
      ).toBeVisible();
      await page
        .getByLabel(ko ? "원문 파일 첨부" : "Attach source file", {
          exact: true,
        })
        .setInputFiles(resolve(fixtures, "rust-basic", "src/views.rs"));
      const verified = page.getByText(
        ko ? "SHA-256 검증 완료" : "SHA-256 verified",
        { exact: true },
      );
      await expect(verified).toBeVisible();
      const saved = new URL(page.url()).searchParams.get("view");
      await chooseLanguage(page, ko ? "en" : "ko");
      await expect(page.locator("html")).toHaveAttribute(
        "lang",
        ko ? "en" : "ko",
      );
      expect(new URL(page.url()).searchParams.get("lang")).toBe(
        ko ? "en" : "ko",
      );
      expect(new URL(page.url()).searchParams.get("view")).toBe(saved);
      await expect(
        page.getByRole("heading", { name: "render", exact: true }),
      ).toBeVisible();
      await expect(
        page.getByText(ko ? "SHA-256 verified" : "SHA-256 검증 완료", {
          exact: true,
        }),
      ).toBeVisible();
      await expectLanguage(page, ko ? "en" : "ko");
      await page.reload();
      await expectLanguage(page, ko ? "en" : "ko");
      await expect(
        page.getByRole("heading", { name: "render", exact: true }),
      ).toBeVisible();
      await chooseLanguage(page, "auto");
      await expectLanguage(page, locale);
      expect(new URL(page.url()).searchParams.get("lang")).toBeNull();
      expect(
        await page.evaluate(() => [
          Object.keys(localStorage).sort(),
          sessionStorage.length,
        ]),
      ).toEqual([["gosanja-custom-colours", "gosanja-recent-snapshots"], 0]);
    } finally {
      await context.close();
    }
  });
}

test("Korean gap explanations and exact technical diagnostics are available", async ({
  browser,
  baseURL,
}) => {
  const context = await browser.newContext({
    baseURL,
    locale: "ko-KR",
    permissions: ["clipboard-read", "clipboard-write"],
  });
  try {
    const page = await context.newPage();
    await page.goto("/viewer/?snapshot=/snap/go-flow/");
    await expect(page.locator(".shell-project-name")).toBeVisible();
    await openWholeSnapshotGaps(page);
    const panel = page.locator(".map-selection");
    await expect(
      panel.getByRole("tab", { name: "색인하지 못한 곳" }),
    ).toHaveAttribute("aria-selected", "true");
    await expect(panel.getByRole("tabpanel")).toContainText(
      /대상을 찾지 못한 호출/,
    );
    await expectLanguage(page, "ko");

    await page.route("**/snap/invalid/manifest.json", (route) =>
      route.fulfill({ contentType: "application/json", body: "{" }),
    );
    await page.goto("/viewer/?snapshot=/snap/invalid/");
    const alert = page.getByRole("alert");
    await showOpenProblem(page);
    await expect(alert).toContainText("스냅샷 파일에 잘못된 데이터가 있습니다");
    await expect(alert).toContainText("manifest.json");
    const diagnostic = alert.locator("pre code");
    await expect(diagnostic).toBeVisible();
    const original = await diagnostic.innerText();
    expect(original).toMatch(/EOF|end of file/i);
    await alert.getByRole("button", { name: "기술 진단 복사" }).click();
    await expect(alert.getByRole("status")).toHaveText("진단을 복사했습니다.");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
      original,
    );
    await expectLanguage(page, "ko");

    await page.addInitScript(() => {
      Object.defineProperty(navigator, "clipboard", { value: undefined });
    });
    await page.reload();
    await showOpenProblem(page);
    await expect(alert).toContainText("manifest.json");
    await expect(diagnostic).toHaveText(original);
    await expect(
      alert.getByRole("button", { name: "기술 진단 복사" }),
    ).toHaveCount(0);

    await page.route("**/snap/rust-basic/entities.jsonl", async (route) => {
      const response = await route.fetch();
      const records = (await response.text()).split("\n");
      records[2] = "{";
      await route.fulfill({ response, body: records.join("\n") });
    });
    await page.goto("/viewer/?snapshot=/snap/rust-basic/");
    await showOpenProblem(page);
    await expect(alert).toContainText("entities.jsonl · 3행");
    await expect(diagnostic).toHaveText(/^entities\.jsonl:3: .+/);
  } finally {
    await context.close();
  }
});

test("selected language survives navigation back to a bookmark without lang", async ({
  page,
}) => {
  await page.goto("/viewer/?snapshot=/snap/rust-basic/");
  await showSummary(page);
  await chooseLanguage(page, "ko");
  const entries = await page.evaluate(() => history.length);
  const map = page
    .locator(".shell-rail")
    .getByRole("button", { name: /^(Map|지도)$/ });
  await page.goBack();
  await expect(map).toHaveAttribute("aria-current", "page");
  await expect(page).toHaveURL(/lang=ko/);
  expect(await page.evaluate(() => history.length)).toBe(entries);

  await chooseLanguage(page, "auto");
  await showSummary(page);
  await page.goBack();
  await expect(map).toHaveAttribute("aria-current", "page");
  expect(new URL(page.url()).searchParams.has("lang")).toBe(false);
});

test("browser default overrides an older explicit language on Back", async ({
  page,
}) => {
  await page.goto("/viewer/?snapshot=/snap/rust-basic/&lang=ko");
  await showSummary(page);
  await chooseLanguage(page, "auto");
  const entries = await page.evaluate(() => history.length);
  await page.goBack();
  await expect(
    page
      .locator(".shell-rail")
      .getByRole("button", { name: "Map", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  expect(new URL(page.url()).searchParams.has("lang")).toBe(false);
  expect(await page.evaluate(() => history.length)).toBe(entries);
});

test("both viewer headers fit at 740 by 480", async ({ page }) => {
  await page.setViewportSize({ width: 740, height: 480 });
  for (const locale of ["en", "ko"] as const) {
    await page.goto(`/viewer/?snapshot=/snap/rust-basic/&lang=${locale}`);
    await expect(page.locator(".shell-project-name")).toBeVisible();
    const header = page.locator(".shell-title");
    const fit = await header.evaluate((bar) => {
      const controls = [...bar.querySelectorAll("button")];
      return controls.every((control) => {
        const { left, right } = control.getBoundingClientRect();
        return left >= 0 && right <= innerWidth;
      });
    });
    expect(fit).toBe(true);
    if (capture)
      await page.screenshot({
        path: resolve(capture, `shell-${locale}-740.png`),
      });
  }
});

test("a multi-file package opens its declarations and dependency evidence", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/viewer/?lang=en");
  await openUrl(page, "/snap/go-flow/");
  await page
    .getByRole("button", { name: "Excludes test files", exact: true })
    .click();
  await searchDefinition(page, "example.com/goflow");
  const panel = page.locator(".map-selection");
  await panel.getByRole("tab", { name: "Definitions", exact: true }).click();
  await expect(panel.getByText("flow.go:1", { exact: true })).toBeVisible();
  await expect(
    panel.getByText("flow_test.go:1", { exact: true }),
  ).toBeVisible();
  await panel.getByText("tagged.go:3", { exact: true }).click();
  await expect(
    panel.getByRole("tab", { name: "Source", exact: true }),
  ).toHaveAttribute("aria-selected", "true");
  await panel.getByRole("tab", { name: "Incoming", exact: true }).click();
  await expect(panel).toContainText("external_test.go");
  await page
    .getByRole("button", { name: "Includes test files", exact: true })
    .click();
  await panel.getByRole("tab", { name: "Definitions", exact: true }).click();
  await expect(panel.getByText("flow_test.go:1", { exact: true })).toHaveCount(
    0,
  );
  await expect(panel.getByText("flow.go:1", { exact: true })).toBeVisible();
});
