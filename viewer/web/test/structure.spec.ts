import { expect, test, type Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { env } from "node:process";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { readFile } from "node:fs/promises";
import {
  openSnapshotUrl,
  controlWorker,
  observeCard,
  cardPoint,
  openWholeSnapshotGaps,
  openGapKind,
  searchDefinition,
  showSummary,
} from "./shell-controls.ts";

const fixtures =
  env.GOSANJA_FIXTURES ??
  fileURLToPath(new URL("../../../fixtures", import.meta.url));
const canvas = (page: Page) =>
  page.locator(".compound-map-surface canvas[data-ready]");
const scopeBar = (page: Page) => page.locator(".map-navigation");
const panel = (page: Page) => page.locator(".map-selection");
const explorer = (page: Page) =>
  page.getByRole("treegrid", { name: "Explorer" });
const mapRows = (page: Page) => page.locator(".map-accessible-items");
const source = (page: Page) =>
  page.getByRole("region", { name: "Source evidence" });

async function openMap(
  page: Page,
  directory = "",
  fixture = "rust-basic",
  expanded?: string[],
) {
  const scope = directory
    ? { kind: "directory", path: directory }
    : { kind: "snapshot" };
  const query = new URLSearchParams({
    lang: "en",
    snapshot: "/snap/" + fixture + "/",
    view: JSON.stringify({
      section: "Structure",
      directory,
      route: { kind: "files", directory },
      offset: 0,
      map: {
        scope,
        expanded: expanded?.map((path) => ({ kind: "directory", path })),
      },
    }),
  });
  await page.goto("/viewer/?" + query.toString());
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
}

async function pick(page: Page, name: string | RegExp) {
  const choice = mapRows(page).getByRole("button", {
    name,
    exact: typeof name === "string",
  });
  await choice.focus();
  await choice.press("Enter");
}

function address(page: Page) {
  return JSON.parse(new URL(page.url()).searchParams.get("view") ?? "{}");
}

async function openLargeFolderFixture(
  page: Page,
  fromAddress = false,
  hideTests = false,
  selectedFile?: string,
) {
  const direct = Array.from({ length: 92 }, (_, index) => {
    const suffix = "x".repeat(index % 33);
    const testSuffix = index % 8 === 0 ? ".test" : "";
    return `wide/card_${String(index).padStart(2, "0")}${suffix}${testSuffix}.rs`;
  });
  const nested = Array.from({ length: 93 }, (_, index) => {
    const directory = index % 4;
    return `wide/group_${directory}/child_${String(index).padStart(2, "0")}.rs`;
  });
  const paths = [...direct, ...nested].sort();
  const key = (path: string) => `fixture:${path}`;
  const sha256 = createHash("sha256").update("x\n").digest("hex");
  const rows = (values: object[]) =>
    values.map((value) => JSON.stringify(value)).join("\n") + "\n";
  const files = rows(
    paths.map((path) => ({
      path,
      language: "rust",
      bytes: 2,
      lines: 1,
      sha256,
      test: path.endsWith(".test.rs") ? "file" : undefined,
    })),
  );
  const entities = rows(
    paths.map((path) => ({
      key: key(path),
      kind: "rust:function",
      role: "callable",
      name: "x",
      def: { file: path, name: [0, 0, 0, 1] },
      src: "fixture",
    })),
  );
  const edges = direct.flatMap((path, index) =>
    [
      direct[index + 1],
      index % 7 === 0 ? direct[index + 11] : undefined,
      index % 9 === 0 ? nested[index] : undefined,
    ].flatMap((target) =>
      target
        ? [
            {
              from: key(path),
              to: key(target),
              rel: "ref",
              roles: ["read"],
              sites: [[path, 0, 0, 0, 1]],
              src: "fixture",
            },
          ]
        : [],
    ),
  );
  const manifest = JSON.parse(
    await readFile(
      resolve(fixtures, "rust-basic/expected/manifest.json"),
      "utf8",
    ),
  );
  manifest.project.name = "wide-directory-fixture";
  manifest.scopes[0].layers.build = "present";
  manifest.counts = {
    files: paths.length,
    entities: paths.length,
    externals: 0,
    relations: edges.length,
    syntax: 0,
    gaps: 0,
    targets: 0,
    dropped_local_references: 0,
  };
  const tables = new Map([
    ["manifest.json", JSON.stringify(manifest)],
    ["files.jsonl", files],
    ["entities.jsonl", entities],
    ["relations.jsonl", rows(edges)],
  ]);
  await page.route(/\/snap\/large-folder\/[^/]+$/, async (route) => {
    const name = new URL(route.request().url()).pathname.split("/").at(-1);
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: tables.get(name ?? "") ?? "",
    });
  });
  const directory = fromAddress ? "wide" : "";
  const query = new URLSearchParams({
    lang: "en",
    snapshot: "/snap/large-folder/",
    view: JSON.stringify({
      section: "Structure",
      directory,
      route: { kind: "files", directory },
      offset: 0,
      hideTests,
      map: {
        selection: selectedFile
          ? { kind: "file", path: selectedFile }
          : undefined,
        scope: fromAddress
          ? { kind: "directory", path: directory }
          : { kind: "snapshot" },
      },
    }),
  });
  await page.goto("/viewer/?" + query.toString());
  if (!fromAddress) {
    await expect(canvas(page)).toHaveAttribute("data-ready", "true");
    await pick(page, "wide");
    await scopeBar(page).getByRole("button", { name: "Enter scope" }).click();
  }
}

test.use({ viewport: { width: 1600, height: 1000 } });

test("Structure clears selection on empty click and Escape but keeps it after panning", async ({
  page,
}) => {
  await openMap(page, "src");
  const surface = canvas(page);
  await pick(page, /lib\.rs → views\.rs/);
  await expect(surface).toHaveAttribute("data-painted-selection", /^edge:/);
  const bounds = (await surface.boundingBox())!;
  const empty = { x: bounds.x + 8, y: bounds.y + 8 };
  await page.mouse.move(empty.x, empty.y);
  await page.mouse.down();
  await page.mouse.move(empty.x + 30, empty.y + 24, { steps: 3 });
  await page.mouse.up();
  await expect(surface).toHaveAttribute("data-painted-selection", /^edge:/);
  await page.mouse.click(empty.x, empty.y);
  await expect(surface).toHaveAttribute("data-painted-selection", "");
  await expect(panel(page).locator(".map-scope-summary")).toBeVisible();
  await expect.poll(() => address(page).map.selection).toBeUndefined();
  await page.goBack();
  await expect(surface).toHaveAttribute("data-painted-selection", /^edge:/);
  await surface.press("Escape");
  await expect(surface).toHaveAttribute("data-painted-selection", "");
  await expect(panel(page).locator(".map-scope-summary")).toBeVisible();
});

for (const fromAddress of [false, true]) {
  for (const hideTests of [false, true]) {
    const entry = fromAddress ? "address" : "parent";
    const tests = hideTests ? "hidden" : "included";
    test(`a folder with many direct files opens from its ${entry} with tests ${tests}`, async ({
      page,
    }) => {
      await openLargeFolderFixture(page, fromAddress, hideTests);
      await expect(
        mapRows(page).locator("ul").first().getByRole("button"),
      ).toHaveCount(hideTests ? 84 : 96);
      await expect(canvas(page)).toHaveAttribute("data-ready", "true");
      await expect(canvas(page)).toHaveAttribute("aria-busy", "false");
      await expect
        .poll(() => address(page).map.scope)
        .toEqual({ kind: "directory", path: "wide" });
      await expect(
        mapRows(page).locator("ul").last().getByRole("button").first(),
      ).toContainText("→");
    });
  }
}

test("a failed map gives recovery advice and the worker's reason", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const NativeWorker = window.Worker;
    let failed = false;
    window.Worker = class extends NativeWorker {
      override postMessage(
        message: { input?: { items?: unknown[] } },
        options?: StructuredSerializeOptions,
      ) {
        if (!failed && message.input?.items?.length === 96) {
          failed = true;
          queueMicrotask(() =>
            this.dispatchEvent(
              new MessageEvent("message", {
                data: { error: "compound map exceeds its routing grid limit" },
              }),
            ),
          );
        } else super.postMessage(message, options);
      }
    };
  });
  await openLargeFolderFixture(page);
  const alert = page
    .getByRole("alert")
    .filter({ hasText: /open a subfolder/i });
  await expect(alert).toContainText(/filter/i);
  await expect(alert).toContainText(/wide/);
  await expect(alert).toContainText(/showing the previous scope/i);
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "snapshot" });
  await expect(scopeBar(page)).not.toContainText("wide");
  await alert.getByText("Technical diagnostic", { exact: true }).click();
  await expect(alert).toContainText(
    "compound map exceeds its routing grid limit",
  );
  await page.getByRole("button", { name: "Try again", exact: true }).click();
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "directory", path: "wide" });
  await expect(canvas(page)).toHaveAttribute("aria-busy", "false");
});

test("a folder that holds everything starts open and remembers being collapsed", async ({
  page,
}) => {
  const file = mapRows(page).getByRole("button", {
    name: "views.rs",
    exact: true,
  });
  const reload = async () => {
    await page.reload();
    await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  };
  await openMap(page);
  await expect(file).toHaveCount(1);
  expect(address(page).map.expanded).toBeUndefined();
  await pick(page, "src");
  await scopeBar(page).getByRole("button", { name: "−", exact: true }).click();
  await expect(file).toHaveCount(0);
  await reload();
  expect(address(page).map.expanded).toEqual([]);
  await expect(file).toHaveCount(0);

  await pick(page, "src");
  await scopeBar(page).getByRole("button", { name: "+", exact: true }).click();
  await expect(file).toHaveCount(1);
  await reload();
  expect(address(page).map.expanded).toContainEqual({
    kind: "directory",
    path: "src",
  });
  await expect(file).toHaveCount(1);
  await pick(page, "src");
  await scopeBar(page).getByRole("button", { name: "Enter scope" }).click();
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "directory", path: "src" });
  await expect(file).toHaveCount(1);
});

test("collapsing one folder keeps the folders around it open", async ({
  page,
}) => {
  await openMap(page, "packages", "ts-flow");
  await pick(page, "src");
  await scopeBar(page).getByRole("button", { name: "−", exact: true }).click();
  await expect
    .poll(() => address(page).map.expanded)
    .toEqual([{ kind: "directory", path: "packages/lib" }]);
  await expect(
    mapRows(page).getByRole("button", { name: "src", exact: true }),
  ).toHaveCount(1);
  await expect(
    mapRows(page).getByRole("button", { name: /^index\.ts/ }),
  ).toHaveCount(0);
});

async function openWithTests(page: Page, hideTests: boolean) {
  const table = (name: string) =>
    readFile(resolve(fixtures, "rust-basic/expected", name), "utf8");
  const manifest = JSON.parse(await table("manifest.json"));
  manifest.scopes[0].layers.build = "present";
  manifest.counts.files++;
  const check = {
    path: "tests/check.rs",
    language: "rust",
    test: "file",
    bytes: 0,
    lines: 0,
    sha256: createHash("sha256").digest("hex"),
  };
  const changed = new Map([
    ["manifest.json", JSON.stringify(manifest)],
    [
      "files.jsonl",
      (await table("files.jsonl")) + JSON.stringify(check) + "\n",
    ],
  ]);
  await page.route(/\/snap\/with-tests\/[^/]+$/, async (route) => {
    const name = new URL(route.request().url()).pathname.split("/").at(-1)!;
    const body =
      changed.get(name) ?? (await table(name).catch(() => undefined));
    await route.fulfill({ status: body === undefined ? 404 : 200, body });
  });
  const query = new URLSearchParams({
    lang: "en",
    snapshot: "/snap/with-tests/",
    view: JSON.stringify({
      section: "Structure",
      directory: "",
      route: { kind: "files", directory: "" },
      offset: 0,
      hideTests,
      map: { scope: { kind: "snapshot" } },
    }),
  });
  await page.goto("/viewer/?" + query.toString());
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
}

test("showing the tests keeps a folder that opened by itself and its evidence", async ({
  page,
}) => {
  await openWithTests(page, true);
  await pick(page, /lib\.rs → views\.rs/);
  const evidence = panel(page).getByRole("button", { name: /src\/lib\.rs/ });
  await expect(evidence.first()).toBeVisible();
  await scopeBar(page).getByRole("button", { name: "Filter" }).click();
  await page.getByRole("button", { name: "Include tests" }).click();
  await expect(
    mapRows(page).getByRole("button", { name: "tests", exact: true }),
  ).toHaveCount(1);
  await expect(canvas(page)).toHaveAttribute(
    "data-painted-selection",
    /^edge:/,
  );
  await expect(panel(page)).not.toContainText("Evidence is unavailable");
  await expect(evidence.first()).toBeVisible();
});

test("a test filter changed while a scope opens keeps the new scope's own folders", async ({
  page,
}) => {
  const worker = await controlWorker(page);
  await openWithTests(page, true);
  await pick(page, "src");
  await worker.hold({ kind: "map", actions: ["scene"], scope: "directory" });
  await scopeBar(page).getByRole("button", { name: "Enter scope" }).click();
  await expect.poll(worker.count).toBe(1);
  await page.getByRole("button", { name: "Excludes test files" }).click();
  await worker.release();
  await expect(canvas(page)).toHaveAttribute("aria-busy", "false");
  await expect.poll(() => address(page).hideTests).toBe(false);
  expect(address(page).map.scope).toEqual({ kind: "directory", path: "src" });
  expect(address(page).map.expanded).toBeUndefined();
});

test("a choice between folders stays collapsed until one is entered", async ({
  page,
}) => {
  await openMap(page, "", "rust-flow");
  const file = mapRows(page).getByRole("button", {
    name: /^function_items\.rs/,
  });
  const kit = /^kit · Unindexed places/;
  await expect(mapRows(page).getByRole("button", { name: kit })).toHaveCount(1);
  await expect(file).toHaveCount(0);
  await pick(page, kit);
  await scopeBar(page).getByRole("button", { name: "Enter scope" }).click();
  await expect(file).toHaveCount(1);
  expect(address(page).map.expanded).toBeUndefined();
});

test("the overview opens the file most others depend on", async ({ page }) => {
  await openMap(page, "", "rust-flow");
  const tabs = panel(page).getByRole("tab");
  await expect(tabs).toHaveText(["Overview"]);
  const headings = panel(page).getByRole("heading", { level: 3 });
  await expect(headings).toHaveText([
    "Largest dependencies",
    "Most depended-on files",
    "Unindexed places by kind",
  ]);
  const first = panel(page)
    .getByRole("region", { name: "Most depended-on files" })
    .getByRole("button")
    .first();
  await expect(first).toContainText("kit/src/lib.rs");
  await first.focus();
  await first.press("Enter");
  await expect(source(page)).toBeVisible();
  await expect(panel(page).getByRole("tab", { selected: true })).toHaveText(
    "Source",
  );
  await expect(tabs).toHaveCount(5);
  await expect
    .poll(() => address(page).map.selection)
    .toEqual({ kind: "file", path: "kit/src/lib.rs" });

  await page.goBack();
  await expect(tabs).toHaveText(["Overview"]);
});

test("a scope without dependencies still leads to its files", async ({
  page,
}) => {
  await openMap(page, "", "go-basic");
  await expect(panel(page)).not.toContainText("No unindexed places");
  const items = panel(page).getByRole("region", { name: "Map items" });
  await items.getByRole("button").first().click();
  await expect(source(page)).toBeVisible();
});

test("the boundary tabs belong to a folder and not to the whole snapshot", async ({
  page,
}) => {
  await openMap(page, "kit", "rust-flow");
  const tabs = panel(page).getByRole("tab");
  await expect(tabs).toHaveText([/^Overview$/, /^Outgoing/, /^Incoming/]);
  await tabs.nth(2).click();
  await expect(tabs.nth(2)).toHaveAttribute("aria-selected", "true");
  await expect(panel(page)).toContainText("app/src/main.rs");

  const url = new URL(page.url());
  const view = address(page);
  url.searchParams.set(
    "view",
    JSON.stringify({ ...view, map: { ...view.map, panel: "definitions" } }),
  );
  await page.goto(url.toString());
  await expect(tabs.first()).toHaveAttribute("aria-selected", "true");
  await expect(
    panel(page).getByRole("region", { name: "Most depended-on files" }),
  ).toBeVisible();
});

test("selection paints in its first frame while the inspector waits for dependencies", async ({
  page,
}) => {
  const worker = await controlWorker(page);
  await openMap(page);
  await observeCard(page, "src");
  await worker.hold({
    kind: "map",
    actions: ["dependencies", "neighborhoods"],
  });
  const tabs = panel(page).getByRole("tablist");
  const position = await tabs.boundingBox();
  const buttons = tabs.getByRole("tab");
  await page.evaluate(() =>
    window.addEventListener(
      "pointerup",
      () =>
        requestAnimationFrame((time) =>
          Reflect.set(window, "selectionFrame", time),
        ),
      { capture: true, once: true },
    ),
  );
  const point = await cardPoint(page);
  await page.mouse.click(point.x, point.y);
  await expect(canvas(page)).toHaveAttribute(
    "data-painted-selection",
    /^card:/,
  );
  expect(
    await canvas(page).evaluate((surface) =>
      Number(surface.getAttribute("data-selection-frame")),
    ),
  ).toBe(await page.evaluate(() => Reflect.get(window, "selectionFrame")));
  expect(await tabs.boundingBox()).toEqual(position);
  await expect.poll(worker.count).toBeGreaterThan(0);
  const selectedFrame = await canvas(page).getAttribute("data-painted-frame");
  await worker.release();
  await expect(
    panel(page).getByRole("tab", { name: "Outgoing" }),
  ).toContainText(/\d/);
  await page.evaluate(
    () =>
      new Promise<void>((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
      ),
  );
  expect(await canvas(page).getAttribute("data-painted-frame")).toBe(
    selectedFrame,
  );
  expect(await tabs.boundingBox()).toEqual(position);
  const gaps = await buttons.evaluateAll((items) =>
    items
      .slice(1)
      .map(
        (item, index) =>
          item.getBoundingClientRect().left -
          items[index].getBoundingClientRect().right,
      ),
  );
  expect(gaps).toEqual([12, 12, 12]);
});

test("the map retains its canvas while projection and layout are pending", async ({
  page,
}) => {
  const worker = await controlWorker(page);
  await openMap(page);
  const surface = canvas(page);
  await expect(surface).toHaveAttribute("aria-busy", "false");
  const initial = await surface.boundingBox();
  const element = await surface.elementHandle();
  await pick(page, "src");
  const controls = page.locator(".compound-map-controls");
  const controlsBefore = await controls.boundingBox();
  await worker.hold({ kind: "map", actions: ["scene"], scope: "directory" });
  await scopeBar(page).getByRole("button", { name: "Enter scope" }).click();
  await expect.poll(worker.count).toBe(1);
  await expect(surface).toHaveAttribute("aria-busy", "true");
  await expect(surface).toHaveAttribute("data-ready", "true");
  await expect(controls.getByRole("status")).toHaveText("Opening map");
  expect(await controls.boundingBox()).toEqual(controlsBefore);
  await expect(panel(page).locator(".map-scope-counts")).toHaveCount(0);
  await expect(
    panel(page).locator(".map-scope-facts .map-scope-count-placeholder"),
  ).toBeVisible();
  await expect(
    panel(page)
      .getByRole("tabpanel", { name: "Overview" })
      .locator(".map-scope-count-placeholder"),
  ).toBeVisible();
  expect(await surface.boundingBox()).toEqual(initial);
  await worker.release();
  await expect(surface).toHaveAttribute("aria-busy", "false");
  await expect(
    mapRows(page).getByRole("button", { name: "views.rs", exact: true }),
  ).toHaveCount(1);
  expect(await element.evaluate((node) => node.isConnected)).toBe(true);

  const before = (await worker.flows()).length;
  await worker.hold({ flow: "right" });
  await page
    .getByRole("button", { name: "Left to right", exact: true })
    .click();
  await expect.poll(worker.count).toBe(1);
  await page
    .getByRole("button", { name: "Top to bottom", exact: true })
    .click();
  await expect(surface).toHaveAttribute("data-ready", "true");
  expect((await worker.flows()).slice(before)).toEqual(["right"]);
  await worker.release();
  await expect(surface).toHaveAttribute("aria-busy", "false");
  expect((await worker.flows()).slice(before)).toEqual(["right", "down"]);
  expect(await element.evaluate((node) => node.isConnected)).toBe(true);
});

test("the tree opens a directory entry and browser history restores the entered scope", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  await explorer(page).getByRole("row", { name: "src", exact: true }).click();
  const tab = (name: string) => panel(page).getByRole("tab", { name });
  await expect(tab("Overview")).toHaveAttribute("aria-selected", "true");
  await expect(source(page)).toHaveCount(0);
  await tab("Source").click();
  await expect(source(page)).toContainText("src/lib.rs");
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await scopeBar(page).getByRole("button", { name: "Enter scope" }).click();
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "directory", path: "src" });
  await scopeBar(page).getByRole("button", { name: "Parent scope" }).click();
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "snapshot" });
  await page.goBack();
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "directory", path: "src" });
});

test("the grouped sites share the drawn direction's filter basis and preserve the open reader", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1150, height: 800 });
  await openMap(page, "src");
  await pick(page, /lib\.rs → views\.rs/);
  const incoming = panel(page).getByRole("tabpanel");
  await incoming.getByRole("button", { name: /src\/lib\.rs · 3/ }).click();
  await expect(
    incoming.getByRole("button", { name: /^src\/lib\.rs:/ }),
  ).toHaveCount(3);
  await incoming
    .getByRole("button", { name: /^src\/lib\.rs:/ })
    .first()
    .click();
  await expect(incoming.locator('button[aria-current="location"]')).toHaveCount(
    1,
  );
  await expect(source(page)).toContainText("src/lib.rs:");
  await scopeBar(page)
    .getByRole("button", { name: "Filter", exact: true })
    .click();
  const dialog = page.getByRole("dialog", { name: "Filter", exact: true });
  await expect(
    dialog.getByRole("button", { name: "Include tests", exact: true }),
  ).toHaveCount(0);
  await expect(dialog).toContainText(
    "All files counted · test list unavailable",
  );
  await dialog.getByRole("checkbox", { name: "Read", exact: true }).click();
  await expect(dialog).toContainText("1 of 1 dependencies hidden");
  await dialog.getByRole("slider").press("ArrowRight");
  await expect(
    scopeBar(page).getByText("Hide fewer than 2 sites", { exact: true }),
  ).toBeVisible();
  await expect
    .poll(async () => {
      const bar = (await scopeBar(page).boundingBox())!;
      const filters = (await dialog.boundingBox())!;
      return filters.y - (bar.y + bar.height);
    })
    .toBeGreaterThanOrEqual(0);
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("button", { name: "Test list unavailable", exact: true }),
  ).toBeDisabled();
  await expect(
    mapRows(page).getByRole("button", { name: /lib\.rs → views\.rs/ }),
  ).toHaveCount(0);
  await expect(source(page)).toContainText("src/lib.rs:");
  await page.reload();
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  expect(address(page).map.roles).toEqual(["read"]);
  await expect(
    mapRows(page).getByRole("button", { name: /lib\.rs → views\.rs/ }),
  ).toHaveCount(0);
});

test("file and definition selection opens verified source and the four tabs use accessible controls", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await searchDefinition(page, "render");
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark").first()).toContainText(
    "render",
  );
  await expect.poll(() => address(page).map.scope.view.kind).toBe("focused");
  expect(address(page).map.selection).toBeUndefined();
  await page.getByRole("button", { name: "Parent scope", exact: true }).click();
  await explorer(page)
    .getByRole("row", { name: "views.rs", exact: true })
    .click();
  await panel(page)
    .getByRole("tab", { name: "Definitions", exact: true })
    .click();
  await expect(
    panel(page)
      .getByRole("tabpanel")
      .getByRole("button", { name: "render", exact: true }),
  ).toBeVisible();
  const joined = panel(page)
    .getByRole("tabpanel")
    .getByRole("button", { name: "Joined", exact: true });
  await expect(joined.locator('[data-kind="struct"]')).toBeVisible();
  const field = joined
    .locator("..")
    .locator(".map-outline-fields")
    .getByRole("button", { name: "items", exact: true });
  await expect(field.locator('[data-kind="field"]')).toBeVisible();
  await panel(page).getByRole("tab", { name: "Incoming", exact: true }).click();
  await expect(panel(page)).toContainText("Incoming · 1 map item · 3 sites");
  const neighbors = panel(page).locator(".map-neighbor-rows");
  await neighbors
    .getByRole("button", { name: /src\/lib\.rs · 3 sites/ })
    .click();
  const files = panel(page).locator(
    ".map-evidence-rows:not(.map-neighbor-rows)",
  );
  await files.getByRole("button", { name: /src\/lib\.rs · 3 sites/ }).click();
  await expect(panel(page).locator(".map-site-file")).toHaveText("src/lib.rs");
  await expect(panel(page).locator(".map-site-place")).toHaveCount(3);
  await expect(
    source(page).locator(".source-find, .source-toolbar"),
  ).toHaveCount(0);
  await panel(page).getByRole("tab", { name: "Outgoing", exact: true }).click();
  await expect(panel(page).getByRole("tabpanel")).toContainText(
    "Outgoing beyond this scope · 0 sites",
  );
  await expect(
    page.locator(
      ".compound-workspace select, .compound-workspace input[type=checkbox], .compound-workspace details",
    ),
  ).toHaveCount(0);
});

test("an overflowing evidence tab indicates more rows until scrolled to the end", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await searchDefinition(page, "render");
  await expect(source(page)).toBeVisible();
  await panel(page)
    .getByRole("tab", { name: "Outgoing", exact: true })
    .press("Enter");
  const evidence = panel(page).getByRole("tabpanel");
  await expect(evidence).toContainText("6 groups · 3 sites");
  const hint = panel(page).getByText("↓ More below", { exact: true });
  await expect(hint).toBeVisible();
  await evidence.evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await expect(hint).toHaveCount(0);
});

test("tree filtering finds files under unopened folders and retains their ancestors", async ({
  page,
}) => {
  await openMap(page);
  const field = page.getByRole("searchbox", { name: "Filter file tree" });
  await field.fill("views.rs");
  await expect(
    explorer(page).getByRole("row", { name: "src", exact: true }),
  ).toBeVisible();
  await expect(
    explorer(page).getByRole("row", { name: "views.rs", exact: true }),
  ).toBeVisible();
  await expect(
    explorer(page).getByRole("row", { name: "lib.rs", exact: true }),
  ).toHaveCount(0);
  await field.clear();
  await expect(
    explorer(page).getByRole("row", { name: "src", exact: true }),
  ).toBeVisible();
});

test("gap groups and a legacy Confidence address open native gap evidence", async ({
  page,
}) => {
  await openMap(page, "", "ts-flow");
  await openWholeSnapshotGaps(page);
  await expect(
    panel(page).getByRole("tab", { name: "Unindexed places" }),
  ).toHaveAttribute("aria-selected", "true");
  await openGapKind(page, "skipped-file");
  await panel(page)
    .getByRole("button", { name: /Broken\.svelte/ })
    .first()
    .click();
  await expect(
    panel(page)
      .getByRole("tabpanel")
      .getByRole("button", { name: "Back", exact: true }),
  ).toBeVisible();
  const legacy = new URL(page.url());
  legacy.searchParams.set(
    "view",
    JSON.stringify({
      section: "Confidence",
      route: { kind: "gaps" },
      directory: "",
      offset: 0,
    }),
  );
  await page.goto(legacy.toString());
  await expect(
    panel(page).getByRole("tab", { name: "Unindexed places" }),
  ).toHaveAttribute("aria-selected", "true");
});

test("the old site ordinal resolves through the original ordering", async ({
  page,
}) => {
  await openMap(page, "src");
  const legacy = new URL(page.url());
  legacy.searchParams.set(
    "view",
    JSON.stringify({
      section: "Structure",
      directory: "src",
      route: { kind: "files", directory: "src" },
      offset: 0,
      structure: {
        scope: { kind: "directory", path: "src" },
        groups: [],
        edge: { from: "path:src/lib.rs", to: "path:src/views.rs" },
        site: 1,
        role: "roleless",
      },
    }),
  );
  await page.goto(legacy.toString());
  await expect(source(page)).toContainText("src/lib.rs:");
  await expect.poll(() => address(page).map.selection.kind).toBe("direction");
});

test("a verified policy bundle reaches the same canvas and opens reported evidence", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(resolve(fixtures, "snapshot-structure-report/example.gj"));
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  const choice = mapRows(page).getByRole("button", { name: / → / }).first();
  await choice.focus();
  await choice.press("Enter");
  await expect(
    panel(page).getByRole("region", { name: "Structure rule report" }),
  ).toBeVisible();
  const permissions = await Promise.all(
    [["Allowed", "✓"]].map(async ([label, glyph]) => ({
      label,
      glyph,
      color: await page
        .locator(".map-legend")
        .getByText(glyph + " " + label, { exact: true })
        .evaluate((mark) => getComputedStyle(mark).color),
    })),
  );
  await showSummary(page);
  for (const { label, glyph, color } of permissions) {
    const mark = page
      .locator(".summary-rules")
      .getByRole("cell", { name: label, exact: true })
      .locator('[aria-hidden="true"]');
    await expect(mark).toHaveText(glyph);
    await expect(mark).toHaveCSS("color", color);
  }
  await page.evaluate(() => {
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (
      ...args: Parameters<Worker["postMessage"]>
    ) {
      const command = args[0] as {
        kind: string;
        query?: { action?: { kind: string; selection?: { kind: string } } };
      };
      const action = command.query?.action;
      if (
        command.kind === "map" &&
        action?.kind === "dependencies" &&
        action.selection?.kind === "direction"
      ) {
        Worker.prototype.postMessage = send;
        document.addEventListener(
          "release-direction-evidence",
          () => Reflect.apply(send, this, args),
          { once: true },
        );
        document.documentElement.dataset.directionEvidence = "pending";
      } else {
        Reflect.apply(send, this, args);
      }
    };
  });
  await page
    .locator(".summary-rules")
    .getByRole("link", { name: "entry → views", exact: true })
    .press("Enter");
  const report = panel(page).getByRole("region", {
    name: "Structure rule report",
  });
  await expect(report).toContainText("Report3 sites");
  await expect(report).toContainText("rendering");
  await expect(
    panel(page).getByRole("tab", { name: "Incoming", exact: true }),
  ).toHaveAttribute("aria-selected", "true");
  await expect(page.locator("html")).toHaveAttribute(
    "data-direction-evidence",
    "pending",
  );
  const evidence = panel(page).getByRole("tabpanel");
  await expect(evidence.getByRole("status")).toHaveText(
    "Reading reference sites…",
  );
  await page.evaluate(() =>
    document.dispatchEvent(new Event("release-direction-evidence")),
  );
  await expect(evidence.locator(".map-evidence-rows li").first()).toBeVisible();
});

test("legend highlights the permission seen on the admitted map without resizing it", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(resolve(fixtures, "snapshot-structure-report/example.gj"));
  const surface = canvas(page);
  await expect(surface).toHaveAttribute("data-ready", "true");
  const legend = page.locator(".map-legend");
  const allowed = legend.getByRole("button", {
    name: "✓ Allowed",
    exact: true,
  });
  await expect(allowed).toBeVisible();
  await expect(
    legend.getByRole("button", { name: "◐ Tests only", exact: true }),
  ).toHaveCount(0);
  const bounds = await surface.boundingBox();
  const before = await surface.evaluate((node) =>
    (node as HTMLCanvasElement).toDataURL(),
  );
  await allowed.press("Enter");
  await expect(allowed).toHaveAttribute("aria-pressed", "true");
  await expect
    .poll(() =>
      surface.evaluate((node) => (node as HTMLCanvasElement).toDataURL()),
    )
    .not.toBe(before);
  expect(await surface.boundingBox()).toEqual(bounds);
  await allowed.press("Space");
  await expect(allowed).toHaveAttribute("aria-pressed", "false");
  await expect
    .poll(() =>
      surface.evaluate((node) => (node as HTMLCanvasElement).toDataURL()),
    )
    .toBe(before);
  expect(await surface.boundingBox()).toEqual(bounds);

  const lane = page.locator(".map-legend-slot");
  const height = (await lane.boundingBox())?.height;
  await page
    .getByRole("button", { name: "Filter", exact: true })
    .press("Enter");
  await page
    .getByRole("slider", { name: "Minimum references", exact: true })
    .press("End");
  await page.keyboard.press("Escape");
  await expect(allowed).toHaveCount(0);
  expect((await lane.boundingBox())?.height).toBe(height);
});

test("a forbidden dependency shows separate verified report and map counts", async ({
  page,
}) => {
  const attachment = resolve(fixtures, "snapshot-structure-report");
  const policy = (
    await readFile(resolve(attachment, "gosanja.toml"), "utf8")
  ).replace('{ from = "entry", to = "views" }, ', "");
  const report = JSON.parse(
    await readFile(resolve(attachment, "expected/example-report.json"), "utf8"),
  );
  report["policy-id"] =
    "sha256:" + createHash("sha256").update(policy).digest("hex");
  report.status = "violation";
  const [rule] = report.rules;
  rule.status = "violation";
  rule.allowed = rule.allowed.filter(
    (row: { from: string }) => row.from !== "entry",
  );
  rule.directions.declared = rule.directions.declared.filter(
    (row: { from: string }) => row.from !== "entry",
  );
  Object.assign(rule.directions.observed[0], { count: 5, declared: false });
  rule.violations = [
    {
      kind: "forbidden-dependency",
      from: "entry",
      to: "views",
      scope: "production",
      sites: [3, 3, 5].map((line) => ({ file: "src/lib.rs", line })),
      "remaining-sites": 2,
      "remaining-cycle-edges": 0,
    },
  ];
  await page.route("**/snap/snapshot-bundle/structure.json", (route) =>
    route.fulfill({ path: resolve(attachment, "expected/structure.json") }),
  );
  await page.route("**/snap/snapshot-bundle/gosanja.toml", (route) =>
    route.fulfill({ body: policy }),
  );
  await page.route("**/snap/snapshot-bundle/structure-report.json", (route) =>
    route.fulfill({ json: report }),
  );
  await openMap(page, "", "snapshot-bundle");
  await showSummary(page);
  await page
    .getByRole("link", { name: /Structure rule violations 1/ })
    .press("Enter");
  const evidence = panel(page).getByRole("region", {
    name: "Structure rule report",
  });
  await expect(evidence.locator("dd")).toHaveText([
    /^5 sites\s*all sites · with tests$/,
    /^3 sites\s*all sites · with tests$/,
  ]);
  const forbiddenColor = await page
    .locator(".map-legend")
    .getByText("× Forbidden", { exact: true })
    .evaluate((mark) => getComputedStyle(mark).color);
  await expect(evidence.getByRole("button")).toHaveText([
    "src/lib.rs:3",
    "src/lib.rs:5",
  ]);
  await expect(evidence).toContainText(
    "3 sites on 2 lines · 2 more sites in the report without a location",
  );
  await evidence
    .getByRole("button", { name: "src/lib.rs:3", exact: true })
    .press("Enter");
  await expect(source(page)).toContainText("SHA-256 verified");
  const opened = source(page).locator('.code-line[data-anchor="true"]');
  await expect(opened.locator(".line-number")).toHaveText("3");
  await expect(opened.locator("code")).toHaveText("pub mod views;");
  await page.setViewportSize({ width: 1600, height: 1000 });
  await expect
    .poll(() =>
      panel(page)
        .locator(".map-inspector-metadata")
        .evaluate((box) => box.scrollHeight - box.clientHeight),
    )
    .toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });
  await showSummary(page);
  const row = page.locator(".summary-rules").getByRole("row", {
    name: /Forbidden entry → views/,
  });
  const permission = row.getByRole("cell", { name: "Forbidden", exact: true });
  await expect(permission).toHaveCSS("overflow-wrap", "normal");
  const mark = permission.locator('[aria-hidden="true"]');
  await expect(mark).toHaveText("×");
  await expect(mark).toHaveCSS("color", forbiddenColor);
  await expect(row.getByRole("cell").nth(2)).toHaveText("5");
  await expect(row.getByRole("cell").nth(3)).toHaveText("3");
  await row.getByRole("link", { name: "entry → views" }).press("Enter");
  await expect(evidence.locator("dd")).toHaveText([
    /^5 sites\s*all sites · with tests$/,
    /^3 sites\s*all sites · with tests$/,
  ]);

  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Filter" })
    .getByRole("button", { name: "Include tests" })
    .click();
  await page.keyboard.press("Escape");
  await expect(evidence.locator("dd").nth(1)).toHaveText(
    /^3 sites\s*all sites · without test files$/,
  );

  const first = page.getByRole("link", { name: /^Check first/ });
  await showSummary(page);
  await expect(first).toBeHidden();
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(first).toHaveText(/Forbidden\s*entry → views/);
  await expect(first).toBeInViewport({ ratio: 1 });
  expect((await first.boundingBox())!.y).toBeLessThan(
    (await page.locator(".summary-tile").first().boundingBox())!.y,
  );
  await first.press("Enter");
  await expect(evidence).toBeVisible();

  rule.violations.push(
    ...Array.from({ length: 69 }, () => ({
      ...rule.violations[0],
      from: "views",
      to: "entry",
    })),
  );
  await page.setViewportSize({ width: 1280, height: 800 });
  await openMap(page, "", "snapshot-bundle");
  await showSummary(page);
  const violations = page.getByRole("link", { name: /^Violation / });
  for (const shown of [8, 20, 32, 44, 56, 60]) {
    await expect(violations).toHaveCount(shown);
    await page.getByRole("button", { name: /^Show \d+ more$/ }).click();
  }
  await expect(violations).toHaveCount(10);
  await page
    .getByRole("link", { name: /Structure rule violations 70/ })
    .press("Enter");
  await expect(
    evidence.getByRole("button", { name: "src/lib.rs:3", exact: true }),
  ).toBeVisible();
  await expect.poll(() => address(page).map.selection.from).toBe("entry");
  await showSummary(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(first).toHaveText(/Forbidden\s*entry → views/);
});

test("a refused cycle names its members and opens the direction shown for it", async ({
  page,
}) => {
  const attachment = resolve(fixtures, "snapshot-structure-report");
  const read = async (name: string) =>
    JSON.parse(await readFile(resolve(attachment, "expected", name), "utf8"));
  const policy = (
    await readFile(resolve(attachment, "gosanja.toml"), "utf8")
  ).replace(/^kind = .*$/m, 'kind = "no-cycles"');
  const report = await read("example-report.json");
  Object.assign(report, {
    "format-version": 4,
    schema: "0.4",
    status: "violation",
    "policy-id": "sha256:" + createHash("sha256").update(policy).digest("hex"),
  });
  const [rule] = report.rules;
  delete rule.allowed;
  const members = Array.from({ length: 7 }, (_, at) => `src/part${at}/lib.rs`);
  const direction = (from: string, to: string) => ({
    from,
    to,
    scope: "all",
    sites: [{ file: "src/lib.rs", line: 3 }],
    "remaining-sites": 0,
  });
  const cycle = (names: string[]) => ({
    kind: "cycle",
    members: names,
    ...direction("entry", "views"),
    cycle: [direction("entry", "views"), direction("views", "entry")],
    "remaining-cycle-edges": 0,
  });
  Object.assign(rule, {
    kind: "no-cycles",
    status: "violation",
    violations: [cycle(["entry", "views"]), cycle(members)],
  });
  rule.directions.declared = [];
  for (const row of rule.directions.observed) row.declared = false;
  const descriptor = await read("structure.json");
  descriptor["report-version"] = 4;
  for (const [name, body] of [
    ["gosanja.toml", policy],
    ["structure.json", JSON.stringify(descriptor) + "\n"],
    ["structure-report.json", JSON.stringify(report)],
  ])
    await page.route("**/snap/snapshot-bundle/" + name, (route) =>
      route.fulfill({ body }),
    );
  await openMap(page, "", "snapshot-bundle");
  await showSummary(page);
  await expect(page.getByText("This rule refuses every cycle.")).toBeVisible();
  await expect(page.locator("table.summary-rules")).toHaveCount(0);
  const rows = page.getByRole("link", { name: /^Refused cycle / });
  await expect(rows).toHaveText([
    /entry, views$/,
    /src part0\/lib\.rs, .*part4\/lib\.rs and 2 more$/,
  ]);
  await rows.first().press("Enter");
  await expect
    .poll(() => address(page).map.selection)
    .toMatchObject({ kind: "policy-direction", from: "entry", to: "views" });
  await showSummary(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.getByRole("link", { name: /^Check first/ })).toHaveText(
    /Refused cycle\s*entry, views/,
  );
});

test("a file outside every rule group is named beside zero violations and opens both sides", async ({
  page,
}) => {
  const attachment = resolve(fixtures, "snapshot-structure-report");
  const report = JSON.parse(
    await readFile(resolve(attachment, "expected/example-report.json"), "utf8"),
  );
  const [rule] = report.rules;
  report.modules.pop();
  rule.membership.groups.pop();
  rule.allowed = [];
  rule.directions = { declared: [], observed: [] };
  rule.coverage.notes = [
    { reason: "unassigned-file", path: "src/views.rs", groups: [] },
  ];
  await page.route("**/snap/snapshot-bundle/structure.json", (route) =>
    route.fulfill({ path: resolve(attachment, "expected/structure.json") }),
  );
  await page.route("**/snap/snapshot-bundle/gosanja.toml", (route) =>
    route.fulfill({ path: resolve(attachment, "gosanja.toml") }),
  );
  await page.route("**/snap/snapshot-bundle/structure-report.json", (route) =>
    route.fulfill({ json: report }),
  );
  await openMap(page, "", "snapshot-bundle");
  await showSummary(page);
  const tile = page.getByRole("link", { name: /Structure rule violations 0/ });
  await expect(tile).toContainText("1 file in no module · views.rs");
  await expect(tile).not.toHaveClass(/is-allowed/);
  await expect(
    page.locator(".summary-rules-unassigned").getByRole("link"),
  ).toHaveText(/views\.rs\s*src/);

  for (const link of [
    tile,
    page.locator(".summary-rules-unassigned").getByRole("link"),
  ]) {
    await link.press("Enter");
    const selected = panel(page);
    await expect(selected).toContainText(/Incoming.*1 map item/);
    await expect(
      selected.getByRole("tab", { name: /Incoming/ }),
    ).toHaveAttribute("aria-selected", "true");
    await expect(selected.getByRole("tabpanel")).toContainText("entry");
    await showSummary(page);
  }
  await page.setViewportSize({ width: 740, height: 480 });
  const first = page.getByRole("link", { name: /^Check first/ });
  await expect(first).toContainText("1 file in no module · views.rs");
  await expect(first).toBeInViewport({ ratio: 1 });
  await expect(tile).toBeInViewport({ ratio: 1 });

  const before = structuredClone(report);
  before.rules[0].coverage.notes = [];
  await page.route("**/previous-report/**", (route) => {
    const name = new URL(route.request().url()).pathname.split("/").at(-1)!;
    if (name === "structure-report.json")
      return route.fulfill({ json: before });
    if (name === "structure.json")
      return route.fulfill({ path: resolve(attachment, "expected", name) });
    if (name === "gosanja.toml")
      return route.fulfill({ path: resolve(attachment, name) });
    return route.fulfill({
      path: resolve(fixtures, "snapshot-bundle/expected", name),
    });
  });
  await page
    .getByRole("button", { name: "Choose a snapshot to compare" })
    .press("Enter");
  const picker = page.getByRole("dialog");
  await picker
    .getByRole("textbox", { name: "Snapshot address" })
    .fill("/previous-report/");
  await picker.getByRole("button", { name: "Open address" }).click();
  await expect(tile).toContainText(
    "1 file in no module · views.rs · previously 0",
  );

  [report.rules[0].coverage.notes, before.rules[0].coverage.notes] = [
    before.rules[0].coverage.notes,
    report.rules[0].coverage.notes,
  ];
  await page.reload();
  await expect(tile).toContainText("0 files in no module · previously 1");
});

test("a narrow Summary leads with a held verdict and leaves out held evidence of a rule that passes", async ({
  page,
}) => {
  const attachment = resolve(fixtures, "snapshot-structure-report");
  const report = JSON.parse(
    await readFile(resolve(attachment, "expected/example-report.json"), "utf8"),
  );
  const [rule] = report.rules;
  rule.directions.declared[0]["evidence-held"] = true;
  await page.route("**/snap/snapshot-bundle/structure.json", (route) =>
    route.fulfill({ path: resolve(attachment, "expected/structure.json") }),
  );
  await page.route("**/snap/snapshot-bundle/gosanja.toml", (route) =>
    route.fulfill({ path: resolve(attachment, "gosanja.toml") }),
  );
  await page.route("**/snap/snapshot-bundle/structure-report.json", (route) =>
    route.fulfill({ json: report }),
  );
  const first = page.getByRole("link", { name: /^Check first/ });
  const open = async () => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await openMap(page, "", "snapshot-bundle");
    await showSummary(page);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(
      page.getByRole("link", { name: /Structure rule violations 0/ }),
    ).toBeVisible();
  };
  await open();
  await expect(first.filter({ hasText: /held/i })).toHaveCount(0);

  report.status = rule.status = "indeterminate";
  await open();
  await expect(first).toContainText("Verdict held rendering");

  rule.coverage.held.count = 1;
  await open();
  await expect(first).toContainText("Held entry → views");
});

test("an expired cycle is explicit and its parent scope stays available", async ({
  page,
}) => {
  await openMap(page, "src");
  const saved = new URL(page.url());
  const view = address(page);
  view.map.scope = {
    kind: "cycle",
    id: "cycle-missing",
    parent: { kind: "directory", path: "src" },
  };
  saved.searchParams.set("view", JSON.stringify(view));
  await page.goto(saved.toString());
  await expect(
    page.getByText("The saved cycle is unavailable in this scope."),
  ).toBeVisible();
  await scopeBar(page).getByRole("button", { name: "Parent scope" }).click();
  await expect
    .poll(() => address(page).map.scope)
    .toEqual({ kind: "directory", path: "src" });
  await showSummary(page);
  await expect(
    page.getByRole("heading", { name: "Summary", exact: true }),
  ).toBeVisible();
});

test("an actual cycle from Summary opens its exact files and restores the same identity", async ({
  page,
}) => {
  const fixture = resolve(fixtures, "rust-basic/expected");
  await page.route(
    /\/snap\/rust-basic\/(manifest\.json|relations\.jsonl|entities\.jsonl)$/,
    async (route) => {
      const name = new URL(route.request().url()).pathname.split("/").at(-1)!;
      const data = await readFile(resolve(fixture, name), "utf8");
      if (name === "manifest.json") {
        const manifest = JSON.parse(data);
        manifest.counts.relations++;
        manifest.counts.entities++;
        await route.fulfill({ json: manifest });
      } else if (name === "entities.jsonl") {
        await route.fulfill({
          body:
            data +
            JSON.stringify({
              key: "cargo:demo:lib/entry().",
              name: "entry",
              kind: "rust:function",
              def: { file: "src/lib.rs", name: [0, 0, 0, 1] },
              src: "fixture",
            }) +
            "\n",
        });
      } else {
        await route.fulfill({
          body:
            data +
            JSON.stringify({
              rel: "ref",
              from: "cargo:demo:lib/views/",
              to: "cargo:demo:lib/entry().",
              roles: ["import"],
              sites: [["src/views.rs", 0, 0, 0, 3]],
              src: "fixture",
            }) +
            "\n",
        });
      }
    },
  );
  await openMap(page);
  await showSummary(page);
  await page
    .locator(".summary-widget")
    .filter({ has: page.getByRole("heading", { name: "Cycles", exact: true }) })
    .getByRole("link", {
      name: "Files 2 · src · lib.rs, views.rs",
      exact: true,
    })
    .click();
  await expect.poll(() => address(page).map.scope?.kind).toBe("cycle");
  const cycle = address(page).map.scope;
  await expect(
    mapRows(page).getByRole("button", { name: /views\.rs → lib\.rs/ }),
  ).toHaveCount(1);
  await expect(
    mapRows(page).getByRole("button", { name: /lib\.rs → views\.rs/ }),
  ).toHaveCount(1);
  await page.reload();
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  expect(address(page).map.scope).toEqual(cycle);
});

test("moving fewer than four pixels selects; an accepted drag persists until reset", async ({
  page,
}) => {
  const worker = await controlWorker(page);
  await openMap(page, "src");
  await observeCard(page, "views.rs");
  const point = await cardPoint(page);
  const reset = page.getByRole("button", { name: "Reset layout", exact: true });
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  await page.mouse.move(point.x + 3, point.y);
  await page.mouse.up();
  await expect
    .poll(() => address(page).map.selection?.path)
    .toBe("src/views.rs");
  await expect(reset).toHaveCount(0);
  const before = (await worker.flows()).length;
  await worker.hold({ flow: "right" });
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  const preview = page.locator(".compound-map-ghost");
  for (const step of [12, 24, 48]) {
    await page.evaluate(() => {
      window.addEventListener(
        "pointermove",
        () => {
          requestAnimationFrame((time) =>
            Reflect.set(window, "dragFrame", time),
          );
        },
        { capture: true, once: true },
      );
    });
    await page.mouse.move(point.x + step, point.y + step / 2);
    await expect(preview).toBeVisible();
    await expect
      .poll(async () =>
        Number(await preview.getAttribute("data-painted-frame")),
      )
      .toBe(await page.evaluate(() => Reflect.get(window, "dragFrame")));
  }
  await page.mouse.up();
  await expect.poll(worker.count).toBe(1);
  await expect(preview).toBeVisible();
  await expect(reset).toHaveCount(0);
  await worker.release();
  await expect(reset).toBeVisible();
  await expect(preview).toBeHidden();
  expect((await worker.flows()).slice(before)).toEqual(["right"]);
  await expect.poll(() => cardPoint(page)).not.toEqual(point);
  await page.reload();
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  await expect(reset).toBeVisible();
  await reset.click();
  await expect(reset).toHaveCount(0);
  await page.reload();
  await expect(reset).toHaveCount(0);
});

test("a line count opens its direction evidence by keyboard", async ({
  page,
}) => {
  await openMap(page, "src");
  const badge = page.locator(".compound-map-surface").getByRole("button", {
    name: /lib\.rs → views\.rs · \d+ sites/,
  });
  await badge.focus();
  await expect(page.getByRole("tooltip")).toHaveText(
    /lib\.rs → views\.rs · \d+ sites/,
  );
  await badge.press("Enter");
  await expect.poll(() => address(page).map.selection?.kind).toBe("direction");
  await expect(panel(page).getByRole("tabpanel")).toContainText("src/lib.rs");
});

test("the horizontal root opens at readable zoom with the first card in view", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.addInitScript(() =>
    localStorage.setItem("gosanja-width-reader", "650"),
  );
  await openMap(page, "", "rust-flow", ["app", "kit"]);
  await observeCard(page, "app");
  const surface = canvas(page);
  const zoom = page.getByRole("textbox", { name: "Map zoom percentage" });
  await expect
    .poll(async () => Number(await zoom.inputValue()))
    .toBeGreaterThanOrEqual(70);
  const bounds = (await surface.boundingBox())!;
  const point = await cardPoint(page);
  expect(point.x).toBeGreaterThan(bounds.x);
  expect(point.x).toBeLessThan(bounds.x + bounds.width);
  expect(point.y).toBeGreaterThan(bounds.y);
  expect(point.y).toBeLessThan(bounds.y + bounds.height);
  await expect(page.locator(".compound-map")).toHaveAttribute(
    "data-overflow",
    "true",
  );
  await page.getByRole("button", { name: "Fit", exact: true }).click();
  await expect
    .poll(async () => Number(await zoom.inputValue()))
    .toBeLessThan(70);
  await expect(page.locator(".compound-map")).toHaveAttribute(
    "data-overflow",
    "false",
  );
});

for (const deviceScaleFactor of [1, 2]) {
  test.describe("compound canvas at DPR " + deviceScaleFactor, () => {
    test.use({ deviceScaleFactor });
    test("fit, percentage and canvas backing agree with CSS bounds", async ({
      page,
    }) => {
      await openMap(page, "src");
      const surface = canvas(page);
      await expect(surface).toHaveAttribute("data-zoom", "1");
      const zoom = page.getByRole("textbox", { name: "Map zoom percentage" });
      await zoom.fill("160");
      await zoom.press("Enter");
      await expect(zoom).toHaveValue("160");
      await page.getByRole("button", { name: "Fit", exact: true }).click();
      await expect(zoom).toHaveValue("100");
      await page
        .getByRole("button", { name: "Left to right", exact: true })
        .click();
      await expect(page).toHaveURL(/map-direction=right/);
      await expect
        .poll(() =>
          surface.evaluate((element: HTMLCanvasElement) => {
            const bounds = element.getBoundingClientRect();
            return (
              element.width === Math.round(bounds.width * devicePixelRatio) &&
              element.height === Math.round(bounds.height * devicePixelRatio)
            );
          }),
        )
        .toBe(true);
    });
  });
}

test("map cards name the gaps recorded against their indexed files", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const paths = new WeakMap<Path2D, string>();
    const painted = new Set<string>();
    const stroke = CanvasRenderingContext2D.prototype.stroke;
    window.Path2D = class extends Path2D {
      constructor(path?: string | Path2D) {
        super(path);
        if (typeof path === "string") paths.set(this, path);
      }
    };
    CanvasRenderingContext2D.prototype.stroke = function (path?: Path2D) {
      const shape = path && paths.get(path);
      if (shape) painted.add(shape);
      Reflect.apply(stroke, this, path ? [path] : []);
    };
    Reflect.set(window, "paintedMapPaths", painted);
  });
  await openMap(page, "src", "ts-flow");
  await page
    .getByRole("button", { name: "Excludes test files", exact: true })
    .click();
  await expect
    .poll(() =>
      page.evaluate(() => {
        const statusIcon = document.querySelector(".shell-gap-total svg path");
        return Reflect.get(window, "paintedMapPaths").has(
          statusIcon?.getAttribute("d"),
        );
      }),
    )
    .toBe(true);
  const gaps = await readFile(
    resolve(fixtures, "ts-flow/expected/gaps.jsonl"),
    "utf8",
  );
  const count = gaps
    .trimEnd()
    .split("\n")
    .filter((row) => JSON.parse(row).file === "src/flow.ts").length;
  expect(count).toBeGreaterThan(0);
  const label = `Unindexed places ${count}`;
  const card = mapRows(page).getByRole("button", {
    name: `flow.ts · ${label}`,
    exact: true,
  });
  await expect(card).toHaveCount(1);
  await expect(
    mapRows(page).getByRole("button", { name: "legacy.js", exact: true }),
  ).toHaveCount(1);
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Filter" })
    .getByRole("button", { name: "Include tests" })
    .click();
  await page.keyboard.press("Escape");
  await expect(
    panel(page).getByRole("button", {
      name: /Unindexed places \d+ · Includes hidden test files/,
    }),
  ).toBeVisible();
  await expect(card).toHaveCount(1);
  await observeCard(page, "flow.ts");
  const point = await cardPoint(page);
  await page.mouse.move(point.x, point.y);
  await expect(
    page.getByRole("tooltip").getByText(label, { exact: true }),
  ).toBeVisible();
});

for (const input of [
  { basis: "policy", file: "views.rs", name: "render", count: 8 },
  { basis: "snapshot", file: "flow_test.go", name: "TestFlow", count: 2 },
]) {
  test(`hidden file definitions use the ${input.basis} test list and can be restored`, async ({
    page,
  }) => {
    if (input.basis === "policy") {
      const attachment = resolve(fixtures, "snapshot-structure-report");
      const policy = (
        await readFile(resolve(attachment, "gosanja.toml"), "utf8")
      ).replace("(^|/)tests/", "^src/views[.]rs$");
      const report = JSON.parse(
        await readFile(
          resolve(attachment, "expected/example-report.json"),
          "utf8",
        ),
      );
      report["policy-id"] =
        "sha256:" + createHash("sha256").update(policy).digest("hex");
      report.rules[0]["test-site-pattern"] = "^src/views[.]rs$";
      report.rules[0]["test-file-paths"] = ["src/views.rs"];
      await page.route("**/snap/snapshot-bundle/structure.json", (route) =>
        route.fulfill({ path: resolve(attachment, "expected/structure.json") }),
      );
      await page.route("**/snap/snapshot-bundle/gosanja.toml", (route) =>
        route.fulfill({ body: policy }),
      );
      await page.route(
        "**/snap/snapshot-bundle/structure-report.json",
        (route) => route.fulfill({ json: report }),
      );
      await openMap(page, "", "snapshot-bundle");
    } else {
      await openMap(page, "", "go-flow");
    }
    await page
      .getByRole("button", { name: "Excludes test files", exact: true })
      .click();
    await page
      .getByRole("button", { name: "Includes test files", exact: true })
      .click();
    await expect(
      page.getByRole("button", { name: "Excludes test files", exact: true }),
    ).toBeVisible();
    await searchDefinition(page, input.file);
    const tab = panel(page).getByRole("tab", {
      name: "Definitions",
      exact: true,
    });
    await tab.click();
    const content = panel(page).getByRole("tabpanel");
    await expect(content).toContainText(
      `${input.count} definitions hidden by tests`,
    );
    await expect(content.locator(".map-outline-row")).toHaveCount(0);
    await expect(panel(page).locator(".map-selection-totals")).toHaveCount(0);
    const incoming = panel(page).getByRole("tab", {
      name: "Incoming",
      exact: true,
    });
    await expect(incoming).toHaveText("Incoming");
    await incoming.click();
    await expect(content).toContainText("The test filter hides this file.");
    await tab.click();
    await content.getByRole("button", { name: "Include tests" }).click();
    await expect(tab).toContainText(String(input.count));
    const row = content.getByRole("button", { name: input.name, exact: true });
    await expect(row.locator(".map-outline-count")).toContainText(/[1-9]/);
    await page.getByRole("button", { name: "Open definition map" }).click();
    await expect.poll(() => address(page).map.scope.kind).toBe("file");
    await page
      .locator(".shell-status-preferences")
      .getByRole("button", { name: "Includes test files", exact: true })
      .click();
    await incoming.click();
    await expect(content).toContainText("The test filter hides this file.");
    await tab.click();
    await expect(content).toContainText(
      `${input.count} definitions hidden by tests`,
    );
    await content.getByRole("button", { name: "Include tests" }).click();
    await expect(
      content.getByRole("button", { name: new RegExp(input.name) }),
    ).toBeVisible();
  });
}

test("the filter keeps the line on hidden tests while the map redraws", async ({
  page,
}) => {
  const worker = await controlWorker(page);
  await openMap(page, "src", "ts-flow");
  await page
    .getByRole("button", { name: "Excludes test files", exact: true })
    .click();
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  const filter = page.getByRole("dialog", { name: "Filter" });
  const minimum = filter.getByRole("slider", { name: "Minimum references" });
  await filter.getByRole("button", { name: "Include tests" }).click();
  const impact = filter.getByRole("group", { name: "Tests" }).locator("p");
  await expect(impact).toContainText("hidden");
  const offset = async () =>
    (await minimum.boundingBox())!.y - (await filter.boundingBox())!.y;
  const drawn = await offset();
  await worker.hold({ kind: "map", actions: ["scene"] });
  await minimum.press("ArrowRight");
  await expect.poll(worker.count).toBe(1);
  await expect(impact).toHaveText("Opening map.");
  expect(await offset()).toBe(drawn);
  await worker.release();
  await expect(impact).toContainText("hidden");
});

test("focusing the map items opens a styled list over the unchanged canvas", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await openMap(page, "src");
  const surface = canvas(page);
  const original = await surface.boundingBox();
  const list = mapRows(page);
  const card = list.getByRole("button", { name: "views.rs", exact: true });
  await card.focus();
  await expect(card).toBeFocused();
  expect(await surface.boundingBox()).toEqual(original);
  await expect(list.getByRole("heading", { name: "Map items" })).toBeVisible();
  await expect(list.getByRole("list").first()).toHaveCSS(
    "list-style-type",
    "none",
  );
  await page.getByRole("button", { name: "Fit", exact: true }).focus();
  await expect(list).not.toBeInViewport();
  expect(await surface.boundingBox()).toEqual(original);
});

test("choosing a policy module opens its verified representative and restores it", async ({
  page,
}) => {
  await page.route("**/bundle/example.gj", (route) =>
    route.fulfill({
      path: resolve(fixtures, "snapshot-structure-report/example.gj"),
      contentType: "application/octet-stream",
    }),
  );
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  await pick(page, "entry");
  const tab = (name: string) => panel(page).getByRole("tab", { name });
  await expect(tab("Overview")).toHaveAttribute("aria-selected", "true");
  await expect(panel(page)).toContainText("Calls the renderer.");
  await tab("Source").click();
  await expect(source(page)).toContainText("src/lib.rs");
  await expect(source(page)).toContainText("SHA-256 verified");
  const selection = {
    kind: "boundary",
    scope: { kind: "policy-module", name: "entry", rule: "rendering" },
  };
  await expect.poll(() => address(page).map.selection).toEqual(selection);
  await page.reload();
  await expect(source(page)).toContainText("src/lib.rs");
  await expect(source(page)).toContainText("SHA-256 verified");
  await expect.poll(() => address(page).map.selection).toEqual(selection);
  await pick(page, "views");
  await tab("Source").click();
  await expect(
    panel(page).getByText(/No representative file could be determined/),
  ).toBeVisible();
  await expect(
    panel(page).getByRole("heading", { name: "Choose a file" }),
  ).toBeVisible();
  await panel(page)
    .getByRole("button", { name: "Choose a file in Explorer" })
    .click();
  await expect(
    page.locator(".map-explorer").getByRole("searchbox"),
  ).toBeFocused();
  await expect(source(page)).toBeHidden();
});

test("a file leads up to its module and each neighbour down to the lines that use it", async ({
  page,
}) => {
  await page.route("**/bundle/example.gj", (route) =>
    route.fulfill({
      path: resolve(fixtures, "snapshot-structure-report/example.gj"),
      contentType: "application/octet-stream",
    }),
  );
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  const modules = panel(page).getByRole("region", {
    name: "Modules and their roles",
  });
  await expect(modules.getByRole("button")).toHaveText([
    /entry\s*Calls the renderer\./,
    /views/,
  ]);
  await explorer(page).getByRole("button", { name: "Expand src" }).click();
  await explorer(page)
    .getByRole("row", { name: "views.rs", exact: true })
    .click();
  await expect(source(page)).toContainText("src/views.rs");
  await panel(page).getByRole("tab", { name: "Overview" }).click();
  await expect(source(page)).toHaveCount(0);

  const users = panel(page).getByRole("region", {
    name: "Where this file is used",
  });
  const entry = users.getByRole("button", { name: /^entry · / });
  await expect(entry).toHaveAccessibleName(/definitions? · \d+ sites?$/);
  await entry.focus();
  await entry.press("Enter");
  await expect(users).toContainText("Calls the renderer.");
  const group = users
    .locator(".map-neighbor-evidence .map-evidence-rows")
    .getByRole("button")
    .first();
  const name = await group.locator("span").nth(1).innerText();
  await group.click();
  await expect(users.getByRole("button", { name: "← " + name })).toBeVisible();
  await users
    .getByRole("button", { name: /^src\/lib\.rs:\d+/ })
    .first()
    .click();
  await expect(source(page)).toContainText("src/lib.rs");
  await expect(entry).toHaveAttribute("aria-expanded", "true");

  await panel(page).getByRole("button", { name: "In module views" }).click();
  const scope = { kind: "policy-module", rule: "rendering", name: "views" };
  await expect.poll(() => address(page).map.scope).toEqual(scope);
  const whole = panel(page).getByRole("region", {
    name: "Where this module is used",
  });
  await expect(
    whole.getByRole("button", { name: /^entry · Allowed · / }),
  ).toBeVisible();
  await expect(
    panel(page)
      .getByRole("region", { name: "What this module depends on" })
      .getByText("No references are recorded."),
  ).toBeVisible();
  await page.reload();
  await expect(whole).toBeVisible();
  await expect(source(page)).toHaveCount(0);
  await page.goBack();
  await expect(panel(page).getByRole("heading", { level: 2 })).toHaveText(
    "views.rs",
  );
});

test("without a policy a file leads up to its folder and apart from its neighbours", async ({
  page,
}) => {
  await openMap(page, "src");
  await pick(page, "views.rs");
  await expect(source(page)).toBeVisible();
  await panel(page).getByRole("tab", { name: "Overview" }).click();
  await expect(
    panel(page)
      .getByRole("region", { name: "Where this file is used" })
      .getByRole("button", { name: /^src\/lib\.rs · / }),
  ).toBeVisible();
  await panel(page).getByRole("button", { name: "In folder src" }).click();
  await expect.poll(() => address(page).map.selection).toBeUndefined();
  await expect(
    panel(page).getByRole("region", { name: "Where this folder is used" }),
  ).toBeVisible();
  await expect(
    panel(page).getByRole("button", { name: /^In folder/ }),
  ).toHaveCount(0);
});

/** Opens the map again from a link with these parts of it changed. */
async function relink(page: Page, map: object) {
  const link = new URL(page.url());
  const view = address(page);
  link.searchParams.set(
    "view",
    JSON.stringify({ ...view, map: { ...view.map, ...map } }),
  );
  await page.goto(link.href);
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
}

const folder = (path: string) => ({
  kind: "boundary",
  scope: { kind: "directory", path },
});

test("a linked selection keeps its name while the map shows only what holds it", async ({
  page,
}) => {
  const heading = panel(page).getByRole("heading", { level: 2 });
  await openMap(page, "", "rust-flow", []);
  await relink(page, { selection: folder("app/src") });
  await expect(
    panel(page).getByRole("region", { name: "Where this folder is used" }),
  ).toBeVisible();
  await expect(heading).toHaveText("app/src");
  await relink(page, { selection: { kind: "file", path: "app/src/main.rs" } });
  await expect(heading).toHaveText("main.rs");
});

test("a linked folder that the snapshot lacks says so on Overview", async ({
  page,
}) => {
  await openMap(page, "", "rust-flow");
  await relink(page, { selection: folder("gone") });
  await expect(
    panel(page)
      .getByRole("tabpanel", { name: "Overview" })
      .getByText("Evidence is unavailable in this scope."),
  ).toBeVisible();
});

for (const saved of [undefined, "source"])
  test(`a folder linked with ${saved ?? "no"} panel stays on Overview while its lines open`, async ({
    page,
  }) => {
    await openMap(page, "kit/src", "rust-flow");
    await relink(page, { panel: saved });
    const users = panel(page).getByRole("region", {
      name: "Where this folder is used",
    });
    const user = users.getByRole("button", { name: /^app\/src · / });
    const groups = users.locator(".map-neighbor-evidence .map-evidence-rows");
    await user.click();
    await groups.getByRole("button").first().click();
    const line = users.getByRole("button", { name: /^app\/src\/main\.rs:\d+/ });
    await line.first().click();
    await expect(source(page)).toContainText("app/src/main.rs");
    await expect(
      panel(page).getByRole("tab", { name: "Overview" }),
    ).toHaveAttribute("aria-selected", "true");
    await expect(user).toHaveAttribute("aria-expanded", "true");

    // Other references may leave the line out, so the part starts over.
    await page.getByRole("button", { name: "Filter", exact: true }).click();
    await page
      .getByRole("dialog", { name: "Filter" })
      .getByRole("checkbox", { name: "Import", exact: true })
      .click();
    await page.keyboard.press("Escape");
    await expect(source(page)).toHaveCount(0);
    await expect(user).toHaveAttribute("aria-expanded", "true");
    await expect(line).toHaveCount(0);
    await expect(groups.getByRole("button").first()).toBeVisible();
  });

test("a part that only tests use closes its line with the tests and returns with them", async ({
  page,
}) => {
  await openMap(page, "calls-lib/src", "rust-calls");
  await page
    .getByRole("button", { name: "Excludes test files", exact: true })
    .click();
  const users = panel(page).getByRole("region", {
    name: "Where this folder is used",
  });
  const tests = users.getByRole("button", { name: /^calls-lib\/tests · / });
  const evidence = users.locator(".map-neighbor-evidence");
  await tests.click();
  await evidence.locator(".map-evidence-rows button").first().click();
  await users
    .getByRole("button", { name: /^calls-lib\/tests\/mount\.rs:\d+/ })
    .first()
    .click();
  await expect(source(page)).toContainText("calls-lib/tests/mount.rs");

  await page
    .getByRole("button", { name: "Includes test files", exact: true })
    .click();
  await expect(tests).toHaveCount(0);
  await expect(
    users.getByRole("button", { name: /^calls-app\/src · / }),
  ).toBeVisible();
  await expect(evidence).toHaveCount(0);
  await expect(source(page)).toHaveCount(0);

  await page
    .getByRole("button", { name: "Excludes test files", exact: true })
    .click();
  await expect(tests).toHaveAttribute("aria-expanded", "true");
  await expect(
    evidence.locator(".map-evidence-rows button").first(),
  ).toBeVisible();
  await expect(source(page)).toHaveCount(0);
});

test("Escape leads from the unindexed places back to Overview", async ({
  page,
}) => {
  await openMap(page, "src");
  await panel(page)
    .getByRole("button", { name: /^Unindexed places/ })
    .click();
  const overview = panel(page).getByRole("tab", { name: "Overview" });
  await expect(overview).toHaveAttribute("aria-selected", "false");
  await canvas(page).press("Escape");
  await expect(overview).toHaveAttribute("aria-selected", "true");
});

test("the scope inspector exposes every filtered direction with its count", async ({
  page,
}) => {
  await openMap(page, "src", "ts-flow");
  await page
    .getByRole("button", { name: "Excludes test files", exact: true })
    .click();
  const dependencies = panel(page).getByRole("region", {
    name: "Largest dependencies",
  });
  const list = dependencies.getByRole("list");
  const show = dependencies.getByRole("button", { name: "Show all" });
  await expect(list.getByRole("listitem")).toHaveCount(4);
  await expect(show).toBeVisible();
  await show.click();
  await expect(list.getByRole("listitem")).toHaveCount(7);
  const lesser = list.getByRole("button", {
    name: /flow\.ts → legacy\.js.*3 sites/,
  });
  await dependencies.getByRole("button", { name: "Show less" }).press("Enter");
  await expect(list.getByRole("listitem")).toHaveCount(4);
  await show.click();
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  const filter = page.getByRole("dialog", { name: "Filter" });
  const minimum = filter.getByRole("slider", { name: "Minimum references" });
  for (const value of ["2", "3", "4"]) {
    await minimum.press("ArrowRight");
    await expect(minimum).toHaveValue(value);
    await expect(minimum).toHaveAttribute("max", "28");
  }
  await page.keyboard.press("Escape");
  await expect(list.getByRole("listitem")).toHaveCount(6);
  await expect(lesser).toHaveCount(0);
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await filter.getByRole("button", { name: "Clear filters" }).click();
  await page.keyboard.press("Escape");
  await expect(list.getByRole("listitem")).toHaveCount(7);
  await lesser.press("Enter");
  await expect
    .poll(() => address(page).map.selection)
    .toMatchObject({
      kind: "direction",
      direction: {
        from: { path: "src/flow.ts" },
        to: { path: "src/legacy.js" },
      },
    });
});

test("an incomplete structure report names the missing file and lets the user open a verified bundle", async ({
  page,
}) => {
  const attachment = resolve(fixtures, "snapshot-structure-report");
  await page.route("**/snap/snapshot-bundle/structure.json", (route) =>
    route.fulfill({ path: resolve(attachment, "expected/structure.json") }),
  );
  await page.route("**/snap/snapshot-bundle/gosanja.toml", (route) =>
    route.fulfill({ path: resolve(attachment, "gosanja.toml") }),
  );
  await openMap(page, "", "snapshot-bundle");
  await expect(
    page
      .locator(".map-panel-notice")
      .filter({ hasText: "Missing structure-report.json" }),
  ).toBeVisible();
  await showSummary(page);
  await expect(
    page.getByText(/Missing structure-report.json/).first(),
  ).toBeVisible({ timeout: 3000 });
  const [picker] = await Promise.all([
    page.waitForEvent("filechooser"),
    page
      .getByRole("button", { name: "Open snapshot bundle (.gj)" })
      .press("Enter"),
  ]);
  await picker.setFiles(resolve(attachment, "example.gj"));
  await expect(canvas(page)).toHaveAttribute("data-ready", "true");
  await expect(
    mapRows(page).getByRole("button", { name: "entry", exact: true }),
  ).toBeAttached();
  await showSummary(page);
  await expect(page.getByText(/Missing structure-report.json/)).toHaveCount(0);
  await expect(page.locator("table.summary-rules")).toBeVisible();
});

test("a bookmark shows the selected card in a large folder", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.addInitScript(() => {
    const paint = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (text, x, y, width) {
      if (text.startsWith("card_66")) {
        const point = this.getTransform().transformPoint({ x, y });
        if (
          point.x >= 0 &&
          point.y >= 0 &&
          point.x < this.canvas.width &&
          point.y < this.canvas.height
        )
          this.canvas.dataset.cardVisible = text;
      }
      paint.call(this, text, x, y, width);
    };
  });
  await openLargeFolderFixture(page, true, false, "wide/card_66.rs");
  await expect(canvas(page)).toHaveAttribute(
    "data-painted-selection",
    /^card:/,
  );
  await expect(canvas(page)).toHaveAttribute("data-card-visible", "card_66.rs");
});

test("closing the reader recenters the map with a file selected", async ({
  page,
}) => {
  await openMap(page, "src");
  await observeCard(page, "views.rs");
  const target = await cardPoint(page);
  await page.mouse.click(target.x, target.y);
  await expect(canvas(page)).toHaveAttribute(
    "data-painted-selection",
    /^card:/,
  );
  const start = await cardPoint(page);
  const width = (await canvas(page).boundingBox())!.width;
  await page.getByRole("button", { name: "Toggle reader" }).click();
  await expect
    .poll(async () => (await canvas(page).boundingBox())!.width)
    .toBeGreaterThan(width + 100);
  await expect
    .poll(async () => {
      const extra = (await canvas(page).boundingBox())!.width - width;
      return Math.abs((await cardPoint(page)).x - start.x - extra / 2);
    })
    .toBeLessThan(2);
});

test("the layer map keeps both ends in place while their boundary changes", async ({
  page,
}) => {
  await page.route("**/bundle/example.gj", (route) =>
    route.fulfill({
      path: resolve(fixtures, "snapshot-structure-report/example.gj"),
      contentType: "application/octet-stream",
    }),
  );
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await page
    .getByRole("button", { name: "Layer map", exact: true })
    .click({ timeout: 3500 });
  const board = page.getByRole("region", { name: "Layer map", exact: true });
  const entry = board.getByRole("button", { name: "entry", exact: true });
  const views = board.getByRole("button", { name: "views", exact: true });
  await expect(entry).toBeVisible();
  const start = await entry.boundingBox();
  await entry.click();
  await expect(board).toContainText("Calls the renderer.");
  await expect(
    board.locator('[data-flow="outgoing"] button').first(),
  ).toContainText("views");
  await views.click();
  await expect(
    board.locator('[data-flow="inside"] button').first(),
  ).toContainText("views");
  expect(await entry.boundingBox()).toEqual(start);
  await page.reload();
  await expect(entry).toHaveAttribute("aria-pressed", "true");
  await expect(views).toHaveAttribute("aria-pressed", "true");
  await board.locator('[data-flow="inside"] button').first().click();
  await expect(canvas(page)).toHaveAttribute(
    "data-painted-selection",
    /^edge:/,
  );
  await page.goBack();
  await expect(views).toHaveAttribute("aria-pressed", "true");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(entry).toBeInViewport();
  await expect(views).toBeInViewport();
  await entry.press("Escape");
  await expect(views).toHaveAttribute("aria-pressed", "false");
});
