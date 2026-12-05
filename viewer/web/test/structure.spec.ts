import { expect, test } from "@playwright/test";
import type { Locator, Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

const corpus = process.env.GOSANJA_STRUCTURE_CORPUS;
const fixtures =
  process.env.GOSANJA_FIXTURES ??
  resolve(import.meta.dirname, "../../../fixtures");
const captures = process.env.GOSANJA_CAPTURE_DIR;

async function openMap(page: Page, snapshot: string) {
  await page.goto("/viewer/?lang=en");
  await page.getByLabel("Snapshot base URL").fill(snapshot);
  await page.getByRole("button", { name: "Open URL" }).click();
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  await expect(
    page.getByRole("navigation", { name: "Map scope" }),
  ).toBeVisible();
}

async function drill(page: Page, path: string) {
  const properties = page.getByRole("button", { name: "Map properties" });
  if ((await properties.getAttribute("aria-expanded")) !== "true")
    await properties.click();
  const list = page.getByRole("list", { name: "Directory summary" });
  await list.getByTitle(path, { exact: true }).click();
  await expect(
    page
      .getByRole("navigation", { name: "Map scope" })
      .getByTitle(path, { exact: true }),
  ).toHaveAttribute("aria-current", "location");
  await expect(properties).toHaveAttribute("aria-expanded", "false");
  await expect(page.locator(".structure-canvas")).toBeFocused();
}

async function openEdge(page: Page, name: string | RegExp) {
  const properties = page.getByRole("button", { name: "Map properties" });
  if ((await properties.getAttribute("aria-expanded")) !== "true")
    await properties.click();
  const list = page.getByText("Map edges", { exact: true });
  if ((await list.evaluate((node) => node.closest("details")?.open)) !== true)
    await list.click();
  await page
    .getByRole("region", { name: "Map edges" })
    .getByRole("button", { name })
    .press("Enter");
  return page.getByRole("region", { name: "Reference sites" });
}

async function initialFitCenter(canvas: Locator) {
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  return canvas.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    return { x: rect.width / 2, y: rect.height / 2 };
  });
}

function textFits(groups: Locator) {
  return groups.evaluateAll((elements) =>
    elements.map((element) => {
      const bounds = element.getBoundingClientRect();
      const range = document.createRange();
      range.selectNodeContents(element);
      return (
        element.scrollWidth <= element.clientWidth &&
        Array.from(range.getClientRects()).every(
          (text) =>
            text.left >= bounds.left - 0.5 &&
            text.right <= bounds.right + 0.5 &&
            text.top >= bounds.top - 0.5 &&
            text.bottom <= bounds.bottom + 0.5,
        )
      );
    }),
  );
}

function cameraInScreen(canvas: Locator) {
  return canvas.evaluate((surface: HTMLCanvasElement) => {
    const { a, e, f } = surface.getContext("2d")!.getTransform();
    const { left, top, width, height } = surface.getBoundingClientRect();
    return [
      (a * width) / surface.width,
      left + (e * width) / surface.width,
      top + (f * height) / surface.height,
    ];
  });
}

test("the Structure map fills the default workspace under the header", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toBeVisible();
  const bounds = await canvas.boundingBox();
  const viewport = await page.locator(".structure-map-viewport").boundingBox();
  expect(bounds?.width).toBeGreaterThanOrEqual(1036);
  expect(bounds?.height).toBeCloseTo(viewport?.height ?? 0, 0);
  await expect(page.locator(".structure-layout .tree-panel")).toBeHidden();
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toBeHidden();
});

test("the compact toolbar and outside summaries keep the scope readable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/go-flow/");
  await drill(page, "meter");
  const toolbar = page.locator(".map-workspace-toolbar");
  await expect(
    toolbar.getByRole("button", { name: "Outside references" }).locator("data"),
  ).toHaveText("· 2");
  const heights = await toolbar.evaluate((workspace) =>
    [
      ".map-workspace-actions",
      ".map-workspace-scope",
      ".map-workspace-controls",
    ]
      .map((selector) =>
        workspace.querySelector(selector)!.getBoundingClientRect(),
      )
      .map(({ top, height }) => ({ top, height })),
  );
  expect(new Set(heights.map(({ top }) => Math.round(top))).size).toBe(1);
  expect(Math.max(...heights.map(({ height }) => height))).toBeLessThan(50);
  const summary = toolbar.getByRole("button", {
    name: /Used from outside.*external_test\.go/,
  });
  await summary.click();
  await expect(
    page
      .getByRole("region", { name: "Used from outside" })
      .getByRole("button", {
        name: "external_test.go → meter.go 3",
      }),
  ).toBeVisible();
  const threshold = page.getByRole("slider", { name: "Minimum references" });
  const hidden = toolbar.locator(".structure-hidden-directions");
  await expect(threshold).toHaveAttribute("aria-valuetext", "All");
  await expect(hidden).toHaveText("0 hidden");
  await expect(hidden).toHaveAttribute("data-active", "false");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-zoom", /.+/);
  const zoom = await canvas.getAttribute("data-zoom");
  await threshold.press("End");
  await expect(hidden).toHaveText(/[1-9]\d* hidden/);
  await expect(hidden).toHaveAttribute("data-active", "true");
  await expect(canvas).toHaveAttribute("data-zoom", zoom!);
  await threshold.press("Home");
  await expect(hidden).toHaveText("0 hidden");
  const legend = toolbar.getByRole("region", { name: "Legend" });
  await expect(legend.getByText("Cycle return direction")).toBeVisible();
  await expect(legend.getByText("Number of references")).toBeVisible();
  await expect(legend.getByText("Mixed kinds in mint")).toBeVisible();
  const samples = await legend.evaluate((element) =>
    [".legend-shared", '[data-kind="other"]'].map((selector) => {
      const ink = getComputedStyle(
        element.querySelector(selector)!,
        "::before",
      );
      return [
        ink.borderTopColor,
        Number.parseFloat(ink.borderTopWidth),
      ] as const;
    }),
  );
  expect(samples[0][0]).toBe(samples[1][0]);
  expect(samples[0][1]).toBeGreaterThan(samples[1][1]);
});

test("English map controls fit on one row in a nested Structure scope", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await routeScope(
    page,
    "wide-toolbar",
    ["packages/core/a.rs", "packages/core/long-module-option.rs"],
    [[0, 1]],
  );
  await openMap(page, "/snap/wide-toolbar/");
  await drill(page, "packages");
  await drill(page, "packages/core");
  const tools = page.locator(".structure-map-tools");
  await expect(
    tools.getByRole("combobox", { name: "Select card" }),
  ).toBeVisible();
  await expect(
    tools.getByRole("slider", { name: "Minimum references" }),
  ).toBeVisible();
  await expect
    .poll(async () => (await tools.boundingBox())?.height)
    .toBeLessThan(50);
});

test("Structure direction follows the bookmark and keeps selected reference evidence", async ({
  page,
  browser,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  await drill(page, "src");
  const picker = page.getByRole("combobox", { name: "Map direction" });
  await expect(picker).toHaveValue("down");
  const sites = await openEdge(page, "lib.rs → views.rs");
  await sites.getByRole("button", { name: "src/lib.rs:3:9" }).click();
  await expect(
    sites.getByRole("button", { name: "src/lib.rs:3:9" }),
  ).toHaveAttribute("aria-current", "location");
  const evidence = page.getByRole("region", { name: "Source evidence" });
  await expect(evidence).toBeVisible();
  await page.getByRole("combobox", { name: "Theme" }).selectOption("Dracula");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "Dracula");
  const historyLength = await page.evaluate(() => history.length);
  const route = new URL(page.url()).searchParams.get("view");
  await picker.selectOption("right");
  await expect(page.getByText("Dependencies flow rightward")).toBeVisible();
  await expect(page.locator(".structure-canvas")).toHaveAttribute(
    "data-initial-fit",
    "complete",
  );
  await expect(
    sites.getByRole("button", { name: "src/lib.rs:3:9" }),
  ).toHaveAttribute("aria-current", "location");
  await expect(evidence).toBeVisible();
  await expect(page).toHaveURL(/map-direction=right/);
  expect(await page.evaluate(() => history.length)).toBe(historyLength);
  expect(new URL(page.url()).searchParams.get("view")).toBe(route);

  const link = page.url();
  await page.reload();
  await expect(picker).toHaveValue("right");
  await expect(evidence).toBeVisible();
  await page.goBack();
  await expect(picker).toHaveValue("down");
  await expect(page.locator("html")).toHaveAttribute(
    "data-theme",
    "Tokyo Night",
  );
  await page.goForward();
  await expect(picker).toHaveValue("right");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "Dracula");

  const other = await browser.newPage();
  try {
    await other.goto(link);
    const direction = other.getByRole("combobox", { name: "Map direction" });
    await expect(direction).toHaveValue("right");
    const existing = new URL(link);
    existing.searchParams.delete("map-direction");
    await other.goto(existing.href);
    await expect(direction).toHaveValue("down");
  } finally {
    await other.close();
  }
});

test("the direction control changes the fitted axis and remains reachable in Korean", async ({
  page,
}) => {
  await routeScope(
    page,
    "direction-chain",
    Array.from({ length: 20 }, (_, index) => "step" + index + "/entry.rs"),
    Array.from({ length: 19 }, (_, index) => [index, index + 1]),
  );
  await page.setViewportSize({ width: 1480, height: 600 });
  await openMap(page, "/snap/direction-chain/");
  const canvas = page.locator(".structure-canvas");
  const picker = page.getByRole("combobox", { name: "Map direction" });
  await expect(
    page.getByRole("slider", { name: "Scroll map vertically" }),
  ).toBeVisible();
  await picker.press("End");
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  await expect(
    page.getByRole("slider", { name: "Scroll map horizontally" }),
  ).toBeVisible();
  await expect(
    page.getByRole("slider", { name: "Scroll map vertically" }),
  ).toBeHidden();
  await page.getByRole("combobox", { name: "Theme" }).selectOption("Dracula");
  const properties = page.getByRole("button", { name: "Map properties" });
  await properties.click();
  await expect(
    page.getByText(
      "Layers read from left to right. Arrows point to the referenced item.",
      { exact: true },
    ),
  ).toBeVisible();
  await properties.click();

  const header = page.locator(".app-bar");
  const language = page.getByRole("combobox", { name: /Language|화면 언어/ });
  for (const [locale, pickerName] of [
    ["en", "Map direction"],
    ["ko", "지도 방향"],
  ]) {
    await language.selectOption(locale);
    const control = page.getByRole("combobox", {
      name: pickerName,
      exact: true,
    });
    for (const [width, height] of [
      [740, 480],
      [390, 844],
    ]) {
      await page.setViewportSize({ width, height });
      await expect(control).toBeVisible();
      await expect
        .poll(() =>
          header.evaluate((element) => {
            const outside = element.getBoundingClientRect();
            const controls = Array.from(
              element.querySelectorAll(
                ":scope > select, .app-actions > :is(label, select, button, .hidden-count, .map-direction-picker)",
              ),
            );
            return controls.every((control, index) => {
              const a = control.getBoundingClientRect();
              return (
                a.left >= outside.left &&
                a.right <= outside.right &&
                controls.slice(index + 1).every((other) => {
                  const b = other.getBoundingClientRect();
                  return (
                    a.right <= b.left + 0.5 ||
                    b.right <= a.left + 0.5 ||
                    a.bottom <= b.top + 0.5 ||
                    b.bottom <= a.top + 0.5
                  );
                })
              );
            });
          }),
        )
        .toBe(true);
      const glyph = header.locator(".compact-map-direction");
      await expect(glyph).toBeVisible();
      await expect(glyph).toHaveText("→");
      await expect(control.locator("option:checked")).toHaveText(
        locale === "ko" ? "왼쪽에서 오른쪽으로" : "Left to right",
      );
      if (width === 390)
        expect((await header.boundingBox())?.height).toBeLessThan(160);
      expect(
        await page.locator("html").evaluate((root) => root.scrollWidth),
      ).toBe(width);
    }
  }
  await expect(page.getByText("의존 방향은 왼쪽에서 오른쪽으로")).toBeVisible();
  await page.getByRole("button", { name: "지도 속성", exact: true }).click();
  await expect(
    page.getByText(
      "왼쪽에서 오른쪽으로 층을 읽습니다. 화살표는 참조 대상을 가리킵니다.",
      { exact: true },
    ),
  ).toBeVisible();
  await page.getByRole("combobox", { name: "지도 방향" }).selectOption("down");
  await expect(page.getByText("의존 방향은 위에서 아래로")).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "Dracula");
  expect(new URL(page.url()).searchParams.has("map-direction")).toBe(false);
});

test("a new scope reveals its selected card after a pending direction change", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await routeScope(
    page,
    "pending-direction",
    Array.from(
      { length: 20 },
      (_, index) => "workspace/step" + index + "/entry.rs",
    ),
    Array.from({ length: 19 }, (_, index) => [index, index + 1]),
  );
  let release!: () => void;
  const layoutReady = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(/gosanja_map_bg[^/]*\.wasm$/, async (route) => {
    await layoutReady;
    await route.continue();
  });
  try {
    await openMap(page, "/snap/pending-direction/");
    const picker = page.getByRole("combobox", { name: "Map direction" });
    await picker.selectOption("right");
    await expect(page.getByText("Dependencies flow rightward")).toBeVisible();
    await drill(page, "workspace");
    const select = page.getByRole("combobox", { name: "Select card" });
    await select.selectOption({ label: "step19" });
    await expect(select.locator("option:checked")).toHaveText("step19");
  } finally {
    release();
  }

  await expect(page.locator(".structure-canvas")).toHaveAttribute(
    "data-initial-fit",
    "complete",
  );
  const scroll = page.getByRole("slider", { name: "Scroll map horizontally" });
  await expect
    .poll(async () => Number(await scroll.inputValue()))
    .toBeGreaterThan(0);
});

test("visible cards keep their Korean file counts at 740 and 390 pixels", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const prototype = CanvasRenderingContext2D.prototype;
    const { fillRect, fillText, roundRect } = prototype;
    prototype.fillRect = function (x, y, width, height) {
      const canvas = this.canvas;
      if (
        canvas.matches(".structure-canvas") &&
        width === canvas.width &&
        height === canvas.height
      ) {
        canvas.dataset.testCards = "0";
        canvas.dataset.testKoreanCounts = "0";
      }
      return fillRect.call(this, x, y, width, height);
    };
    prototype.roundRect = function (x, y, w, h, radii) {
      const canvas = this.canvas;
      if (canvas.matches(".structure-canvas"))
        canvas.dataset.testCards = String(Number(canvas.dataset.testCards) + 1);
      return roundRect.call(this, x, y, w, h, radii);
    };
    prototype.fillText = function (text, x, y, maxWidth) {
      const canvas = this.canvas;
      if (canvas.matches(".structure-canvas") && text === "파일 1개")
        canvas.dataset.testKoreanCounts = String(
          Number(canvas.dataset.testKoreanCounts) + 1,
        );
      return fillText.call(this, text, x, y, maxWidth);
    };
  });
  await routeScope(
    page,
    "korean-card-counts",
    Array.from(
      { length: 14 },
      (_, index) => String.fromCharCode(97 + index) + "/entry.rs",
    ),
    Array.from({ length: 13 }, (_, index) => [index, index + 1]),
  );
  await openMap(page, "/snap/korean-card-counts/");
  await page.getByRole("combobox", { name: "Language" }).selectOption("ko");
  const canvas = page.locator(".structure-canvas");
  for (const [width, height] of [
    [740, 480],
    [390, 844],
  ]) {
    await page.setViewportSize({ width, height });
    await page.getByRole("button", { name: "지도 맞춤", exact: true }).click();
    await expect(canvas).toHaveAttribute("data-zoom", "0.53");
    await expect
      .poll(() =>
        canvas.evaluate(
          ({ dataset }) =>
            Number(dataset.testCards) > 1 &&
            dataset.testKoreanCounts === dataset.testCards,
        ),
      )
      .toBe(true);
    await expect(page.getByText(/카드.*파일 수 생략/)).toHaveCount(0);
  }
});

test("the file tree keeps the map in place on desktop and compact screens", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/go-flow/");
  await drill(page, "meter");
  const canvas = page.locator(".structure-canvas");
  const tree = page.getByRole("button", { name: "File tree", exact: true });
  for (const [width, height] of [
    [1480, 960],
    [1366, 768],
    [1280, 720],
    [1001, 480],
    [740, 480],
    [390, 844],
  ]) {
    await page.setViewportSize({ width, height });
    await expect
      .poll(() =>
        canvas.evaluate((surface: HTMLCanvasElement) => {
          const bounds = surface.getBoundingClientRect();
          return (
            surface.width === Math.round(bounds.width * devicePixelRatio) &&
            surface.height === Math.round(bounds.height * devicePixelRatio)
          );
        }),
      )
      .toBe(true);
    await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
    const before = await cameraInScreen(canvas);
    for (const expanded of ["true", "false"]) {
      await tree.click();
      await expect(tree).toHaveAttribute("aria-expanded", expanded);
      await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
      await expect
        .poll(
          async () =>
            Math.max(
              ...(await cameraInScreen(canvas)).map((coordinate, index) =>
                Math.abs(coordinate - before[index]),
              ),
            ),
          { message: `tree expanded ${expanded} at ${width}×${height}` },
        )
        .toBeLessThan(0.005);
    }
  }
});

test("a long outside module name wraps inside its boundary button", async ({
  page,
}) => {
  const name = "module".repeat(43) + ".go";
  await page.route("**/snap/long-outside/*", async (route) => {
    const response = await route.fetch({
      url: route.request().url().replace("/long-outside/", "/go-flow/"),
    });
    await route.fulfill({
      response,
      body: (await response.text()).replaceAll("external_test.go", name),
    });
  });
  await page.setViewportSize({ width: 1024, height: 768 });
  await openMap(page, "/snap/long-outside/");
  await drill(page, "meter");
  const label = page
    .locator(".structure-outside-name")
    .filter({ hasText: name });
  await expect(label).toBeVisible();
  const layout = await label.evaluate((element) => {
    const boundary = element.closest("button")!.getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(element);
    const lines = Array.from(range.getClientRects());
    return {
      wraps: new Set(lines.map((line) => line.top)).size > 1,
      fits: lines.every(
        (line) => line.left >= boundary.left && line.right <= boundary.right,
      ),
      scrolls: element.scrollWidth > element.clientWidth,
    };
  });
  expect(layout).toEqual({ wraps: true, fits: true, scrolls: false });
});

for (const locale of ["en", "ko"]) {
  test(
    "Structure controls and reference rows fit in " + locale,
    async ({ page }) => {
      await page.addInitScript(() => {
        const Observer = window.ResizeObserver;
        window.ResizeObserver = class extends Observer {
          constructor(callback: ResizeObserverCallback) {
            super((entries, observer) => {
              callback(entries, observer);
              for (const { target } of entries) {
                if (
                  !(target instanceof HTMLCanvasElement) ||
                  !target.matches(".structure-canvas") ||
                  !target.dataset.zoom
                )
                  continue;
                const { width, height } = target.getBoundingClientRect();
                if (
                  width &&
                  height &&
                  (target.width !== Math.round(width * devicePixelRatio) ||
                    target.height !== Math.round(height * devicePixelRatio))
                ) {
                  target.dataset.testBackingSizeMismatch = "true";
                }
              }
            });
          }
        };
      });
      await page.setViewportSize({ width: 1480, height: 960 });
      await openMap(page, "/snap/rust-basic/");
      await drill(page, "src");
      const evidence = await openEdge(page, "lib.rs → views.rs");
      const sites = evidence.locator(".structure-site-list > li");
      await sites.first().locator(".text-button").click();
      await page
        .getByLabel("Attach source file", { exact: true })
        .setInputFiles(resolve(fixtures, "rust-basic/src/lib.rs"));
      await expect(page.locator(".source-code mark.reference")).toHaveText(
        "views",
      );
      await page
        .getByRole("combobox", { name: "Language" })
        .selectOption(locale);
      const layout = page.locator(".structure-map-first");
      for (const [width, height] of [
        [1480, 960],
        [1366, 768],
        [1100, 650],
        [1001, 480],
        [740, 480],
        [390, 850],
      ]) {
        await page.setViewportSize({ width, height });
        if (width <= 1000) {
          const reader = layout.locator(".source-panel");
          const canvas = layout.locator(".structure-canvas");
          await expect(reader).toBeVisible();
          await expect(canvas).toBeHidden();
          await expect
            .poll(async () => (await reader.boundingBox())?.height ?? 0)
            .toBeGreaterThan(height * 0.6);
          const sourceButtons = reader.locator(
            ".source-toolbar :is(button, .file-button)",
          );
          for (const button of await sourceButtons.all())
            await expect(button).toBeInViewport({ ratio: 0.99 });
          await reader.locator(".structure-back-to-map").click();
          await expect(reader).toBeHidden();
          await expect(canvas).toBeVisible();
          await expect(layout.locator(".structure-site-list")).toBeVisible();
          const buttons = layout.locator(
            ".map-workspace-actions button, .structure-map-tools > button",
          );
          await expect
            .poll(
              async () =>
                new Set(
                  await buttons.evaluateAll((all) =>
                    all.map((button) =>
                      Math.round(button.getBoundingClientRect().top),
                    ),
                  ),
                ).size,
            )
            .toBe(1);
          const addresses = layout.locator(".structure-site-address");
          await expect(addresses.first().locator("wbr")).toHaveCount(2);
          await expect(addresses.first()).toHaveText("src/lib.rs:3:9");
          await layout.locator('[data-map-toggle="source"]').click();
          continue;
        }
        const measure = () =>
          layout.evaluate((section) => {
            const row = section.querySelector(
              ".structure-site-list > li:last-child",
            )!;
            row.scrollIntoView({ block: "nearest" });
            let collisions = 0;
            let clippedRows = 0;
            const rect = (child: Element) => child.getBoundingClientRect();
            for (const group of section.querySelectorAll(
              ".map-workspace-actions, .structure-map-tools, .structure-site-controls, " +
                ".structure-site-list > li, .source-heading, .source-toolbar, .source-find",
            )) {
              const boxes = Array.from(group.children, rect).filter(
                (box) => box.width > 1 && box.height > 1,
              );
              for (let i = 0; i < boxes.length; i++) {
                for (const later of boxes.slice(i + 1)) {
                  const first = boxes[i];
                  if (
                    Math.min(first.right, later.right) -
                      Math.max(first.left, later.left) >
                      0.5 &&
                    Math.min(first.bottom, later.bottom) -
                      Math.max(first.top, later.top) >
                      0.5
                  )
                    collisions++;
                }
              }
            }
            const path = section.querySelector(".source-heading code")!;
            const pathText = document.createRange();
            pathText.selectNodeContents(path);
            const pathLines = new Set(
              Array.from(pathText.getClientRects(), (box) => Math.round(box.y)),
            ).size;
            const rowBox = rect(row);
            for (const selector of [
              ".structure-site-list",
              ".structure-properties-pane",
            ]) {
              const pane = rect(section.querySelector(selector)!);
              if (
                rowBox.top < pane.top - 0.5 ||
                rowBox.bottom > pane.bottom + 0.5
              )
                clippedRows++;
            }
            const slot = rect(section);
            const source = rect(section.querySelector(".source-panel")!);
            const actions = rect(
              section.querySelector(".map-workspace-actions")!,
            );
            const properties = rect(
              section.querySelector(".structure-properties-pane")!,
            );
            const canvas = rect(
              section.querySelector(".structure-map-viewport")!,
            );
            const surface =
              section.querySelector<HTMLCanvasElement>(".structure-canvas")!;
            const overlapsCanvas = (box: DOMRect) =>
              Math.min(box.right, canvas.right) -
                Math.max(box.left, canvas.left) >
                0.5 &&
              Math.min(box.bottom, canvas.bottom) -
                Math.max(box.top, canvas.top) >
                0.5;
            return {
              collisions,
              clippedRows,
              mapUncovered: ![source, properties, actions].some(overlapsCanvas),
              readerBelowMap: canvas.bottom <= source.top,
              mapTakesHalf:
                canvas.height >= slot.height / 2 &&
                canvas.height >= source.height,
              backingReadyWithinResize:
                !surface.dataset.testBackingSizeMismatch,
              pathLines,
              controlsVisible: actions.top >= slot.top,
              readerFitsWorkspace:
                Math.abs(slot.width - source.width - 16) < 1 ||
                (source.right <= properties.left &&
                  Math.abs(slot.width - source.width - properties.width - 32) <
                    1),
            };
          });
        let result = await measure();
        await expect
          .poll(async () => {
            result = await measure();
            return result;
          })
          .toEqual({
            collisions: 0,
            clippedRows: 0,
            mapUncovered: true,
            readerBelowMap: true,
            mapTakesHalf: true,
            backingReadyWithinResize: true,
            pathLines: 1,
            controlsVisible: true,
            readerFitsWorkspace: true,
          });
        console.log(JSON.stringify({ locale, width, height, ...result }));
        if (captures)
          await page.screenshot({
            path: resolve(
              captures,
              "structure-controls-" + locale + "-" + width + ".png",
            ),
          });
      }
    },
  );
}

for (const dpr of [1, 2]) {
  test.describe("structure canvas at DPR " + dpr, () => {
    test.use({
      deviceScaleFactor: dpr,
      viewport: { width: 1480, height: 960 },
    });
    test("a pointer opens the card at either backing scale and zoom stops at the floor", async ({
      page,
    }) => {
      await openMap(page, "/snap/rust-basic/");
      const canvas = page.locator(".structure-canvas");
      const point = await initialFitCenter(canvas);
      await canvas.hover({ position: point });
      await expect(page.getByRole("tooltip")).toHaveText("src");
      await canvas.dblclick({ position: point });
      await expect(
        page
          .getByRole("navigation", { name: "Map scope" })
          .getByText("src", { exact: true }),
      ).toBeVisible();
      const zoomOut = page.getByRole("button", {
        name: "Zoom out",
        exact: true,
      });
      for (let step = 0; step < 12; step++) await zoomOut.click();
      await expect(canvas).toHaveAttribute("data-zoom", /^0\.53(?:0*)?$/);
      await page.setViewportSize({ width: 1310, height: 900 });
      await expect
        .poll(() =>
          canvas.evaluate((element: HTMLCanvasElement) => {
            const rect = element.getBoundingClientRect();
            const style = getComputedStyle(element);
            const width =
              rect.width -
              parseFloat(style.borderLeftWidth) -
              parseFloat(style.borderRightWidth);
            const height =
              rect.height -
              parseFloat(style.borderTopWidth) -
              parseFloat(style.borderBottomWidth);
            return [
              element.width - Math.round(width * devicePixelRatio),
              element.height - Math.round(height * devicePixelRatio),
            ];
          }),
        )
        .toEqual([0, 0]);
    });
  });
}

test("structure and verified source share selection across a narrow pane change", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.addInitScript(() => {
    const prototype = CanvasRenderingContext2D.prototype;
    const { fillRect, moveTo, lineTo } = prototype;
    const positions = new WeakMap<CanvasRenderingContext2D, [number, number]>();
    const longest = new WeakMap<CanvasRenderingContext2D, number>();
    prototype.fillRect = function (x, y, width, height) {
      if (
        this.canvas.matches(".structure-canvas") &&
        width === this.canvas.width &&
        height === this.canvas.height
      ) {
        delete this.canvas.dataset.testRoutePoint;
        longest.set(this, 0);
      }
      return fillRect.call(this, x, y, width, height);
    };
    prototype.moveTo = function (x, y) {
      positions.set(this, [x, y]);
      return moveTo.call(this, x, y);
    };
    prototype.lineTo = function (x, y) {
      const previous = positions.get(this);
      positions.set(this, [x, y]);
      if (previous && this.canvas.matches(".structure-canvas")) {
        const length = Math.abs(x - previous[0]) + Math.abs(y - previous[1]);
        if (length > (longest.get(this) ?? 0)) {
          const point = this.getTransform().transformPoint({
            x: (x + previous[0]) / 2,
            y: (y + previous[1]) / 2,
          });
          const rect = this.canvas.getBoundingClientRect();
          longest.set(this, length);
          this.canvas.dataset.testRoutePoint = JSON.stringify({
            x: (point.x * rect.width) / this.canvas.width,
            y: (point.y * rect.height) / this.canvas.height,
          });
        }
      }
      return lineTo.call(this, x, y);
    };
  });
  await openMap(page, "/snap/rust-basic/");
  await drill(page, "src");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  await expect(canvas).toHaveAttribute("data-test-route-point", /.+/);
  const point = await canvas.evaluate((element: HTMLCanvasElement) => {
    const { x, y } = JSON.parse(element.dataset.testRoutePoint!);
    const { left, top } = element.getBoundingClientRect();
    return { x: left + x, y: top + y };
  });
  await page.mouse.click(point.x, point.y);
  const sites = page.getByRole("region", { name: "Reference sites" });
  const firstSite = sites.getByRole("button", { name: "src/lib.rs:3:9" });
  await expect(firstSite).toHaveAttribute("aria-current", "location");
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toBeVisible();
  await expect
    .poll(() => {
      const view = new URL(page.url()).searchParams.get("view");
      return view ? JSON.parse(view).structure?.site : undefined;
    })
    .toBe(0);
  await page
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles(resolve(fixtures, "rust-basic/src/lib.rs"));
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark.reference")).toHaveText("views");
  await expect(canvas).toBeInViewport({ ratio: 0.9 });
  if (captures)
    await page.screenshot({
      path: resolve(captures, "structure-reference-wide.png"),
    });
  const panes = page.getByRole("navigation", { name: "Structure panes" });
  await page.setViewportSize({ width: 480, height: 850 });
  await expect(panes.getByRole("button", { name: "Details" })).toBeInViewport();
  if (captures)
    await page.screenshot({
      path: resolve(captures, "structure-map-480.png"),
    });
  await page.setViewportSize({ width: 390, height: 850 });
  await expect(panes.getByRole("button", { name: "Details" })).toBeInViewport({
    ratio: 1,
  });
  const notice = page.getByRole("button", { name: "Dismiss map notices" });
  const source = panes.getByRole("button", { name: "Source", exact: true });
  const evidence = page.getByRole("region", { name: "Source evidence" });
  const zoom = await canvas.getAttribute("data-zoom");
  await evidence.getByLabel("Find in source").press("Escape");
  await expect(source).toBeFocused();
  await expect(evidence).toBeHidden();
  await expect(canvas).toBeVisible();
  await expect(notice).toBeInViewport({ ratio: 1 });
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  // The rounded backing size can introduce subpixel error in CSS coordinates.
  const before = await cameraInScreen(canvas);
  const properties = panes.getByRole("button", { name: "Map properties" });
  for (const _ of [0, 1]) {
    await properties.click();
    await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
    await expect
      .poll(async () =>
        Math.max(
          ...(await cameraInScreen(canvas)).map((coordinate, index) =>
            Math.abs(coordinate - before[index]),
          ),
        ),
      )
      .toBeLessThan(0.005);
  }
  await source.click();
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(canvas).toHaveAttribute("data-zoom", zoom!);
  await source.click();
  await sites.getByRole("button", { name: "Next reference site" }).click();
  await expect(evidence).toBeVisible();
  await expect(evidence.locator(".source-heading code")).toHaveText(
    "src/lib.rs:5:9",
  );
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark.reference")).toHaveText("views");
  if (captures)
    await page.screenshot({
      path: resolve(captures, "structure-reference-narrow.png"),
    });
  await source.click();
  await expect(
    sites.getByRole("button", { name: "src/lib.rs:5:9" }),
  ).toHaveAttribute("aria-current", "location");
});

test("clicking a shared stroke lists the directions and hovering a branch reads its count", async ({
  page,
}) => {
  test.skip(
    !corpus,
    "Set GOSANJA_STRUCTURE_CORPUS to the paired snapshots and source roots.",
  );
  await page.addInitScript(() => {
    const prototype = CanvasRenderingContext2D.prototype;
    const { beginPath, moveTo, lineTo, fillRect, stroke } = prototype;
    const paths = new WeakMap<CanvasRenderingContext2D, number[][]>();
    const prior = new WeakMap<CanvasRenderingContext2D, [number, number]>();
    const dashes: number[][] = [];
    const arrows: number[][] = [];
    prototype.beginPath = function () {
      paths.set(this, []);
      return beginPath.call(this);
    };
    prototype.moveTo = function (x, y) {
      prior.set(this, [x, y]);
      return moveTo.call(this, x, y);
    };
    prototype.lineTo = function (x, y) {
      const start = prior.get(this);
      if (start) paths.get(this)?.push([start[0], start[1], x, y]);
      prior.set(this, [x, y]);
      return lineTo.call(this, x, y);
    };
    prototype.fillRect = function (x, y, width, height) {
      if (
        this.canvas.matches(".structure-canvas") &&
        width === this.canvas.width &&
        height === this.canvas.height
      ) {
        delete this.canvas.dataset.testSharedPoint;
        delete this.canvas.dataset.testSharedLength;
        delete this.canvas.dataset.testBranchPoint;
        delete this.canvas.dataset.testBranchLength;
        delete this.canvas.dataset.testDashDirections;
        dashes.length = arrows.length = 0;
      }
      return fillRect.call(this, x, y, width, height);
    };
    prototype.stroke = function (path?: Path2D) {
      const lines = paths.get(this);
      if (lines?.length && this.canvas.matches(".structure-canvas")) {
        const canvas = this.canvas;
        if (this.getLineDash().length && lines.length === 1) {
          dashes.push(lines[0]);
        } else if (
          lines.length === 2 &&
          lines[0][0] !== lines[0][2] &&
          lines[1][0] !== lines[1][2]
        ) {
          const [, tailY, tipX, tipY] = lines[0];
          arrows.push([tipX, tipY, Math.sign(tipY - tailY)]);
        }
        if (dashes.length && arrows.length) {
          const directions = dashes.flatMap(([x, y, u, v]) =>
            arrows
              .filter(
                ([tipX, tipY]) =>
                  x === u && x === tipX && (tipY === y || tipY === v),
              )
              .map(([, , direction]) => direction),
          );
          canvas.dataset.testDashDirections = directions.join(",");
        }
        const rect = canvas.getBoundingClientRect();
        const transform = this.getTransform();
        const width = this.lineWidth * Number(canvas.dataset.zoom);
        const point = ([x, y, u, v]: number[]) => {
          const length = Math.hypot(
            transform.a * (x - u),
            transform.d * (y - v),
          );
          const device = transform.transformPoint({
            x: (x + u) / 2,
            y: (y + v) / 2,
          });
          return {
            x: (device.x * rect.width) / canvas.width,
            y: (device.y * rect.height) / canvas.height,
            length,
          };
        };
        const within = ({ x, y, length }: ReturnType<typeof point>) =>
          length > 8 &&
          x > 6 &&
          x < rect.width - 6 &&
          y > 6 &&
          y < rect.height - 6;
        if (width > 2.2 && width < 2.6) {
          const [x, y, u, v] = lines[0];
          const stem = point(
            lines.length === 2
              ? lines[0]
              : [x, y, x + (u - x) / 4, y + (v - y) / 4],
          );
          if (
            stem.x > 3 &&
            stem.x < rect.width - 3 &&
            stem.y > 3 &&
            stem.y < rect.height - 3 &&
            stem.length >
              Math.max(3, Number(canvas.dataset.testSharedLength ?? 0))
          ) {
            canvas.dataset.testSharedPoint = JSON.stringify(stem);
            canvas.dataset.testSharedLength = String(stem.length);
          }
        }
        if (width > 1.2 && width < 1.3) {
          for (const segment of lines.map(point).filter(within)) {
            if (segment.length > Number(canvas.dataset.testBranchLength ?? 0)) {
              canvas.dataset.testBranchPoint = JSON.stringify(segment);
              canvas.dataset.testBranchLength = String(segment.length);
            }
          }
        }
      }
      if (path) return stroke.call(this, path);
      return Reflect.apply(stroke, this, []);
    };
  });
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/structure-rust/");
  for (const path of ["crates", "crates/core", "crates/core/src"])
    await drill(page, path);
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  await expect(canvas).toHaveAttribute(
    "data-test-dash-directions",
    /^-1(?:,-1)*$/,
  );
  const point = (which: "shared" | "branch") =>
    canvas.evaluate((element: HTMLCanvasElement, which) => {
      const { x, y } = JSON.parse(
        (which === "shared"
          ? element.dataset.testSharedPoint
          : element.dataset.testBranchPoint)!,
      );
      const { left, top } = element.getBoundingClientRect();
      return { x: left + x, y: top + y };
    }, which);
  await expect(canvas).toHaveAttribute("data-test-branch-point", /.+/);
  const branch = await point("branch");
  await page.mouse.move(branch.x, branch.y);
  await expect(page.getByRole("tooltip")).toHaveText(/\d[\d,]* references?/);
  await expect(canvas).toHaveAttribute("data-test-shared-point", /.+/);
  const shared = await point("shared");
  await page.mouse.click(shared.x, shared.y);
  const directions = page.getByRole("region", {
    name: "Directions on this shared line",
  });
  await expect(directions).toBeVisible();
  await expect
    .poll(() => directions.getByRole("button").count())
    .toBeGreaterThan(1);
});

test("Fit keeps a dense scope readable and exposes the rest through scrolling", async ({
  page,
}) => {
  test.skip(
    !corpus,
    "Set GOSANJA_STRUCTURE_CORPUS to the paired snapshots and source roots.",
  );
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/structure-typescript/");
  await drill(page, "packages");
  await page.setViewportSize({ width: 540, height: 820 });
  await page.getByRole("button", { name: "Fit map" }).click();
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-zoom", "0.53");
  await page.getByRole("button", { name: "Map controls" }).click();
  const horizontal = page.getByRole("slider", {
    name: "Scroll map horizontally",
  });
  await expect(horizontal).toHaveValue("0");
  const horizontalPosition = () =>
    canvas.evaluate(
      (element: HTMLCanvasElement) =>
        element.getContext("2d")!.getTransform().e,
    );
  const start = await horizontalPosition();
  await horizontal.press("End");
  await expect.poll(horizontalPosition).toBeLessThan(start - 10);
  await expect(canvas).toHaveAttribute("data-zoom", "0.53");
  await horizontal.press("Home");
  await expect.poll(horizontalPosition).toBeCloseTo(start, 0);
});

test("Fit readiness waits for a paint at the current canvas size", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const request = window.requestAnimationFrame;
    const fill = CanvasRenderingContext2D.prototype.fillRect;
    let armed = false;
    let checked = false;
    CanvasRenderingContext2D.prototype.fillRect = function (
      x,
      y,
      width,
      height,
    ) {
      if (
        !checked &&
        this.canvas.matches(".structure-canvas") &&
        width === this.canvas.width &&
        height === this.canvas.height
      )
        armed = true;
      return fill.call(this, x, y, width, height);
    };
    window.requestAnimationFrame = (callback) => {
      if (!armed) return request.call(window, callback);
      armed = false;
      checked = true;
      return request.call(window, (time) => {
        const canvas =
          document.querySelector<HTMLCanvasElement>(".structure-canvas")!;
        canvas.style.width = canvas.getBoundingClientRect().width - 32 + "px";
        callback(time);
        canvas.dataset.fitDuringUnpaintedResize =
          canvas.dataset.initialFit ?? "pending";
        canvas.style.removeProperty("width");
        canvas.dispatchEvent(
          new PointerEvent("pointerout", {
            bubbles: true,
            pointerType: "mouse",
          }),
        );
        canvas.dispatchEvent(
          new PointerEvent("pointerleave", { pointerType: "mouse" }),
        );
      });
    };
  });
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute(
    "data-fit-during-unpainted-resize",
    "pending",
  );
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
});

test("a measured long card keeps its full name and a reachable start", async ({
  page,
}) => {
  const name = "module_" + "with_full_source_name_".repeat(8) + "entry.rs";
  await page.addInitScript(() => {
    const BrowserResizeObserver = ResizeObserver;
    window.ResizeObserver = class extends BrowserResizeObserver {
      constructor(callback: ResizeObserverCallback) {
        super((entries, observer) => {
          const canvas = entries.find(({ target }) =>
            target.matches(".structure-canvas"),
          )?.target;
          const hadFit =
            canvas?.getAttribute("data-initial-fit") === "complete";
          callback(entries, observer);
          if (hadFit && !canvas?.hasAttribute("data-initial-fit"))
            canvas?.setAttribute("data-fit-reset-on-resize", "true");
        });
      }
    };
  });
  await page.route("**/snap/wide-name/*", async (route) => {
    const response = await route.fetch({
      url: route.request().url().replace("/wide-name/", "/rust-basic/"),
    });
    await route.fulfill({
      response,
      body: (await response.text()).replaceAll("src/lib.rs", "src/" + name),
    });
  });
  await page.addInitScript((label) => {
    const fillText = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (
      text,
      x,
      y,
      maxWidth,
    ) {
      if (this.canvas.classList.contains("structure-canvas") && text === label)
        this.canvas.dataset.fullNameDrawn = "true";
      if (maxWidth === undefined) fillText.call(this, text, x, y);
      else fillText.call(this, text, x, y, maxWidth);
    };
  }, name);
  await page.setViewportSize({ width: 900, height: 820 });
  await openMap(page, "/snap/wide-name/");
  await drill(page, "src");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  await expect(canvas).toHaveAttribute("data-zoom", "0.53");
  await expect(canvas).toHaveAttribute("data-full-name-drawn", "true");
  await page.getByRole("button", { name: "Map controls" }).click();
  const slider = page.getByRole("slider", { name: "Scroll map horizontally" });
  await expect(slider).toHaveValue("0");
  const xOffset = () =>
    canvas.evaluate(
      (element: HTMLCanvasElement) =>
        (element.getContext("2d")!.getTransform().e *
          element.getBoundingClientRect().width) /
        element.width,
    );
  const initial = await xOffset();
  await page.setViewportSize({ width: 1000, height: 820 });
  await expect(canvas).toHaveAttribute("data-fit-reset-on-resize", "true");
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  await expect.poll(xOffset).toBeCloseTo(initial + 50, 0);
});

async function routeScope(
  page: Page,
  scope: string,
  paths: string[],
  directions: [number, number, number?, string[]?][],
  kinds?: string[],
) {
  const fixture = resolve(fixtures, "rust-basic/expected");
  const manifest = JSON.parse(
    await readFile(resolve(fixture, "manifest.json"), "utf8"),
  );
  const original = JSON.parse(
    (await readFile(resolve(fixture, "files.jsonl"), "utf8")).split("\n")[0],
  );
  const files = paths.map((path) => ({ ...original, path }));
  const definition = JSON.parse(
    (await readFile(resolve(fixture, "entities.jsonl"), "utf8")).split("\n")[0],
  );
  const entities = files.map(({ path }, index) => ({
    ...definition,
    kind: kinds?.[index] ?? definition.kind,
    key: "module-" + index,
    symbol: "module-" + index,
    name: "module-" + index,
    def: { ...definition.def, file: path },
  }));
  const relations = directions.map(([from, to, count = 1, roles]) => ({
    from: "module-" + from,
    to: "module-" + to,
    rel: "ref",
    roles,
    sites: Array.from({ length: count }, (_, index) => [
      files[from].path,
      0,
      index,
      0,
      index + 1,
    ]),
    src: "core:reference-in-body",
  }));
  for (const [name] of Object.entries(manifest.counts))
    manifest.counts[name] = 0;
  manifest.counts.files = files.length;
  manifest.counts.entities = entities.length;
  manifest.counts.relations = relations.length;
  const tables: Record<string, string> = {
    "manifest.json": JSON.stringify(manifest),
    "files.jsonl": files.map((file) => JSON.stringify(file)).join("\n") + "\n",
    "entities.jsonl":
      entities.map((entity) => JSON.stringify(entity)).join("\n") + "\n",
    "relations.jsonl":
      relations.map((relation) => JSON.stringify(relation)).join("\n") + "\n",
  };
  await page.route("**/snap/" + scope + "/*", (route) => {
    const table = new URL(route.request().url()).pathname.split("/").at(-1)!;
    const body = tables[table] ?? "";
    return route.fulfill({ status: 200, body });
  });
}

test("Fit respects height when dependency ranks exceed the workspace", async ({
  page,
}) => {
  await routeScope(
    page,
    "tall-scope",
    Array.from({ length: 14 }, (_, index) => "module_" + index + ".rs"),
    Array.from({ length: 13 }, (_, index) => [index, index + 1]),
  );
  await page.setViewportSize({ width: 1480, height: 340 });
  await openMap(page, "/snap/tall-scope/");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
  await expect(canvas).toHaveAttribute("data-zoom", "0.53");
  await expect(
    page.getByRole("slider", { name: "Scroll map vertically" }),
  ).toHaveValue("0");
});

test("hiding tests clears a vanished boundary edge and keeps its verified source", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const deferred: Array<() => void> = [];
    let released = false;
    Worker.prototype.postMessage = new Proxy(Worker.prototype.postMessage, {
      apply(send, worker, args) {
        const [command] = args;
        if (
          !released &&
          command.kind === "query" &&
          command.query.hide_tests &&
          ["files", "flat-files"].includes(command.query.route.kind)
        ) {
          deferred.push(() => Reflect.apply(send, worker, args));
          return;
        }
        return Reflect.apply(send, worker, args);
      },
    });
    document.addEventListener(
      "release-filter-queries",
      () => {
        released = true;
        for (const send of deferred) send();
        deferred.length = 0;
      },
      { once: true },
    );
  });
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/go-flow/");
  const rootSites = await openEdge(page, "flow_test.go → flow.go 6");
  await expect(rootSites).toContainText("6 shown · 0 hidden");
  await page.reload();
  await expect(rootSites).toContainText("6 shown · 0 hidden");
  await drill(page, "meter");
  await page.getByRole("button", { name: "Outside references" }).click();
  const incoming = page.getByRole("region", { name: "Used from outside" });
  const edge = incoming.getByRole("button", {
    name: "external_test.go → meter.go 3",
  });
  await edge.click();
  const evidence = page.getByRole("region", { name: "Reference sites" });
  await expect(evidence).toContainText("3 shown · 0 hidden");
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toContainText("external_test.go");
  await page
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles(resolve(fixtures, "go-flow/external_test.go"));
  await expect(page.getByText("SHA-256 verified")).toBeVisible();

  await page.getByLabel("Include tests").uncheck();
  await expect(page.getByText("Counting hidden files…")).toBeVisible();
  const tree = page.locator(".file-tree");
  await expect(tree).toHaveAttribute("aria-busy", "true");
  await expect(tree).toContainText("flow.go");
  if (captures)
    await page.screenshot({
      path: resolve(captures, "structure-filter-busy.png"),
    });
  await page.evaluate(() =>
    document.dispatchEvent(new Event("release-filter-queries")),
  );
  await expect(evidence).toHaveCount(0);
  await expect(edge).toHaveCount(0);
  await expect(
    page.getByRole("status").filter({
      hasText: "The current filter removed the selected reference.",
    }),
  ).toBeVisible();
  await expect(
    page.locator(".structure-counts").filter({ hasText: "Used from outside" }),
  ).toContainText("21 shown · 3 hidden");
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await page.goBack();
  await expect(page.getByLabel("Include tests")).toBeChecked();
  await page.getByRole("button", { name: "Outside references" }).click();
  await expect(edge).toHaveAttribute("aria-pressed", "true");
  await page.goForward();
  await expect(page.getByLabel("Include tests")).not.toBeChecked();
  const drawer = page.getByRole("button", { name: "Outside references" });
  if ((await drawer.getAttribute("aria-expanded")) !== "true")
    await drawer.click();
  await expect(edge).toHaveCount(0);
  await page.getByLabel("Include tests").check();
  await expect(edge).toBeVisible();
  await expect(edge).toHaveAttribute("aria-pressed", "false");
  const production = incoming.getByRole("button", {
    name: "flow.go → meter.go 21",
  });
  await production.click();
  const site = evidence.locator('[aria-current="location"]');
  await expect(site).toHaveCount(1);
  await evidence.getByRole("button", { name: "Next reference site" }).click();
  await expect(site).toHaveCount(1);
  const selected = (await site.textContent())?.trim();
  expect(selected).toBeTruthy();
  const sourcePath = page
    .getByRole("region", { name: "Source evidence" })
    .locator(".source-path");
  await expect(sourcePath).toContainText(selected ?? "");
  await page.getByLabel("Include tests").uncheck();
  await expect(
    page.locator("#structure-panel-outside .structure-edge").filter({
      hasText: "flow.go → meter.go",
    }),
  ).toHaveAttribute("aria-pressed", "true");
  await expect(
    page.getByText(
      "The test filter changed. Select a reference site to open it.",
    ),
  ).toBeVisible();
  await expect(evidence.locator(".structure-site-list")).toHaveAttribute(
    "aria-busy",
    "false",
  );
  await expect(site).toHaveCount(0);
  await expect(sourcePath).toContainText(selected ?? "");
});

async function holdStructureReply(
  page: Page,
  mode: "root" | "first-sites" | "second-page",
) {
  await page.addInitScript((wanted) => {
    const descriptor = Object.getOwnPropertyDescriptor(
      Worker.prototype,
      "onmessage",
    );
    if (!descriptor?.set) throw new Error("Expected a Worker message setter");
    const set = descriptor.set;
    Object.defineProperty(Worker.prototype, "onmessage", {
      ...descriptor,
      set(handler: (event: MessageEvent) => void) {
        set.call(this, (event: MessageEvent) => {
          const reply = event.data;
          const result = reply.kind === "structure" ? reply.result : undefined;
          const matches =
            wanted === "root"
              ? result?.kind === "view" && result.view.scope.path === ""
              : result?.kind === "sites" &&
                (wanted === "first-sites" || result.next === 100);
          if (matches && !document.documentElement.dataset.structureDelay) {
            document.documentElement.dataset.structureDelay = "held";
            document.addEventListener(
              "deliver-structure-reply",
              () => {
                handler.call(this, event);
                document.documentElement.dataset.structureDelay = "delivered";
              },
              { once: true },
            );
          } else handler.call(this, event);
        });
      },
    });
  }, mode);
}

async function deliverStructureReply(page: Page) {
  await page.evaluate(async () => {
    document.dispatchEvent(new Event("deliver-structure-reply"));
    await new Promise<void>((done) => {
      requestAnimationFrame(() => requestAnimationFrame(() => done()));
    });
  });
}

test("a role filter ignores a late site reply and restores matching evidence", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await holdStructureReply(page, "first-sites");
  await openMap(page, "/snap/rust-basic/");
  await drill(page, "src");
  await page
    .getByRole("combobox", { name: "Map direction" })
    .selectOption("right");
  const evidence = await openEdge(page, "lib.rs → views.rs 3");
  const filter = page.getByRole("combobox", { name: "Reference role" });
  await expect(filter).toHaveValue("");
  const html = page.locator("html");
  await expect(html).toHaveAttribute("data-structure-delay", "held");
  await filter.selectOption("read");
  await expect(evidence).toContainText("0 sites shown · 3 role mismatches");
  await expect(evidence).toContainText(
    "No sites on this arrow match this role.",
  );
  await deliverStructureReply(page);
  await expect(html).toHaveAttribute("data-structure-delay", "delivered");
  await expect(evidence.locator(".structure-site-list li")).toHaveCount(0);

  await filter.selectOption("roleless");
  await expect(evidence).toContainText("3 sites shown · 0 role mismatches");
  const site = evidence.getByRole("button", { name: "src/lib.rs:3:9" });
  await site.click();
  await page
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles(resolve(fixtures, "rust-basic/src/lib.rs"));
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(site.locator("..")).toContainText("No recorded role");
  await expect(site.locator("..")).toContainText("core:reference-in-body");
  const source = page.getByRole("region", { name: "Source evidence" });
  await filter.selectOption("read");
  await expect(source).toContainText("src/lib.rs:3:9");
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await page.goBack();
  await expect(filter).toHaveValue("roleless");
  await expect(site).toHaveAttribute("aria-current", "location");
  await page.reload();
  await expect(filter).toHaveValue("roleless");
  await expect(html).toHaveAttribute("data-structure-delay", "held");
  await deliverStructureReply(page);
  await expect(site).toHaveAttribute("aria-current", "location");
});

test("the Korean role filter fits and keeps focus at narrow widths", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  await drill(page, "src");
  await page.getByLabel("Language").selectOption("ko");
  const filter = page.getByRole("combobox", { name: "참조 역할" });
  for (const width of [740, 390]) {
    await page.setViewportSize({ width, height: 840 });
    const options = page.getByRole("button", { name: "지도 조작" });
    if ((await options.getAttribute("aria-expanded")) !== "true")
      await options.click();
    await expect(filter).toBeVisible();
    await filter.focus();
    await expect(filter).toBeFocused();
    await filter.selectOption("");
    const canvas = page.locator(".structure-canvas");
    if (width === 390) {
      // The previous viewport can still be marked fitted before the narrow notice renders.
      await expect(
        page.getByText("카드 2개가 화면 밖에 있습니다."),
      ).toBeVisible();
    }
    await expect(canvas).toHaveAttribute("data-initial-fit", "complete");
    const before = await canvas.boundingBox();
    await filter.selectOption("roleless");
    await expect(page.locator(".structure-role-status:visible")).toContainText(
      "참조 위치 3건 표시 · 역할 불일치 0건 · 지도에서 흐린 방향 0개",
    );
    await expect(options).toHaveAttribute("data-role-active", "true");
    await expect.poll(() => canvas.boundingBox()).toEqual(before);
    await filter.scrollIntoViewIfNeeded();
    const bounds = await filter.boundingBox();
    expect(bounds?.x).toBeGreaterThanOrEqual(0);
    expect((bounds?.x ?? width) + (bounds?.width ?? width)).toBeLessThanOrEqual(
      width,
    );
    expect(bounds?.height).toBeGreaterThanOrEqual(36);
    if (captures)
      await page.screenshot({
        path: resolve(captures, "role-filter-ko-" + width + ".png"),
      });
  }
});

test("role counts use the cutoff and keep outside context directions", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await routeScope(
    page,
    "role-cutoff",
    ["src/a.rs", "src/b.rs", "src/c.rs", "outside.rs"],
    [
      [0, 1, 8],
      [2, 1, 2, ["read"]],
      [2, 3, 3],
    ],
  );
  await openMap(page, "/snap/role-cutoff/");
  await drill(page, "src");
  await page
    .getByRole("combobox", { name: "Reference role" })
    .selectOption("read");
  const status = page.locator(".structure-role-map-status");
  await expect(status).toHaveText(
    "2 sites shown · 11 role mismatches · 1 map direction dimmed · 1 outside direction dimmed",
  );
  const outside = page.getByRole("button", { name: "Outside references" });
  await expect(outside.locator("data")).toHaveText("· 1");
  await outside.click();
  const context = page.getByRole("button", {
    name: "c.rs → outside.rs 0",
    exact: true,
  });
  await expect(context).toHaveAttribute("data-role-context", "");
  await context.click();
  await expect(
    page.getByRole("region", { name: "Reference sites" }),
  ).toContainText("0 sites shown · 3 role mismatches");
  const threshold = page.getByRole("slider", { name: "Minimum references" });
  await threshold.press("End");
  await expect(threshold).toHaveAttribute("aria-valuetext", "2");
  await expect(page.locator(".structure-hidden-directions")).toHaveText(
    "2 hidden",
  );
  await expect(status).toHaveText(
    "2 sites shown · 0 role mismatches · 0 map directions dimmed",
  );
});

test("a late root view cannot replace a directory opened from the tree", async ({
  page,
}) => {
  await holdStructureReply(page, "root");
  await page.goto("/viewer/?lang=en");
  await page.getByLabel("Snapshot base URL").fill("/snap/rust-basic/");
  await page.getByRole("button", { name: "Open URL" }).click();
  await page.getByRole("button", { name: "Structure", exact: true }).click();
  const root = page.locator("html");
  await expect(root).toHaveAttribute("data-structure-delay", "held");
  await page.getByRole("button", { name: "File tree", exact: true }).click();
  await page
    .getByRole("list", { name: "Directory children" })
    .getByRole("button", { name: "src", exact: true })
    .click();
  const scope = page.getByRole("navigation", { name: "Map scope" });
  await expect(scope.getByText("src", { exact: true })).toHaveAttribute(
    "aria-current",
    "location",
  );
  await deliverStructureReply(page);
  await expect(root).toHaveAttribute("data-structure-delay", "delivered");
  await expect(scope.getByText("src", { exact: true })).toHaveAttribute(
    "aria-current",
    "location",
  );
  await expect(page.locator(".structure-data")).toHaveAttribute(
    "aria-busy",
    "false",
  );
});

test("recorded grouping works with the checked-in Rust targets snapshot", async ({
  page,
}) => {
  await openMap(page, "/snap/rust-targets/");
  await drill(page, "src");
  await page.getByRole("button", { name: "Map properties" }).click();
  const panel = page.getByRole("region", { name: "Grouping suggestions" });
  await page.getByRole("button", { name: "Grouping suggestions" }).click();
  await expect(panel).toContainText("src/a/child.rs");
  await panel.getByRole("button", { name: "Apply group" }).click();
  await drill(page, "a");
  await page.getByRole("button", { name: "Map properties" }).click();
  await expect(
    page.getByRole("list", { name: "Directory summary" }),
  ).toContainText("src/a/child.rs");
  await expect(
    panel.getByRole("button", { name: "Remove group" }),
  ).toBeVisible();
  await panel.getByRole("button", { name: "Remove group" }).click();
  await expect(
    page
      .getByRole("navigation", { name: "Map scope" })
      .getByText("src", { exact: true }),
  ).toHaveAttribute("aria-current", "location");
});

test("paging and filtering an edge keeps the selected source until a new site is picked", async ({
  page,
}) => {
  test.skip(
    !corpus,
    "Set GOSANJA_STRUCTURE_CORPUS to the paired snapshots and source roots.",
  );
  await holdStructureReply(page, "second-page");
  await openMap(page, "/snap/structure-typescript/");
  await drill(page, "packages");
  const sites = await openEdge(page, "eslint-plugin → utils");
  await expect(sites.getByText("Page 1 of 214")).toBeVisible();
  await sites.getByRole("button", { name: "Next page", exact: true }).click();
  await expect(page.locator("html")).toHaveAttribute(
    "data-structure-delay",
    "held",
  );
  await expect(sites.locator('ol[start="1"]')).toHaveAttribute(
    "aria-busy",
    "true",
  );
  await expect(sites.locator('ol[start="1"] > li').first()).toBeVisible();
  await deliverStructureReply(page);
  await expect(sites.getByText("Page 2 of 214")).toBeVisible();
  await expect(
    sites.locator('ol[start="51"] [aria-current="location"]'),
  ).toHaveCount(1);
  const source = page.getByRole("region", { name: "Source evidence" });
  const before = await source.locator(".source-path").textContent();
  await page.getByLabel("Include tests").uncheck();
  await expect(
    page.getByText(
      "The test filter changed. Select a reference site to open it.",
    ),
  ).toBeVisible();
  await expect(sites.locator('ol[start="1"]')).toBeVisible();
  await expect(sites.locator('[aria-current="location"]')).toHaveCount(0);
  await expect(source.locator(".source-path")).toHaveText(before ?? "");
});

test("Structure distinguishes recorded relationship kinds from references", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const prototype = CanvasRenderingContext2D.prototype;
    const { beginPath, fillRect, moveTo, lineTo, stroke } = prototype;
    const begin = new WeakMap<CanvasRenderingContext2D, [number, number]>();
    const end = new WeakMap<CanvasRenderingContext2D, [number, number]>();
    const segments = new WeakMap<CanvasRenderingContext2D, number>();
    prototype.beginPath = function () {
      segments.set(this, 0);
      return beginPath.call(this);
    };
    prototype.moveTo = function (x, y) {
      begin.set(this, [x, y]);
      return moveTo.call(this, x, y);
    };
    prototype.lineTo = function (x, y) {
      end.set(this, [x, y]);
      segments.set(this, (segments.get(this) ?? 0) + 1);
      return lineTo.call(this, x, y);
    };
    prototype.fillRect = function (x, y, width, height) {
      const canvas = this.canvas;
      if (
        canvas.matches(".structure-canvas") &&
        width === canvas.width &&
        height === canvas.height
      ) {
        delete canvas.dataset.testSharedOpacity;
        delete canvas.dataset.testSharedPoint;
      }
      return fillRect.call(this, x, y, width, height);
    };
    prototype.stroke = function (path?: Path2D) {
      const canvas = this.canvas;
      const width = this.lineWidth * Number(canvas.dataset.zoom);
      if (
        canvas.matches(".structure-canvas") &&
        segments.get(this) === 1 &&
        (Math.abs(width - 1.25) < 0.01 || Math.abs(width - 2.4) < 0.01) &&
        this.strokeStyle ===
          getComputedStyle(canvas).getPropertyValue("--map-kind-mixed").trim()
      ) {
        if (width < 2) canvas.dataset.testMixedDirection = "true";
        else {
          canvas.dataset.testSharedOpacity = String(this.globalAlpha);
          const a = begin.get(this)!;
          const b = end.get(this)!;
          const point = this.getTransform().transformPoint({
            x: (a[0] + b[0]) / 2,
            y: (a[1] + b[1]) / 2,
          });
          const rect = canvas.getBoundingClientRect();
          canvas.dataset.testSharedPoint = JSON.stringify({
            x: (point.x * rect.width) / canvas.width,
            y: (point.y * rect.height) / canvas.height,
          });
        }
      }
      if (path) return stroke.call(this, path);
      return Reflect.apply(stroke, this, []);
    };
  });
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  await drill(page, "src");
  const localeLegend = page.getByRole("region", { name: "Legend" });
  await expect(localeLegend.getByText("No call facts recorded")).toBeVisible();
  let sites = await openEdge(page, "lib.rs → views.rs");
  await sites.getByText("Recorded relationship kinds", { exact: true }).click();
  await expect(sites.getByText("Other", { exact: true })).toBeVisible();
  const reference = sites.getByRole("button", { name: "src/lib.rs:3:9" });
  await expect(reference).toHaveAttribute("aria-current", "location");

  await openMap(page, "/snap/ts-flow/");
  await expect(localeLegend.getByText("Partial call facts")).toBeVisible();
  await expect(page.locator(".structure-canvas")).toHaveAttribute(
    "data-test-mixed-direction",
    "true",
  );
  sites = await openEdge(page, "src → packages");
  const kinds = sites.locator(".structure-index");
  await kinds.getByText("Recorded relationship kinds", { exact: true }).click();
  await expect(kinds.getByText("11 references", { exact: true })).toBeVisible();
  await expect(
    kinds.getByText("typescript:class", { exact: true }),
  ).toBeVisible();
  for (const [kind, count] of [
    ["Type", 1],
    ["Other", 10],
    ["Call", 2],
  ] as const) {
    const row = kinds.locator("dl > div").filter({
      has: page.getByText(kind, { exact: true }),
    });
    await expect(row.locator("dd")).toContainText(count + " shown");
  }
  await expect(
    kinds.getByText(/can describe the same relationship/),
  ).toBeVisible();

  await routeScope(
    page,
    "shared-scope",
    ["a/entry.rs", "b/entry.rs", "c/entry.rs", "d/entry.rs"],
    [
      [0, 1],
      [0, 2, 2],
      [3, 2],
    ],
    ["rust:function", "rust:struct", "rust:constant", "rust:function"],
  );
  await openMap(page, "/snap/shared-scope/");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-test-shared-opacity", "1");
  const sharedPoint = JSON.parse(
    (await canvas.getAttribute("data-test-shared-point"))!,
  );
  await canvas.hover({ position: sharedPoint });
  await expect(page.getByRole("tooltip").getByRole("listitem")).toHaveText([
    "a → b · 1 reference",
    "a → c · 2 references",
  ]);
  await page.mouse.move(0, 0);
  const select = page.getByRole("combobox", { name: "Select card" });
  await select.press("End");
  await expect(select.locator("option:checked")).toHaveText("d");
  await expect(canvas).toHaveAttribute("data-test-shared-opacity", "0.24");
});

test("the reference cutoff removes hidden directions from edge and card emphasis", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const prototype = CanvasRenderingContext2D.prototype;
    const { beginPath, fillRect, roundRect, stroke } = prototype;
    const rectangle = new WeakMap<CanvasRenderingContext2D, boolean>();
    prototype.beginPath = function () {
      rectangle.set(this, false);
      return beginPath.call(this);
    };
    prototype.roundRect = function (x, y, w, h, radii) {
      rectangle.set(this, true);
      return roundRect.call(this, x, y, w, h, radii);
    };
    prototype.fillRect = function (x, y, w, h) {
      const canvas = this.canvas;
      if (
        canvas.matches(".structure-canvas") &&
        w === canvas.width &&
        h === canvas.height
      ) {
        canvas.dataset.activeCards = "0";
        canvas.dataset.dimCards = "0";
      }
      return fillRect.call(this, x, y, w, h);
    };
    prototype.stroke = function (path?: Path2D) {
      const canvas = this.canvas;
      if (canvas.matches(".structure-canvas") && rectangle.get(this)) {
        if (this.globalAlpha < 1)
          canvas.dataset.dimCards = String(Number(canvas.dataset.dimCards) + 1);
        else if (this.lineWidth * Number(canvas.dataset.zoom) > 2)
          canvas.dataset.activeCards = String(
            Number(canvas.dataset.activeCards) + 1,
          );
      }
      if (path) return stroke.call(this, path);
      return Reflect.apply(stroke, this, []);
    };
  });
  await page.setViewportSize({ width: 1480, height: 960 });
  await routeScope(
    page,
    "filtered-focus",
    ["a/entry.rs", "b/entry.rs", "c/entry.rs"],
    [
      [0, 1],
      [0, 2, 2],
    ],
  );
  await openMap(page, "/snap/filtered-focus/");
  await openEdge(page, "a → b");
  await page.getByRole("button", { name: "Fit map" }).click();
  const canvas = page.locator(".structure-canvas");
  const cutoff = page.getByRole("slider", { name: "Minimum references" });
  await expect(canvas).toHaveAttribute("data-active-cards", "2");
  await expect(canvas).toHaveAttribute("data-dim-cards", "1");
  await cutoff.press("End");
  await expect(page.locator(".structure-hidden-directions")).toHaveText(
    "1 hidden",
  );
  await expect(canvas).toHaveAttribute("data-active-cards", "0");
  await expect(canvas).toHaveAttribute("data-dim-cards", "0");

  await page.getByRole("combobox", { name: "Select card" }).press("Home");
  await expect(canvas).toHaveAttribute("data-active-cards", "2");
  await expect(canvas).toHaveAttribute("data-dim-cards", "1");
  await cutoff.press("Home");
  await expect(canvas).toHaveAttribute("data-active-cards", "3");
  await expect(canvas).toHaveAttribute("data-dim-cards", "0");
});

test("route kinds and selection retain distinct inks in every theme", async ({
  page,
}) => {
  await openMap(page, "/snap/go-flow/");
  const legend = page.getByRole("region", { name: "Legend" });
  const names = [
    "background",
    "type",
    "constant",
    "other",
    "mixed",
    "selection",
  ];
  const session = await page.context().newCDPSession(page);
  const linear = (value: number) => {
    const channel = value / 255;
    return channel <= 0.04045
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  };
  const oklab = (pixel: number[]) => {
    const [r, g, b] = pixel.map(linear);
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    return [
      0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
      1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
      0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ];
  };
  const distance = (a: number[], b: number[]) =>
    100 * Math.hypot(...a.map((value, index) => value - b[index]));
  const luminance = (pixel: number[]) => {
    const [r, g, b] = pixel.map(linear);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  await legend.evaluate((element) => {
    const swatches = document.createElement("canvas");
    swatches.id = "route-swatches";
    swatches.width = 70;
    swatches.height = 30;
    swatches.style.position = "fixed";
    swatches.style.inset = "0 auto auto 0";
    swatches.style.zIndex = "100";
    element.append(swatches);
  });
  const swatches = page.locator("#route-swatches");
  for (const theme of ["Tokyo Night", "Catppuccin", "Dracula"]) {
    await page.getByRole("combobox", { name: "Theme" }).selectOption(theme);
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    await swatches.evaluate((canvas: HTMLCanvasElement) => {
      const context = canvas.getContext("2d")!;
      const theme = getComputedStyle(canvas);
      const roleOpacity = Number(
        theme.getPropertyValue("--map-role-context-opacity"),
      );
      const colors = [
        theme.getPropertyValue("--canvas"),
        ...["type", "constant", "other", "mixed"].map(
          (kind) =>
            getComputedStyle(
              canvas.parentElement!.querySelector(`[data-kind="${kind}"]`)!,
              "::before",
            ).borderTopColor,
        ),
        theme.getPropertyValue("--amber"),
        theme.getPropertyValue("--text"),
      ];
      context.fillStyle = colors[0].trim();
      context.fillRect(0, 0, canvas.width, canvas.height);
      colors.forEach((color, column) => {
        context.fillStyle = color.trim();
        context.globalAlpha = 1;
        context.fillRect(column * 10, 0, 10, 10);
        // Keep the fixed faded sample for the route palette checks.
        context.globalAlpha = 0.72;
        context.fillRect(column * 10, 10, 10, 10);
        context.globalAlpha = roleOpacity;
        context.fillRect(column * 10, 20, 10, 10);
      });
      context.globalAlpha = 1;
    });
    for (const mode of ["none", "protanopia", "deuteranopia", "tritanopia"]) {
      await session.send("Emulation.setEmulatedVisionDeficiency", {
        type: mode,
      });
      const png = (await swatches.screenshot({ scale: "css" })).toString(
        "base64",
      );
      const rows = await page.evaluate(async (encoded) => {
        const bytes = Uint8Array.from(atob(encoded), (byte) =>
          byte.charCodeAt(0),
        );
        const bitmap = await createImageBitmap(
          new Blob([bytes], { type: "image/png" }),
        );
        const context = new OffscreenCanvas(
          bitmap.width,
          bitmap.height,
        ).getContext("2d")!;
        context.drawImage(bitmap, 0, 0);
        return [5, 15, 25].map((y) =>
          Array.from({ length: 7 }, (_, index) =>
            Array.from(
              context.getImageData(index * 10 + 5, y, 1, 1).data,
            ).slice(0, 3),
          ),
        );
      }, png);
      const [normal, faded] = rows.map((row) => row.map(oklab));
      const contrastBase = luminance(rows[0][0]) + 0.05;
      expect(
        (luminance(rows[2][6]) + 0.05) / contrastBase,
        theme + " / " + mode + " / role count",
      ).toBeGreaterThanOrEqual(3);
      for (let ink = 1; ink < names.length - 1; ink++) {
        const name = [theme, mode, names[ink]].join(" / ");
        expect(
          (luminance(rows[1][ink]) + 0.05) / contrastBase,
          name,
        ).toBeGreaterThanOrEqual(4);
        expect(
          (luminance(rows[2][ink]) + 0.05) / contrastBase,
          name + " / role context",
        ).toBeGreaterThanOrEqual(3);
        expect(
          distance(faded[ink], normal[5]),
          name + " / selection",
        ).toBeGreaterThanOrEqual(8);
        for (let other = ink + 1; other < names.length; other++) {
          const pair = name + " / " + names[other];
          expect(
            distance(normal[ink], normal[other]),
            pair,
          ).toBeGreaterThanOrEqual(8);
          if (other < names.length - 1)
            expect(
              distance(faded[ink], faded[other]),
              pair + " faded",
            ).toBeGreaterThanOrEqual(7);
        }
      }
    }
    await session.send("Emulation.setEmulatedVisionDeficiency", {
      type: "none",
    });
  }
  await session.detach();
});

test("a definition keeps its neighbor provenance while opening the recorded site", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  await page.getByRole("button", { name: "File tree", exact: true }).click();
  const search = page.getByRole("searchbox", { name: "Search definitions" });
  await search.fill("render");
  await search.press("Enter");
  await page
    .getByRole("list", { name: "Recorded results" })
    .getByRole("button", { name: "render", exact: true })
    .click();
  await page.getByRole("button", { name: "Map properties" }).click();
  await page.getByRole("button", { name: "Definition neighbors" }).click();
  await page
    .getByRole("button", { name: "Used from outside", exact: true })
    .click();
  const neighbors = page.getByRole("region", { name: "Definition neighbors" });
  await expect(neighbors.getByRole("button", { name: "crate" })).toBeVisible();
  await neighbors.getByRole("button", { name: "Reference sites" }).click();
  const provenance = page.getByText("core:reference-in-body", { exact: true });
  await expect(provenance).toBeVisible();
  await page.getByRole("button", { name: "src/lib.rs:5", exact: true }).click();
  await page
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles(resolve(fixtures, "rust-basic/src/lib.rs"));
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark.reference")).toHaveText(
    "render",
  );
  await expect(provenance).toBeVisible();
});

const projects = [
  {
    name: "rust",
    drill: ["crates", "crates/core", "crates/core/src"],
    edge: "validate.rs → validate",
    file: "crates/core/src/validate.rs",
    target: "crates/core/src/validate/token_sites.rs",
    position: "23:5",
    token: "token_sites",
    role: "roleless",
    roleLabel: "No recorded role",
  },
  {
    name: "typescript",
    drill: ["packages"],
    edge: "eslint-plugin → utils",
    file: "packages/eslint-plugin/index.d.ts",
    target: "packages/utils/src/ts-eslint/Config.ts",
    position: "2:3",
    token: "ClassicConfig",
    role: "import",
    roleLabel: "Import",
  },
];

for (const project of projects) {
  test(
    "live structure journey reaches verified " + project.name + " source",
    async ({ page, browser }) => {
      test.skip(
        !corpus,
        "Set GOSANJA_STRUCTURE_CORPUS to the paired snapshots and source roots.",
      );
      test.setTimeout(80_000);
      await page.addInitScript(() => {
        const prototype = CanvasRenderingContext2D.prototype;
        const { beginPath, fillRect, moveTo, lineTo, stroke, fillText } =
          prototype;
        type Point = [number, number];
        const paths = new WeakMap<CanvasRenderingContext2D, Point[]>();
        const routes: [Point, Point][] = [];
        prototype.beginPath = function () {
          paths.set(this, []);
          return beginPath.call(this);
        };
        prototype.moveTo = function (x, y) {
          paths.get(this)?.push([x, y]);
          return moveTo.call(this, x, y);
        };
        prototype.lineTo = function (x, y) {
          paths.get(this)?.push([x, y]);
          return lineTo.call(this, x, y);
        };
        prototype.fillRect = function (x, y, width, height) {
          const canvas = this.canvas;
          if (
            canvas.matches(".structure-canvas") &&
            width === canvas.width &&
            height === canvas.height
          ) {
            routes.length = 0;
            canvas.dataset.testLabelCount = "0";
            canvas.dataset.testAmbiguousLabels = "0";
          }
          return fillRect.call(this, x, y, width, height);
        };
        prototype.stroke = function (path?: Path2D) {
          const line = paths.get(this);
          if (this.canvas.matches(".structure-canvas") && line?.length === 2)
            routes.push([line[0], line[1]]);
          if (path) return stroke.call(this, path);
          return Reflect.apply(stroke, this, []);
        };
        prototype.fillText = function (text, x, y, maxWidth) {
          const canvas = this.canvas;
          if (
            canvas.matches(".structure-canvas") &&
            this.textAlign === "center"
          ) {
            const metrics = this.measureText(text);
            const midY =
              y +
              (metrics.actualBoundingBoxDescent -
                metrics.actualBoundingBoxAscent) /
                2;
            const distances = routes
              .map(([[ax, ay], [bx, by]]) =>
                Math.hypot(
                  Math.max(Math.min(ax, bx) - x, 0, x - Math.max(ax, bx)),
                  Math.max(Math.min(ay, by) - midY, 0, midY - Math.max(ay, by)),
                ),
              )
              .sort((a, b) => a - b);
            const zoom =
              (this.getTransform().a * canvas.getBoundingClientRect().width) /
              canvas.width;
            canvas.dataset.testLabelCount = String(
              Number(canvas.dataset.testLabelCount) + 1,
            );
            if (
              distances.length > 1 &&
              (distances[1] - distances[0]) * zoom < 3.999
            )
              canvas.dataset.testAmbiguousLabels = String(
                Number(canvas.dataset.testAmbiguousLabels) + 1,
              );
          }
          if (maxWidth === undefined) return fillText.call(this, text, x, y);
          return fillText.call(this, text, x, y, maxWidth);
        };
      });
      if (project.name === "typescript") {
        await page.addInitScript(() => {
          const prototype = CanvasRenderingContext2D.prototype;
          const { beginPath, fillRect, roundRect, stroke } = prototype;
          const cards = new WeakMap<CanvasRenderingContext2D, number[]>();
          prototype.beginPath = function () {
            cards.delete(this);
            return beginPath.call(this);
          };
          prototype.fillRect = function (x, y, width, height) {
            if (
              this.canvas.matches(".structure-canvas") &&
              width === this.canvas.width &&
              height === this.canvas.height
            )
              this.canvas.dataset.visibleEndpoints = "0";
            return fillRect.call(this, x, y, width, height);
          };
          prototype.roundRect = function (x, y, width, height, radii) {
            cards.set(this, [x, y, width, height]);
            return roundRect.call(this, x, y, width, height, radii);
          };
          prototype.stroke = function (path?: Path2D) {
            const card = cards.get(this);
            if (card && this.canvas.matches(".structure-canvas")) {
              if (this.lineWidth * Number(this.canvas.dataset.zoom) >= 2) {
                const [x, y, width, height] = card;
                const transform = this.getTransform();
                const start = transform.transformPoint({ x, y });
                const end = transform.transformPoint({
                  x: x + width,
                  y: y + height,
                });
                if (
                  start.x >= 0 &&
                  start.y >= 0 &&
                  end.x <= this.canvas.width &&
                  end.y <= this.canvas.height
                )
                  this.canvas.dataset.visibleEndpoints = String(
                    Number(this.canvas.dataset.visibleEndpoints) + 1,
                  );
              }
            }
            if (path) return stroke.call(this, path);
            return Reflect.apply(stroke, this, []);
          };
        });
      }
      await page.setViewportSize({ width: 1480, height: 960 });
      await openMap(page, "/snap/structure-" + project.name + "/");
      for (const path of project.drill) await drill(page, path);
      const surface = page.locator(".structure-canvas");
      await expect(surface).toHaveAttribute("data-initial-fit", "complete");
      await expect(surface).toHaveAttribute(
        "data-test-label-count",
        /^[1-9]\d*$/,
      );
      await expect(surface).toHaveAttribute("data-test-ambiguous-labels", "0");
      const legend = page.getByRole("region", { name: /Legend|범례/ });
      const language = page.getByRole("combobox", { name: /Language|언어/ });
      for (const locale of ["ko", "en"]) {
        await language.selectOption(locale);
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
        for (const [width, height] of [
          [740, 480],
          [390, 844],
        ]) {
          await page.setViewportSize({ width, height });
          await expect(legend).toBeVisible();
          await expect.poll(() => textFits(legend)).toEqual([true]);
          const controls = page.locator(
            ".map-workspace-actions button, .structure-map-tools > button",
          );
          for (const button of await controls.all())
            await expect(button).toBeInViewport({ ratio: 1 });
          if (width === 740) {
            await expect
              .poll(() =>
                page.locator(".structure-canvas").evaluate((canvas) => {
                  const { width, height } = canvas.getBoundingClientRect();
                  return (width * height) / (innerWidth * innerHeight);
                }),
              )
              .toBeGreaterThanOrEqual(0.6);
          }
        }
      }
      await page.setViewportSize({ width: 1480, height: 960 });
      if (project.name === "typescript") {
        const longPaths = await openEdge(
          page,
          /^eslint-plugin → types [\d,]+$/,
        );
        await longPaths.getByRole("button", { name: "Next page" }).click();
        const path = longPaths
          .getByRole("button", {
            name: /adjacent-overload-signatures\.ts:71:22/,
          })
          .first();
        for (const [width, height] of [
          [1480, 960],
          [1001, 480],
        ]) {
          await page.setViewportSize({ width, height });
          await expect(path).toBeVisible();
          await expect.poll(() => textFits(path)).toEqual([true]);
        }
        await page.setViewportSize({ width: 1480, height: 960 });
      }
      const sites = await openEdge(page, project.edge);
      const expectedSite = sites.getByRole("button", {
        name: project.file + ":" + project.position,
        exact: true,
      });
      await expectedSite.click();
      await page
        .getByLabel("Attach source file", { exact: true })
        .setInputFiles(resolve(corpus!, project.name, "source", project.file));
      await expect(page.getByText("SHA-256 verified")).toBeVisible();
      await expect(page.locator(".source-code mark.reference")).toHaveText(
        project.token,
      );
      await expect(expectedSite).toHaveAttribute("aria-current", "location");
      await expect(expectedSite.locator("..")).toContainText(project.roleLabel);
      await expect(expectedSite.locator("..")).toContainText(
        "core:reference-in-body",
      );
      const properties = sites.locator(".structure-role-evidence");
      await properties.locator("summary").click();
      const roleCount = properties
        .getByText(project.roleLabel, { exact: true })
        .locator("..")
        .locator("dd");
      const countAt = (value: string | null) =>
        Number(value?.match(/^[\d,]+/)?.[0].replaceAll(",", ""));
      const shown = countAt(await roleCount.textContent());
      const all = countAt(
        await sites.locator(":scope > p").first().textContent(),
      );
      expect(shown).toBeGreaterThan(0);
      expect(all).toBeGreaterThanOrEqual(shown);
      const filter = page.getByRole("combobox", { name: "Reference role" });
      await filter.selectOption(project.role);
      await expect(sites).toContainText(
        shown.toLocaleString("en-US") +
          " sites shown · " +
          (all - shown).toLocaleString("en-US") +
          " role mismatches",
      );
      await expect(page.locator(".source-code mark.reference")).toHaveText(
        project.token,
      );
      await expect(expectedSite).not.toHaveAttribute(
        "aria-current",
        "location",
      );
      await expectedSite.click();
      await expect(expectedSite).toHaveAttribute("aria-current", "location");
      if (captures) {
        await page.screenshot({
          path: resolve(captures, "role-filter-" + project.name + ".png"),
        });
      }
      await filter.selectOption("");
      await expectedSite.click();
      await expect(expectedSite).toHaveAttribute("aria-current", "location");
      await properties.locator("summary").click();
      for (const [width, height] of [
        [1480, 960],
        [1366, 768],
        [1280, 720],
        [1100, 650],
        [1001, 480],
      ]) {
        await page.setViewportSize({ width, height });
        await expect
          .poll(
            () =>
              page.locator(".structure-map-first").evaluate((layout) => {
                const bounds = layout.getBoundingClientRect();
                const map = layout.querySelector(".structure-canvas")!;
                const source = layout.querySelector(".source-panel")!;
                const reader = source.getBoundingClientRect();
                const padding = getComputedStyle(source);
                return {
                  mapTakesHalf:
                    map.getBoundingClientRect().height >= bounds.height / 2,
                  readerFits:
                    source.clientHeight -
                      Number.parseFloat(padding.paddingTop) -
                      Number.parseFloat(padding.paddingBottom) >=
                      48 &&
                    reader.top >= bounds.top &&
                    reader.bottom <= bounds.bottom + 0.5,
                };
              }),
            { message: `${project.name} reader at ${width}×${height}` },
          )
          .toEqual({ mapTakesHalf: true, readerFits: true });
        if (width === 1001) {
          await expect(
            page.locator(".structure-map-notices [data-omitted]"),
          ).toBeVisible();
          await expect
            .poll(() =>
              textFits(
                page.locator(".structure-legend, .structure-notice-copy"),
              ),
            )
            .toEqual([true, true]);
        }
      }
      await page.setViewportSize({ width: 1480, height: 960 });
      const focus = sites.getByRole("button", { name: "Next reference site" });
      await focus.click();
      await expect(expectedSite).not.toHaveAttribute(
        "aria-current",
        "location",
      );
      await sites
        .getByRole("button", { name: "Previous reference site" })
        .click();
      const row = expectedSite.locator("..");
      await row.getByRole("button", { name: "Open target" }).click();
      await expect(
        page.getByRole("region", { name: "Source evidence" }),
      ).toContainText(project.target);
      if (project.name === "rust") {
        const saved = await browser.newPage();
        try {
          await saved.goto(page.url());
          await expect(
            saved
              .getByRole("region", { name: "Reference sites" })
              .getByRole("button", {
                name: project.file + ":" + project.position,
                exact: true,
              }),
          ).toHaveAttribute("aria-current", "location");
          await expect(
            saved.getByRole("region", { name: "Source evidence" }),
          ).toContainText(project.target);
        } finally {
          await saved.close();
        }
      }
      await page.goBack();
      await expect(expectedSite).toHaveAttribute("aria-current", "location");
      await expect(
        page.getByRole("region", { name: "Source evidence" }),
      ).toContainText(project.file);
      await expect(page.locator(".structure-canvas")).toBeInViewport({
        ratio: 0.9,
      });
      const reveal = page.getByRole("button", { name: "Reveal selection" });
      if (project.name === "typescript")
        await page.setViewportSize({ width: 1480, height: 340 });
      await reveal.click();
      if (project.name === "typescript") {
        const canvas = page.locator(".structure-canvas");
        await expect(
          page.getByText("Both endpoints cannot fit", { exact: false }),
        ).toBeVisible();
        await expect(canvas).toHaveAttribute("data-visible-endpoints", "1");
        await page.getByRole("button", { name: "Dismiss map notices" }).click();
        await expect(
          page.getByText("Both endpoints cannot fit", { exact: false }),
        ).toBeHidden();
        await expect(page.locator(".structure-hidden-directions")).toHaveText(
          "0 hidden",
        );
        const source = page
          .getByRole("navigation", { name: "Structure panes" })
          .getByRole("button", { name: "Source", exact: true });
        await source.click();
        await page.setViewportSize({ width: 1480, height: 960 });
        await reveal.click();
        await expect(canvas).toHaveAttribute("data-visible-endpoints", "2");
        await source.click();
        await expect(
          page.getByRole("region", { name: "Source evidence" }),
        ).toContainText(project.file);
      }
      if (captures)
        await page.screenshot({
          path: resolve(captures, "structure-live-" + project.name + ".png"),
        });
    },
  );
}

test("a fresh session restores an applied group and its scope from the address", async ({
  page,
  browser,
}) => {
  test.skip(
    !corpus,
    "Set GOSANJA_STRUCTURE_CORPUS to the paired snapshots and source roots.",
  );
  await openMap(page, "/snap/structure-rust/");
  for (const path of ["crates", "crates/core", "crates/core/src"])
    await drill(page, path);
  await page.getByRole("button", { name: "Map properties" }).click();
  await page.getByRole("button", { name: "Grouping suggestions" }).click();
  const suggestion = page
    .getByRole("region", { name: "Grouping suggestions" })
    .getByTitle("crates/core/src/validate.rs", { exact: true })
    .locator("..");
  await suggestion.getByRole("button", { name: "Apply group" }).click();
  await drill(page, "validate");
  const fresh = await browser.newContext();
  try {
    const bookmarked = await fresh.newPage();
    await bookmarked.goto(page.url());
    await expect(
      bookmarked
        .getByRole("navigation", { name: "Map scope" })
        .getByText("validate", { exact: true }),
    ).toHaveAttribute("aria-current", "location");
    await bookmarked.getByRole("button", { name: "Map properties" }).click();
    await expect(
      bookmarked.getByRole("list", { name: "Directory summary" }),
    ).toContainText("crates/core/src/validate/token_sites.rs");
    await bookmarked
      .getByRole("button", { name: "Grouping suggestions" })
      .click();
    await bookmarked
      .getByRole("region", { name: "Grouping suggestions" })
      .getByTitle("crates/core/src/validate.rs", { exact: true })
      .locator("..")
      .getByRole("button", { name: "Remove group" })
      .click();
    await expect(
      bookmarked
        .getByRole("navigation", { name: "Map scope" })
        .getByText("src", { exact: true }),
    ).toHaveAttribute("aria-current", "location");
  } finally {
    await fresh.close();
  }
});
