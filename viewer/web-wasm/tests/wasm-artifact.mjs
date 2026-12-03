import { readFileSync } from "node:fs";

const target = process.argv[3] ?? "gosanja_viewer_web";
for (const line of readFileSync(process.argv[2], "utf8").trim().split("\n")) {
  const message = JSON.parse(line);
  if (message.reason !== "compiler-artifact" || message.target.name !== target) continue;
  const artifact = message.filenames.find((file) => file.endsWith(".wasm"));
  if (artifact) {
    process.stdout.write(artifact);
    process.exit(0);
  }
}
throw new Error("Cargo did not emit the WASM artifact for " + target + ".");
