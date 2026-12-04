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
  await page.addInitScript(() => {
    window.addEventListener("error", (event) => {
      if (event.message.includes("ResizeObserver loop"))
        document.documentElement.dataset.resizeError = "true";
    });
  });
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
  await expect
    .poll(() => code.evaluate((node) => node.scrollHeight > node.clientHeight))
    .toBe(true);
  await code.evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await expect(code.locator(".compare-gutter").last()).toHaveText("57");
  await page.getByRole("checkbox", { name: "Wrap", exact: true }).check();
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

test.describe("Compare at DPR 2", () => {
  test.use({ deviceScaleFactor: 2 });
  test("keeps the canvas backing separate from the map layout", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1480, height: 960 });
    await page.goto("/viewer/?lang=en");
    await page
      .getByRole("button", { name: "Compare releases", exact: true })
      .click();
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
            box.width === sheet.width,
            box.height === sheet.height,
          ];
        }),
      )
      .toEqual([true, true, true, true]);
    await expect
      .poll(() =>
        page
          .locator(".compare-crate-band")
          .first()
          .evaluate((node) => Number.parseFloat(getComputedStyle(node).left)),
      )
      .toBeGreaterThan(0);
  });
});

test("direction rows and details share exact site evidence and preserve selection on Back", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1480, height: 960 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByRole("button", { name: "Compare releases", exact: true })
    .click();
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
  const bundles = Object.fromEntries(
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
  async function attach(value: object) {
    await page.getByLabel("Attach commit evidence").setInputFiles({
      name: "comparison.json",
      mimeType: "application/json",
      buffer: Buffer.from(JSON.stringify(value) + "\n"),
    });
  }
  await attach(attachment);
  await expect(row).toContainText(/1 commit touched these files/);
  await expect(detail).toContainText(/1 commit touched these files/);
  await expect(detail).not.toContainText("File history subject");
  await attach({
    ...attachment,
    version: "1.1",
    interval_commits: {
      ...attachment.interval_commits,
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
      coverage: "complete",
      counts: {
        recorded: total,
        unchanged: total - 1,
        attributed: 1,
        ambiguous: 0,
        unavailable: 0,
        omitted: 0,
      },
      reasons: {},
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
  await expect(detail.locator(".compare-commit-list summary")).toContainText(
    "Exact reference subject",
  );
  const reference = detail
    .locator(".compare-reference-list button")
    .filter({ hasText: "Exact reference subject" });
  await expect(reference).toContainText("Counterpart unconfirmed");

  for (const theme of ["Tokyo Night", "Catppuccin", "Dracula"]) {
    await page
      .getByLabel("Theme", { exact: true })
      .selectOption({ label: theme });
    const ink = await page
      .locator("html")
      .evaluate((node) => getComputedStyle(node).color);
    await expect(reference).toHaveCSS("color", ink);
  }
  await reference.click();
  await expect(page.locator(".compare-source-pane")).toBeVisible();
  await expect(page).toHaveURL(/comparePane=both/);
  await page.goBack();
  await expect(row).toHaveAttribute("aria-current", "true");
  await expect(detail).toBeVisible();
  await expect(page).toHaveURL(/comparePane=changes/);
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
  await expect(
    page.getByRole("button", { name: "Compare", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  expect(
    await page.evaluate(() => {
      const shortcut = new KeyboardEvent("keydown", {
        key: "k",
        ctrlKey: true,
        cancelable: true,
      });
      window.dispatchEvent(shortcut);
      return shortcut.defaultPrevented;
    }),
  ).toBe(false);
  await page.goBack();
  await expect(
    page.getByRole("heading", { name: "Overview", exact: true }),
  ).toBeVisible();
});
