import { createHash } from "node:crypto";
import { expect, test, type Page } from "@playwright/test";

const surface = (page: Page) =>
  page.locator(".compound-map-surface canvas[data-ready=true]");
const cards = (page: Page) => page.locator(".map-accessible-items");
const panel = (page: Page) => page.locator(".map-selection");

function navigation(page: Page) {
  return JSON.parse(new URL(page.url()).searchParams.get("view") ?? "{}");
}

async function openDirectory(page: Page) {
  const query = new URLSearchParams({
    lang: "en",
    snapshot: "/bundle/example.gj",
    view: JSON.stringify({
      section: "Structure",
      directory: "src",
      route: { kind: "files", directory: "src" },
      offset: 0,
      map: { scope: { kind: "directory", path: "src" } },
    }),
  });
  await page.goto("/viewer/?" + query);
  await expect(surface(page)).toHaveCount(1);
}

test("a file opens its definition scope and Esc retains the chosen definition", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await openDirectory(page);
  await cards(page)
    .getByRole("button", { name: "views.rs", exact: true })
    .press("Enter");
  const whole = page.getByRole("button", { name: "Whole file", exact: true });
  await expect(whole).toHaveAttribute("aria-pressed", "true");
  expect(navigation(page).map.scope).toEqual({
    kind: "file",
    path: "src/views.rs",
    parent: { kind: "directory", path: "src" },
    view: { kind: "whole" },
  });
  const explorer = page.getByRole("treegrid", {
    name: "Explorer",
    exact: true,
  });
  const file = explorer.getByRole("row", { name: "views.rs", exact: true });
  await expect(file).toHaveAttribute("aria-expanded", "true");
  await expect(
    explorer.getByRole("row", { name: "lib.rs", exact: true }),
  ).toBeVisible();
  const group = explorer.getByRole("row", { name: "Joined", exact: true });
  await expect(group).toHaveAttribute("aria-expanded", "false");
  await expect(
    cards(page).getByRole("button", { name: "items", exact: true }),
  ).toHaveCount(0);
  await group.locator(".map-tree-chevron").click();
  await expect(
    cards(page).getByRole("button", { name: "items", exact: true }),
  ).toHaveCount(1);

  await cards(page)
    .getByRole("button", { name: "badge", exact: true })
    .press("Space");
  await expect(
    page.getByRole("button", { name: "Selected definition", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  const key = "cargo:demo:lib/views/badge().";
  const token = "d:" + createHash("sha256").update(key).digest("base64url");
  expect(navigation(page).map.scope.view).toEqual({
    kind: "focused",
    anchor: token,
  });
  expect(navigation(page).map.selection).toBeUndefined();
  const location = navigation(page).focus;
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toContainText("src/views.rs");
  await page.keyboard.press("Escape");
  await expect(whole).toHaveAttribute("aria-pressed", "true");
  expect(navigation(page).map.selection).toEqual({ kind: "definition", key });
  expect(navigation(page).focus).toEqual(location);
  await page.keyboard.press("Escape");
  await expect(whole).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => navigation(page).map.selection).toBeUndefined();
  await expect(page.locator(".compound-map-surface canvas")).toHaveAttribute(
    "data-painted-selection",
    "",
  );
});

test("file tree selection and explicit scope entry have separate keyboard and pointer actions", async ({
  page,
}) => {
  await openDirectory(page);
  const explorer = page.getByRole("treegrid", {
    name: "Explorer",
    exact: true,
  });
  const folder = explorer.getByRole("row", { name: "src", exact: true });
  await folder.getByRole("button", { name: "Expand src" }).click();
  const row = explorer.getByRole("row", { name: "views.rs", exact: true });
  const reader = page.getByRole("region", { name: "Source evidence" });
  const whole = page.getByRole("button", { name: "Whole file", exact: true });
  await explorer
    .getByRole("row", { name: "lib.rs", exact: true })
    .press("Space");
  await expect(reader).toContainText("src/lib.rs");
  await expect(whole).toHaveCount(0);
  await row.press("Enter");
  await expect(reader).toContainText("src/views.rs");
  await expect(whole).toHaveCount(0);

  const enter = row.getByRole("button", { name: "Enter scope: views.rs" });
  await page.keyboard.press("ArrowRight");
  await expect(row).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("ArrowRight");
  await expect(enter).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(whole).toHaveAttribute("aria-pressed", "true");

  await page.getByRole("button", { name: "Parent scope", exact: true }).click();
  const name = row.getByText("views.rs", { exact: true });
  await name.click();
  await expect(reader).toContainText("src/views.rs");
  await expect(whole).toHaveCount(0);
  await name.dblclick();
  await expect(whole).toHaveAttribute("aria-pressed", "true");

  const neighbor = explorer.getByRole("row", { name: "lib.rs", exact: true });
  await neighbor.getByText("lib.rs", { exact: true }).click();
  await expect(reader).toContainText("src/lib.rs");
  expect(navigation(page).map.scope.path).toBe("src/views.rs");
  expect(navigation(page).focus.file).toBe("src/lib.rs");
  await page.reload();
  await expect(whole).toHaveAttribute("aria-pressed", "true");
  await expect(reader).toContainText("src/lib.rs");
  await neighbor.getByText("lib.rs", { exact: true }).dblclick();
  await expect.poll(() => navigation(page).map.scope.path).toBe("src/lib.rs");
});

test("a placed dependency site links its highlighted reference to the target definition", async ({
  page,
}) => {
  await openDirectory(page);
  await cards(page)
    .getByRole("button", { name: /lib\.rs → views\.rs/ })
    .press("Enter");
  const dependencies = panel(page).getByRole("tabpanel");
  await dependencies.getByRole("button", { name: /src\/lib\.rs · 3/ }).click();
  await dependencies.getByRole("button", { name: /^src\/lib\.rs:3:9/ }).click();
  const link = page
    .getByRole("region", { name: "Source evidence" })
    .getByRole("link", { name: "views", exact: true });
  await expect(link).toBeVisible();
  await link.press("Enter");
  await expect(
    page.getByRole("button", { name: "Selected definition", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  expect(navigation(page).map.scope.path).toBe("src/views.rs");
  expect(navigation(page).focus.kind).toBe("definition");
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toContainText("src/views.rs");

  const map = page.locator(".compound-map-surface");
  // The source can open while the canvas still shows the dependency.
  await expect(surface(page)).toHaveAttribute("aria-busy", "false");
  await expect(surface(page)).toHaveAttribute(
    "data-painted-selection",
    /^card:/,
  );
  const zoom = await surface(page).getAttribute("data-zoom");
  await map.evaluate((element) => {
    element.style.maxHeight = "58px";
  });
  await expect
    .poll(() => surface(page).evaluate((canvas) => canvas.clientHeight))
    .toBe(58);
  await expect(
    map.getByRole("button", { name: "Return to views", exact: true }),
  ).toHaveCount(0);
  await expect(surface(page)).toHaveAttribute("data-zoom", zoom!);
});

test("folding outside peers preserves distinct sites across the visible line and definition tab", async ({
  page,
}) => {
  await openDirectory(page);
  await cards(page)
    .getByRole("button", { name: "lib.rs", exact: true })
    .press("Enter");
  await cards(page)
    .getByRole("button", { name: "lib", exact: true })
    .press("Space");
  await expect(
    page.getByRole("button", { name: "Selected definition", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  await cards(page)
    .getByRole("button", { name: "views.rs", exact: true })
    .press("Space");
  const folded = cards(page).getByRole("button", {
    name: /^lib → views\.rs · 3$/,
  });
  await expect(folded).toHaveCount(1);
  await expect(panel(page).locator(".map-selection-totals")).toContainText(
    "Outgoing · 3 sites",
  );
  const scope = page.locator(".map-navigation");
  await scope.getByRole("button", { name: "Filter", exact: true }).click();
  await page
    .getByRole("slider", { name: "Minimum references", exact: true })
    .press("End");
  await expect(folded).toHaveCount(0);
  await expect(panel(page).locator(".map-selection-totals")).toContainText(
    "Outgoing · 3 sites",
  );
});

test("counts without room on their line are shown whole above the source", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await openDirectory(page);
  await cards(page)
    .getByRole("button", { name: "views.rs", exact: true })
    .press("Enter");
  await cards(page)
    .getByRole("button", { name: "views", exact: true })
    .press("Space");
  const counts = panel(page).getByRole("region", {
    name: "Unplaced direction counts",
    exact: true,
  });
  await expect(counts.getByRole("button")).toContainText("views → Joined");
  await expect(panel(page).locator(".map-reader-source")).toBeVisible();
  const metadata = panel(page).locator(".map-inspector-metadata");
  await expect
    .poll(() => metadata.evaluate((box) => box.scrollHeight - box.clientHeight))
    .toBe(0);
});

test("a reference without a placed target keeps its original text and reason", async ({
  page,
}) => {
  await openDirectory(page);
  await cards(page)
    .getByRole("button", { name: "views.rs", exact: true })
    .press("Enter");
  await cards(page)
    .getByRole("button", { name: "badge", exact: true })
    .press("Space");
  await panel(page).getByRole("tab", { name: "Outgoing", exact: true }).click();
  const dependencies = panel(page).getByRole("tabpanel");
  await dependencies.getByRole("button", { name: /concat.*0 sites/ }).click();
  await dependencies
    .getByRole("button", { name: "src/views.rs:16:24" })
    .click();
  const highlight = page
    .getByRole("region", { name: "Source evidence" })
    .locator("mark.reference");
  await expect(highlight).toHaveText("concat");
  await expect(highlight).toHaveAttribute("title", /no source location/);
  await expect(highlight.getByRole("link")).toHaveCount(0);
});
