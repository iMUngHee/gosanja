import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { createServer } from "node:http";
import { dirname, extname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const fixtures =
  process.env.GOSANJA_FIXTURES || resolve(here, "../../../fixtures");
const benchmark = process.env.GOSANJA_BENCHMARK;
const corpus = process.env.GOSANJA_STRUCTURE_CORPUS;
const appPort = Number(process.env.GOSANJA_APP_PORT ?? 4217);
const fixturePort = Number(process.env.GOSANJA_FIXTURE_PORT ?? 4218);
const appOrigin = "http://127.0.0.1:" + appPort;
const fixtureOrigin = "http://127.0.0.1:" + fixturePort;
const policy = [
  "default-src 'none'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "worker-src 'self'",
  "style-src 'self' 'sha256-38RhXrc7EdReTKsOm23ZPOCUgniTUUcjky8QOOrQx6o=' 'sha256-gYiS/BvZvRcK27JIXTuwhZ3hs2+VJ1X+2gUlE+farlg='",
  "img-src 'self'",
  "font-src 'self'",
  "connect-src 'self' " + fixtureOrigin,
  "base-uri 'none'",
].join("; ");
const mime = {
  ".css": "text/css",
  ".html": "text/html",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".json": "application/json",
  ".jsonl": "application/jsonl",
  ".gj": "application/octet-stream",
};

function serve(port, cors) {
  return createServer(async (request, response) => {
    try {
      const path = new URL(request.url, appOrigin).pathname;
      response.setHeader("Content-Security-Policy", policy);
      response.setHeader("Cache-Control", "no-store");
      if (cors && !path.startsWith("/denied/"))
        response.setHeader("Access-Control-Allow-Origin", appOrigin);
      if (path === "/health") return response.end("ready");
      let dir;
      let file;
      if (path.startsWith("/viewer/") && !cors) {
        dir = resolve(here, "../dist");
        file = path.slice("/viewer/".length) || "index.html";
      } else if (path === "/bundle/example.gj") {
        dir = resolve(fixtures, "snapshot-bundle");
        file = "example.gj";
      } else {
        const match =
          /^\/(snap|denied|slow)\/([a-z0-9-]+)\/([a-z.]+|structure-report\.json|source-[0-9a-f]{64})$/.exec(
            path,
          );
        if (!match) {
          response.writeHead(404).end();
          return;
        }
        const [, area, fixture, name] = match;
        if (fixture === "benchmark" && benchmark) dir = benchmark;
        else if (
          corpus &&
          (fixture === "structure-rust" || fixture === "structure-typescript")
        )
          dir = resolve(corpus, fixture.slice("structure-".length), "snapshot");
        else dir = resolve(fixtures, fixture, "expected");
        file = name;
        if (area === "slow")
          await new Promise((ready) => setTimeout(ready, 1_200));
      }
      const absolute = resolve(dir, file);
      if (
        !absolute.startsWith(resolve(dir) + sep) ||
        !(await stat(absolute)).isFile()
      ) {
        response.writeHead(404).end();
        return;
      }
      response.setHeader(
        "Content-Type",
        mime[extname(absolute)] || "application/octet-stream",
      );
      createReadStream(absolute)
        .on("error", () => response.destroy())
        .pipe(response);
    } catch {
      response.writeHead(404).end();
    }
  }).listen(port, "127.0.0.1");
}

serve(fixturePort, true);
serve(appPort, false);
