import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { basename, dirname, join, resolve } from "node:path";

const [, , root, inventoryPath, adapterRoot] = process.argv;
const require = createRequire(join(adapterRoot, "package.json"));
const ts = require("typescript");
const files = JSON.parse(readFileSync(inventoryPath, "utf8"));
if (!Array.isArray(files) || files.length === 0)
  throw new Error("self-check: empty viewer web source inventory");

const config = ts.readConfigFile(join(root, "tsconfig.json"), ts.sys.readFile);
if (config.error)
  throw new Error(
    ts.flattenDiagnosticMessageText(config.error.messageText, "\n"),
  );
const { options } = ts.parseJsonConfigFileContent(config.config, ts.sys, root);
const bindings = join(root, "bindings");
const snapshotWorker = "src/data/worker.ts";
const compareWorker = "src/data/compare/worker.ts";
const dataOwners = new Set([snapshotWorker, compareWorker]);
const mapOwners = new Set([
  "src/map/structure-map.tsx",
  "src/map/compare-map.tsx",
]);
const workerEntries = new Set(
  [snapshotWorker, compareWorker].map((file) => join(root, file)),
);

for (const file of files) {
  const fileName = join(root, file);
  const { outputText } = ts.transpileModule(readFileSync(fileName, "utf8"), {
    fileName,
    compilerOptions: options,
  });
  // Type-only imports are erased. Check the remaining module specifiers, including
  // side-effect imports and dynamic imports, against the generated binding paths.
  for (const { fileName: specifier } of ts.preProcessFile(
    outputText,
    true,
    true,
  ).importedFiles) {
    const name = specifier.split(/[?#]/, 1)[0];
    const module = ts.resolveModuleName(
      name,
      fileName,
      options,
      ts.sys,
    ).resolvedModule;
    const target =
      module?.resolvedFileName ??
      (name.startsWith("/")
        ? join(root, name)
        : resolve(dirname(fileName), name));
    const binding =
      dirname(target) === bindings
        ? /^gosanja_(web|map)[._]/.exec(basename(target))?.[1]
        : undefined;
    if (binding && !(binding === "web" ? dataOwners : mapOwners).has(file)) {
      console.error(
        `self-check: runtime WASM binding import: ${file} → ${specifier}`,
      );
      process.exitCode = 1;
    }
    if (
      workerEntries.has(target) &&
      !(file === snapshotWorker && target === join(root, compareWorker))
    ) {
      console.error(
        `self-check: worker implementation import: ${file} → ${specifier}`,
      );
      process.exitCode = 1;
    }
  }
}

if (!process.exitCode)
  console.log(
    "viewer runtime WASM and worker implementation imports have allowed owners",
  );
