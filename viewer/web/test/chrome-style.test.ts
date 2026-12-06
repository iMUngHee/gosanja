import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

test("shared chrome uses the viewer typography and spacing tokens", async () => {
  const roles = [
    ["app/shell.css", ".shell-settings-content", ["gap", "padding"]],
    [
      "app/shell.css",
      ".shell-command-result",
      ["gap", "padding", "min-height"],
    ],
    ["screens/compare/style.css", ".compare-open", ["gap", "padding"]],
    [
      "screens/map/compound-workspace.css",
      ".map-selection .react-aria-TabList",
      ["gap", "padding-inline"],
    ],
    [
      "screens/map/compound-workspace.css",
      ".map-filter-dialog",
      ["gap", "font-size", "line-height"],
    ],
    ["screens/summary/style.css", ".summary-grid", ["gap", "padding"]],
    ["ui/notice.css", ".viewer-state", ["gap", "padding"]],
    [
      "ui/notice.css",
      ".viewer-state-title",
      ["font-size", "line-height", "font-weight"],
    ],
  ] as const;

  for (const [path, selector, properties] of roles) {
    const css = await readFile(
      new URL(`../src/${path}`, import.meta.url),
      "utf8",
    );
    const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const blocks = [
      ...css.matchAll(new RegExp(`^\\s*${escaped}\\s*\\{([^{}]*)\\}`, "gm")),
    ];
    for (const property of properties) {
      const declarations = blocks.flatMap(([, body]) =>
        [
          ...body.matchAll(new RegExp(`^\\s*${property}:\\s*([^;]+);`, "gm")),
        ].map(([, value]) => value.trim()),
      );
      assert.ok(declarations.length, `${path} ${selector} has no ${property}`);
      for (const value of declarations) {
        assert.match(
          value,
          /^var\(--[a-z0-9-]+\)(?:\s+var\(--[a-z0-9-]+\))*$/,
          `${path} ${selector} ${property}: ${value}`,
        );
      }
    }
  }
});
