import { defineConfig } from "@playwright/test";
import { createServer } from "node:net";
import { once } from "node:events";

if (!process.env.GOSANJA_APP_PORT || !process.env.GOSANJA_FIXTURE_PORT) {
  const listeners = [createServer(), createServer()];
  try {
    await Promise.all(
      listeners.map((listener) => {
        listener.listen(0, "127.0.0.1");
        return once(listener, "listening");
      }),
    );
    const ports = listeners.map((listener) => {
      const address = listener.address();
      if (!address || typeof address === "string")
        throw new Error("No loopback port");
      return String(address.port);
    });
    process.env.GOSANJA_APP_PORT = ports[0];
    process.env.GOSANJA_FIXTURE_PORT = ports[1];
  } finally {
    for (const listener of listeners) listener.close();
  }
}
const baseURL = "http://127.0.0.1:" + process.env.GOSANJA_APP_PORT;

export default defineConfig({
  testDir: ".",
  testMatch: [
    "browser.spec.ts",
    "structure.spec.ts",
    "gap-help.spec.ts",
    "definition-map.spec.ts",
    "compare.spec.ts",
    "shell.spec.ts",
  ],
  workers: 1,
  timeout: 35_000,
  use: { baseURL, browserName: "chromium" },
  webServer: {
    command: "node test/serve.mjs",
    cwd: new URL("..", import.meta.url).pathname,
    url: baseURL + "/health",
    reuseExistingServer: false,
  },
});
