import {
  openComparison,
  chooseSetting,
  chooseLanguage,
} from "./shell-controls.ts";
import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { env as hostEnvironment } from "node:process";
import { fileURLToPath } from "node:url";

const fixtures =
  hostEnvironment.GOSANJA_FIXTURES ??
  fileURLToPath(new URL("../../../fixtures", import.meta.url));
const fixture = resolve(fixtures, "diff-basic");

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
    await page
      .getByRole("group", { name: label })
      .getByLabel("Choose folder")
      .setInputFiles(folder);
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
  await page.getByLabel("Attach commit evidence").setInputFiles({
    name: "comparison.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify(value) + "\n"),
  });
}

function visibleMapShare(page: Page) {
  return page.locator(".compare-map-scroll").evaluate((element) => {
    const { left, top, right, bottom } = element.getBoundingClientRect();
    const width = Math.max(0, Math.min(right, innerWidth) - Math.max(left, 0));
    const height = Math.max(
      0,
      Math.min(bottom, innerHeight) - Math.max(top, 0),
    );
    return (width * height) / (innerWidth * innerHeight);
  });
}

const archiveFixture = resolve(fixtures, "comparison-bundle", "example.gj");
const archiveVerified =
  "The included diff was checked against the snapshots and was not recalculated.";

test("a comparison file opens both verified original sources", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await page
    .getByLabel("Choose comparison file (.gj)")
    .setInputFiles(archiveFixture);
  await expect(page.getByText(archiveVerified)).toBeVisible();
  await page
    .getByRole("button", { name: "Commit evidence", exact: true })
    .click();
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await page.getByRole("button", { name: /^Internal changes/ }).click();
  await page
    .getByRole("searchbox", { name: "Find changes in this group" })
    .fill("old_name");
  await page
    .locator(".compare-change-list button")
    .filter({ hasText: "old_name" })
    .click();
  await expect(
    page.getByRole("button", { name: "Copy original file" }),
  ).toHaveCount(2);
  await expect(
    page.locator('.compare-code [data-focus="definition"]').first(),
  ).toHaveText("old_name");
});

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
});

test("Compare reads a .gj address on the explicit open action", async ({
  page,
}) => {
  await page.route("**/example.gj", (route) =>
    route.fulfill({
      path: archiveFixture,
      contentType: "application/zip",
    }),
  );
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await page
    .getByLabel("Comparison file address")
    .fill(new URL("/example.gj", page.url()).href);
  await page
    .getByRole("button", { name: "Open comparison bundle", exact: true })
    .click();
  await expect(page.getByText(archiveVerified)).toBeVisible();
});

test("a malformed comparison bundle leaves the current comparison available", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  const comparisonFile = page.getByLabel("Choose comparison file (.gj)");
  await comparisonFile.setInputFiles(archiveFixture);
  await expect(page.getByText(archiveVerified)).toBeVisible();
  const filter = page.getByRole("searchbox", { name: "Filter file tree" });
  await filter.fill("lib.rs");

  await page.getByRole("button", { name: "Open another comparison" }).click();
  const bytes = await readFile(archiveFixture);
  await comparisonFile.setInputFiles({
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
  await page
    .getByLabel("Choose comparison file (.gj)")
    .setInputFiles(archiveFixture);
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

test("compare opens a matched pair and verifies a selected source on mobile", async ({
  page,
}) => {
  await page.addInitScript(() => {
    window.addEventListener("error", (event) => {
      if (event.message.includes("ResizeObserver loop"))
        document.documentElement.dataset.resizeError = "true";
    });
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  await expect(
    page.getByText("12 definitions added, 7 removed, 4 changed.", {
      exact: false,
    }),
  ).toBeVisible();
  await expect(
    page.getByRole("checkbox", { name: /^Hide tests/ }),
  ).not.toBeChecked();
  await expect.poll(() => visibleMapShare(page)).toBeGreaterThan(0.6);
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await page.getByRole("button", { name: /^Internal changes/ }).click();
  await page
    .getByRole("searchbox", { name: "Find changes in this group" })
    .fill("old_name");
  await page
    .locator(".compare-change-list button")
    .filter({ hasText: "old_name" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Compare source" }),
  ).toBeVisible();
  await page
    .locator(".compare-source-picker input")
    .first()
    .setInputFiles(resolve(fixture, "old"));
  await expect(
    page.locator('.compare-code [data-focus="definition"]').first(),
  ).toHaveText("old_name");
  await expect(
    page.getByText("This side has no recorded definition."),
  ).toBeVisible();
  await expect(page.locator(".compare-source-head").nth(1)).toContainText(
    "src/lib.rs",
  );
  await page
    .locator(".compare-source-picker input")
    .nth(1)
    .setInputFiles(resolve(fixture, "new"));
  await expect(
    page.getByRole("button", { name: "Copy original file" }),
  ).toHaveCount(2);
  await expect(
    page.locator('.compare-code [data-focus="definition"]'),
  ).toHaveCount(1);
  await expect(
    page.locator(".compare-code .token-keyword").first(),
  ).toBeAttached();
  const code = page.locator(".compare-code");
  const wrap = page.getByRole("checkbox", { name: "Wrap", exact: true });
  await expect(wrap).toBeChecked();
  await expect(code).toHaveClass(/\bwrap\b/);
  await expect
    .poll(() =>
      code
        .locator("code[data-side]")
        .evaluateAll((lines) =>
          lines.every((line) => line.scrollWidth <= line.clientWidth),
        ),
    )
    .toBe(true);

  await expect
    .poll(() => code.evaluate((node) => node.scrollHeight > node.clientHeight))
    .toBe(true);
  await code.evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await expect(code.locator(".compare-gutter").last()).toHaveText("57");
  await code.evaluate((node) => {
    (node as HTMLElement).style.width = node.clientWidth - 6 + "px";
    return new Promise<void>((done) =>
      requestAnimationFrame(() =>
        requestAnimationFrame(() => requestAnimationFrame(() => done())),
      ),
    );
  });
  await expect(code.locator(".compare-gutter").last()).toHaveText("57");
  await wrap.uncheck();
  await expect(code).not.toHaveClass(/\bwrap\b/);
  await expect(code.locator('[data-focus="definition"]')).toHaveText(
    "old_name",
  );
  await wrap.check();
  await expect(code).toHaveClass(/\bwrap\b/);
  await expect(code.locator('[data-focus="definition"]')).toHaveText(
    "old_name",
  );
  await expect(page.locator("html")).not.toHaveAttribute("data-resize-error");
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBe(390);
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Changes", exact: true }),
  ).toBeVisible();
  await expect(page.locator(".compare-source-pane")).toBeHidden();
});

test("the changes and direction remain reachable in a short window", async ({
  page,
}) => {
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  const verdict = page.getByText(
    "12 definitions added, 7 removed, 4 changed.",
    { exact: false },
  );
  await expect.poll(() => visibleMapShare(page)).toBeGreaterThan(0.6);
  await page.getByRole("button", { name: "Summary & options" }).click();
  await expect(verdict).toBeInViewport();
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await page.getByRole("button", { name: /^Module dependencies/ }).click();
  await page.locator(".compare-change-list button").first().click();
  const direction = page.getByRole("heading", { name: "src/bin → src" });
  await direction.scrollIntoViewIfNeeded();
  await expect(direction).toBeInViewport();
  const map = page.locator(".compare-map-scroll");
  const changes = page.locator(".compare-change-pane");
  const reader = page.locator(".compare-source-pane");
  const workspace = (await page
    .locator(".compare-entry-screen")
    .boundingBox())!;
  await expect(map).toBeHidden();
  expect((await changes.boundingBox())!.height).toBeGreaterThan(
    workspace.height * 0.75,
  );

  const mapButton = page.getByRole("button", {
    name: "Module map",
    exact: true,
  });
  const changesButton = page.getByRole("button", {
    name: "Changes",
    exact: true,
  });
  await mapButton.click();
  await expect.poll(() => visibleMapShare(page)).toBeGreaterThan(0.6);
  await changesButton.click();
  await expect(direction).toBeVisible();
  await page.locator(".compare-reference-list button").first().click();
  await expect(reader).toBeVisible();
  await expect(changes).toBeHidden();
  await expect(map).toBeHidden();
  expect((await reader.boundingBox())!.height).toBeGreaterThan(
    workspace.height * 0.75,
  );
  await mapButton.click();
  await expect(map).toBeVisible();
  await page.getByRole("button", { name: "Source", exact: true }).click();
  await expect(reader.locator(".compare-source-head").nth(1)).toContainText(
    "src/bin/extra.rs",
  );
});

test("a filtered mobile bookmark shows active counts and keeps map controls in view", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(
    "/viewer/?mode=compare&lang=en&compareHideHeld=1&compareHideLines=1",
  );
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  const live = page.locator(".compare-active-filters");
  await expect(live).toHaveText(
    /line and outline changes \d+ · held candidates \d+/,
  );
  await expect(live).toBeInViewport();
  const rail = page.locator(".shell-rail");
  async function expectRailFits() {
    await expect
      .poll(() =>
        rail.evaluate((element) => element.scrollWidth - element.clientWidth),
      )
      .toBe(0);
    const links = rail.getByRole("button");
    await expect(links).toHaveCount(4);
    for (const link of await links.all()) {
      await expect(link).toBeInViewport({ ratio: 1 });
    }
  }
  await expectRailFits();
  await chooseLanguage(page, "ko");
  await expect(live).toHaveText(/줄·개요 변경 \d+ · 보류 후보 \d+/);
  await expectRailFits();
  for (const label of ["원문", "요약 및 설정", "축소", "지도 맞추기", "확대"]) {
    await expect(
      page.getByRole("button", { name: label, exact: true }),
    ).toBeInViewport({ ratio: 1 });
  }
  await expect(
    page.getByRole("slider", { name: "한쪽 이상에서 필요한 최소 참조 수" }),
  ).toBeInViewport({ ratio: 1 });
  await expect(page.getByLabel("지도 범례", { exact: true })).toBeInViewport({
    ratio: 1,
  });
  const legend = page.getByLabel("지도 범례", { exact: true });
  await legend.click();
  const groups = page.getByRole("list", { name: "모듈 묶음" });
  await expect(groups).toHaveCount(0);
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
  const verdict = page.getByText(
    "12 definitions added, 7 removed, 4 changed.",
    { exact: false },
  );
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

test.describe("Compare at DPR 2", () => {
  test.use({ deviceScaleFactor: 2 });
  test("keeps the canvas backing separate from the map layout", async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.setViewportSize({ width: 1480, height: 960 });
    await page.goto("/viewer/?lang=en");
    await openComparison(page);
    await chooseBundles(page);
    await page
      .getByRole("button", { name: "Open comparison", exact: true })
      .click();
    const canvas = page.locator(".compare-map-sheet canvas");
    await expect(canvas).toBeVisible();
    const viewport = await page.locator(".compare-map-scroll").boundingBox();
    expect(viewport?.width ?? 0).toBeGreaterThan(1480 * 0.7);
    expect(viewport?.height ?? 0).toBeGreaterThan(420);
    await expect
      .poll(() =>
        canvas.evaluate((node: HTMLCanvasElement) => {
          const box = node.getBoundingClientRect();
          const sheet = node.parentElement!.getBoundingClientRect();
          return [
            node.width === box.width * 2,
            node.height === box.height * 2,
            box.left === sheet.left && box.right === sheet.right,
            box.height === sheet.height,
          ];
        }),
      )
      .toEqual([true, true, true, true]);
    await expect(page.locator(".compare-crate-band")).toHaveCount(0);
    const language = page.locator(
      ".compare-application .language-picker select",
    );
    await chooseLanguage(page, "ko");
    await expect(
      page.getByRole("heading", { name: "릴리스 비교", exact: true }),
    ).toBeVisible();
    await expect(canvas).toBeVisible();
    await chooseLanguage(page, "en");
    await page.getByRole("checkbox", { name: /^Hide tests/ }).check();
    await expect(canvas).toBeVisible();
    expect(errors).toEqual([]);
  });
});

test("map hover and click follow the canvas after scrolling under the pointer", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const context = CanvasRenderingContext2D.prototype;
    const { moveTo, lineTo } = context;
    const previous = new WeakMap<CanvasRenderingContext2D, [number, number]>();
    context.moveTo = function (x, y) {
      previous.set(this, [x, y]);
      moveTo.call(this, x, y);
    };
    context.lineTo = function (x, y) {
      const from = previous.get(this);
      if (
        from &&
        this.canvas.closest(".compare-map-sheet") &&
        this.strokeStyle ===
          getComputedStyle(this.canvas)
            .getPropertyValue("--source-function")
            .trim() &&
        Math.hypot(x - from[0], y - from[1]) > 12
      ) {
        const point = this.getTransform().transformPoint({
          x: (x + from[0]) / 2,
          y: (y + from[1]) / 2,
        });
        this.canvas.dataset.directionPoint = JSON.stringify([point.x, point.y]);
      }
      previous.set(this, [x, y]);
      lineTo.call(this, x, y);
    };
  });
  await page.setViewportSize({ width: 740, height: 480 });
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  const host = page.locator(".compare-map-scroll");
  const canvas = host.locator("canvas");
  await expect(canvas).toBeVisible();
  await host.evaluate((element) => {
    element.style.maxHeight = "100px";
    // Give the two-card fixture enough room to scroll before the click.
    const space = document.createElement("div");
    space.style.height = "100px";
    element.append(space);
  });
  await host.scrollIntoViewIfNeeded();
  for (let i = 0; i < 5; i++) {
    await page.getByRole("button", { name: "Zoom in", exact: true }).click();
  }
  await expect(canvas).toHaveAttribute("data-direction-point", /\[/);
  await host.scrollIntoViewIfNeeded();
  const scrollTop = await host.evaluate((element) => {
    const canvas = element.querySelector("canvas")!;
    const [x, y] = JSON.parse(canvas.dataset.directionPoint!);
    element.scrollTop = Math.max(0, y - 30);
    element.scrollLeft = Math.max(0, x - 90);
    return element.scrollTop;
  });
  expect(scrollTop).toBeGreaterThan(20);
  let point = { x: 0, y: 0 };
  const tooltip = page.getByRole("tooltip");
  await expect
    .poll(async () => {
      point = await canvas.evaluate((element) => {
        const [x, y] = JSON.parse(element.dataset.directionPoint!);
        const rect = element.getBoundingClientRect();
        return { x: Math.round(rect.left + x), y: Math.round(rect.top + y) };
      });
      await page.mouse.move(point.x, point.y);
      return tooltip.isVisible();
    })
    .toBe(true);
  const canvasUnderPointer = await host.evaluate((element, { x, y }) => {
    element.scrollTop = 0;
    const canvas = element.querySelector("canvas")!;
    canvas.dispatchEvent(
      new MouseEvent("click", {
        bubbles: true,
        clientX: x,
        clientY: y,
      }),
    );
    return document.elementFromPoint(x, y) === canvas;
  }, point);
  expect(canvasUnderPointer).toBe(true);
  await expect(tooltip).toBeHidden();
  await expect(page).not.toHaveURL(/compareSelection=/);
});

test("the wheel pans the map and zooms at the pointer with Control", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1120, height: 600 });
  await page.goto("/viewer/?mode=compare&lang=en");
  await chooseBundles(page);
  await page.getByRole("button", { name: "Open comparison" }).click();
  const canvas = page.locator(".compare-map-sheet canvas");
  await expect(canvas).toBeVisible();

  const host = page.locator(".compare-map-scroll");
  const canvasWidth = () =>
    canvas.evaluate((node: HTMLCanvasElement) => node.width);
  // This fixture has no group gutter and stays under the 16M backing-pixel cap.
  const viewportWidth = await host.evaluate((node) =>
    Math.round(
      Math.floor(node.getBoundingClientRect().width) * devicePixelRatio,
    ),
  );
  // The canvas can be visible before the first host measurement is painted.
  await expect.poll(canvasWidth).toBe(viewportWidth);
  await host.evaluate((node) => {
    node.style.width = "220px";
    node.style.maxHeight = "150px";
  });
  await expect.poll(canvasWidth).toBeLessThan(viewportWidth);
  await host.evaluate((node) => node.scrollTo(40, 35));
  const box = (await host.boundingBox())!;
  const point = { x: box.x + 145, y: box.y + 105 };
  const view = () =>
    canvas.evaluate((surface: HTMLCanvasElement, point) => {
      const box = surface.getBoundingClientRect();
      const transform = surface.getContext("2d")!.getTransform();
      return {
        x:
          (((point.x - box.left) * surface.width) / box.width - transform.e) /
          transform.a,
        y:
          (((point.y - box.top) * surface.height) / box.height - transform.f) /
          transform.d,
        scale: (transform.a * box.width) / surface.width,
      };
    }, point);
  const start = await view();
  await canvas.evaluate((surface: HTMLCanvasElement) => {
    const sheet = surface.parentElement!;
    const observer = new MutationObserver(() => {
      const frame = surface.getBoundingClientRect();
      surface.dataset.wheelFrame =
        surface.width === Math.round(frame.width * devicePixelRatio) &&
        surface.height === Math.round(frame.height * devicePixelRatio)
          ? "ready"
          : "stretched";
      observer.disconnect();
    });
    observer.observe(sheet, {
      attributes: true,
      attributeFilter: ["style"],
      subtree: true,
    });
  });
  await page.mouse.move(point.x, point.y);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -70);
  await page.keyboard.up("Control");
  await expect
    .poll(async () => (await view()).scale)
    .toBeGreaterThan(start.scale);
  const zoomed = await view();
  await expect(canvas).toHaveAttribute("data-wheel-frame", "ready");
  expect(Math.abs(zoomed.x - start.x) * zoomed.scale).toBeLessThan(1.5);
  expect(Math.abs(zoomed.y - start.y) * zoomed.scale).toBeLessThan(1.5);
  const top = await host.evaluate((node) => node.scrollTop);
  await page.mouse.wheel(0, top > 0 ? -20 : 20);
  await expect
    .poll(() => host.evaluate((node) => node.scrollTop))
    .not.toBe(top);
  expect((await view()).scale).toBeCloseTo(zoomed.scale);
});

test.describe("Compare in a Danish browser", () => {
  test.use({ locale: "da-DK" });

  test("desktop map group captions stay in their bands and the legend shows their full names", async ({
    page,
  }) => {
    const names = [
      "Ab",
      "Packages/another-long-package/very-long-package-name/layer-0",
      "_packages/another-long-package/very-long-package-name/layer-0",
      "aa",
      "packages/another-long-package/very-long-package-name/layer-0",
      "uninterruptedwordbeyondthewidthofanycaption",
      "zpackages/another-long-package/very-long-package-name/layer-0",
      "\uE000/another-long-package/very-long-package-name/layer-0",
      "\u{10000}/another-long-package/very-long-package-name/layer-0",
    ];
    await page.addInitScript((names) => {
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function (message, ...options) {
        const route =
          message.kind === "compareQuery" && message.query.route.kind;
        if (route !== "modules" && route !== "edges") {
          Reflect.apply(post, this, [message, ...options]);
          return;
        }
        const items =
          route === "edges"
            ? []
            : [...names].reverse().map((name, id) => ({
                id,
                path: "module-" + id,
                cluster: name,
                layer: 0,
                order: 0,
                lines: ["12", "12"],
                changes: { added: 0, removed: 0, changed: 0 },
              }));
        queueMicrotask(() =>
          this.dispatchEvent(
            new MessageEvent("message", {
              data: {
                id: message.id,
                kind: "compareResult",
                view: { kind: route, page: { items } },
              },
            }),
          ),
        );
      };
    }, names);

    await page.setViewportSize({ width: 1480, height: 700 });
    await page.goto("/viewer/?mode=compare&lang=en");
    await chooseBundles(page);
    await page.getByRole("button", { name: "Open comparison" }).click();
    expect(await page.evaluate(() => navigator.language)).toBe("da-DK");
    const groups = page.locator(".compare-crate-band");
    const fullNames = () =>
      groups.evaluateAll((titles) =>
        titles.map((title) => title.getAttribute("title")),
      );
    await expect.poll(fullNames).toEqual(names);
    const language = page.locator(
      ".compare-application .language-picker select",
    );
    const zoomOut = page.getByRole("button", { name: "Zoom out" });
    for (let step = 0; step < 4; step++) await zoomOut.click();
    await expect(page.locator(".compare-map-zoom")).toHaveText("53%");
    for (const viewport of [
      { width: 1480, height: 960 },
      { width: 1280, height: 720 },
      { width: 1001, height: 480 },
    ]) {
      await page.setViewportSize(viewport);
      for (const [lang, legend] of [
        ["en", "Map legend"],
        ["ko", "지도 범례"],
      ] as const) {
        await chooseLanguage(page, lang);
        await expect(page.getByLabel(legend, { exact: true })).toBeVisible();
        await expect.poll(fullNames).toEqual(names);
        await expect
          .poll(() =>
            groups.evaluateAll((titles) => {
              const canvas = titles[0]?.parentElement?.querySelector("canvas");
              if (!canvas) return false;
              const frame = canvas.getBoundingClientRect();
              const boxes = titles.map((title) =>
                title.getBoundingClientRect(),
              );
              return boxes.every(
                (box, index) =>
                  box.height > 0 &&
                  box.right <= frame.left &&
                  (index === 0 || boxes[index - 1]!.bottom <= box.top),
              );
            }),
          )
          .toBe(true);
        const shortened = await groups.evaluateAll((titles) =>
          titles
            .map((title) => ({
              full: title.getAttribute("title")!,
              text: title.textContent!.replaceAll("\n", ""),
              visible:
                title.scrollWidth === title.clientWidth &&
                title.scrollHeight === title.clientHeight &&
                getComputedStyle(title).pointerEvents !== "none",
            }))
            .filter(({ full, text }) => text !== full),
        );
        expect(shortened.map(({ full }) => full)).toContain(
          "uninterruptedwordbeyondthewidthofanycaption",
        );
        for (const { full, text, visible } of shortened) {
          expect(visible).toBe(true);
          expect(text).toMatch(/…$/);
          const prefix = text.slice(0, -1);
          expect(full.startsWith(prefix)).toBe(true);
          expect(
            prefix === "" ||
              /[/ -]$/.test(prefix) ||
              /^[/ -]/.test(full.slice(prefix.length)),
          ).toBe(true);
        }
      }
    }
    const root = page.locator("html");
    await root.evaluate((node) => (node.style.fontSize = "80px"));
    await page.setViewportSize({ width: 1280, height: 720 });
    await expect
      .poll(() =>
        groups.evaluateAll((titles) => {
          const rootFont = getComputedStyle(document.documentElement).fontSize;
          const lineHeight = Number.parseFloat(rootFont) * 0.75 * 1.4;
          const compact = titles.filter(
            (title) =>
              Number.parseFloat(getComputedStyle(title).maxBlockSize) <
              lineHeight,
          );
          return (
            compact.length > 0 &&
            compact.every(
              (title) =>
                title.textContent === "…" &&
                title.clientHeight > 0 &&
                title.scrollHeight === title.clientHeight &&
                title.hasAttribute("title"),
            )
          );
        }),
      )
      .toBe(true);
    await root.evaluate((node) => node.style.removeProperty("font-size"));
    await chooseLanguage(page, "en");
    const legend = page.getByLabel("Map legend", { exact: true });
    const list = page.getByRole("list", { name: "Module groups" });
    await legend.click();
    await expect(list.getByRole("button")).toHaveText(names);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(list.getByRole("button")).toHaveText(names);
    await list.getByRole("button").last().click();
    await expect(list).toBeHidden();
    await expect(page.locator(".compare-map-scroll")).toBeFocused();
  });
});

test("a filtered shared arrival reports only its own hidden directions", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1120, height: 700 });
  await page.addInitScript(() => {
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...options) {
      if (
        message.kind !== "compareQuery" ||
        message.query.route.kind !== "edges"
      ) {
        Reflect.apply(post, this, [message, ...options]);
        return;
      }
      const items = [
        { from: 0, to: 1, counts: [8, 9] },
        { from: 0, to: 1, counts: [6, 8] },
        { from: 0, to: 1, counts: [1, 1] },
        { from: 1, to: 0, counts: [2, 2] },
      ];
      queueMicrotask(() =>
        this.dispatchEvent(
          new MessageEvent("message", {
            data: {
              id: message.id,
              kind: "compareResult",
              view: { kind: "edges", page: { items } },
            },
          }),
        ),
      );
    };
  });
  await page.goto("/viewer/?mode=compare&lang=en");
  await chooseBundles(page);
  await page.getByRole("button", { name: "Open comparison" }).click();
  const canvas = page.locator(".compare-map-sheet canvas");
  await expect(canvas).toBeVisible();
  await page.evaluate(async () => {
    const asset = performance
      .getEntriesByType("resource")
      .find(({ name }) => /\/gosanja_map-[\w-]+\.js$/.test(name))!;
    const { CompoundMapScene } = (await import(
      asset.name
    )) as typeof import("../bindings/gosanja_map.js");
    const proto = CompoundMapScene.prototype;
    const { take_packed, pan } = proto;
    const points = new WeakMap<typeof proto, [number, number]>();
    proto.take_packed = function () {
      const packed = take_packed.call(this);
      if (!packed) return packed;
      const { arrivals, members, triangles } = packed;
      for (let i = 0; i < arrivals.length; i += 5) {
        const [start, count] = arrivals.subarray(i, i + 2);
        if (members.slice(start, start + count).join() !== "0,1,2") continue;
        const index = (i / 5) * 6;
        points.set(this, [
          (triangles[index + 2] + triangles[index + 4]) / 2,
          (triangles[index + 3] + triangles[index + 5]) / 2,
        ]);
        break;
      }
      return packed;
    };
    proto.pan = function (x, y) {
      pan.call(this, x, y);
      const point = points.get(this);
      if (!point) return;
      const state = this.view_state();
      document.documentElement.dataset.sharedArrival = JSON.stringify([
        state.x + point[0] * state.zoom,
        state.y + point[1] * state.zoom,
      ]);
      state.free();
    };
  });
  await chooseLanguage(page, "ko");
  await expect(page.locator("html")).toHaveAttribute(
    "data-shared-arrival",
    /\[/,
  );
  await chooseLanguage(page, "en");
  await page
    .getByRole("slider", { name: /^Minimum references/ })
    .evaluate((slider: HTMLInputElement) => {
      slider.value = "5";
      slider.dispatchEvent(new Event("input", { bubbles: true }));
    });
  await expect(page.locator(".compare-map-status")).toContainText(
    "Hidden directions · 2",
  );
  const tooltip = page.getByRole("tooltip");
  const picker = page.getByRole("region", {
    name: "Directions on this connection",
  });
  const [x, y] = JSON.parse(
    (await page.locator("html").getAttribute("data-shared-arrival"))!,
  ) as [number, number];
  await canvas.hover({ position: { x, y } });
  await expect(tooltip).toContainText("2 directions");
  await expect(tooltip).toContainText("Hidden directions 1");
  await canvas.click({ position: { x, y } });
  await expect(picker.getByRole("listitem")).toHaveCount(2);
  await expect(picker).toContainText("Hidden directions 1");
});

test("desktop drawers preserve the comparison map camera", async ({ page }) => {
  await page.setViewportSize({ width: 1120, height: 400 });
  await page.goto("/viewer/?mode=compare&lang=en");
  await chooseBundles(page);
  await page
    .getByRole("button", { name: "Open comparison", exact: true })
    .click();
  const canvas = page.locator(".compare-map-sheet canvas");
  await expect(canvas).toBeVisible();
  const pose = () =>
    canvas.evaluate((element: HTMLCanvasElement) => {
      const box = element.getBoundingClientRect();
      const transform = element.getContext("2d")!.getTransform();
      const x = box.width / element.width;
      const y = box.height / element.height;
      return {
        scale: Math.round(transform.a * x * 1000),
        x: Math.round(box.left + transform.e * x),
        y: Math.round(box.top + transform.f * y),
      };
    });
  await expect.poll(async () => (await pose()).scale).toBeGreaterThan(500);
  const before = await pose();
  const size = () =>
    canvas.evaluate((node: HTMLCanvasElement) => ({
      width: node.width,
      height: node.height,
    }));
  const overviewSize = await size();
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await page.getByRole("button", { name: /^Module dependencies/ }).click();
  await page
    .locator(".compare-change-list button")
    .filter({ hasText: "src/bin → src" })
    .click();
  await expect(page.locator(".compare-row-detail")).toBeVisible();
  await expect
    .poll(async () => (await size()).width)
    .toBeLessThan(overviewSize.width);
  await expect.poll(pose).toEqual(before);
  await page.getByRole("button", { name: "Source", exact: true }).click();
  await expect(page.locator(".compare-source-pane")).toBeVisible();
  await expect
    .poll(async () => (await size()).height)
    .toBeLessThan(overviewSize.height);
  await expect.poll(pose).toEqual(before);

  const bookmark = page.url();
  expect(bookmark).toContain("comparePane=both");
  await page.goto(bookmark);
  await chooseBundles(page);
  await page.getByRole("button", { name: "Open comparison" }).click();
  await expect(page.locator(".compare-source-pane")).toBeVisible();
  await expect(page.locator(".compare-change-pane")).toBeVisible();
  await expect.poll(async () => (await pose()).scale).toBe(before.scale);
  await page.getByRole("button", { name: "Fit map" }).click();
  await expect
    .poll(async () => (await pose()).scale)
    .toBeLessThan(before.scale);
});

test("opening a reference and switching the language preserves the 1480px map zoom", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.goto("/viewer/?mode=compare&lang=en");
  await chooseBundles(page);
  await page.getByRole("button", { name: "Open comparison" }).click();
  await expect(page.locator(".compare-map-sheet canvas")).toBeVisible();
  const zoom = page.locator(".compare-map-zoom");
  const startingZoom = await zoom.innerText();
  await page.getByRole("button", { name: "Zoom in" }).click();
  await expect(zoom).not.toHaveText(startingZoom);
  const selectedZoom = await zoom.innerText();

  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await page.getByRole("button", { name: /^Module dependencies/ }).click();
  await page
    .locator(".compare-change-list button")
    .filter({ hasText: "src/bin → src" })
    .click();
  await page.locator(".compare-reference-list button").first().click();
  await expect(page.locator(".compare-source-pane")).toBeVisible();
  await expect(zoom).toHaveText(selectedZoom);
  await chooseLanguage(page, "ko");
  await expect(
    page.getByRole("heading", { name: "릴리스 비교", exact: true }),
  ).toBeVisible();
  await expect(page.locator(".compare-map-sheet canvas")).toBeVisible();
  await expect(zoom).toHaveText(selectedZoom);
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
  await page.getByRole("button", { name: "Changes", exact: true }).click();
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
          from: "cargo:diff-basic:main().~1",
          to: "cargo:diff-basic:width().",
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
  await expect(attachmentDetails).not.toHaveAttribute("open");
  await expect(attachmentDetails.locator("summary").first()).toContainText(
    "Partial Git path coverage · 2 commits",
  );
  await expect(
    attachmentDetails.getByText("Omitted sites in attachment · 1"),
  ).toBeVisible();
  await expect(detail).toContainText("Partial reference-site coverage");
  await expect(detail.locator(".compare-commit-list summary")).toContainText(
    "Exact reference subject",
  );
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
  await expect(page.locator(".compare-source-pane")).toBeVisible();
  const map = await page.locator(".compare-map-scroll").boundingBox();
  const reader = await page.locator(".compare-source-pane").boundingBox();
  const workspace = await page.locator(".compare-entry-screen").boundingBox();
  expect(map!.height).toBeGreaterThanOrEqual(workspace!.height / 2 - 1);
  expect(reader!.y).toBeGreaterThanOrEqual(map!.y + map!.height);
  await expect(page).toHaveURL(/comparePane=both/);
  const bookmark = page.url();
  expect(
    JSON.parse(new URL(bookmark).searchParams.get("compareSelection")!)
      .reference,
  ).not.toHaveProperty("ordinal");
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
    await expect(fresh.locator(".compare-source-head").nth(1)).toContainText(
      "src/bin/extra.rs",
    );
    await expect(fresh.locator(".compare-source-head").nth(1)).toContainText(
      "Reference line",
    );
    const missing = new URL(bookmark);
    const selection = JSON.parse(missing.searchParams.get("compareSelection")!);
    selection.reference.path = "src/bin/missing.rs";
    missing.searchParams.set("compareSelection", JSON.stringify(selection));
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
  await expect(page).toHaveURL(/comparePane=changes/);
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
  await page.getByRole("button", { name: "Changes", exact: true }).click();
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
  await page.getByRole("button", { name: "Changes", exact: true }).click();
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
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await page.getByRole("button", { name: /^Rename candidates/ }).click();
  await page.getByRole("searchbox").fill("old_name");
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
        entity_key: "cargo:diff-basic:old_name().",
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

test("a comparison bundle shows model counts for the selected scope", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  await page
    .getByLabel("Choose comparison file (.gj)")
    .setInputFiles(archiveFixture);
  const directions = page
    .getByText("Dependencies", { exact: true })
    .locator("..")
    .locator("dd");
  await expect(directions).toHaveText("0 → 0");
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
});
