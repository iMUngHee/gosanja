import { expect, test, type Locator, type Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { env } from "node:process";
import { fileURLToPath } from "node:url";
import {
  controlWorker,
  openSnapshotUrl,
  searchDefinition,
  showSummary,
} from "./shell-controls.ts";

const fixtures =
  env.GOSANJA_FIXTURES ??
  fileURLToPath(new URL("../../../fixtures", import.meta.url));

for (const [platform, label, modifier] of [
  ["MacIntel", "⌘", "Meta"],
  ["Linux x86_64", "Ctrl", "Control"],
]) {
  test(`shortcut labels and accessible keys match ${platform}`, async ({
    page,
  }) => {
    await page.addInitScript((platform) => {
      Object.defineProperty(navigator, "platform", { value: platform });
    }, platform);
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.goto("/viewer/?lang=en");
    const command = page.locator(".shell-command-button");
    await expect(command.locator("kbd")).toHaveText(`${label} K`);
    await expect(command).toHaveAttribute("aria-keyshortcuts", `${modifier}+K`);
    await openSnapshotUrl(page, "/snap/rust-basic/");
    const explorer = page
      .locator(".shell-title-actions button[aria-keyshortcuts]")
      .first();
    await expect(explorer).toHaveAttribute(
      "aria-keyshortcuts",
      `${modifier}+B`,
    );
    await explorer.hover();
    await expect(page.getByRole("tooltip").locator("kbd")).toHaveText(
      `${label} B`,
    );
    const settings = page.getByRole("button", {
      name: "Settings",
      exact: true,
    });
    await expect(settings).toHaveAttribute(
      "aria-keyshortcuts",
      `${modifier}+,`,
    );
    await settings.hover();
    await expect(page.getByRole("tooltip").locator("kbd")).toHaveText(
      `${label} ,`,
    );
    await page.keyboard.press(`${modifier}+k`);
    await expect(
      page.getByRole("option", { name: /Toggle Explorer/i }).locator("kbd"),
    ).toHaveText(`${label} B`);
    await page.keyboard.press("Escape");
    await searchDefinition(page, "render");
    const reader = page.getByRole("region", { name: "Source evidence" });
    await reader
      .getByLabel("Choose source folder", { exact: true })
      .setInputFiles(resolve(fixtures, "rust-basic"));
    const find = reader.getByRole("button", { name: "Find in file" });
    await expect(find).toBeEnabled();
    await expect(find).toHaveAttribute("title", `Find in file (${label} F)`);
    await page.keyboard.press(`${modifier}+f`);
    await expect(reader.getByLabel("Find in source")).toBeFocused();
  });
}

test("source text starts beside the line number with or without markers", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/snap/rust-basic/");
  await searchDefinition(page, "render");
  await page
    .getByLabel("Choose source folder", { exact: true })
    .setInputFiles(resolve(fixtures, "rust-basic"));
  const reader = page.getByRole("region", { name: "Source evidence" });
  const marker = reader.locator(".line-markers button").first();
  await expect(marker).toBeVisible();
  const offsets = await reader.locator(".code-line").evaluateAll((lines) => {
    return [true, false].map((marked) => {
      const line = lines.find(
        (line) => !!line.querySelector(".line-markers > *") === marked,
      );
      const number = line
        ?.querySelector(".line-number")
        ?.getBoundingClientRect();
      const code = line?.querySelector("code")?.getBoundingClientRect();
      return number && code
        ? { left: code.left, gap: code.left - number.right }
        : undefined;
    });
  });
  const [marked, plain] = offsets;
  expect(marked).toBeDefined();
  expect(plain).toBeDefined();
  expect(marked?.left).toBe(plain?.left);
  expect(plain?.gap).toBeLessThanOrEqual(2);
  await marker.focus();
  await expect(marker).toBeFocused();
});

test("opening a snapshot retries after the prepared worker fails", async ({
  page,
}) => {
  const workerScript = /\/assets\/worker-[^/]+\.js$/;
  await page.route(workerScript, (route) => route.abort(), { times: 1 });
  const failed = page.context().waitForEvent("requestfailed", {
    predicate: (request) => workerScript.test(request.url()),
  });
  await page.goto("/viewer/?lang=en");
  await failed;
  await openSnapshotUrl(page, "/bundle/example.gj");
  await expect(page.locator(".compound-map-surface canvas")).toHaveAttribute(
    "data-ready",
    "true",
  );
});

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
    .getByRole("link", { name: /Unindexed places/ })
    .first()
    .click();
  await expect(rail.getByRole("button", { name: "Map" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await expect(
    page.getByRole("tab", { name: "Unindexed places" }),
  ).toBeVisible();
  await page.goBack();
  await expect(summary.locator(".summary-pair kbd")).toHaveCount(2);
});

/** Serves one snapshot for each side, in which the files of each group refer to each other in turn. */
async function serveCycles(
  page: Page,
  sides: Record<string, string[][]>,
  targets: Record<string, "module" | "declared" | "group" | "test"> = {},
  build = false,
) {
  const base = JSON.parse(
    await readFile(
      resolve(fixtures, "rust-basic/expected/manifest.json"),
      "utf8",
    ),
  );
  const sha256 = createHash("sha256").update("x\nx\n").digest("hex");
  const name = (path: string) => path.replace(/[./]/g, "_");
  const symbol = (path: string) => `cargo:cycles:${name(path)}().`;
  const encode = (rows: object[]) =>
    rows.map((row) => JSON.stringify(row)).join("\n") + "\n";
  for (const [side, groups] of Object.entries(sides)) {
    const paths = groups.flat().sort();
    const manifest = structuredClone(base);
    if (build) {
      manifest.scopes[0].layers.syntax = "present";
      manifest.scopes[0].layers.build = "present";
    }
    for (const field of Object.keys(manifest.counts))
      manifest.counts[field] = 0;
    const entities = paths.flatMap((path): object[] => {
      const key = symbol(path);
      const base = { key, name: name(path), src: "fixture" };
      const [first, second] = [0, 1].map((line) => ({
        file: path,
        name: [line, 0, line, 1],
      }));
      switch (targets[path]) {
        case "group":
          return [
            { ...base, group: true },
            ...[first, second].map((def, i) => ({
              ...base,
              key: key + "~" + (i + 1),
              member_of: key,
              def,
            })),
          ];
        case "declared":
          return [{ ...base, decls: [first, second] }];
        case "test":
          return [{ ...base, def: first, test: "cfg" }];
        default:
          return [
            {
              ...base,
              kind:
                targets[path] === "module" ? "rust:module" : "rust:function",
              def: first,
            },
          ];
      }
    });
    const mixed = paths.find((path) => targets[path] === "group");
    const extra = mixed
      ? [
          {
            from: symbol(groups[0][0]),
            to: "module",
            rel: "ref",
            roles: ["import"],
            sites: [[groups[0][0], 1, 0, 1, 1]],
            src: "fixture",
          },
        ]
      : [];
    if (mixed) {
      entities.push({
        key: "module",
        kind: "rust:module",
        name: "module",
        def: { file: mixed, name: [0, 0, 0, 1] },
        src: "fixture",
      });
    }
    Object.assign(manifest.counts, {
      files: paths.length,
      entities: entities.length,
      relations: paths.length + extra.length,
    });
    const tables: Record<string, string> = {
      "manifest.json": JSON.stringify(manifest),
      "files.jsonl": encode(
        paths.map((path) => ({
          path,
          language: "rust",
          bytes: 4,
          lines: 2,
          sha256,
        })),
      ),
      "entities.jsonl": encode(entities),
      "relations.jsonl": encode([
        ...extra,
        ...groups.flatMap((group) =>
          group.map((path, index) => ({
            from: symbol(path),
            to: symbol(group[(index + 1) % group.length]),
            rel: "ref",
            roles: [],
            sites: [[path, 0, 0, 0, 1]],
            src: "fixture",
          })),
        ),
      ]),
    };
    await page.route(`**/cycle-fixture-${side}/**`, (route) => {
      const file = new URL(route.request().url()).pathname.split("/").at(-1)!;
      return route.fulfill({ body: tables[file] ?? "" });
    });
  }
}

test("each Summary cycle link names its side, members and change", async ({
  page,
}) => {
  await serveCycles(page, {
    previous: [
      ["stable/a.rs", "stable/b.rs"],
      ["replace/a.rs", "replace/b.rs"],
      ["grow/a.rs", "grow/b.rs"],
      ["gone/a.rs", "gone/b.rs"],
      ["split/a.rs", "split/b.rs", "split/c.rs", "split/d.rs"],
    ],
    current: [
      ["stable/a.rs", "stable/b.rs"],
      ["replace/a.rs", "replace/c.rs"],
      ["grow/a.rs", "grow/b.rs", "grow/c.rs"],
      ["added/a.rs", "added/b.rs"],
      ["split/a.rs", "split/b.rs"],
      ["split/c.rs", "split/d.rs"],
    ],
  });
  const openCycleSummary = async () => {
    await page.goto("/viewer/?lang=en");
    await openSnapshotUrl(page, "/cycle-fixture-current/");
    await showSummary(page);
    await page
      .getByRole("button", { name: "Choose a snapshot to compare" })
      .click();
    const dialog = page.getByRole("dialog", {
      name: "Choose a snapshot to compare",
    });
    await dialog
      .getByRole("textbox", { name: "Snapshot address" })
      .fill("/cycle-fixture-previous/");
    await dialog.getByRole("button", { name: "Open address" }).click();
  };
  await openCycleSummary();
  const cycles = page.locator(".summary-widget").filter({
    has: page.getByRole("heading", { name: "Cycles", exact: true }),
  });
  const link = (name: string) =>
    cycles.getByRole("link", { name, exact: true });
  for (const expected of [
    "Current cycle · Files 2 · stable · a.rs, b.rs · No change",
    "Previous cycle · Files 2 · stable · a.rs, b.rs · No change",
    "Current cycle · Files 2 · replace · a.rs, c.rs · Member files changed",
    "Previous cycle · Files 2 · replace · a.rs, b.rs · Member files changed",
    "Current cycle · Files 3 · grow · a.rs, b.rs and 1 more · 2 → 3 files",
    "Previous cycle · Files 2 · grow · a.rs, b.rs · 2 → 3 files",
    "Current cycle · Files 2 · added · a.rs, b.rs · Added",
    "Previous cycle · Files 2 · gone · a.rs, b.rs · Removed",
    "Current cycle · Files 2 · split · c.rs, d.rs · No unique match",
    "Previous cycle · Files 4 · split · a.rs, b.rs and 2 more · No unique match",
  ]) {
    await expect(link(expected)).toBeVisible();
  }
  await expect(
    cycles.getByText("Member files changed", { exact: true }),
  ).toBeVisible();
  for (const [label, side] of [
    ["Previous", "old"],
    ["Current", "new"],
  ]) {
    const previous = side === "old";
    if (!previous) await openCycleSummary();
    const members = previous ? "a.rs, b.rs" : "a.rs, c.rs";
    const cycle = link(
      `${label} cycle · Files 2 · replace · ${members} · Member files changed`,
    );
    await expect(cycle).toBeVisible();
    const summaryAddress = page.url();
    await cycle.focus();
    await expect(cycle).toBeFocused();
    await cycle.press("Enter");
    await expect
      .poll(() => {
        const address = new URL(page.url()).searchParams.get("comparePair");
        return address && JSON.parse(address).bookmark.cycle?.side;
      })
      .toBe(side);
    await expect(page.locator(".paired-workspace")).toBeVisible();
    await page.goBack();
    await expect(page).toHaveURL(summaryAddress);
    await expect(
      page.locator(".shell-rail").getByRole("button", { name: "Summary" }),
    ).toHaveAttribute("aria-current", "page");
    await expect(cycle).toBeVisible();
  }
});

test("cycle membership skips Rust module targets and a split opens the original direction", async ({
  page,
}) => {
  await serveCycles(
    page,
    {
      current: [
        ["real/a.rs", "real/b.rs", "real/c.rs"],
        ["path/lib.rs", "path/child.rs"],
      ],
    },
    { "path/lib.rs": "module", "real/b.rs": "group", "real/c.rs": "declared" },
  );
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/cycle-fixture-current/");
  await showSummary(page);
  const cycles = page.locator(".summary-widget").filter({
    has: page.getByRole("heading", { name: "Cycles", exact: true }),
  });
  await expect(cycles.getByText(/rust:module/)).toBeVisible();
  await expect(cycles.getByRole("link")).toHaveCount(1);
  await cycles.getByRole("link", { name: /Files 3 · real/ }).click();
  const splits = page.getByRole("region", {
    name: "Directions that split this cycle",
  });
  await expect(splits.getByRole("button")).toHaveCount(3);
  const edge = splits.getByRole("button", { name: /a.rs → b.rs/ });
  await expect(edge).toContainText("3 fewer pairs");
  await expect(edge).toContainText("1 site (2 total)");
  const filters = page.getByRole("button", { name: "Filter", exact: true });
  const read = page.getByRole("checkbox", { name: "Read", exact: true });
  await filters.click();
  await read.click();
  await page.keyboard.press("Escape");
  await expect(splits).toHaveCount(0);
  await expect(page.getByText(/Clear the role filter/)).toBeVisible();
  await filters.click();
  await read.click();
  await page.keyboard.press("Escape");
  await expect(edge).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  if (!(await splits.isVisible())) {
    await page.getByRole("button", { name: "Toggle reader" }).click();
  }
  await expect(edge).toBeVisible();
  expect(
    await edge.evaluate((button) => button.getBoundingClientRect().height),
  ).toBeLessThan(96);
  await edge.click();
  await expect(page.locator(".map-scope-summary")).toHaveCount(0);
  await expect
    .poll(
      () =>
        JSON.parse(new URL(page.url()).searchParams.get("view") ?? "{}").map
          ?.selection,
    )
    .toEqual({
      kind: "direction",
      direction: {
        from: { kind: "file", path: "real/a.rs" },
        to: { kind: "file", path: "real/b.rs" },
      },
    });
  await expect(
    page.getByText("1 of 2 sites counts toward this split."),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Referenced definition", exact: true })
    .click();
  const groups = page.locator(".map-evidence-rows");
  await expect(
    groups.getByText("Counted in cycle", { exact: true }),
  ).toHaveCount(1);
  await expect(
    groups.getByText("Excluded from cycle", { exact: true }),
  ).toHaveCount(1);
  await page
    .getByRole("button", { name: "Depending file", exact: true })
    .click();
  await page
    .locator(".map-evidence-rows button")
    .filter({ hasText: "a.rs" })
    .first()
    .click();
  const sites = page.locator(".map-site-rows");
  await expect(
    sites.getByText("Counted in cycle", { exact: true }),
  ).toHaveCount(1);
  await expect(
    sites.getByText("Excluded from cycle", { exact: true }),
  ).toHaveCount(1);
});

for (const build of [true, false]) {
  test(`inline tests in cycles ${build ? "are hidden with build coverage" : "stay without build coverage"}`, async ({
    page,
  }) => {
    await serveCycles(
      page,
      { current: [["one.rs", "two.rs"]] },
      { "two.rs": "test" },
      build,
    );
    await page.goto("/viewer/?lang=en");
    await openSnapshotUrl(page, "/cycle-fixture-current/");
    await showSummary(page);
    const cycles = page.locator(".summary-widget").filter({
      has: page.getByRole("heading", { name: "Cycles", exact: true }),
    });
    await expect(cycles).toBeVisible();
    await expect(cycles.getByRole("link")).toHaveCount(build ? 0 : 1);
  });
}

test("a large cycle opens with a way to check splits outside the viewer", async ({
  page,
}) => {
  await serveCycles(page, {
    current: [Array.from({ length: 1025 }, (_, i) => "ring/" + i + ".rs")],
  });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/cycle-fixture-current/");
  await showSummary(page);
  await page.getByRole("link", { name: /Files 1,025 · ring/ }).click();
  await expect(page.getByText(/gosanja structure cycles/)).toBeVisible();
  await expect(page.getByText("Largest dependencies")).toBeVisible();
});

test("files of one name in a cycle are told apart by their folders", async ({
  page,
}) => {
  const group = ["src/a/mod.rs", "src/a/use.rs", "src/b/mod.rs", "src/mod.rs"];
  await serveCycles(page, {
    previous: [group, ["two/a/mod.rs", "two/b/mod.rs"]],
    current: [group, ["two/a/mod.rs", "two/b/mod.rs"]],
  });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/cycle-fixture-current/");
  await showSummary(page);
  const cycles = page.locator(".summary-widget").filter({
    has: page.getByRole("heading", { name: "Cycles", exact: true }),
  });
  await expect(
    cycles.getByRole("link", { name: "Files 2 · two · a/mod.rs, b/mod.rs" }),
  ).toBeVisible();
  const summary = page.url();
  await cycles
    .getByRole("link", { name: "Files 4 · src · mod.rs, use.rs and 2 more" })
    .click();
  const items = page.locator(".map-accessible-items");
  for (const name of [
    "a/mod.rs → use.rs",
    "use.rs → b/mod.rs",
    "b/mod.rs → src/mod.rs",
    "src/mod.rs → a/mod.rs",
  ])
    await expect(
      items.getByRole("button", { name: new RegExp("^" + name) }),
    ).toHaveCount(1);
  await page.goto(summary);
  await page
    .getByRole("button", { name: "Choose a snapshot to compare" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Choose a snapshot to compare",
  });
  await dialog
    .getByRole("textbox", { name: "Snapshot address" })
    .fill("/cycle-fixture-previous/");
  await dialog.getByRole("button", { name: "Open address" }).click();
  await cycles.getByRole("link", { name: /^Current cycle · Files 4/ }).click();
  const members = page
    .getByRole("region", { name: "Files in cycles", exact: true })
    .getByRole("button");
  await expect(members).toHaveText([
    "a/mod.rs",
    "use.rs",
    "b/mod.rs",
    "src/mod.rs",
  ]);
  await members.first().click();
  await expect(
    page.locator(".paired-selection").getByRole("heading", { level: 2 }),
  ).toHaveText("a/mod.rs");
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
      "snapshot-bundle",
      "snapshot-bundle",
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
  const worker = await controlWorker(page);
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
  await worker.hold({ flow: "right" });
  await canvas.press("d");
  await expect(page).toHaveURL(/map-direction=right/);
  await expect.poll(worker.count).toBe(1);
  const zoom = page.getByRole("textbox", { name: "Map zoom percentage" });
  await zoom.fill("125");
  await zoom.press("Enter");
  await expect(zoom).toHaveValue("125");
  await worker.release();
  await expect(canvas).toHaveAttribute("aria-busy", "false");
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
  await expect(
    page.getByRole("button", { name: "Whole file", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  await expect(reader).toBeVisible();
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

test("moving through the explorer preserves source and gap selections", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await searchDefinition(page, "render");
  const reader = page.getByRole("region", { name: "Source evidence" });
  await expect(reader).toContainText("SHA-256 verified");
  const tree = page.getByRole("treegrid", { name: "Explorer" });
  const definition = tree.getByRole("row", { name: "render", exact: true });
  await definition.press("ArrowUp");
  await expect(reader).toContainText("SHA-256 verified");
  await expect(reader).toContainText("src/views.rs:");
  await expect(definition).toHaveAttribute("aria-selected", "true");

  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/snap/ts-flow/");
  await page
    .getByRole("complementary", { name: "Snapshot", exact: true })
    .getByRole("button", { name: /^Unindexed places \d/ })
    .click();
  const gaps = page.getByRole("tabpanel", { name: "Unindexed places" });
  const filter = page.getByRole("searchbox", { name: "Filter file tree" });
  await expect(gaps).toBeVisible();
  await filter.press("Tab");
  await expect
    .poll(() =>
      tree.evaluate((element) => element.contains(document.activeElement)),
    )
    .toBe(true);
  await expect(gaps).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await expect(gaps).toBeVisible();

  const folder = tree.getByRole("row", { name: "src", exact: true });
  const packages = tree.getByRole("row", { name: "packages", exact: true });
  await packages.getByRole("button", { name: /^Expand packages/ }).click();
  await expect(packages).toHaveAttribute("aria-expanded", "true");
  await expect(gaps).toBeVisible();
  await folder.press("Space");
  await expect(folder).toHaveAttribute("aria-selected", "true");
  await expect(gaps).toBeHidden();
  await packages.click();
  await expect(packages).toHaveAttribute("aria-selected", "true");
  await folder.press("Enter");
  await expect(folder).toHaveAttribute("aria-selected", "true");
  const scope = page.locator(".map-navigation");
  await expect(
    scope.getByRole("button", { name: "Enter scope" }),
  ).toBeVisible();
  await folder.dblclick();
  await expect(
    scope.getByRole("button", { name: "Parent scope" }),
  ).toBeVisible();
});

test("the Find highlight, active descendant and Enter use the same result", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  await page.keyboard.press("Control+k");
  const find = page.getByRole("dialog", { name: "Find" });
  const query = find.getByRole("textbox");
  const options = find.getByRole("option");
  const active = find.locator('[role="option"][data-active="true"]');

  async function expectActive(index: number) {
    const id = await options.nth(index).getAttribute("id");
    expect(id).toBeTruthy();
    await expect(active).toHaveAttribute("id", id!);
    await expect(query).toHaveAttribute("aria-activedescendant", id!);
  }

  await query.fill(".rs");
  await expect(options.nth(1)).toBeVisible();
  await expectActive(0);
  await query.press("ArrowDown");
  await expectActive(1);
  await query.press("ArrowUp");
  await expectActive(0);
  await query.fill("no-matching-result-50709");
  await expect(options).toHaveCount(0);
  await expect(query).not.toHaveAttribute("aria-activedescendant", /.+/);
  await query.fill("render");
  await expect(options.first()).toContainText("render");
  await expectActive(0);
  await query.press("Enter");
  await expect(find).toBeHidden();
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toContainText("src/views.rs:");
});

test("arrow keys reach every search result and Escape returns to the opener", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/snap/rust-calls/");
  await expect(page.locator(".shell-project-name")).toBeVisible();
  const opener = page.getByRole("button", {
    name: /Find files, definitions or commands/,
  });
  await opener.focus();
  await page.keyboard.press("Control+k");
  const palette = page.getByRole("dialog", { name: "Find" });
  const query = palette.getByRole("textbox");
  await query.fill("a");
  const count = palette.getByRole("status");
  await expect(count).toHaveText(/^\d+ matches$/);
  const total = parseInt((await count.textContent()) ?? "", 10);
  expect(total).toBeGreaterThan(48);

  const active = palette.locator('[role="option"][data-active="true"]');
  const expectActive = async (position: number) => {
    await expect(active).toHaveAttribute("aria-posinset", String(position));
    await expect(active).toHaveAttribute("aria-setsize", String(total));
    await expect(active).toBeInViewport({ ratio: 1 });
    await expect(query).toHaveAttribute(
      "aria-activedescendant",
      (await active.getAttribute("id")) ?? "",
    );
  };
  await expectActive(1);
  const tops = await palette.getByRole("option").evaluateAll((options) =>
    options.slice(0, 3).map((option) => {
      const { top, height } = option.getBoundingClientRect();
      return { top, height };
    }),
  );
  expect(tops[1].top - tops[0].top).toBeCloseTo(tops[0].height, 1);
  expect(tops[2].top - tops[1].top).toBeCloseTo(tops[1].height, 1);
  for (let step = 0; step < 24; step++) await query.press("ArrowDown");
  await expectActive(25);
  await query.press("ArrowDown");
  await query.press("ArrowUp");
  await expectActive(25);
  await query.press("PageDown");
  await expect
    .poll(async () => Number(await active.getAttribute("aria-posinset")))
    .toBeGreaterThan(30);
  await query.press("PageUp");
  await expectActive(25);
  for (let step = 0; step < total / 5; step++) await query.press("PageDown");
  await expectActive(total);
  for (let step = 0; step < total / 5; step++) await query.press("PageUp");
  await expectActive(1);
  for (let step = 0; step < 24; step++) await query.press("ArrowDown");

  const list = palette.getByRole("listbox");
  await list.evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await expect(
    palette.locator(`[role="option"][aria-posinset="${total}"]`),
  ).toBeInViewport();
  await query.press("ArrowDown");
  await expectActive(26);

  await list.evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  await query.fill("no-matching-result-50709");
  await expect(list).toHaveCount(0);
  await query.fill("a");
  await expectActive(1);
  await expect(
    palette.locator('[role="option"][aria-posinset="3"]'),
  ).toBeInViewport();
  for (let step = 0; step < 25; step++) await query.press("ArrowDown");
  await expectActive(26);

  for (let step = 0; step < 26; step++) await query.press("ArrowUp");
  await expectActive(total);
  const last = await active.locator(".shell-result-name").textContent();
  await query.press("ArrowDown");
  await expectActive(1);
  await query.press("Escape");
  await expect(palette).toHaveCount(0);
  await expect(opener).toBeFocused();

  await page.keyboard.press("Control+k");
  await query.fill("a");
  await expectActive(1);
  await query.press("ArrowUp");
  await expect(active.locator(".shell-result-name")).toHaveText(last ?? "");
  await query.press("Enter");
  await expect(palette).toHaveCount(0);
});

test("the Summary map uses its allotted area at both audit sizes", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await showSummary(page);
  const preview = page.locator(".summary-preview-canvas");
  const canvas = preview.locator("canvas[data-ready=true]");
  for (const [width, height] of [
    [1600, 1000],
    [1280, 800],
  ]) {
    await page.setViewportSize({ width, height });
    await expect(canvas).toBeVisible();
    await expect
      .poll(() =>
        preview.evaluate((frame) => {
          const area = frame.getBoundingClientRect();
          const drawn = frame
            .querySelector("canvas[data-ready=true]")!
            .getBoundingClientRect();
          return [
            Math.round(area.width - drawn.width),
            Math.round(area.height - drawn.height),
          ];
        }),
      )
      .toEqual([0, 0]);
  }
});

test("the Summary rule header and module names stay whole", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(resolve(fixtures, "snapshot-structure-report/example.gj"));
  await page
    .locator(".shell-rail")
    .getByRole("button", { name: "Summary" })
    .click();
  const table = page.locator(".summary-rules");
  const header = table.getByRole("columnheader", { name: "Permission" });
  await expect(header).toBeVisible();
  await expect
    .poll(() =>
      header.evaluate((element) => {
        const text = document.createRange();
        text.selectNodeContents(element);
        return new Set(Array.from(text.getClientRects(), (rect) => rect.y))
          .size;
      }),
    )
    .toBe(1);
  const rule = table.getByRole("link", { name: "entry → views", exact: true });
  await expect(rule.locator(".summary-rule-module")).toHaveText([
    "entry",
    "views",
  ]);
});

test("Summary panels in the same row share their height", async ({ page }) => {
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot files", { exact: true })
    .setInputFiles(resolve(fixtures, "snapshot-structure-report/example.gj"));
  await showSummary(page);
  const row = page.locator(".summary-widget").filter({
    has: page.getByRole("heading", { name: /^(Cycles|Module map)$/ }),
  });
  await expect(row).toHaveCount(2);
  await expect(
    page.locator(".summary-preview canvas[data-ready=true]"),
  ).toBeVisible();
  for (const [width, height] of [
    [1280, 800],
    [1600, 1000],
  ]) {
    await page.setViewportSize({ width, height });
    await expect
      .poll(() =>
        row.evaluateAll(([cycles, map]) => {
          const left = cycles.getBoundingClientRect();
          const right = map.getBoundingClientRect();
          return [right.top - left.top, right.bottom - left.bottom];
        }),
      )
      .toEqual([0, 0]);
  }
  await page.setViewportSize({ width: 1280, height: 800 });
  const evidence = page.getByRole("button", { name: /^Observed evidence/ });
  await evidence.scrollIntoViewIfNeeded();
  await evidence.click();
  await expect(evidence).toHaveAttribute("aria-expanded", "true");
});

test("the header buttons mark and toggle the corresponding panel", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  const header = page.locator(".shell-title");
  for (const [side, label, panel] of [
    ["left", "Toggle explorer", ".map-explorer"],
    ["right", "Toggle reader", ".map-selection"],
  ]) {
    const button = header.getByRole("button", { name: label, exact: true });
    await expect(button.locator(`[data-panel-side="${side}"]`)).toBeVisible();
    await expect(page.locator(panel)).toBeVisible();
    await button.press("Enter");
    await expect(page.locator(panel)).toBeHidden();
    await button.click();
    await expect(page.locator(panel)).toBeVisible();
  }
});

test("a check visibly follows each setting's selection", async ({ page }) => {
  await page.goto("/viewer/?lang=en");
  await page
    .locator(".shell-rail")
    .getByRole("button", { name: "Settings" })
    .click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  const appearance = settings.getByRole("radio", { name: "Catppuccin" });
  await appearance.press("Space");
  await expect(appearance).toHaveAttribute("aria-checked", "true");
  const selected = settings.getByRole("radio", { checked: true });
  const unselected = settings.getByRole("radio", { checked: false });
  await expect(selected).toHaveCount(5);
  const checkCount = (controls: Locator) =>
    controls.evaluateAll(
      (buttons) =>
        buttons.filter((button) => {
          const check = getComputedStyle(button, "::before");
          return check.content !== "none" && parseFloat(check.width) > 0;
        }).length,
    );
  expect(await checkCount(selected)).toBe(5);
  expect(await checkCount(unselected)).toBe(0);
});

test("a narrow file ranking row preserves its full filename", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await showSummary(page);
  const heading = page.getByRole("heading", { name: "Most depended-on files" });
  const ranking = page.locator(".summary-widget").filter({ has: heading });
  const row = ranking.locator(".summary-link").first();
  await expect(row).toBeVisible();
  await row.evaluate((element) => {
    (element as HTMLElement).style.inlineSize = "145px";
  });
  const name = row.locator(".summary-file-label code");
  await expect
    .poll(() =>
      name.evaluate((element) => element.scrollWidth - element.clientWidth),
    )
    .toBeLessThanOrEqual(1);
});

test("a very small Summary map renders names at eight pixels without counts", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const labels = new WeakMap<HTMLCanvasElement, Map<string, number>>();
    Reflect.set(window, "testSummaryLabels", labels);
    const { fillRect, fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.fillRect = function (
      x,
      y,
      width,
      height,
    ) {
      if (
        x === 0 &&
        y === 0 &&
        width === this.canvas.width &&
        height === this.canvas.height
      )
        labels.delete(this.canvas);
      fillRect.call(this, x, y, width, height);
    };
    CanvasRenderingContext2D.prototype.fillText = function (
      text,
      x,
      y,
      maxWidth,
    ) {
      if (this.canvas.closest(".summary-preview-canvas")) {
        const entries = labels.get(this.canvas) ?? new Map<string, number>();
        const fontSize = Number(this.font.match(/([\d.]+)px/)?.[1]);
        entries.set(
          text,
          (fontSize * this.getTransform().a) / devicePixelRatio,
        );
        labels.set(this.canvas, entries);
      }
      if (maxWidth === undefined) fillText.call(this, text, x, y);
      else fillText.call(this, text, x, y, maxWidth);
    };
  });

  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await showSummary(page);
  const preview = page.locator(".summary-preview-canvas");
  const canvas = preview.locator("canvas[data-ready=true]");
  await expect(canvas).toBeVisible();
  await preview.evaluate((element) => {
    const style = (element as HTMLElement).style;
    style.inlineSize = "100px";
    style.blockSize = "60px";
  });
  await expect
    .poll(() =>
      canvas.evaluate((element) => {
        const records = Reflect.get(window, "testSummaryLabels") as WeakMap<
          HTMLCanvasElement,
          Map<string, number>
        >;
        const names = records.get(element as HTMLCanvasElement);
        return (
          names?.size &&
          [...names].every(([name, size]) => /[a-z]/u.test(name) && size >= 7.9)
        );
      }),
    )
    .toBe(true);
});

test("the Summary ranking opens a file definition map separately from file evidence", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/viewer/?lang=en");
  await openSnapshotUrl(page, "/bundle/example.gj");
  await showSummary(page);
  const ranking = page.locator(".summary-widget").filter({
    has: page.getByRole("heading", { name: "Most depended-on files" }),
  });
  const row = ranking.locator(".summary-definition-row").first();
  const file = await row.getByRole("link").getAttribute("aria-label");
  await row.getByRole("link").click();
  await expect(
    page.getByRole("tab", { name: "Incoming", exact: true }),
  ).toHaveAttribute("aria-selected", "true");
  await page.goBack();
  const action = row.getByRole("button", { name: /^Open definition map/ });
  await expect(action).toHaveAttribute("title", "Open definition map");
  const geometry = await row.evaluate((item) => {
    const row = item.getBoundingClientRect();
    const centerY = (selector: string) => {
      const bounds = item.querySelector(selector)!.getBoundingClientRect();
      return bounds.top + bounds.height / 2;
    };
    return {
      height: row.height,
      verticalDifference: Math.abs(
        centerY("button") - centerY(".summary-file-label code"),
      ),
    };
  });
  expect(geometry.height).toBeLessThanOrEqual(29);
  expect(geometry.verticalDifference).toBeLessThanOrEqual(1);
  await action.press("Enter");
  await expect(
    page.getByRole("button", { name: "Whole file", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  const view = JSON.parse(new URL(page.url()).searchParams.get("view")!);
  expect(view.map.scope.path).toBe(file);
  expect(view.route).toEqual({ kind: "file", path: file });
  await expect(
    page.getByRole("region", { name: "Source evidence" }),
  ).toContainText("SHA-256 verified");
});

test("Summary inventory opens a removed definition from the previous snapshot", async ({
  page,
}) => {
  const pair = resolve(fixtures, "diff-basic");
  await page.goto("/viewer/?lang=en");
  await page
    .getByLabel("Choose snapshot folder", { exact: true })
    .setInputFiles(resolve(pair, "new", "expected"));
  await showSummary(page);
  await page
    .getByRole("button", { name: "Choose a snapshot to compare", exact: true })
    .click();
  await page
    .getByLabel("Previous snapshot folder", { exact: true })
    .setInputFiles(resolve(pair, "old", "expected"));
  const inventory = page.locator(".summary-inventory").filter({
    has: page.getByRole("heading", { name: "Definitions", exact: true }),
  });
  await inventory.getByRole("button", { name: /No module/ }).click();
  await page
    .getByRole("dialog", { name: "Item changes" })
    .getByRole("button", { name: /^Open definition map · .*old_name/ })
    .click();
  await expect(
    page.getByRole("button", { name: "Selected definition", exact: true }),
  ).toHaveAttribute("aria-pressed", "true");
  const reader = page.getByRole("region", { name: "Source evidence" });
  await reader
    .getByLabel("Choose source folder", { exact: true })
    .setInputFiles(resolve(pair, "old"));
  await expect(reader).toContainText("SHA-256 verified");
  await expect(
    reader.locator("mark").filter({ hasText: "old_name" }),
  ).toHaveCount(1);
});

test("a first visit can explore the bundled Rust example without supplying files", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1366, height: 800 });
  await page.goto("/viewer/?lang=en");
  const example = page.getByRole("button", { name: "Explore Rust example" });
  await expect(example.locator("svg text")).toHaveText([
    "src",
    "lib.rs",
    "views.rs",
    "3",
  ]);
  await expect(example).toBeVisible();
  expect(
    await page.evaluate(() =>
      performance
        .getEntriesByType("resource")
        .some((entry) => entry.name.endsWith(".gj")),
    ),
  ).toBe(false);
  await example.press("Enter");
  await expect(page.locator(".compound-map-surface canvas")).toHaveAttribute(
    "data-ready",
    "true",
  );
  const reader = page.getByRole("region", { name: "Source evidence" });
  await expect(reader).toContainText("pub fn render");
  await expect(page.locator(".shell-project-name")).toHaveText("Rust example");
  await page.reload();
  await expect(reader).toContainText("pub fn render");
  await expect(page.locator(".shell-project-name")).toHaveText("Rust example");
  await page.goBack();
  await expect(example).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Recently opened snapshots" }),
  ).toHaveCount(0);
});

test("retrying a failed example download restores the example selection", async ({
  page,
}) => {
  await page.route("**/*.gj", (route) => route.fulfill({ status: 503 }), {
    times: 1,
  });
  await page.goto("/viewer/?lang=ko");
  await page.getByRole("button", { name: "Rust 예제 열기" }).click();
  await expect(page.getByRole("alert")).toContainText("503");
  await page.locator(".shell-open-card .shell-primary").click();
  await expect(page.locator(".map-reader-source")).toContainText(
    "pub fn render",
  );
});

test("the bundled example gives recovery advice without asking for a URL", async ({
  page,
}) => {
  await page.route("**/*.gj", (route) => route.abort());
  await page.goto("/viewer/?lang=en");
  await page.getByRole("button", { name: "Explore Rust example" }).click();
  await expect(page.getByRole("alert")).toContainText("Check your connection");
});

test("a narrow map keeps its controls and the selected source reachable at every zoom", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/viewer/?lang=ko");
  await page.getByRole("button", { name: "Rust 예제 열기" }).click();
  const workspace = page.locator(".compound-workspace");
  const surface = workspace.locator(".compound-map-surface");
  const controls = workspace.locator(".compound-map-controls");
  const reader = workspace.locator(".map-selection");
  await expect(reader).toContainText("pub fn render");
  for (const width of [390, 320, 640]) {
    await page.setViewportSize({ width, height: 844 });
    const bounds = (await workspace.boundingBox())!;
    expect((await surface.boundingBox())!.width).toBeCloseTo(bounds.width, 0);
    expect((await reader.boundingBox())!.width).toBeCloseTo(bounds.width, 0);
    await expect(controls).toBeInViewport({ ratio: 1 });
    const zoom = controls.getByRole("textbox");
    await zoom.fill("400");
    await zoom.press("Enter");
    const mini = workspace.locator(".compound-map-mini");
    await expect(mini).toBeVisible();
    const box = (await mini.boundingBox())!;
    expect((await controls.boundingBox())!.x).toBeGreaterThanOrEqual(
      box.x + box.width,
    );
    await expect(controls).toBeInViewport({ ratio: 1 });
    await controls.getByRole("button", { name: "화면에 맞추기" }).click();
  }
  await page.setViewportSize({ width: 1366, height: 800 });
  expect(
    (await surface.boundingBox())!.x + (await surface.boundingBox())!.width,
  ).toBeLessThanOrEqual((await reader.boundingBox())!.x);
  await expect(reader).toContainText("pub fn render");
});

test("widening the reader preserves the map when the window shrinks", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1366, height: 800 });
  await page.goto("/viewer/?lang=en");
  await page.getByRole("button", { name: "Explore Rust example" }).click();
  await page.getByRole("button", { name: "Widen reader" }).click();
  const surface = page.locator(".compound-map-surface");
  for (const width of [1366, 970, 844, 390]) {
    await page.setViewportSize({ width, height: 800 });
    expect((await surface.boundingBox())!.width).toBeGreaterThanOrEqual(272);
    await expect(page.locator(".compound-map-controls")).toBeInViewport({
      ratio: 1,
    });
    await expect(page.locator(".map-reader-source")).toContainText(
      "pub fn render",
    );
  }
});

test("a small screen keeps map details above the source and status actions intact", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto("/viewer/?lang=en");
  await page.locator(".snapshot-example").click();
  await expect(page.locator(".map-reader-source")).toContainText(
    "pub fn render",
  );
  const details = page.locator(".map-inspector-metadata");
  await details.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  const facts = (await details.locator(".map-scope-facts").boundingBox())!;
  expect(facts.y + facts.height).toBeLessThanOrEqual(
    (await page.locator(".map-reader-source").boundingBox())!.y + 1,
  );
  for (const status of [".shell-status-facts", ".shell-status-preferences"]) {
    expect(
      await page
        .locator(status)
        .evaluate((el) => el.scrollWidth - el.clientWidth),
    ).toBe(0);
  }
});

test("a question stays in view while following evidence and returning to the earlier step", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=ko");
  await page.locator(".snapshot-example").click();
  const board = page.getByRole("region", { name: "기술 논의" });
  await expect(board).toContainText("빈 목록");
  await board.getByRole("button", { name: /공개 API/ }).click();
  await expect(page.locator(".code-line[data-anchor=true]")).toContainText(
    "pub use views::render",
  );
  await board.getByRole("button", { name: /빈 목록 처리/ }).click();
  await expect(page.locator(".code-line[data-anchor=true]")).toContainText(
    'String::from("(none)")',
  );
  await page.reload();
  await expect(
    board.getByRole("button", { name: /빈 목록 처리/ }),
  ).toHaveAttribute("aria-current", "step");
  await page.goBack();
  await expect(page.locator(".code-line[data-anchor=true]")).toContainText(
    "pub use views::render",
  );
  await page.setViewportSize({ width: 390, height: 844 });
  await board.getByRole("button", { name: "접기" }).click();
  await expect(board.getByRole("button", { name: /공개 API/ })).toBeHidden();
  await expect(page.locator(".compound-map-controls")).toBeInViewport();
  await board.getByRole("button", { name: "펼치기" }).click();
  await expect(board.getByRole("button", { name: /공개 API/ })).toBeVisible();
});

test("an authored discussion follows only the matching graph and renders notes as text", async ({
  page,
}) => {
  const { snapshotMemberDigest, snapshotIdentity } =
    await import("../src/data/snapshot-identity.ts");
  const names = [
    "manifest.json",
    "files.jsonl",
    "entities.jsonl",
    "externals.jsonl",
    "relations.jsonl",
    "syntax.jsonl",
    "targets.jsonl",
    "gaps.jsonl",
  ];
  const snapshot = await snapshotIdentity(
    await Promise.all(
      names.map(async (name) =>
        snapshotMemberDigest(
          name,
          await readFile(
            resolve(fixtures, "snapshot-bundle", "expected", name),
          ),
        ),
      ),
    ),
  );
  const link = (id: string) =>
    "/viewer/?lang=en&snapshot=/bundle/example.gj#discussion=" +
    encodeURIComponent(
      JSON.stringify({
        snapshot: id,
        question: "Which branch?",
        steps: [
          {
            title: "Render",
            note: "<b>Text</b>",
            file: "src/views.rs",
            line: 4,
          },
        ],
      }),
    );
  await page.setViewportSize({ width: 390, height: 700 });
  await page.goto(link(snapshot!));
  const board = page.getByRole("region", { name: "Technical discussion" });
  await expect(board).toContainText("<b>Text</b>");
  await expect(board.locator("b")).toHaveCount(0);
  await board.getByRole("button", { name: "src/views.rs:4" }).click();
  await expect(page.locator(".code-line[data-anchor=true]")).toContainText(
    "items.is_empty()",
  );
  await expect(page.locator(".code-line[data-anchor=true]")).toBeInViewport();
  await page.goto(link("b".repeat(64)));
  await expect(page.locator(".discussion")).toContainText("different snapshot");
  await expect(board).toHaveCount(0);
  await expect(page.locator(".compound-map-surface")).toBeVisible();
});

test("leaving the anchored line clears the current step without losing the note", async ({
  page,
}) => {
  await page.goto("/viewer/?lang=en");
  await page.locator(".snapshot-example").click();
  const bar = page.locator(".discussion");
  await expect(bar.locator("[aria-current=step]")).toHaveText(
    "1Choose a branch",
  );
  await bar.getByRole("button", { name: /Public API/ }).click();
  await expect(bar.locator("[aria-current=step]")).toHaveText("3Public API");
  await page
    .locator(".map-navigation")
    .getByRole("button", { name: "Snapshot", exact: true })
    .click();
  await expect(bar.locator("[aria-current=step]")).toHaveCount(0);
  await expect(bar).toContainText("re-exports render");
});
