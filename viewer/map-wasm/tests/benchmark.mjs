import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { once } from "node:events";

const require = createRequire(
  new URL("../../web/package.json", import.meta.url),
);
const { chromium, firefox } = require("playwright");
const bindings = resolve(process.argv[2]);
const files = new Map([
  [
    "/",
    [
      "text/html",
      Buffer.from(
        `<!doctype html><title>Gosanja map benchmark</title>
        <label>Map rows <select><option value="">Select an item</option>
        <option value="1:71">Origin</option><option value="1:90">Destination</option>
        <option value="2:7">Call site</option></select></label>
        <output aria-live="polite"></output>
        <div><canvas aria-label="Module map"></canvas></div>
        <script type="module" src="/browser-scene.mjs"></script>`,
      ),
    ],
  ],
  [
    "/browser-scene.mjs",
    [
      "text/javascript",
      await readFile(new URL("./browser-scene.mjs", import.meta.url)),
    ],
  ],
  [
    "/gosanja_map.js",
    ["text/javascript", await readFile(resolve(bindings, "gosanja_map.js"))],
  ],
  [
    "/gosanja_map_bg.wasm",
    [
      "application/wasm",
      await readFile(resolve(bindings, "gosanja_map_bg.wasm")),
    ],
  ],
]);
const server = createServer((request, response) => {
  const file = files.get(request.url);
  if (!file) return response.writeHead(404).end();
  response
    .writeHead(200, {
      "Content-Type": file[0],
      "Content-Security-Policy":
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'",
    })
    .end(file[1]);
}).listen(0, "127.0.0.1");
await once(server, "listening");
const url = `http://127.0.0.1:${server.address().port}/`;
const p95 = (data) =>
  data.toSorted((a, b) => a - b)[Math.ceil(data.length * 0.95) - 1];
try {
  for (const [name, launcher] of [
    ["chromium", chromium],
    ["firefox", firefox],
  ]) {
    const browser = await launcher.launch();
    try {
      for (const dpr of [1, 2]) {
        const page = await browser.newPage({
          deviceScaleFactor: dpr,
          viewport: { width: 1250, height: 760 },
        });
        await page.goto(url);
        await page.waitForFunction(() => globalThis.benchmark);
        const list = page.getByRole("combobox", { name: "Map rows" });
        await page.locator("canvas").click({ position: { x: 50, y: 25 } });
        assert.equal(await list.inputValue(), "1:71");
        await list.focus();
        await list.press("End");
        await page.waitForFunction(
          () => document.querySelector("output").value === "Call at demo.rs:12",
        );
        await page.goBack();
        await page.waitForFunction(
          () => document.querySelector("output").value === "Origin",
        );
        for (const [nodes, edges] of [
          [200, 400],
          [2000, 5000],
        ]) {
          const { paintTimes, frames, ...result } = await page.evaluate(
            ([nodes, edges]) => globalThis.benchmark(nodes, edges),
            [nodes, edges],
          );
          assert.equal(result.transferredDuringInteraction, 0);
          console.log(
            JSON.stringify({
              browser: name,
              version: browser.version(),
              dpr,
              nodes,
              edges,
              clickKeyboardAndBack: true,
              ...result,
              paintP95: p95(paintTimes),
              frameP95: p95(frames),
            }),
          );
        }
        await page.close();
      }
    } finally {
      await browser.close();
    }
  }
} finally {
  server.close();
}
