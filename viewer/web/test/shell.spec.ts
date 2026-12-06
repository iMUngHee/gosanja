import { expect, test } from "@playwright/test";
import { openSnapshotUrl, searchDefinition } from "./shell-controls.ts";

test("Summary opens a second snapshot without a diff and restores its pair after visiting Map", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  const rail = page.locator(".shell-rail");
  await rail.getByRole("button", { name: "Summary" }).press("Enter");
  const summary = page.getByRole("region", { name: "Summary", exact: true });
  await expect(
    summary.getByText("This snapshot has no structure rules."),
  ).toBeVisible();
  const picker = summary.getByRole("button", {
    name: "Choose a snapshot to compare",
  });
  await picker.press("Enter");
  const dialog = page.getByRole("dialog", {
    name: "Choose a snapshot to compare",
  });
  await dialog
    .getByRole("textbox", { name: "Snapshot address" })
    .fill("/bundle/example.gj");
  await dialog.getByRole("button", { name: "Open address" }).click();
  await expect(summary.locator(".summary-pair kbd")).toHaveCount(2);
  await expect(
    summary.locator("select,input[type=checkbox],details"),
  ).toHaveCount(0);
  await expect(
    summary.getByRole("heading", { name: "Directory dependency changes" }),
  ).toBeVisible();
  await summary
    .getByRole("link", { name: /Unresolved places/ })
    .first()
    .click();
  await expect(rail.getByRole("button", { name: "Map" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await expect(page.getByRole("tab", { name: "Indexing gaps" })).toBeVisible();
  await page.goBack();
  await expect(summary.locator(".summary-pair kbd")).toHaveCount(2);
});

test("cancelling a replacement leaves the accepted Summary pair open", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await page
    .locator(".shell-rail")
    .getByRole("button", { name: "Summary" })
    .click();
  const summary = page.getByRole("region", { name: "Summary", exact: true });
  const chooser = summary.getByRole("button", {
    name: "Choose a snapshot to compare",
    exact: true,
  });
  const dialog = page.getByRole("dialog", {
    name: "Choose a snapshot to compare",
  });
  async function enter(address: string) {
    await chooser.click();
    await dialog
      .getByRole("textbox", { name: "Snapshot address" })
      .fill(address);
    await dialog.getByRole("button", { name: "Open address" }).click();
  }
  await enter("/bundle/example.gj");
  await expect(summary.locator(".summary-pair kbd")).toHaveCount(2);
  let started!: () => void;
  let release!: () => void;
  const requested = new Promise<void>((resolve) => {
    started = resolve;
  });
  const blocked = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route("**/slow/rust-basic/structure.json", async (route) => {
    started();
    await blocked;
    await route.abort().catch(() => {});
  });
  try {
    await enter("/slow/rust-basic/");
    await requested;
    await summary.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(summary.locator(".summary-pair kbd")).toHaveText([
      "example.gj",
      "example.gj",
    ]);
    await expect(
      summary.getByText("Reading the previous snapshot."),
    ).toHaveCount(0);
  } finally {
    release();
  }
});

test("opens a hosted bundle, searches definitions and edits a scheme under CSP", async ({
  page,
}) => {
  const violations: string[] = [];
  await page.exposeFunction("recordCspViolation", (name: string) =>
    violations.push(name),
  );
  await page.addInitScript(() => {
    document.addEventListener(
      "securitypolicyviolation",
      ({ violatedDirective }) => {
        void Reflect.get(window, "recordCspViolation")(violatedDirective);
      },
    );
  });
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/viewer/?lang=en");
  await expect(
    page.getByRole("heading", { name: "Open snapshot" }),
  ).toBeVisible();
  await openSnapshotUrl(page, "/bundle/example.gj");
  await expect(
    page.locator(".shell-rail").getByRole("button", { name: "Map" }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.locator("canvas[data-zoom]")).toBeVisible();
  await expect(page.getByText("Whole snapshot", { exact: true })).toBeVisible();
  await expect
    .poll(() => new URL(page.url()).searchParams.get("snapshot"))
    .toContain("/bundle/example.gj");

  const command = page.getByRole("button", {
    name: /Find files, definitions or commands/,
  });
  await command.focus();
  await page.keyboard.press("Control+k");
  const palette = page.getByRole("dialog", { name: "Find" });
  const query = palette.getByRole("textbox");
  await query.fill("render");
  const result = palette.getByRole("option", {
    name: /\brender src\/views\.rs/,
  });
  await expect(result).toBeVisible();
  await query.press("Enter");
  await expect(
    page.getByText("SHA-256 verified", { exact: true }),
  ).toBeVisible();

  await page.keyboard.press("Control+,");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings).toBeVisible();
  const field = settings.getByLabel("Accent", { exact: true });
  await field.fill("#82aaff");
  await field.press("Tab");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "Custom");
  await expect(page.locator("html")).toHaveCSS("--indigo", "#82aaff");
  await expect(
    settings.locator("select,input[type=checkbox],details"),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  await page.reload();
  await expect(page.locator("html")).toHaveCSS("--indigo", "#82aaff");
  await expect(page.getByText("Whole snapshot", { exact: true })).toBeVisible();
  expect(violations).toEqual([]);
});

test("keyboard controls keep source, zoom and directory navigation accessible", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  const canvas = page.locator(".compound-map-surface canvas[data-ready]");
  await expect(canvas).toHaveAttribute("data-ready", "true");
  const explorer = page.getByRole("treegrid", { name: "Explorer" });
  await canvas.press("Control+b");
  await expect(explorer).toBeHidden();
  await canvas.press("Control+b");
  await expect(explorer).toBeVisible();
  await canvas.press("d");
  await expect(page).toHaveURL(/map-direction=right/);
  const zoom = page.getByRole("textbox", { name: "Map zoom percentage" });
  await zoom.fill("125");
  await zoom.press("Enter");
  await expect(zoom).toHaveValue("125");
  await canvas.press("+");
  await expect(zoom).toHaveValue("150");
  await canvas.press("-");
  await expect(zoom).toHaveValue("125");
  await canvas.press("0");
  await expect(zoom).toHaveValue("100");
  const card = page
    .locator(".map-accessible-items")
    .getByRole("button", { name: "src", exact: true });
  await card.focus();
  await card.press("Enter");
  await canvas.press("Enter");
  const scope = page.locator(".map-navigation");
  await expect(scope).toContainText("src");
  await canvas.press("Backspace");
  await expect(scope).not.toContainText("src");

  await searchDefinition(page, "render");
  const reader = page.getByRole("region", { name: "Source evidence" });
  await expect(reader).toBeVisible();
  await canvas.press("Control+j");
  await expect(reader).toBeHidden();
  await canvas.press("Control+j");
  await expect(reader).toBeVisible();
  await canvas.press("Control+f");
  await expect(reader.getByLabel("Find in source")).toBeFocused();
  await page.keyboard.press("Control+g");
  await expect(reader.locator("[data-source-line]")).toBeFocused();
  await canvas.press("Escape");
  await expect(reader).toBeHidden();
});

test("a failed or cancelled replacement retains verified source and its address", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await searchDefinition(page, "render");
  const verified = page.getByText("SHA-256 verified", { exact: true });
  await expect(verified).toBeVisible();
  const address = page.url();
  await openSnapshotUrl(page, "/snap/missing/");
  await expect(page.getByText(/HTTP 404/)).toBeVisible();
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await expect(verified).toBeVisible();
  expect(page.url()).toBe(address);
  await openSnapshotUrl(page, "/slow/ts-basic/");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(verified).toBeVisible();
  expect(page.url()).toBe(address);
  await page.goto("/viewer/?lang=en");
  await expect(
    page.getByRole("heading", { name: "Recently opened snapshots" }),
  ).toBeVisible();
  await page.getByRole("button", { name: /example\.gj/ }).click();
  await expect(page.locator(".shell-project-name")).toHaveText(
    "snapshot-bundle",
  );
});
