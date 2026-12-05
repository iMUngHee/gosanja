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

async function openUrl(page: Page, url: string) {
  await page.getByLabel("Snapshot base URL").fill(url);
  await page.getByRole("button", { name: "Open URL" }).click();
}

async function openStructureDrawer(page: Page, name: string) {
  const control = page
    .getByRole("navigation", { name: "Structure panes" })
    .getByRole("button", { name, exact: true });
  if ((await control.getAttribute("aria-expanded")) !== "true")
    await control.click();
}

async function localBundle(fixture: string) {
  const folder = resolve(fixtures, fixture, "expected");
  const names = await readdir(folder);
  return names
    .filter((name) => name.endsWith(".jsonl") || name === "manifest.json")
    .map((name) => resolve(folder, name));
}

test("disabled rail reasons keep the next click on its original target", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=ko");
  await page
    .getByLabel("스냅샷 기본 URL", { exact: true })
    .fill("/snap/rust-basic/");
  await page.getByRole("button", { name: "URL 열기", exact: true }).click();
  const rail = page.locator(".app-rail");
  const links = rail.getByRole("button");
  await expect(links).toHaveCount(6);
  const overview = links.nth(0);
  const confidence = links.nth(4);
  const positions = () =>
    links.evaluateAll((buttons) =>
      buttons.map((button) => {
        const { x, y, width, height } = button.getBoundingClientRect();
        return { x, y, width, height };
      }),
    );
  const original = await positions();
  for (const [index, description] of [
    [2, "이 버전에는 순환 분석 화면이 없습니다."],
    [3, "이 버전에는 규칙 검사 화면이 없습니다."],
  ] as const) {
    const disabled = links.nth(index);
    await expect(disabled).toBeDisabled();
    await expect(disabled).toHaveAccessibleDescription(description);
    if (index === 2) await disabled.hover();
    else {
      await links.nth(2).focus();
      await page.keyboard.press("Tab");
      await expect(disabled).toBeFocused();
    }
    const reasonId = await disabled.getAttribute("aria-describedby");
    const reason = page.locator("#" + reasonId);
    await expect(reason).toBeVisible();
    expect(await positions()).toEqual(original);
    expect(
      await rail.evaluate(
        (element) => element.scrollWidth - element.clientWidth,
      ),
    ).toBeLessThanOrEqual(1);
    const { x, y, width, height } = original[4];
    await page.mouse.click(x + width / 2, y + height / 2);
    await expect(confidence).toHaveAttribute("aria-current", "page");
    await overview.click();
  }
});

test("the compact rail fits and navigates the English snapshot screens", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=en");
  await openUrl(page, "/snap/rust-basic/");
  const rail = page.locator(".app-rail");
  for (const name of ["Overview", "Confidence", "Structure", "Overview"]) {
    const entry = rail.getByRole("button", { name, exact: true });
    await entry.click();
    await expect(entry).toHaveAttribute("aria-current", "page");
    expect(
      await rail.evaluate(
        (element) => element.scrollWidth - element.clientWidth,
      ),
    ).toBeLessThanOrEqual(1);
    if (name === "Structure") {
      await expect(
        page
          .getByRole("region", { name: "Structure map", exact: true })
          .getByLabel("Structure map", { exact: true }),
      ).toBeVisible();
      await expect(
        rail.getByRole("button", { name: "Cycles" }),
      ).toHaveAccessibleDescription("This version has no Cycles screen.");
      await expect(
        rail.getByRole("button", { name: "Rules" }),
      ).toHaveAccessibleDescription("This version has no Rules screen.");
    }
    const labelLines = await entry.locator(".nav-label").evaluate((label) => {
      const range = document.createRange();
      range.selectNodeContents(label);
      return range.getClientRects().length;
    });
    expect(labelLines).toBe(1);
  }
});

test("opening the Overview drawer keeps tile labels and counts on one line", async ({
  page,
}) => {
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/");
  await openUrl(page, "/snap/ts-flow/");
  const files = page.getByRole("list", { name: "Project files and folders" });
  await files.getByRole("button", { name: "src", exact: true }).click();
  await expect(
    page.getByRole("region", { name: "Selection details" }),
  ).toBeVisible();
  for (const width of [740, 1001]) {
    await page.setViewportSize({ width, height: 480 });
    const text = page.locator(".dashboard-tiles .tile :is(strong, data)");
    await expect(text).toHaveCount(8);
    const wrapped = await text.evaluateAll((labels) =>
      labels.flatMap((label) => {
        const range = document.createRange();
        range.selectNodeContents(label);
        const tile = label.closest(".tile")!.getBoundingClientRect();
        const rects = Array.from(range.getClientRects());
        return rects.length === 1 && rects[0].right <= tile.right - 1
          ? []
          : [label.textContent];
      }),
    );
    expect(wrapped).toEqual([]);
  }
  await page.getByRole("button", { name: "Close details" }).click();
  await expect(
    page.getByRole("region", { name: "Selection details" }),
  ).toHaveCount(0);
});

test("a Korean Overview drawer keeps the gap note text and path together", async ({
  page,
}) => {
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/?lang=ko");
  await page
    .getByLabel("스냅샷 기본 URL", { exact: true })
    .fill("/snap/ts-flow/");
  await page.getByRole("button", { name: "URL 열기", exact: true }).click();
  await page
    .locator(".dashboard")
    .getByRole("button", { name: "src", exact: true })
    .click();
  const coverage = page.locator(".dashboard-layout .detail-panel .coverage");
  await coverage.locator("summary").click();
  const note = coverage.locator("li").filter({ hasText: "src/Badge.svelte" });
  await expect(note).toHaveText(
    "skipped-file · src/Badge.svelte · 계층이 처리하지 못한 파일을 보고함",
  );
  expect(await note.locator(".source-path > span").allTextContents()).toEqual([
    "src/",
    "Badge.svelte",
  ]);
});

test("Confidence shows complete open-call titles without horizontal scrolling", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/");
  await openUrl(page, "/snap/ts-flow/");
  await page.getByRole("button", { name: "Confidence", exact: true }).click();
  await page.getByRole("checkbox", { name: "Include tests" }).uncheck();
  await page.getByRole("button", { name: "Open recorded gaps" }).click();
  const details = page.getByRole("region", { name: "Selection details" });
  const title = details
    .getByText("A reported call could not be matched to a reference", {
      exact: true,
    })
    .first();
  await expect(title).toBeVisible();
  const lines = await title.evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    return range.getClientRects().length;
  });
  expect(lines).toBeGreaterThan(1);
  const clipped = await details
    .getByRole("list", { name: "Recorded results" })
    .evaluate((list) => {
      const panel = list.closest(".detail-panel")!;
      return [
        panel,
        list,
        ...list.querySelectorAll(".identifier, .source-path"),
      ]
        .filter((element) => element.scrollWidth > element.clientWidth + 1)
        .map((element) => element.className);
    });
  expect(clipped).toEqual([]);
});

test("Confidence gives the gaps panel most of the width or height", async ({
  page,
}) => {
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/");
  await openUrl(page, "/snap/ts-flow/");
  await page.getByRole("button", { name: "Confidence", exact: true }).click();
  await page.getByRole("button", { name: "Open recorded gaps" }).click();
  const scope = page.getByRole("region", { name: "Confidence", exact: true });
  const gaps = page.getByRole("region", { name: "Selection details" });
  await expect(
    gaps.getByRole("list", { name: "Recorded results" }),
  ).toBeVisible();
  const wideScope = (await scope.boundingBox())!;
  const wideGaps = (await gaps.boundingBox())!;
  expect(wideGaps.x).toBeGreaterThanOrEqual(wideScope.x + wideScope.width);
  expect(wideGaps.width).toBeGreaterThanOrEqual(wideScope.width * 1.8);
  await page.setViewportSize({ width: 390, height: 844 });
  const narrowScope = (await scope.boundingBox())!;
  const narrowGaps = (await gaps.boundingBox())!;
  expect(narrowGaps.y).toBeGreaterThanOrEqual(
    narrowScope.y + narrowScope.height,
  );
  expect(narrowGaps.height).toBeGreaterThan(narrowScope.height);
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  const overview = await page.locator(".widget-rows").innerText();
  await page.getByRole("button", { name: "Open another" }).click();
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
  await page.locator(".drop-zone").dispatchEvent("drop", { dataTransfer });
  await expect(page.locator(".widget-rows")).toHaveText(overview, {
    useInnerText: true,
  });
  await page.getByRole("button", { name: "Open another" }).click();
  await openUrl(page, "/snap/rust-basic");
  await expect(page.locator(".widget-rows")).toHaveText(overview, {
    useInnerText: true,
  });
  for (const fixture of ["go-basic", "ts-basic"]) {
    await page.getByRole("button", { name: "Open another" }).click();
    await openUrl(page, fixtureOrigin + "/snap/" + fixture);
    await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
    await expect(
      page
        .getByRole("combobox", { name: "Switch snapshot" })
        .locator("option:checked"),
    ).toHaveText(fixture);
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
  await expect(page.getByRole("alert")).toContainText("files.jsonl");
  await openUrl(page, fixtureOrigin + "/denied/rust-basic/");
  await expect(page.getByRole("alert")).toContainText("allowed origin");
  await openUrl(page, "/snap/missing/");
  await expect(page.getByRole("alert")).toContainText("HTTP 404");
  await openUrl(page, "/slow/rust-basic/");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await openUrl(page, "/snap/ts-basic/");
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await expect(
    page
      .getByRole("combobox", { name: "Switch snapshot" })
      .locator("option:checked"),
  ).toHaveText("ts-basic");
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
  await expect(page.getByLabel("Snapshot base URL")).toHaveValue(remote);
  await expect(page.getByRole("status")).toContainText("different site");
  await expect(page.getByRole("button", { name: "Open URL" })).toBeEnabled();
  expect(requests).toEqual([]);
  await page.getByRole("button", { name: "Open URL" }).click();
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  expect(requests).toContain(remote + "manifest.json");

  await page.evaluate(() =>
    window.dispatchEvent(new Event("test-close-worker")),
  );
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await expect(
    page.getByText(
      "The snapshot worker could not start or ran out of resources. Try another input.",
    ),
  ).toBeVisible();
});

async function openRenderOriginal(page: Page) {
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox").fill("render");
  await page.getByRole("searchbox").press("Enter");
  await page
    .getByRole("button", { name: "render", exact: true })
    .first()
    .click();
  await page
    .getByRole("button", { name: "Definition name", exact: true })
    .click();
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  expect(spans).not.toHaveLength(0);
  const sourceReads = () =>
    spans.filter(([start, end]) =>
      payloads.some(([left, right]) => start < right && left < end),
    );
  expect(sourceReads()).toEqual([]);
  await openRenderOriginal(page);
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark")).toHaveText("render");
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  if (capture)
    await page.screenshot({
      path: resolve(capture, "browse-wide.png"),
      fullPage: true,
    });
  const tree = page.getByRole("list", { name: "Project files and folders" });
  await expect(tree).toContainText("2 files · 9 definitions · 0 gaps");
  await tree.getByRole("button", { name: "src", exact: true }).click();
  await expect(
    page.getByRole("region", { name: "Selection details" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Close details" }).click();
  await page.getByRole("button", { name: "Open structure" }).click();
  await openStructureDrawer(page, "Map properties");
  const summary = page.getByRole("list", { name: "Directory summary" });
  await summary.getByRole("button", { name: "src", exact: true }).click();
  await openStructureDrawer(page, "Map properties");
  await summary
    .getByRole("button", { name: entity.def.file, exact: true })
    .click();
  await openStructureDrawer(page, "Details");
  await expect(
    page.getByRole("heading", { name: "Definitions in file" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: entity.name, exact: true }),
  ).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox").fill(entity.name);
  await page.getByRole("searchbox").press("Enter");
  await expect(page.getByRole("heading", { name: "Search" })).toBeFocused();
  await page
    .getByRole("button", { name: entity.name, exact: true })
    .first()
    .press("Enter");
  await expect(
    page.getByRole("heading", { name: entity.name, exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Outgoing relationships" }).click();
  await expect(
    page.getByRole("heading", { name: "Outgoing relationships" }),
  ).toBeVisible();
  if (await page.getByRole("list", { name: "Recorded results" }).count()) {
    await page
      .getByRole("list", { name: "Recorded results" })
      .getByRole("button")
      .first()
      .click();
    await expect(
      page.getByRole("heading", { name: "Relationship sites" }),
    ).toBeVisible();
    await page.getByRole("button", { name: "Back" }).click();
  }
  await page.getByRole("button", { name: "Back" }).click();
  await expect(
    page.getByRole("button", { name: "Outgoing relationships" }),
  ).toBeFocused();
  await page
    .getByRole("button", { name: "Definition name", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { name: entity.name, exact: true }),
  ).toBeVisible();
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
  await expect(page.locator(".structure-canvas")).toBeInViewport({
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
  await page.getByRole("button", { name: "Back" }).click();
  await expect(
    page.getByRole("button", { name: "Definition name", exact: true }),
  ).toBeFocused();
  await page
    .getByRole("button", { name: "Definition body", exact: true })
    .click();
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

test("target, test filters, external uses and gaps stay navigable", async ({
  page,
}) => {
  await page.goto("/viewer/");
  await openUrl(page, "/snap/go-flow/");
  const tiles = page.getByLabel("Snapshot summary");
  await expect(tiles).toBeVisible();
  const relations = tiles.locator(".tile").filter({ hasText: "Relationships" });
  const recordedRelations = Number(
    (await relations.locator("data").getAttribute("value")) ?? 0,
  );
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await openStructureDrawer(page, "File tree");
  const nav = page.getByRole("navigation", { name: "Browse snapshot" });
  await nav.getByRole("button", { name: "Files", exact: true }).click();
  await openStructureDrawer(page, "Details");
  await page.getByRole("button", { name: "List all indexed files" }).click();
  const summary = page.getByRole("list", { name: "Recorded results" });
  await expect(
    summary.getByRole("button", { name: "flow_test.go", exact: true }),
  ).toBeVisible();
  await page.getByLabel("Include tests").uncheck();
  await expect(page.getByText("excluded by browse filters")).toContainText(
    "2 excluded",
  );
  await expect(
    summary.getByRole("button", { name: "flow_test.go", exact: true }),
  ).toHaveCount(0);
  await expect(page.getByText("2 files hidden", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Overview", exact: true }).click();
  await expect(relations).toContainText("excluded");
  expect(
    Number(await relations.locator("data").getAttribute("value")),
  ).toBeLessThan(recordedRelations);
  const gaps = tiles.getByRole("button", { name: /Recorded gaps/ });
  const visibleGaps = await gaps.locator("data").getAttribute("value");
  expect(visibleGaps).toBeTruthy();
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await openStructureDrawer(page, "File tree");
  await nav.getByRole("button", { name: "Gaps", exact: true }).click();
  await expect(page.locator(".result-count")).toContainText(
    visibleGaps + " results",
  );
  await expect(page.locator(".result-count")).toContainText(
    "excluded by browse filters",
  );

  const search = page.getByRole("searchbox", { name: "Search definitions" });
  await page.keyboard.press("Control+k");
  await search.fill("TestFlow");
  await search.press("Enter");
  await expect(page.locator(".result-count")).toContainText(
    "0 results · 1 excluded",
  );
  await page.keyboard.press("Control+k");
  await search.fill("Flow");
  await search.press("Enter");
  const results = page.getByRole("list", { name: "Recorded results" });
  await results.getByRole("button", { name: "Flow", exact: true }).click();
  await page.getByRole("button", { name: "Incoming relationships" }).click();
  await expect(page.locator(".result-count")).toContainText(
    "excluded by browse filters",
  );
  await expect(results.getByRole("button", { name: /TestFlow/ })).toHaveCount(
    0,
  );
  await page.getByLabel("Include tests").check();
  await openStructureDrawer(page, "File tree");
  await nav.getByRole("button", { name: "Files", exact: true }).click();
  await openStructureDrawer(page, "Map properties");
  await expect(
    page
      .getByRole("list", { name: "Directory summary" })
      .getByRole("button", { name: "flow_test.go", exact: true }),
  ).toBeVisible();

  await openStructureDrawer(page, "File tree");
  await nav.getByRole("button", { name: "Targets", exact: true }).click();
  await page
    .getByRole("button", { name: "example.com/goflow/meter", exact: true })
    .click();
  await expect(
    page.getByText("Target: example.com/goflow/meter", { exact: true }),
  ).toBeVisible();
  await nav.getByRole("button", { name: "Externals", exact: true }).click();
  const external = page
    .getByRole("list", { name: "Recorded results" })
    .getByRole("button")
    .first();
  const name = await external.innerText();
  await external.click();
  await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
  await nav.getByRole("button", { name: "Gaps", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Gaps", exact: true }),
  ).toBeVisible();
  await expect(
    page
      .getByRole("list", { name: "Recorded results" })
      .getByRole("listitem")
      .first(),
  ).toBeVisible();
  await page.emulateMedia({ forcedColors: "active" });
  const confidence = page.getByRole("button", {
    name: "Confidence",
    exact: true,
  });
  await confidence.click();
  await expect(confidence).toHaveAttribute("aria-current", "page");
  await expect(
    page.getByRole("heading", { name: "Indexed scopes and layers" }),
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox").fill("render");
  await page.getByRole("searchbox").press("Enter");
  await page.getByRole("button", { name: "render", exact: true }).click();
  await page
    .getByRole("button", { name: "Definition name", exact: true })
    .click();
  await page.getByLabel("Attach source file", { exact: true }).setInputFiles({
    name: "views.rs",
    mimeType: "text/plain",
    buffer: source,
  });
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark")).toHaveText("render");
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
    ["demo.go", "package demo\nconst value = 1\n"],
    ["demo.js", "const value = 'js';\n"],
    ["demo.rs", "pub const VALUE: i32 = 1;\n"],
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await openStructureDrawer(page, "File tree");
  const panel = page.getByRole("region", { name: "File tree" });
  for (const [name, source] of probes) {
    await panel.getByRole("button", { name, exact: true }).click();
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
      await page.getByRole("combobox", { name: "Theme" }).selectOption(theme);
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
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Compare", exact: true }),
  ).toBeEnabled();
  await page.keyboard.press("Control+k");
  const search = page.getByRole("searchbox");
  await expect(search).toBeFocused();
  await search.fill("crate");
  await search.press("Enter");
  const results = page.getByRole("list", { name: "Recorded results" });
  const match = results
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "crate", exact: true }) });
  await expect(match.locator(".kind-badge")).toHaveText("module");
  await expect(match).toContainText("src/lib.rs");
  await match.getByRole("button", { name: "crate", exact: true }).click();
  await page.getByRole("button", { name: "Outgoing relationships" }).click();
  const sourceEvidence = page.getByRole("region", { name: "Source evidence" });
  await expect(sourceEvidence).toContainText("src/lib.rs");
  await expect(sourceEvidence).toContainText("Choose the project folder");
  await results
    .getByRole("button", {
      name: "crate → views",
      exact: true,
    })
    .click();
  const controls = page.getByRole("navigation", {
    name: "Relationship evidence",
  });
  await expect(controls).toContainText(/1 \/ [3-9][0-9]*/);
  await openStructureDrawer(page, "File tree");
  const tree = page.getByRole("list", { name: "Directory children" });
  await expect(
    tree.getByRole("button", { name: "lib.rs", exact: true }),
  ).toHaveAttribute("aria-current", "location");
  await openStructureDrawer(page, "Details");
  await page
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles({ name: "lib.rs", mimeType: "text/plain", buffer: library });
  await expect(page.locator(".source-code mark.reference")).toHaveText("views");
  const preview = results.locator(".site-preview").first();
  await expect(preview.locator("mark")).toHaveText("views");
  await expect.poll(() => preview.textContent()).toBe(line);
  await expect
    .poll(() => preview.evaluate((box) => box.scrollLeft))
    .toBeGreaterThan(0);
  const visible = await preview.evaluate((box) => {
    const token = box.querySelector("mark")!.getBoundingClientRect();
    const viewport = box.getBoundingClientRect();
    return token.left >= viewport.left && token.right <= viewport.right;
  });
  expect(visible).toBe(true);
  await expect(results.locator(".site-preview-frame").first()).toHaveClass(
    /clips-start.*clips-end/,
  );
  const source = page.locator("section.source");
  const revision = await source.getAttribute("data-source-revision");
  if (!revision) throw new Error("Verified source has no attachment revision");
  const wrap = page.getByRole("checkbox", { name: "Wrap lines" });
  await expect(wrap).not.toBeChecked();
  await wrap.check();
  await expect(page.locator(".source-code code").first()).toHaveCSS(
    "white-space",
    "pre-wrap",
  );
  await expect(page.locator(".source-code code").first()).toHaveCSS(
    "font-variant-ligatures",
    "none",
  );
  await page.getByLabel("Find in source").fill("render");
  await page.getByRole("button", { name: "Next match" }).click();
  await page.getByRole("button", { name: "Select and copy source" }).click();
  const nextSite = controls.getByRole("button", { name: "Next site" });
  const initialHistory = await page.evaluate(() => history.length);
  await nextSite.click();
  await expect(controls).toContainText(/2 \/ [3-9][0-9]*/);
  await expect(nextSite).toBeFocused();
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(source).toHaveAttribute("data-source-revision", revision);
  await expect(page.getByLabel("Find in source")).toHaveValue("render");
  const selected = await page
    .getByRole("textbox", { name: "Full verified source" })
    .evaluate((field: HTMLTextAreaElement) =>
      field.value.slice(field.selectionStart, field.selectionEnd),
    );
  expect(selected).toBe("render");
  await expect(
    page
      .getByRole("region", { name: "Source evidence" })
      .getByText("src/lib.rs:5:9", { exact: true }),
  ).toBeVisible();
  await expect(results.locator('[aria-current="location"]')).toContainText(
    "src/lib.rs:5:9",
  );
  await page.getByRole("button", { name: "Show highlighted source" }).click();
  await nextSite.click();
  await expect(controls).toContainText("3 / 3");
  await expect(page.locator(".source-code mark.reference")).toHaveText(
    "render",
  );
  await controls.getByRole("button", { name: "Previous site" }).click();
  await controls.getByRole("button", { name: "Previous site" }).click();
  await expect(controls).toContainText(/1 \/ [3-9][0-9]*/);
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  if (capture) {
    await page.screenshot({
      path: resolve(capture, "reference-wide.png"),
      fullPage: true,
    });
    await page.setViewportSize({ width: 360, height: 800 });
    await page.emulateMedia({ forcedColors: "active" });
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(360);
    await page.screenshot({
      path: resolve(capture, "reference-forced-colors.png"),
      fullPage: true,
    });
    await page.setViewportSize({ width: 1280, height: 720 });
    await page.emulateMedia({ forcedColors: "none" });
  }
  await nextSite.click();
  await expect(controls).toContainText("2 / 3");
  await nextSite.click();
  await expect(controls).toContainText("3 / 3");
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Outgoing relationships" }),
  ).toBeVisible();
  await expect(
    results.getByRole("button", { name: "crate → views", exact: true }),
  ).toBeFocused();
  await expect(sourceEvidence).toContainText("src/lib.rs");
  expect(await page.evaluate(() => history.length)).toBe(initialHistory + 1);
  await page.reload();
  await expect(
    sourceEvidence.getByRole("button", { name: "Back", exact: true }),
  ).toBeVisible();
  await openStructureDrawer(page, "File tree");
  await tree.getByRole("button", { name: "views.rs", exact: true }).click();
  await openStructureDrawer(page, "Details");
  await expect(
    page.getByRole("heading", { name: "src/views.rs", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("SHA-256 verified")).toHaveCount(0);
});

test("opening the first snapshot creates a browser entry and restores the chooser on Back", async ({
  page,
}) => {
  await page.goto("/viewer/");
  await openUrl(page, "/snap/rust-basic/");
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await page.goBack();
  await expect(page.getByLabel("Snapshot base URL")).toBeVisible();
  await page.goForward();
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await page.getByRole("button", { name: "Open another" }).click();
  await page
    .getByLabel("Choose snapshot folder")
    .setInputFiles(resolve(fixtures, "rust-basic", "expected"));
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await page.goBack();
  await expect(page.getByLabel("Snapshot base URL")).toBeVisible();
  await page.goForward();
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
});

test("browser history restores the correct snapshots after reloading two inputs", async ({
  page,
}) => {
  await page.goto("/viewer/");
  const picker = page.getByRole("combobox", { name: "Switch snapshot" });
  const selected = picker.locator("option:checked");
  await openUrl(page, "/snap/rust-basic/");
  await expect(selected).toHaveText("rust-basic");
  await page.getByRole("button", { name: "Open another" }).click();
  await openUrl(page, "/snap/ts-basic/");
  await expect(selected).toHaveText("ts-basic");
  await page.reload();
  await expect(selected).toHaveText("ts-basic");
  await page.goBack();
  await expect(page.getByLabel("Snapshot base URL")).toBeVisible();
  await page.goBack();
  await expect(selected).toHaveText("rust-basic");
  expect(new URL(page.url()).searchParams.get("snapshot")).toContain(
    "/snap/rust-basic/",
  );
  await page.goForward();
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
      key: "cargo:demo:" + name + "().",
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
  await page.getByRole("button", { name: "Open structure" }).click();
  await openStructureDrawer(page, "Map properties");
  const summary = page.getByRole("list", { name: "Directory summary" });
  await summary.getByRole("button", { name: "src", exact: true }).click();
  await openStructureDrawer(page, "Map properties");
  await summary
    .getByRole("button", { name: "src/views.rs", exact: true })
    .click();
  await openStructureDrawer(page, "Details");
  const list = page.getByRole("region", { name: "Definitions in file" });
  await expect(list.getByRole("listitem")).toHaveCount(50);
  await expect(list.getByRole("button").first()).toHaveText("sample110");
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
  await list.getByRole("button").last().click();
  await expect(
    page.getByRole("button", { name: "Definition name" }),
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
  await expect(page.getByRole("main")).toBeFocused();
  await page.getByRole("combobox", { name: "Theme" }).selectOption("Dracula");
  await page.keyboard.press("Control+k");
  const find = page.getByRole("searchbox");
  await find.fill("render");
  await find.press("Enter");
  await page.getByRole("button", { name: "render", exact: true }).click();
  await expect(
    page.getByRole("region", { name: "Definitions in file" }),
  ).toHaveCount(0);
  await page.getByRole("button", { name: "Definition body" }).click();
  const sourceFolder = page.getByLabel("Choose source folder", { exact: true });
  const sourceEvidence = page.getByRole("region", { name: "Source evidence" });
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();
  await page.goBack();
  await expect(
    sourceEvidence.getByText("src/views.rs:3:8", { exact: true }),
  ).toBeVisible();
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
  await openStructureDrawer(page, "File tree");
  const tree = page.getByRole("list", { name: "Directory children" });
  await tree.getByRole("button", { name: "lib.rs", exact: true }).click();
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.getByLabel("Verified source text")).toContainText(
    "pub mod views",
  );
  await expect(
    sourceEvidence.getByText("5 lines", { exact: true }),
  ).toBeVisible();
  await expect(sourceEvidence.locator('[data-line="5"]')).toHaveCount(0);
  await page.getByRole("button", { name: "Back", exact: true }).click();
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
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "Dracula");
  await expect(page.getByText("SHA-256 verified")).toHaveCount(0);

  await page.getByRole("button", { name: "Open another" }).click();
  await page.getByRole("button", { name: "Return to snapshot" }).click();
  await expect(
    sourceEvidence.getByText("src/views.rs:3:1", { exact: true }),
  ).toBeVisible();

  await page.getByRole("button", { name: "Open another" }).click();
  await openUrl(page, "/snap/ts-basic/");
  const switcher = page.getByRole("combobox", { name: "Switch snapshot" });
  await expect(switcher.getByRole("option")).toHaveCount(2);
  await switcher.selectOption({ label: "rust-basic" });
  await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  await expect
    .poll(() => new URL(page.url()).searchParams.get("snapshot"))
    .toContain("/snap/rust-basic/");

  await page.getByRole("button", { name: "Open another" }).click();
  const local = resolve(fixtures, "rust-basic", "expected");
  await chooser.setInputFiles(local);
  await expect(page.getByRole("main")).toBeFocused();
  await page.keyboard.press("Control+k");
  await find.fill("render");
  await find.press("Enter");
  await page.getByRole("button", { name: "render", exact: true }).click();
  await page.getByRole("button", { name: "Definition body" }).click();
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
      "Overview",
      "Structure",
      "Confidence",
      "Switch snapshot",
      "Language",
      "Include tests",
      "File tree",
      "Browse snapshot",
      "Recorded files",
      "Recorded definitions",
      "Recorded gaps",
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
      const picker = page.getByRole("combobox", {
        name: ko ? "화면 언어" : "Language",
      });
      await expect(picker).toHaveValue("auto");
      await expect(picker.locator('option[value="en"]')).toHaveText("English");
      await expect(picker.locator('option[value="ko"]')).toHaveText("한국어");
      await expect(
        page.getByRole("heading", {
          name: ko ? "스냅샷 열기" : "Open a snapshot",
        }),
      ).toBeVisible();
      await expectLanguage(page, locale);
      const address = page.getByLabel(
        ko ? "스냅샷 기본 URL" : "Snapshot base URL",
      );
      const open = page.getByRole("button", {
        name: ko ? "URL 열기" : "Open URL",
        exact: true,
      });
      await address.fill("/snap/missing/");
      await open.click();
      await expect(page.getByRole("alert")).toContainText(
        ko ? "HTTP 404 상태" : "HTTP 404",
      );
      await expectLanguage(page, locale);
      await address.fill("/snap/rust-basic/");
      await open.click();
      await expect(
        page.getByRole("heading", {
          name: ko ? "개요" : "Overview",
          exact: true,
        }),
      ).toBeVisible();
      await expect(
        page.getByText(ko ? "기록된 근거 공백" : "Recorded gaps", {
          exact: true,
        }),
      ).toBeVisible();
      await expectLanguage(page, locale);
      if (capture)
        await page.screenshot({
          path: resolve(capture, `language-${locale}-overview.png`),
        });

      await page.keyboard.press("Control+k");
      const search = page.getByRole("searchbox", {
        name: ko ? "정의 검색" : "Search definitions",
      });
      await search.fill("render");
      await search.press("Enter");
      const results = page.getByRole("list", {
        name: ko ? "기록된 결과" : "Recorded results",
      });
      await results
        .getByRole("button", { name: "render", exact: true })
        .click();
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
      await picker.focus();
      await picker.press(ko ? "ArrowDown" : "End");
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
      await page
        .getByRole("combobox", { name: ko ? "Language" : "화면 언어" })
        .selectOption("auto");
      await expectLanguage(page, locale);
      expect(new URL(page.url()).searchParams.get("lang")).toBeNull();
      expect(
        await page.evaluate(() => [localStorage.length, sessionStorage.length]),
      ).toEqual([0, 0]);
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
    await expect(
      page.getByRole("heading", { name: "개요", exact: true }),
    ).toBeVisible();
    await page.getByRole("button", { name: "구조도", exact: true }).click();
    await page.getByRole("button", { name: "파일 트리", exact: true }).click();
    await page
      .getByRole("navigation", { name: "스냅샷 탐색" })
      .getByRole("button", { name: "근거 공백", exact: true })
      .click();
    const listed = page.getByRole("list", { name: "기록된 결과" });
    const gap = listed
      .getByText("unattributed-references", { exact: true })
      .first();
    await expect(gap).toHaveAttribute(
      "title",
      /참조를 감싸는 정의를 찾지 못함/,
    );
    await expectLanguage(page, "ko");

    await page.route("**/snap/invalid/manifest.json", (route) =>
      route.fulfill({ contentType: "application/json", body: "{" }),
    );
    await page.goto("/viewer/?snapshot=/snap/invalid/");
    const alert = page.getByRole("alert");
    await expect(alert).toContainText("스냅샷 파일에 잘못된 데이터가 있습니다");
    await expect(alert).toContainText("manifest.json");
    const diagnostic = alert.locator("pre code");
    await expect(diagnostic).toBeHidden();
    await alert.getByText("기술 진단", { exact: true }).click();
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
    await expect(alert).toContainText("manifest.json");
    await alert.getByText("기술 진단", { exact: true }).click();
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
    await expect(alert).toContainText("entities.jsonl · 3행");
    await alert.getByText("기술 진단", { exact: true }).click();
    await expect(diagnostic).toHaveText(/^entities\.jsonl:3: .+/);
  } finally {
    await context.close();
  }
});

test("selected language survives navigation back to a bookmark without lang", async ({
  page,
}) => {
  await page.goto("/viewer/?snapshot=/snap/rust-basic/");
  const structure = page.getByRole("button", {
    name: "Structure",
    exact: true,
  });
  await structure.click();
  await page.getByRole("combobox", { name: "Language" }).selectOption("ko");
  const entries = await page.evaluate(() => history.length);
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "개요", exact: true }),
  ).toBeVisible();
  await expect(page).toHaveURL(/lang=ko/);
  expect(await page.evaluate(() => history.length)).toBe(entries);

  await page.getByRole("combobox", { name: "화면 언어" }).selectOption("auto");
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Overview", exact: true }),
  ).toBeVisible();
  expect(new URL(page.url()).searchParams.has("lang")).toBe(false);
});

test("browser default overrides an older explicit language on Back", async ({
  page,
}) => {
  await page.goto("/viewer/?snapshot=/snap/rust-basic/&lang=ko");
  await page.getByRole("button", { name: "구조도", exact: true }).click();
  await page.getByRole("combobox", { name: "화면 언어" }).selectOption("auto");
  const entries = await page.evaluate(() => history.length);
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Overview", exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("combobox", { name: "Language" })).toHaveValue(
    "auto",
  );
  expect(new URL(page.url()).searchParams.has("lang")).toBe(false);
  expect(await page.evaluate(() => history.length)).toBe(entries);
});

test("both viewer headers fit at 740 by 480", async ({ page }) => {
  await page.setViewportSize({ width: 740, height: 480 });
  for (const locale of ["en", "ko"] as const) {
    await page.goto(`/viewer/?snapshot=/snap/rust-basic/&lang=${locale}`);
    await expect(
      page.getByRole("combobox", {
        name: locale === "en" ? "Language" : "화면 언어",
      }),
    ).toBeVisible();
    const header = page.locator(".app-bar");
    const fit = await header.evaluate((bar) => {
      const controls = [...bar.querySelectorAll("button, select, label")];
      return controls.every((control) => {
        const { left, right } = control.getBoundingClientRect();
        return left >= 0 && right <= innerWidth;
      });
    });
    expect(fit).toBe(true);
    if (capture) {
      await page.screenshot({
        path: resolve(capture, `overview-${locale}-740.png`),
      });
    }
  }
});
