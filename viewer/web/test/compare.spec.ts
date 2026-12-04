import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { resolve } from "node:path";
import { env as hostEnvironment } from "node:process";
import { fileURLToPath } from "node:url";

const fixtures =
  hostEnvironment.GOSANJA_FIXTURES ??
  fileURLToPath(new URL("../../../fixtures", import.meta.url));
const fixture = resolve(fixtures, "diff-basic");

async function chooseBundles(page: Page, diff = resolve(fixture, "expected")) {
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

test("compare opens a matched pair and verifies a selected source on mobile", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByRole("button", { name: "Compare releases", exact: true })
    .click();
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
});

test("a rejected comparison keeps the prior comparison available", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page
    .getByRole("button", { name: "Compare releases", exact: true })
    .click();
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

test("the snapshot navigation opens Compare and browser Back restores the snapshot", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(resolve(fixture, "old", "expected"));
  await expect(
    page.getByRole("heading", { name: "Overview", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Compare", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Compare releases" }),
  ).toBeVisible();
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Overview", exact: true }),
  ).toBeVisible();
});
