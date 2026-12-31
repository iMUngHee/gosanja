import { resolve } from "node:path";
import { env } from "node:process";
import { expect, test } from "@playwright/test";
import {
  openComparison,
  openGapKind,
  openWholeSnapshotGaps,
  showSummary,
} from "./shell-controls.ts";

const fixtures = env.GOSANJA_FIXTURES ?? resolve("../..", "fixtures");

test("a recorded gap explains its count and code with pointer and keyboard", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en&snapshot=/snap/ts-flow/");
  await openWholeSnapshotGaps(page);
  const kind = page.locator(".map-gap-kind").filter({
    has: page.getByText("skipped-file", { exact: true }),
  });
  const help = page.getByRole("tooltip");
  await kind.hover();
  await expect(help).toContainText("component-transform-failed");
  await expect(help).toContainText("2 sites");
  await expect(help).toContainText("unobserved-source");
  await expect(help).toContainText("Check the file’s diagnostic code");
  await page.mouse.move(0, 0);
  await expect(help).toBeHidden();
  await page.keyboard.press("Tab");
  await kind.focus();
  await expect(help).toBeVisible();
  await expect(kind).toHaveAccessibleDescription(/component-transform-failed/);
  await kind.press("Escape");
  await expect(help).toBeHidden();

  await openGapKind(page, "skipped-file");
  await page
    .locator(".map-gap-files")
    .getByRole("button", { name: /only-imported\.ts/ })
    .click();
  await expect(page.locator(".map-gap-locations")).toContainText(
    "Check which project or build includes this file",
  );
  await page.locator(".map-gap-current-file button").click();
  await page
    .locator(".map-gap-files")
    .getByRole("button", { name: /Broken\.svelte/ })
    .click();
  const locations = page.locator(".map-gap-locations");
  await expect(locations).toContainText("component-transform-failed");
  await expect(locations).toContainText("No line was recorded.");
  await expect(locations.getByRole("button")).toHaveCount(0);

  await showSummary(page);
  await page
    .getByRole("main", { name: "Overview" })
    .getByRole("button", { name: "Show explanations by kind" })
    .click();
  const summary = page.getByRole("dialog", {
    name: "Unindexed places by kind",
  });
  await summary.getByText("A file was left out in whole or in part").hover();
  await expect(help).toContainText("component-transform-failed");
  await expect(help).toContainText("Check the file’s diagnostic code");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  await page
    .locator("button.shell-text-button")
    .filter({
      hasText: "Show explanations by kind",
    })
    .click();
  await page
    .getByRole("dialog", { name: "Unindexed places by kind" })
    .getByText("A file was left out in whole or in part")
    .hover();
  await expect(help).toContainText("component-transform-failed");
});

test("location excerpts follow verified source attachment", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en&snapshot=/snap/rust-flow/");
  await openWholeSnapshotGaps(page);
  await openGapKind(page, "opaque-region");
  await page
    .locator(".map-gap-files")
    .getByRole("button", { name: /app\/src\/main\.rs/ })
    .click();
  await expect(page.locator(".map-gap-current-file code")).toHaveText(
    "app/src/main.rs",
  );
  const locations = page.locator(".map-gap-locations");
  const site = locations.getByRole("listitem").filter({
    has: page.getByRole("button", { name: "38:5", exact: true }),
  });
  await expect(site).toContainText("Source text for this line is unavailable.");
  await site.getByRole("button", { name: "38:5", exact: true }).click();
  await page
    .getByLabel("Choose source folder", { exact: true })
    .setInputFiles(resolve(fixtures, "rust-flow"));
  await expect(site.locator(".gap-location-excerpt")).toContainText(
    "assert!(true);",
  );
  await expect(site).toContainText("Rust adapter · Syntax");
});

test("comparison explains gaps within each side of the current scope", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openComparison(page);
  const [chooser] = await Promise.all([
    page.waitForEvent("filechooser"),
    page.getByRole("button", { name: "Choose comparison file (.gj)" }).click(),
  ]);
  await chooser.setFiles(resolve(fixtures, "comparison-bundle/example.gj"));
  await page
    .locator(".paired-selection")
    .getByRole("button", { name: "Show explanations by kind" })
    .click();
  const breakdown = page.getByRole("dialog", {
    name: "Unindexed places by kind",
  });
  await expect(
    breakdown.getByRole("columnheader", { name: "Old" }),
  ).toBeVisible();
  await expect(
    breakdown.getByRole("columnheader", { name: "New" }),
  ).toBeVisible();
  const row = breakdown.getByRole("row").filter({
    has: page.getByRole("rowheader", { name: "Definitions sharing a symbol" }),
  });
  await expect(row.getByRole("cell")).toHaveText(["2", "2"]);
  for (const kind of await row.locator(".gap-kind-count").all()) {
    await kind.hover();
    const help = page.getByRole("tooltip");
    await expect(help).toContainText("Definitions sharing a symbol · 2 sites");
    await expect(help).toContainText(
      "Open the definition sites and inspect the one you need.",
    );
  }
});

test("source gaps share a row and their explanations can be hidden", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const file = "app/src/main.rs";
  const view = {
    section: "Structure",
    directory: "",
    route: { kind: "file", path: file },
    offset: 0,
    map: { scope: { kind: "snapshot" } },
    focus: { file, line: 37, column: 4, kind: "gap", end: [37, 17] },
  };
  await page.goto(
    "/viewer/?" +
      new URLSearchParams({
        lang: "en",
        snapshot: "/snap/rust-flow/",
        view: JSON.stringify(view),
      }),
  );
  const reader = page.getByRole("region", { name: "Source evidence" });
  await reader
    .getByLabel("Attach source file", { exact: true })
    .setInputFiles(resolve(fixtures, "rust-flow", file));
  const line = reader.locator('[data-line-group="37"]');
  const notes = line.locator(".source-gap-note");
  await expect(notes).toHaveCount(3);
  await expect(notes.first()).toContainText("Rust adapter");
  const single = reader.locator('[data-line-group="36"] .source-gap-note');
  await expect(single.getByRole("button", { name: "37:13" })).toHaveCount(1);
  await expect(single.locator("small")).toHaveCSS("display", "block");
  const gapColor = await page
    .locator(".shell-gap-total .atlas-icon")
    .evaluate((icon) => getComputedStyle(icon).color);
  await expect(notes.first()).toHaveCSS("border-inline-start-color", gapColor);
  await expect(line.locator(".source-gap-range").first()).toBeVisible();
  await expect(line.locator("mark.gap")).toHaveText("assert!(true)");
  const position = notes.nth(1).getByRole("button", { name: "38:27" });
  await position.focus();
  await position.press("Enter");
  await expect(position).toHaveAttribute("aria-pressed", "true");
  expect(
    (await line.locator(".source-gap-inspected").allTextContents()).join(""),
  ).toBe("flow_kit::int!()");
  await expect
    .poll(() =>
      notes.first().evaluate((annotation) => {
        const reader = annotation
          .closest(".source-code")!
          .getBoundingClientRect();
        const note = annotation.getBoundingClientRect();
        return note.left >= reader.left && note.right <= reader.right;
      }),
    )
    .toBe(true);
  const wrap = reader.getByRole("button", { name: "Wrap lines" });
  await wrap.click();
  await expect(notes).toHaveCount(3);
  await wrap.click();
  await expect(notes).toHaveCount(3);
  const toggle = reader.getByRole("button", { name: "Gap explanations" });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(notes).toHaveCount(0);
  await expect(line.locator(".source-gap-range")).toHaveCount(0);
  await toggle.click();
  await expect(notes).toHaveCount(3);
});
