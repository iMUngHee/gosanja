// Recreate the changed files from the pinned archive before touching the npm installation.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdtempSync, readFileSync, renameSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { mismatchedIndexerFile } from "../src/indexer.ts";
import pin from "./pin.json" with { type: "json" };
import lock from "../package-lock.json" with { type: "json" };

const entry = lock.packages["node_modules/@sourcegraph/scip-typescript"];

function command(exe: string, args: string[], cwd: string): void {
  const child = spawnSync(exe, args, { cwd, stdio: "inherit" });
  if (child.error !== undefined) throw child.error;
  if (child.status !== 0) throw new Error(`${exe} failed (${child.status ?? child.signal})`);
}

function verify(directory: string): void {
  const file = mismatchedIndexerFile(directory);
  if (file !== undefined) throw new Error(`${file} does not match the patched pin`);
}

function apply(packageDirectory: string): void {
  const installed = JSON.parse(readFileSync(join(packageDirectory, "package.json"), "utf8"));
  if (
    installed.version !== pin.upstream ||
    entry.version !== pin.upstream ||
    entry.integrity !== pin.integrity
  ) {
    throw new Error("the installation and npm lock must match the upstream pin");
  }

  const work = mkdtempSync(join(tmpdir(), "gosanja-indexer-"));
  try {
    command("npm", ["pack", "--offline", "--ignore-scripts", "--silent", entry.resolved], work);
    const archive = join(work, `sourcegraph-scip-typescript-${pin.upstream}.tgz`);
    const integrity =
      "sha512-" + createHash("sha512").update(readFileSync(archive)).digest("base64");
    if (integrity !== pin.integrity) throw new Error("the upstream tarball checksum differs");

    command("tar", ["-xzf", archive], work);
    const patched = join(work, "package");
    for (const patch of pin.patches) {
      command(
        "git",
        ["apply", "--whitespace=nowarn", join(import.meta.dirname, "patches", patch)],
        patched,
      );
    }
    verify(patched);

    // Copy across file systems first. A concurrent reader sees a whole old or new file.
    const staging = mkdtempSync(join(packageDirectory, ".gosanja-"));
    try {
      for (const [ordinal, file] of Object.keys(pin.files).entries()) {
        const replacement = join(staging, String(ordinal));
        copyFileSync(join(patched, file), replacement);
        renameSync(replacement, join(packageDirectory, file));
      }
      verify(packageDirectory);
    } finally {
      rmSync(staging, { recursive: true, force: true });
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

try {
  const args = process.argv.slice(2);
  if (args.length !== 1 || (args[0] !== "apply" && args[0] !== "check")) {
    throw new Error("usage: node indexer/pin.ts apply|check");
  }
  const packageDirectory = dirname(
    createRequire(import.meta.url).resolve("@sourcegraph/scip-typescript/package.json"),
  );
  if (args[0] === "apply") apply(packageDirectory);
  else verify(packageDirectory);
  console.log(`scip-typescript ${pin.version}: patched files verified`);
} catch (error) {
  console.error(`scip-typescript pin: ${String(error)}`);
  process.exitCode = 1;
}
