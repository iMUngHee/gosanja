import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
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
  const list = page.getByRole("list", { name: "Directory summary" });
  await list.getByTitle(path, { exact: true }).click();
  await expect(
    page
      .getByRole("navigation", { name: "Map scope" })
      .getByTitle(path, { exact: true }),
  ).toHaveAttribute("aria-current", "location");
}

async function openEdge(page: Page, name: string) {
  await page.getByText("Map edges", { exact: true }).click();
  await page
    .getByRole("region", { name: "Map edges" })
    .getByRole("button", { name })
    .press("Enter");
  return page.getByRole("region", { name: "Reference sites" });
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
      await expect(canvas).toHaveAttribute("data-zoom", /.+/);
      const point = await canvas.evaluate((element: HTMLCanvasElement) => {
        const rect = element.getBoundingClientRect();
        const value = getComputedStyle(element)
          .getPropertyValue("--surface")
          .trim();
        const color = value
          .slice(1)
          .match(/../g)!
          .map((hex) => Number.parseInt(hex, 16));
        const data = element
          .getContext("2d")!
          .getImageData(0, 0, element.width, element.height).data;
        let x = 0;
        let y = 0;
        let count = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (!color.every((channel, index) => channel === data[i + index]))
            continue;
          x += (i / 4) % element.width;
          y += Math.floor(i / 4 / element.width);
          count++;
        }
        return {
          x: ((x / count) * rect.width) / element.width,
          y: ((y / count) * rect.height) / element.height,
        };
      });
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
            return [
              element.width - Math.round(rect.width * devicePixelRatio),
              element.height - Math.round(rect.height * devicePixelRatio),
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
  await openMap(page, "/snap/rust-basic/");
  await drill(page, "src");
  const canvas = page.locator(".structure-canvas");
  await expect(canvas).toHaveAttribute("data-zoom", /.+/);
  await canvas.click();
  const sites = page.getByRole("region", { name: "Reference sites" });
  await expect(
    sites.getByRole("button", { name: "src/lib.rs:3:9" }),
  ).toHaveAttribute("aria-current", "location");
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
  await panes.getByRole("button", { name: "Structure map" }).click();
  await sites.getByRole("button", { name: "Next reference site" }).click();
  await expect(
    sites.getByRole("button", { name: "src/lib.rs:5:9" }),
  ).toHaveAttribute("aria-current", "location");
  await panes.getByRole("button", { name: "Source", exact: true }).click();
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await expect(page.locator(".source-code mark.reference")).toHaveText("views");
  if (captures)
    await page.screenshot({
      path: resolve(captures, "structure-reference-narrow.png"),
    });
});

test("hiding tests clears a vanished boundary edge and keeps its verified source", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/go-flow/");
  const rootSites = await openEdge(page, "flow_test.go → flow.go 6");
  await expect(rootSites).toContainText("6 shown · 0 hidden");
  await page.reload();
  await expect(rootSites).toContainText("6 shown · 0 hidden");
  await drill(page, "meter");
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
  await expect(evidence).toHaveCount(0);
  await expect(edge).toHaveCount(0);
  await expect(
    page.getByRole("status").filter({
      hasText: "The current filter removed the selected reference.",
    }),
  ).toBeVisible();
  await expect(page.locator(".structure-counts")).toContainText(
    "21 shown · 3 hidden",
  );
  await expect(page.getByText("SHA-256 verified")).toBeVisible();
  await page.getByLabel("Include tests").check();
  await expect(edge).toBeVisible();
  await expect(edge).toHaveAttribute("aria-pressed", "false");
});

test("a definition keeps its neighbor provenance while opening the recorded site", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await openMap(page, "/snap/rust-basic/");
  const search = page.getByRole("searchbox", { name: "Search definitions" });
  await search.fill("render");
  await search.press("Enter");
  await page
    .getByRole("list", { name: "Recorded results" })
    .getByRole("button", { name: "render", exact: true })
    .click();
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
  },
  {
    name: "typescript",
    drill: ["packages"],
    edge: "eslint-plugin → utils",
    file: "packages/eslint-plugin/index.d.ts",
    target: "packages/utils/src/ts-eslint/Config.ts",
    position: "2:3",
    token: "ClassicConfig",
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
      await page.setViewportSize({ width: 1480, height: 960 });
      await openMap(page, "/snap/structure-" + project.name + "/");
      for (const path of project.drill) await drill(page, path);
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
