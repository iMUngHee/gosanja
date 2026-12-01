// The installed entry point: runs the adapter with the pinned scip-typescript, the one this
// package's lock resolves, and refuses an installation in which the indexer would load another
// TypeScript than the adapter's own.

import { createRequire } from "node:module";
import * as path from "node:path";
import { mismatchedIndexerFile } from "./indexer.ts";
import { run } from "./main.ts";

const require = createRequire(import.meta.url);
const indexerPackage = require.resolve("@sourcegraph/scip-typescript/package.json");
const indexerTypescript = createRequire(indexerPackage).resolve("typescript/package.json");
const ownTypescript = require.resolve("typescript/package.json");
const mismatch = mismatchedIndexerFile(path.dirname(indexerPackage));

if (indexerTypescript !== ownTypescript) {
  process.stderr.write(
    `gosanja-adapter-typescript: the installation is broken: scip-typescript loads ${indexerTypescript}, the adapter ${ownTypescript}; run npm ci in ${path.dirname(path.dirname(import.meta.filename))}\n`,
  );
  process.exitCode = 1;
} else if (mismatch !== undefined) {
  process.stderr.write(
    `gosanja-adapter-typescript: the installed indexer has an unexpected ${mismatch}; run node indexer/pin.ts apply in ${path.resolve(import.meta.dirname, "..")}\n`,
  );
  process.exitCode = 1;
} else {
  process.exitCode = run(process.argv.slice(2), {
    indexer: path.join(path.dirname(indexerPackage), "dist/src/main.js"),
    cwd: process.cwd(),
    stdout: (text) => process.stdout.write(text),
    stderr: (text) => process.stderr.write(text),
  });
}
