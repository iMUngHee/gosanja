import {
  controlWorker,
  observeCard,
  cardPoint,
  openComparison,
  chooseSetting,
  chooseLanguage,
  showSummary,
} from "./shell-controls.ts";
import { expect, test } from "@playwright/test";
import type { Locator, Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { cp, mkdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { env as hostEnvironment } from "node:process";
import { fileURLToPath } from "node:url";

const fixtures =
  hostEnvironment.GOSANJA_FIXTURES ??
  fileURLToPath(new URL("../../../fixtures", import.meta.url));
const fixture = resolve(fixtures, "diff-basic");

async function pickFiles(
  button: Locator,
  files: Parameters<Locator["setInputFiles"]>[0],
) {
  const [chooser] = await Promise.all([
    button.page().waitForEvent("filechooser"),
    button.click(),
  ]);
  await chooser.setFiles(files);
}

async function chooseBundles(page: Page, diff = resolve(fixture, "expected")) {
  const separate = page.getByRole("button", {
    name: "Open separate comparison inputs",
  });
  if (await separate.isVisible()) await separate.click();
  for (const [label, folder] of [
    ["Old snapshot", resolve(fixture, "old", "expected")],
    ["New snapshot", resolve(fixture, "new", "expected")],
    ["Structural diff", diff],
  ] as const) {
    await pickFiles(
      page
        .getByRole("group", { name: label })
        .getByRole("button", { name: "Choose folder" }),
      folder,
    );
  }
}

async function comparisonDigests() {
  const bundleFiles = [
    "manifest.json",
    "files.jsonl",
    "entities.jsonl",
    "externals.jsonl",
    "targets.jsonl",
    "relations.jsonl",
    "syntax.jsonl",
    "gaps.jsonl",
  ];
  return Object.fromEntries(
    await Promise.all(
      ["old", "new", "diff"].map(async (role) => {
        const files =
          role === "diff"
            ? [
                "manifest.json",
                "entities.jsonl",
                "externals.jsonl",
                "relations.jsonl",
                "candidates.jsonl",
              ]
            : bundleFiles;
        const folder =
          role === "diff"
            ? resolve(fixture, "expected")
            : resolve(fixture, role, "expected");
        return [
          role,
          await Promise.all(
            files.map(async (name) => [
              name,
              createHash("sha256")
                .update(await readFile(resolve(folder, name)))
                .digest("hex"),
            ]),
          ),
        ];
      }),
    ),
  );
}

async function attachEvidence(page: Page, value: object) {
  await showDiffPanel(page);
  await page.getByLabel("Attach commit evidence").setInputFiles({
    name: "comparison.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify(value) + "\n"),
  });
}

async function showDiffPanel(page: Page) {
  const toggle = page.locator(".paired-diff-evidence > button");
  if ((await toggle.getAttribute("aria-expanded")) !== "true")
    await toggle.press("Enter");
}

function pairedAddress(url: string) {
  return JSON.parse(new URL(url).searchParams.get("comparePair")!);
}

const archiveFixture = resolve(fixtures, "comparison-bundle", "example.gj");
const archiveVerified =
  "The included diff was checked against the snapshots and was not recalculated.";

test("a comparison file opens both verified original sources", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await pickFiles(
    page.getByRole("button", { name: "Choose comparison file (.gj)" }),
    archiveFixture,
  );
  await expect(page.getByText(archiveVerified)).toBeVisible();
  await showDiffPanel(page);
  await page.getByRole("button", { name: /^Internal changes/ }).click();
  await page
    .getByRole("searchbox", { name: "Find changes in this group" })
    .fill("old_name");
  await page
    .locator(".compare-change-list button")
    .filter({ hasText: "old_name" })
    .click();
  const readers = page.locator(
    ".paired-source-dock .source[data-source-revision]",
  );
  await expect(readers).toHaveCount(2);
  await expect(readers.first().locator("mark.definition")).toHaveText(
    "old_name",
  );
});

for (const admission of ["archive", "triplet"] as const) {
  test(`the ${admission} comparison opens a removed definition on the old snapshot and Back restores evidence`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.goto("/viewer/?lang=en");
    await openComparison(page);
    if (admission === "archive") {
      await pickFiles(
        page.getByRole("button", { name: "Choose comparison file (.gj)" }),
        archiveFixture,
      );
    } else {
      await chooseBundles(page);
      await page
        .getByRole("button", { name: "Open comparison", exact: true })
        .click();
    }
    await showDiffPanel(page);
    await page
      .getByRole("button", { name: "Internal changes", exact: true })
      .click();
    const find = page.getByRole("searchbox", {
      name: "Find changes in this group",
    });
    await find.fill("old_name");
    const row = page
      .locator(".compare-change-list li")
      .filter({ hasText: "old_name" });
    await row.locator("[data-compare-select]").click();
    const receipt = await page.evaluate(
      () =>
        performance.getEntriesByName("gosanja.compare.admitted")[0]?.startTime,
    );
    const comparison = pairedAddress(page.url()).bookmark.diff.selection.item;
    const action = {
      name: "Open definition map · Old · old_name",
      exact: true,
    };
    if (admission === "triplet") {
      await page
        .locator(".compare-row-detail")
        .getByRole("button", action)
        .press("Enter");
    } else {
      await row.getByRole("button", action).click();
    }
    const focused = page.getByRole("button", {
      name: "Selected definition",
      exact: true,
    });
    await expect(focused).toHaveAttribute("aria-pressed", "true");
    const view = JSON.parse(new URL(page.url()).searchParams.get("view")!);
    expect(view.map.scope.path).toBe("src/lib.rs");
    expect(view.map.scope.view.anchor).toBe(
      "d:" +
        createHash("sha256")
          .update("cargo:diff-basic:lib/old_name().")
          .digest("base64url"),
    );
    const reader = page.getByRole("region", { name: "Source evidence" });
    if (admission === "triplet")
      await reader
        .getByLabel("Choose source folder", { exact: true })
        .setInputFiles(resolve(fixture, "old"));
    await expect(reader).toContainText("SHA-256 verified");
    await expect(
      reader.locator("mark").filter({ hasText: "old_name" }),
    ).toHaveCount(1);
    for (const pass of [0, 1]) {
      if (pass) {
        await page.goForward();
        await expect(focused).toHaveAttribute("aria-pressed", "true");
      }
      await page.goBack();
      await expect(
        page.locator(".compare-row-detail").getByRole("button", action),
      ).toBeVisible();
      expect(pairedAddress(page.url()).bookmark.diff.selection.item).toEqual(
        comparison,
      );
      expect(
        await page.evaluate(
          () =>
            performance.getEntriesByName("gosanja.compare.admitted")[0]
              ?.startTime,
        ),
      ).toBe(receipt);
    }
  });
}

test("Compare opens a dropped bundle", async ({ page }) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  const dataTransfer = await page.evaluateHandle(
    (encoded) => {
      const files = new DataTransfer();
      const data = Uint8Array.from(atob(encoded), (byte) => byte.charCodeAt(0));
      files.items.add(
        new File([data], "example.gj", { type: "application/zip" }),
      );
      return files;
    },
    (await readFile(archiveFixture)).toString("base64"),
  );
  await page.locator(".compare-open").dispatchEvent("drop", { dataTransfer });
  await expect(page.getByText(archiveVerified)).toBeVisible();
  await dataTransfer.dispose();
});

test("the shared snapshot file dialog opens a comparison bundle", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page.locator(".shell-command-button").click();
  const file = page.waitForEvent("filechooser");
  await page.getByRole("option", { name: "Choose snapshot files" }).click();
  await (await file).setFiles(archiveFixture);
  await expect(page.getByText(archiveVerified)).toBeVisible();
  await expect(
    page.locator(".paired-workspace canvas[data-ready=true]"),
  ).toBeVisible();
});

test("Compare keeps the legend inside the map and the filter on its title row", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(archiveFixture);
  const compare = page.locator(".paired-workspace");
  const title = compare.getByRole("heading", { level: 1 });
  const filter = compare.getByRole("button", { name: "Filter", exact: true });
  const legend = compare.locator(".paired-legend");
  const map = compare.locator("canvas[data-ready=true]").first();
  await expect(map).toBeVisible();
  const [titleBox, filterBox, legendBox, mapBox] = await Promise.all(
    [title, filter, legend, map].map((locator) => locator.boundingBox()),
  );
  expect(filterBox!.y).toBeLessThan(titleBox!.y + titleBox!.height);
  expect(legendBox!.y).toBeGreaterThanOrEqual(mapBox!.y);
  await compare
    .getByRole("row", { name: "src", exact: true })
    .getByText("src", { exact: true })
    .dblclick();
  await expect(compare.locator(".paired-scope-path")).toHaveText("src");
  const toolbar = compare.locator(".paired-toolbar");
  await expect
    .poll(() => toolbar.evaluate((row) => row.scrollWidth - row.clientWidth))
    .toBe(0);
  await filter.press("Enter");
  const filters = page.getByRole("dialog", { name: "Filter" });
  await expect(filters).toBeVisible();
  await expect(filters).toHaveCSS("font-size", "13px");
  await expect(filters).toHaveCSS("line-height", "18px");
  await expect(filters).toHaveCSS("outline-style", "none");
  await expect(filters.getByRole("group", { name: "Tests" })).toBeVisible();
  await expect(
    filters.getByRole("group", { name: "Reference roles" }),
  ).toBeVisible();
  const slider = filters.getByRole("slider", {
    name: "Minimum references",
    exact: true,
  });
  const range = await slider.boundingBox();
  const value = await filters.locator("output").boundingBox();
  expect(range).not.toBeNull();
  expect(value).not.toBeNull();
  expect(
    Math.abs(range!.y + range!.height / 2 - value!.y - value!.height / 2),
  ).toBeLessThan(1);
  await expect(
    filters.getByRole("button", { name: "Clear filters" }),
  ).toHaveCSS("border-top-style", "solid");
  await page.keyboard.press("Escape");
  await expect(filter).toBeFocused();
});

test("Compare clears selection on empty click and Escape but keeps it after panning", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(archiveFixture);
  const compare = page.locator(".paired-workspace");
  const surface = compare.locator(
    ".compound-map-surface canvas[data-ready=true]",
  );
  await expect(surface).toBeVisible();
  await observeCard(page, "src");
  const card = await cardPoint(page);
  await page.mouse.click(card.x, card.y);
  await expect(surface).toHaveAttribute("data-painted-selection", /^card:/);
  const bounds = (await surface.boundingBox())!;
  const empty = { x: bounds.x + 8, y: bounds.y + 8 };
  await page.mouse.move(empty.x, empty.y);
  await page.mouse.down();
  await page.mouse.move(empty.x + 30, empty.y + 24, { steps: 3 });
  await page.mouse.up();
  await expect(surface).toHaveAttribute("data-painted-selection", /^card:/);
  await page.mouse.click(empty.x, empty.y);
  await expect(surface).toHaveAttribute("data-painted-selection", "");
  await expect(compare.locator(".paired-selection h2")).toHaveText(
    "Changes in scope",
  );
  await expect
    .poll(() => pairedAddress(page.url()).bookmark.selection)
    .toBeUndefined();
  await page.goBack();
  await expect(surface).toHaveAttribute("data-painted-selection", /^card:/);
  await surface.press("Escape");
  await expect(surface).toHaveAttribute("data-painted-selection", "");
  await expect(compare.locator(".paired-selection h2")).toHaveText(
    "Changes in scope",
  );
});

for (const width of [1280, 390])
  test(`the filter at ${width} px holds still when the scope it opened in arrives`, async ({
    page,
  }) => {
    const worker = await controlWorker(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/viewer/?lang=en");
    await page
      .getByLabel("Choose snapshot files", { exact: true })
      .setInputFiles(archiveFixture);
    const compare = page.locator(".paired-workspace");
    await expect(
      compare.locator("canvas[data-ready=true]").first(),
    ).toBeVisible();
    await worker.hold({ kind: "comparePairedMap", scope: "directory" });
    await compare
      .getByRole("row", { name: "src", exact: true })
      .getByText("src", { exact: true })
      .dblclick();
    await expect.poll(worker.count).toBe(1);
    await page.setViewportSize({ width, height: 800 });
    await compare.getByRole("button", { name: "Filter", exact: true }).click();
    const filters = page.getByRole("dialog", { name: "Filter" });
    const places = async () => {
      const { x, y, width } = (await filters.boundingBox())!;
      const controls = [
        filters.getByRole("slider"),
        filters.getByRole("button", { name: "Clear filters" }),
      ];
      return [
        { x, y, width },
        ...(await Promise.all(
          controls.map((control) => control.boundingBox()),
        )),
      ];
    };
    const impact = filters.locator("footer").getByRole("status");
    await expect(impact).toHaveText("Opening map.");
    const opened = await places();
    await worker.release();
    await expect(impact).toContainText("hidden in this scope");
    expect(await places()).toEqual(opened);
  });

test("a failed paired scope restores the admitted graph and can be retried", async ({
  page,
}) => {
  const worker = await controlWorker(page);
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(archiveFixture);
  const compare = page.locator(".paired-workspace");
  const map = compare.locator(".compound-map-surface canvas");
  await expect(map).toHaveAttribute("data-ready", "true");
  await observeCard(page, "src");
  const original = await map.elementHandle();
  const bounds = await map.boundingBox();
  await worker.hold({ kind: "comparePairedMap", scope: "directory" });
  const src = compare.getByRole("row", { name: "src", exact: true });
  await src.getByText("src", { exact: true }).dblclick();
  await expect.poll(worker.count).toBe(1);
  await expect(map).toHaveAttribute("aria-busy", "true");
  await expect(map).toHaveAttribute("data-ready", "true");
  expect(await map.boundingBox()).toEqual(bounds);
  const pendingHistory = await page.evaluate(() => history.length);
  await worker.release(true);
  await expect(map).toHaveAttribute("aria-busy", "false");
  await expect
    .poll(() => pairedAddress(page.url()).bookmark.scope)
    .toEqual({ kind: "snapshot" });
  expect(await page.evaluate(() => history.length)).toBe(pendingHistory);
  const retry = compare.getByRole("button", { name: "Try again" });
  await expect(retry).toBeVisible();
  await src.click();
  await expect(retry).toBeVisible();
  const point = await cardPoint(page);
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  await page.mouse.move(point.x + 42, point.y + 20);
  await page.mouse.up();
  const reset = compare.getByRole("button", { name: "Reset layout" });
  await expect(reset).toBeVisible();
  await expect(retry).toBeVisible();
  expect(
    await page.evaluate(() =>
      Object.keys(localStorage).filter((key) =>
        key.startsWith("gosanja:map-pins:"),
      ),
    ),
  ).toEqual([]);
  await retry.click();
  await expect(map).toHaveAttribute("aria-busy", "false");
  await expect(reset).toHaveCount(0);
  await expect
    .poll(() => pairedAddress(page.url()).bookmark.scope)
    .toEqual({
      kind: "directory",
      path: "src",
    });
  expect(await original.evaluate((node) => node.isConnected)).toBe(true);
});

test("the Compare cycle tile follows the test basis switch", async ({
  page,
}) => {
  const snapshotWithTests = resolve(fixtures, "rust-targets", "expected");
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(snapshotWithTests);
  await openComparison(page);
  await page
    .getByRole("button", { name: "Choose the previous snapshot" })
    .click();
  await page
    .getByLabel("Previous snapshot folder")
    .setInputFiles(snapshotWithTests);
  const cycle = page
    .locator(".paired-figures > div")
    .filter({ hasText: "Files in cycles" });
  await expect(cycle).toContainText("Excludes test files");
  await page
    .locator(".shell-status")
    .getByRole("button", { name: "Excludes test files", exact: true })
    .press("Enter");
  await expect(cycle).toContainText("Includes test files");
  await page
    .locator(".shell-status")
    .getByRole("button", { name: "Includes test files", exact: true })
    .press("Enter");
  await expect(cycle).toContainText("Excludes test files");
});

test("Korean comparison spells out the newly added dependencies", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=ko");
  await page
    .getByLabel("스냅샷 파일 고르기", { exact: true })
    .setInputFiles(archiveFixture);
  const tree = page.getByRole("treegrid");
  await tree
    .getByRole("row", { name: "src", exact: true })
    .getByText("src", { exact: true })
    .dblclick();
  await expect(page.locator(".paired-figures")).toContainText(
    /새로 생김 \d+ · 없어짐 \d+ · 바뀜 \d+/,
  );
});

test("the previous snapshot picker opens the matching pair from Map", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page.locator(".shell-command-button").click();
  const folder = page.waitForEvent("filechooser");
  await page.getByRole("option", { name: "Choose snapshot folder" }).click();
  await (await folder).setFiles(resolve(fixture, "new", "expected"));
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
  await openComparison(page);
  await page
    .getByRole("button", { name: "Choose the previous snapshot" })
    .click();
  await page
    .getByLabel("Previous snapshot folder")
    .setInputFiles(resolve(fixture, "old", "expected"));
  await expect(
    page.locator(".paired-workspace canvas[data-ready=true]"),
  ).toBeVisible();
  await expect(
    page.getByText("gosanja diff OLD NEW --bundle --out comparison.gj"),
  ).toBeVisible();

  const tree = page.getByRole("treegrid", { name: "Explorer", exact: true });
  await tree.getByRole("button", { name: "Expand src" }).click();
  await tree.getByRole("button", { name: "Expand lib.rs" }).click();
  await tree.getByRole("row", { name: "old_name", exact: true }).press("Enter");
  await page
    .locator(".paired-source-dock")
    .getByRole("button", {
      name: "Open definition map",
      exact: true,
    })
    .press("Enter");
  await expect(
    page.getByRole("button", { name: "Selected definition", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  const reader = page.getByRole("region", { name: "Source evidence" });
  await reader
    .getByLabel("Choose source folder", { exact: true })
    .setInputFiles(resolve(fixture, "old"));
  await expect(reader).toContainText("SHA-256 verified");
  await expect(
    reader.locator("mark").filter({ hasText: "old_name" }),
  ).toHaveCount(1);
});

test("Compare shows an address failure and can open the same address again", async ({
  page,
}) => {
  let requests = 0;
  await page.route("**/example.gj", (route) => {
    requests++;
    return requests === 1
      ? route.fulfill({ status: 500, body: "Fixture comparison failure" })
      : route.fulfill({ path: archiveFixture, contentType: "application/zip" });
  });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  const form = page.locator(".compare-open");
  await expect(form.locator(".shell-primary")).toHaveCount(1);
  const file = form.getByRole("button", {
    name: "Choose comparison file (.gj)",
  });
  await expect(file).toHaveCSS("justify-content", "center");
  await page
    .getByLabel("Comparison file address")
    .fill(new URL("/example.gj", page.url()).href);
  const open = form.getByRole("button", {
    name: "Open comparison bundle",
    exact: true,
  });
  await open.click();
  const failure = form.getByRole("region", {
    name: "Could not open comparison.",
  });
  await expect(failure.getByRole("alert")).toBeVisible();
  const details = failure.getByRole("button", { name: "Technical diagnostic" });
  await expect(details).toHaveAttribute("aria-expanded", "false");
  await details.press("Enter");
  await expect(failure.locator("pre")).toHaveText("example.gj");
  const retry = failure.getByRole("button", { name: "Try again", exact: true });
  await expect(retry).toBeEnabled();
  await retry.click();
  await expect(page.getByText(archiveVerified)).toBeVisible();
  expect(requests).toBe(2);
});

test("a malformed comparison bundle leaves the current comparison available", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  const comparisonFile = page.getByRole("button", {
    name: "Choose comparison file (.gj)",
  });
  await pickFiles(comparisonFile, archiveFixture);
  await expect(page.getByText(archiveVerified)).toBeVisible();
  const filter = page.getByRole("searchbox", { name: "Filter file tree" });
  await filter.fill("lib.rs");

  await page.getByRole("button", { name: "Open another comparison" }).click();
  const bytes = await readFile(archiveFixture);
  await pickFiles(comparisonFile, {
    name: "incomplete.gj",
    mimeType: "application/zip",
    buffer: bytes.subarray(0, bytes.length - 20),
  });
  await expect(page.getByRole("alert")).toBeVisible();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(filter).toHaveValue("lib.rs");
});

test("canceling a comparison download restores the open comparison", async ({
  page,
}) => {
  const response = Promise.withResolvers<void>();
  await page.route("**/pending.gj", async (route) => {
    await response.promise;
    await route
      .fulfill({ path: archiveFixture, contentType: "application/zip" })
      .catch(() => {});
  });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await pickFiles(
    page.getByRole("button", { name: "Choose comparison file (.gj)" }),
    archiveFixture,
  );
  await expect(page.getByText(archiveVerified)).toBeVisible();
  await page.getByRole("button", { name: "Open another comparison" }).click();
  await page
    .getByLabel("Comparison file address")
    .fill(new URL("/pending.gj", page.url()).href);
  try {
    await Promise.all([
      page.waitForRequest("**/pending.gj"),
      page.getByRole("button", { name: "Open comparison bundle" }).click(),
    ]);
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
  } finally {
    response.resolve();
  }
  await expect(page.getByText(archiveVerified)).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Changes in scope", exact: true }),
  ).toBeVisible();
});

test("a compact comparison opens a verified definition and keeps the shared map reachable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await pickFiles(
    page.getByRole("button", { name: "Choose comparison file (.gj)" }),
    archiveFixture,
  );
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Changes in scope", exact: true })
    .press("Enter");
  await showDiffPanel(page);
  await page
    .getByRole("button", { name: "Internal changes", exact: true })
    .press("Enter");
  await page
    .getByRole("searchbox", { name: "Find changes in this group" })
    .fill("old_name");
  await page
    .locator(".compare-change-list button")
    .filter({ hasText: "old_name" })
    .press("Enter");
  const readers = page.locator(
    ".paired-source-dock .source[data-source-revision]",
  );
  await expect(readers).toHaveCount(2);
  await expect(readers.first().locator("mark.definition")).toHaveText(
    "old_name",
  );
  await expect(
    page.locator(
      ".paired-workspace select, .paired-workspace input[type=checkbox], .paired-workspace details",
    ),
  ).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    390,
  );
  await page
    .getByRole("button", { name: "Close source", exact: true })
    .press("Enter");
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
});

test("a rejected comparison keeps the prior comparison available", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  const verdict = page.locator(".compound-map-surface canvas[data-ready=true]");
  await expect(verdict).toBeVisible();
  await page.getByRole("button", { name: "Open another comparison" }).click();
  await chooseBundles(page, resolve(fixture, "new", "expected"));
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  await expect(page.getByRole("alert")).toBeVisible();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(verdict).toBeVisible();
});

test("direction rows and details share exact site evidence and preserve selection on Back", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  await showDiffPanel(page);
  await page.getByRole("button", { name: /^Module dependencies/ }).click();
  const row = page
    .locator(".compare-change-list button")
    .filter({ hasText: "src/bin → src" });
  await row.click();
  const detail = page.locator(".compare-row-detail");
  await expect(
    detail.getByRole("heading", { name: "src/bin → src" }),
  ).toBeVisible();
  await expect(
    detail.getByText("No attachment", { exact: true }),
  ).toBeVisible();

  const bundles = await comparisonDigests();
  const fileCommit = "2".repeat(40);
  const exactCommit = "3".repeat(40);
  const attachment = {
    format: "gosanja-commit-evidence",
    version: "1.0",
    object_format: "sha1",
    git_version: "2.56.0",
    history: "first-parent-interval",
    revisions: { old: "1".repeat(40), new: fileCommit },
    bundles,
    entries: [],
    interval_commits: {
      coverage: "complete",
      reasons: [],
      items: [
        {
          oid: fileCommit,
          subject: "File history subject",
          path_coverage: "complete",
          paths: [
            {
              old_path: null,
              new_path: "src/bin/extra.rs",
              added: 1,
              removed: 0,
              binary: false,
            },
          ],
        },
      ],
    },
  };
  const totalSites = async (side: string) =>
    (
      await readFile(
        resolve(fixture, side, "expected", "relations.jsonl"),
        "utf8",
      )
    )
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line))
      .reduce(
        (count, row) => count + (row.rel === "ref" ? row.sites.length : 0),
        0,
      );
  const total = (await totalSites("old")) + (await totalSites("new"));
  await attachEvidence(page, { ...attachment, version: "1.2" });
  await expect(page.getByRole("alert")).toContainText(
    "The commit evidence has an invalid format.",
  );
  await attachEvidence(page, attachment);
  await expect(row).toContainText(/1 commit touched these files/);
  await expect(detail).toContainText(/1 commit touched these files/);
  await expect(detail).not.toContainText("File history subject");
  await attachEvidence(page, {
    ...attachment,
    version: "1.1",
    interval_commits: {
      ...attachment.interval_commits,
      coverage: "truncated",
      reasons: ["path_limit"],
      items: [
        ...attachment.interval_commits.items,
        {
          ...attachment.interval_commits.items[0],
          oid: exactCommit,
          subject: "Exact reference subject",
        },
      ],
    },
    reference_sites: {
      coverage: "truncated",
      counts: {
        recorded: total,
        unchanged: total - 2,
        attributed: 1,
        ambiguous: 0,
        unavailable: 0,
        omitted: 1,
      },
      reasons: { trace_limit: 1 },
      git_calls: 1,
      items: [
        {
          side: "new",
          from: "cargo:diff-basic:shared/main().~1",
          to: "cargo:diff-basic:lib/width().",
          roles: [],
          path: "src/bin/extra.rs",
          range: [1, 24, 1, 29],
          status: "attributed",
          reason: null,
          commits: [
            {
              oid: exactCommit,
              subject: "Exact reference subject",
              added: 1,
              removed: 0,
              methods: ["line_history"],
              file_scope: "narrow",
            },
          ],
        },
      ],
    },
  });
  await expect(row).toContainText("Exact reference subject");
  await expect(row).toContainText("References with unconfirmed counterparts");
  await expect(row).toContainText("1 attributed site · 1 commit");
  await expect(row).toContainText("Partial reference-site coverage");
  const attachmentDetails = page.locator(".compare-attachment-details");
  await expect(attachmentDetails.locator("> button")).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await expect(attachmentDetails.locator("> button")).toContainText(
    "Partial Git path coverage · 2 commits",
  );
  await expect(
    attachmentDetails.getByText("Omitted sites in attachment · 1"),
  ).toBeVisible();
  await expect(detail).toContainText("Partial reference-site coverage");
  await expect(
    detail.locator(".compare-commit-list button").first(),
  ).toContainText("Exact reference subject");
  const reference = detail
    .locator(".compare-reference-list button")
    .filter({ hasText: "Exact reference subject" });
  await expect(reference).toContainText("Counterpart unconfirmed");

  for (const theme of ["Tokyo Night", "Catppuccin", "Dracula"]) {
    await chooseSetting(page, theme);
    const ink = await page
      .locator("html")
      .evaluate((node) => getComputedStyle(node).color);
    await expect(reference).toHaveCSS("color", ink);
  }
  await reference.click();
  const dock = page.locator(".paired-source-dock");
  await expect(dock).toBeVisible();
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
  await expect
    .poll(() => pairedAddress(page.url()).bookmark.sources?.new?.path)
    .toBe("src/bin/extra.rs");
  const bookmark = page.url();
  expect(
    pairedAddress(bookmark).bookmark.diff.selection.reference,
  ).not.toHaveProperty("ordinal");
  expect(pairedAddress(bookmark).bookmark.sources.new.focus.kind).toBe(
    "reference",
  );
  const fresh = await page.context().newPage();
  try {
    await fresh.goto(bookmark);
    await chooseBundles(fresh);
    await fresh
      .getByRole("button", { name: "Open comparison", exact: true })
      .click();
    await expect(
      fresh.locator(".compare-change-list button[aria-current=true]"),
    ).toContainText("src/bin → src");
    const reader = fresh
      .locator(".paired-source-dock .paired-source-side")
      .nth(1);
    await expect(reader.locator(".source-heading")).toContainText(
      "src/bin/extra.rs",
    );
    await reader
      .getByLabel("Choose source folder")
      .setInputFiles(resolve(fixture, "new"));
    await expect(
      reader.locator(".source[data-source-revision] mark.reference"),
    ).toHaveText("width");
    const missing = new URL(bookmark);
    const state = pairedAddress(bookmark);
    state.bookmark.diff.selection.reference.path = "src/bin/missing.rs";
    missing.searchParams.set("comparePair", JSON.stringify(state));
    await fresh.goto(missing.href);
    await chooseBundles(fresh);
    await fresh
      .getByRole("button", { name: "Open comparison", exact: true })
      .click();
    await expect(
      fresh.getByText("The saved change or reference could not be found."),
    ).toBeVisible();
    await expect(
      fresh.locator(".compare-change-list button[aria-current=true]"),
    ).toContainText("src/bin → src");
  } finally {
    await fresh.close();
  }
  await page.goBack();
  await expect(row).toHaveAttribute("aria-current", "true");
  await expect(detail).toBeVisible();
  await expect(dock).toBeHidden();
  await expect(detail).toContainText("Exact reference subject");
});

test("1.2 shows omitted sites for the selected direction and retains evidence after a bad upload", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  await showDiffPanel(page);
  await page.getByRole("button", { name: /^Module dependencies/ }).click();
  const row = page
    .locator(".compare-change-list button")
    .filter({ hasText: "src/bin → src" });
  await row.click();
  const detail = page.locator(".compare-row-detail");

  const makeIndex = async (side: "old" | "new") => {
    const relations = await readFile(
      resolve(fixture, side, "expected", "relations.jsonl"),
      "utf8",
    );
    const sites: [string, number, number, number, number][] = relations
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line))
      .filter((row) => row.rel === "ref")
      .flatMap((row) => row.sites);
    const bits = Buffer.alloc(Math.ceil(sites.length / 8));
    if (side === "new") {
      const ordinal = sites.findIndex(
        ([path, line, col]) =>
          path === "src/bin/extra.rs" && line === 1 && col === 24,
      );
      expect(ordinal).toBeGreaterThanOrEqual(0);
      bits[Math.floor(ordinal / 8)]! |= 1 << (ordinal % 8);
    }
    return { recorded: sites.length, omitted_bits: bits.toString("hex") };
  };
  const [old, latest] = await Promise.all([makeIndex("old"), makeIndex("new")]);
  const recorded = old.recorded + latest.recorded;
  const attachment = {
    format: "gosanja-commit-evidence",
    version: "1.2",
    object_format: "sha1",
    git_version: "2.56.0",
    history: "first-parent-interval",
    revisions: { old: "1".repeat(40), new: "2".repeat(40) },
    bundles: await comparisonDigests(),
    entries: [],
    interval_commits: { coverage: "complete", reasons: [], items: [] },
    reference_sites: {
      coverage: "truncated",
      counts: {
        recorded,
        unchanged: recorded - 1,
        attributed: 0,
        ambiguous: 0,
        unavailable: 0,
        omitted: 1,
      },
      reasons: { trace_limit: 1 },
      git_calls: 0,
      items: [],
      omission_index: { old, new: latest },
    },
  };
  await attachEvidence(page, attachment);
  await expect(
    row.getByText("Omitted sites · 1", { exact: true }),
  ).toBeVisible();
  await expect(
    detail.getByText("Omitted sites · 1", { exact: true }),
  ).toBeVisible();
  await expect(detail.getByText(/^Unchanged sites · \d+$/)).toBeVisible();

  const invalid = structuredClone(attachment);
  invalid.reference_sites.omission_index.new.omitted_bits = "";
  await attachEvidence(page, invalid);
  await expect(page.getByRole("alert")).toContainText(
    "The commit evidence has an invalid format.",
  );
  await expect(
    detail.getByText("Omitted sites · 1", { exact: true }),
  ).toBeVisible();
  await chooseLanguage(page, "ko");
  await expect(
    detail.getByText("생략된 위치 · 1", { exact: true }),
  ).toBeVisible();
  await expect(detail.getByText(/^변경 없는 위치 · \d+$/)).toBeVisible();
});

test("direction rows keep commit-specific counts and complete subjects readable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.addInitScript(() => {
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...options) {
      if (message.kind !== "compareEvidence" || !message.directions?.length) {
        Reflect.apply(post, this, [message, ...options]);
        return;
      }
      const evidence = {
        kind: "direction",
        groups: {
          changed: [
            {
              oid: "3".repeat(40),
              subject:
                "Keep the whole reference attribution subject visible when the direction panel narrows",
              sites: 21,
            },
            { oid: "4".repeat(40), subject: "Follow-up", sites: 5 },
            { oid: "5".repeat(40), subject: "Another edit", sites: 4 },
          ],
        },
        referenceCoverage: "truncated",
        referenceStatus: { ambiguous: 33, unavailable: 2, unrecorded: 17 },
      };
      queueMicrotask(() =>
        this.dispatchEvent(
          new MessageEvent("message", {
            data: {
              id: message.id,
              kind: "compareEvidenceResult",
              definitions: [],
              directions: message.directions.map(() => evidence),
              sites: [],
            },
          }),
        ),
      );
    };
  });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  await attachEvidence(page, {
    format: "gosanja-commit-evidence",
    version: "1.0",
    object_format: "sha1",
    git_version: "2.56.0",
    history: "first-parent-interval",
    revisions: { old: "1".repeat(40), new: "2".repeat(40) },
    bundles: await comparisonDigests(),
    entries: [],
    interval_commits: { coverage: "complete", reasons: [], items: [] },
  });
  await showDiffPanel(page);
  await page.getByRole("button", { name: /^Module dependencies/ }).click();
  const row = page
    .locator(".compare-change-list button")
    .filter({ hasText: "src/bin → src" });
  await expect(row).toContainText("30 attributed sites · 3 commits");
  const headline = row.locator(".compare-leading-proof");
  await expect(headline).toContainText("21 attributed sites");
  await expect(headline).toContainText("+2 commits");
  await expect(row).toContainText("Ambiguous sites · 33");
  await expect(row).toContainText("Unavailable sites · 2");
  await expect(row).toContainText(
    "Unrecorded sites · 17 (unchanged or omitted)",
  );
  const subject = headline.getByText(
    /^Keep the whole reference attribution subject/,
  );
  await subject.scrollIntoViewIfNeeded();
  await expect(subject).toBeInViewport();
  await expect(headline).toHaveCSS("flex-wrap", "wrap");
  await expect(subject).toHaveCSS("white-space", "normal");
  expect(
    await headline.evaluate((node) => node.scrollWidth <= node.clientWidth),
  ).toBe(true);
});

test("definition evidence shows distinct attachment, request, record and competitor states", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.addInitScript(() => {
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...options) {
      const inject = document.documentElement.dataset.compareEvidenceTest;
      if (message.kind !== "compareEvidence" || !inject) {
        Reflect.apply(post, this, [message, ...options]);
      } else if (inject === "pending") {
        window.addEventListener(
          "resume-evidence",
          () => {
            Reflect.apply(post, this, [message, ...options]);
          },
          { once: true },
        );
      } else {
        queueMicrotask(() =>
          this.dispatchEvent(
            new MessageEvent("message", {
              data: {
                id: message.id,
                kind: "compareError",
                problem: { kind: "test", message: { label: "requestFailed" } },
              },
            }),
          ),
        );
      }
    };
  });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  await showDiffPanel(page);
  await page.getByRole("button", { name: /^Rename candidates/ }).click();
  await page
    .getByRole("searchbox", { name: "Find changes in this group" })
    .fill("old_name");
  const candidate = page
    .locator(".compare-change-list button")
    .filter({ hasText: "0.798" });
  await candidate.click();
  const rowProof = candidate.locator(".compare-proof");
  const detail = page.locator(".compare-row-detail");
  const old = detail.locator(".compare-proof-sides > div").nth(0);
  const after = detail.locator(".compare-proof-sides > div").nth(1);
  await expect(old).toContainText("No attachment");
  await expect(after).toContainText("No attachment");
  await expect(rowProof).toHaveAttribute("data-kind", "noAttachment");
  const evidence = {
    format: "gosanja-commit-evidence",
    version: "1.0",
    object_format: "sha1",
    git_version: "2.56.0",
    history: "first-parent-interval",
    revisions: { old: "1".repeat(40), new: "2".repeat(40) },
    bundles: await comparisonDigests(),
    entries: [
      {
        side: "old",
        entity_key: "cargo:diff-basic:lib/old_name().",
        anchor: null,
        status: "unavailable",
        reason: "file_missing",
        commits: [],
      },
    ],
    interval_commits: { coverage: "complete", reasons: [], items: [] },
  };
  await page.evaluate(() => {
    document.documentElement.dataset.compareEvidenceTest = "pending";
  });
  await attachEvidence(page, evidence);
  await expect(old).toContainText("Reading evidence…");
  await expect(after).toContainText("Reading evidence…");
  await expect(rowProof).toHaveAttribute("data-kind", "pending");
  await page.evaluate(() => {
    delete document.documentElement.dataset.compareEvidenceTest;
    window.dispatchEvent(new Event("resume-evidence"));
  });
  await expect(old).toContainText("Evidence unavailable");
  await expect(old).toContainText("Source file missing");
  await expect(after).toContainText("No matching record");
  await page.evaluate(() => {
    document.documentElement.dataset.compareEvidenceTest = "failed";
  });
  await attachEvidence(page, evidence);
  await expect(old).toContainText("Could not read evidence.");
  await expect(after).toContainText("Could not read evidence.");
  await expect(rowProof).toHaveAttribute("data-kind", "failed");
  await detail.getByText(/^Competing candidates/).click();
  await detail
    .getByRole("button", { name: /old_name → added · Rank 2/ })
    .click();
  await expect(after).toContainText("Competing candidate selected");
  await page.getByRole("button", { name: /^Internal changes/ }).click();
  await page
    .getByRole("searchbox", { name: "Find changes in this group" })
    .fill("old_name");
  const removed = page
    .locator(".compare-change-list button")
    .filter({ hasText: "old_name" })
    .filter({ hasText: "Removed" });
  await removed.click();
  await expect(
    after.getByText("No matching record", { exact: true }),
  ).toBeVisible();
});

test("the snapshot navigation opens Compare and browser Back restores the snapshot", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(resolve(fixture, "old", "expected"));
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
  await page.getByRole("button", { name: "Compare", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Compare releases" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Compare", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("dialog", { name: "Find" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.goBack();
  await expect(page.locator(".shell-compare-host")).toBeHidden();
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
});

test("Compare limits Find to commands until the map is restored", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en&snapshot=/snap/snapshot-bundle/");
  await expect(
    page.locator(".compound-map-surface canvas[data-ready=true]"),
  ).toBeVisible();
  await openComparison(page);
  await pickFiles(
    page.getByRole("button", { name: "Choose comparison file (.gj)" }),
    archiveFixture,
  );
  await expect(page.locator(".shell-status")).toContainText("old → new");
  const find = page.getByRole("dialog", { name: "Find" });
  const box = find.getByRole("textbox");
  await page.keyboard.press("Control+k");
  await box.fill("render");
  await expect(find.getByRole("status")).toContainText("No commands match");
  await expect(find.getByRole("status")).toContainText("Map or Summary");
  await expect(box).toHaveAccessibleName("Find commands only");
  await expect(find.getByRole("option")).toHaveCount(0);
  await box.press("Enter");
  await expect(find).toBeVisible();
  await box.fill("Settings");
  await expect(find.getByRole("option", { name: /Settings/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Map", exact: true }).click();
  await page.keyboard.press("Control+k");
  await box.fill("render");
  await expect(
    find.getByRole("option", { name: /render src\/views.rs/ }),
  ).toBeVisible();
});

test("a comparison bundle shows model counts for the selected scope", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await pickFiles(
    page.getByRole("button", { name: "Choose comparison file (.gj)" }),
    archiveFixture,
  );
  const directions = page
    .getByText("Dependencies", { exact: true })
    .locator("..")
    .locator("dd");
  await expect(directions).toHaveText("0 → 0");
  const status = page.locator(".shell-status");
  await expect(status).toContainText("old → new");
  await expect(status).toContainText("Tools match");
  await expect(status).toContainText("Layers match");
  await expect(page.locator(".paired-figures")).toContainText("No change");
  await expect(page.locator(".paired-cycle-basis")).toHaveText([
    "All files counted · test list unavailable",
    "Cycle counts exclude references to rust:module. The map still shows them.",
  ]);
  await expect(
    page.locator(".paired-panel-summary .paired-verified"),
  ).toBeVisible();
  const allDirections = page.getByRole("button", { name: "All dependencies" });
  await allDirections.press("Enter");
  await expect(page.getByText("No dependencies in this view.")).toBeVisible();
  await allDirections.press("Enter");
  await page.locator(".paired-toolbar .map-filter-trigger").press("Enter");
  const filters = page.getByRole("dialog", { name: "Filter", exact: true });
  const testOptions = filters.getByRole("group", { name: "Tests" });
  await expect(testOptions).toHaveText(
    /All files counted · test list unavailable/,
  );
  await page.keyboard.press("Escape");
  await expect(page.locator(".paired-diff-evidence > button")).toBeVisible();
  await page.getByRole("row", { name: "src", exact: true }).click();
  await page
    .getByRole("button", { name: "Enter scope", exact: true })
    .press("Enter");
  await expect(directions).toHaveText("3 → 3");
  const changes = page.getByRole("complementary", { name: "Changes in scope" });
  await changes.getByRole("button", { name: /lib\.rs Changed/ }).click();
  const readers = page.locator(
    ".paired-source-dock .source[data-source-revision]",
  );
  await expect(readers).toHaveCount(2);
  await page.goBack();
  await expect(readers).toHaveCount(0);
  await expect(directions).toHaveText("3 → 3");
  await changes
    .getByRole("button", { name: "All dependencies", exact: true })
    .click();
  await changes
    .getByRole("button", { name: /^bin → lib\.rs/ })
    .first()
    .click();
  const previous = changes.getByRole("region", { name: "old", exact: true });
  await previous.locator(".map-evidence-rows button").first().click();
  await previous.locator(".map-site-place").first().click();
  await expect(readers).toHaveCount(2);
  await page.goBack();
  await expect(readers).toHaveCount(0);
  await expect(
    changes.getByRole("heading", { name: "bin → lib.rs" }),
  ).toBeVisible();
});

test("Summary opens the same pair and shows all three added directory directions", async ({
  page,
}, testInfo) => {
  const source = resolve(fixture, "new", "expected");
  const paths = [
    ["src/bin/extra.rs", "extra/extra.rs"],
    ["src/bin/tool.rs", "tool/tool.rs"],
    ["src/lib.rs", "library/lib.rs"],
    ["src/main.rs", "app/main.rs"],
    ["src/util.rs", "utility/util.rs"],
  ];
  const readRows = async (name: string) => {
    let data = await readFile(resolve(source, name + ".jsonl"), "utf8");
    for (const [original, moved] of paths)
      data = data.replaceAll(JSON.stringify(original), JSON.stringify(moved));
    return data
      .trim()
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  };
  const entries = new Map(
    (await readRows("entities")).map(({ key, def }) => [key, def?.file]),
  );
  const references = await readRows("relations");
  const labels = ["library → utility", "extra → library", "tool → library"];
  const relations = labels.map((label) =>
    references.find((row) => {
      const target: string | undefined = entries.get(row.to);
      if (row.rel !== "ref" || !row.sites.length || !target) return false;
      const source: string = row.sites[0][0];
      return source.split("/")[0] + " → " + target.split("/")[0] === label;
    }),
  );
  expect(relations.every(Boolean)).toBe(true);
  const create = async (name: string, observed: typeof relations) => {
    const directory = testInfo.outputPath("input-" + name.toLowerCase());
    await mkdir(directory, { recursive: true });
    const manifest = JSON.parse(
      await readFile(resolve(source, "manifest.json"), "utf8"),
    );
    manifest.project.name = name;
    manifest.counts.relations = observed.length;
    await writeFile(
      resolve(directory, "manifest.json"),
      JSON.stringify(manifest) + "\n",
    );
    for (const member of [
      "files",
      "entities",
      "externals",
      "relations",
      "targets",
      "syntax",
      "gaps",
    ]) {
      const data = member === "relations" ? observed : await readRows(member);
      if (member === "files") data.sort((a, b) => a.path.localeCompare(b.path));
      await writeFile(
        resolve(directory, member + ".jsonl"),
        data.map((row) => JSON.stringify(row) + "\n").join(""),
      );
    }
    return directory;
  };
  const [old, current] = await Promise.all([
    create("Before", []),
    create("After", relations),
  ]);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(current);
  await showSummary(page);
  await page
    .getByRole("button", { name: "Choose a snapshot to compare" })
    .press("Enter");
  await page.getByLabel("Previous snapshot folder").setInputFiles(old);
  await expect(page.locator(".summary-pair kbd")).toHaveText([
    "Before",
    "After",
  ]);
  const open = page.getByRole("button", {
    name: "Open in Compare",
    exact: true,
  });
  await expect(open).toBeInViewport({ ratio: 1 });
  await open.press("Enter");
  await expect(
    page.getByRole("heading", { name: "Before → After", exact: true }),
  ).toBeVisible();
  await expect(page.locator(".paired-diff-guidance")).toContainText(
    "gosanja diff OLD NEW",
  );
  await page.goBack();
  await page
    .getByRole("button", { name: "Added dependencies · 3" })
    .press("Enter");
  await expect(
    page.getByRole("heading", { name: "New dependencies · 3" }),
  ).toBeVisible();
  const counts = page.locator(".paired-workspace .compound-map-count");
  await expect(counts).toHaveCount(3);
  for (const label of labels)
    await expect(
      counts.and(page.getByRole("button", { name: new RegExp("^" + label) })),
    ).toHaveCount(1);
  await page
    .getByRole("button", { name: "extra → library", exact: true })
    .click();
  await expect
    .poll(() => pairedAddress(page.url()).bookmark.selection?.direction)
    .toEqual({
      from: { kind: "directory", path: "extra" },
      to: { kind: "directory", path: "library" },
    });
});

for (const width of [1600, 390])
  test(`the first changed file opens below a collapsed folder and Back restores the root at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/viewer/?lang=en");
    await openComparison(page);
    await pickFiles(
      page.getByRole("button", { name: "Choose comparison file (.gj)" }),
      archiveFixture,
    );
    if (width === 390) {
      await page
        .getByRole("button", { name: "Changes in scope", exact: true })
        .press("Enter");
    }
    const jump = page.getByRole("button", { name: /First changed file/ });
    await expect(jump).toContainText("src/bin/extra.rs", { timeout: 3000 });
    await expect(jump).toBeInViewport({ ratio: 1 });
    await jump.press("Enter");
    await expect(
      page.locator(".paired-source-dock .source[data-source-revision]"),
    ).toHaveCount(1);
    await expect
      .poll(() => pairedAddress(page.url()).bookmark.selection?.card.path)
      .toBe("src/bin/extra.rs");
    await page.goBack();
    await expect(jump).toBeVisible();
    expect(pairedAddress(page.url()).bookmark.scope.kind).toBe("snapshot");
  });

test("Summary and Compare distinguish a change of recorded build", async ({
  page,
}, info) => {
  const before = info.outputPath("windows");
  await cp(resolve(fixture, "old", "expected"), before, { recursive: true });
  const path = resolve(before, "manifest.json");
  const manifest = JSON.parse(await readFile(path, "utf8"));
  manifest.scopes[0].context.target = "x86_64-pc-windows-gnu";
  await writeFile(path, JSON.stringify(manifest) + "\n");
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(resolve(fixture, "new", "expected"));
  await showSummary(page);
  await expect(page.locator(".summary-metadata")).toContainText(
    "Build x86_64-unknown-linux-gnu",
  );
  await page
    .getByRole("button", { name: "Choose a snapshot to compare" })
    .press("Enter");
  await page.getByLabel("Previous snapshot folder").setInputFiles(before);
  const change = "x86_64-pc-windows-gnu → x86_64-unknown-linux-gnu";
  await expect(page.locator(".summary-screen .build-notice")).toContainText(
    change,
  );
  await page
    .getByRole("button", { name: "Open in Compare", exact: true })
    .press("Enter");
  const notice = page.locator(".paired-workspace .build-notice");
  await expect(notice).toContainText(change);
  await expect(notice).toBeInViewport({ ratio: 1 });
  await chooseLanguage(page, "ko");
  await expect(notice).toContainText("빌드가 다릅니다");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(notice).toBeInViewport({ ratio: 1 });
  await expect(page.locator(".paired-workspace .map-explorer")).toHaveCount(0);
  await expect(notice.locator("strong")).toBeInViewport({ ratio: 1 });
  await notice.locator("strong").click({ trial: true });
});
