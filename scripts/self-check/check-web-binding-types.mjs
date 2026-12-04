import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { basename, dirname, join, resolve } from "node:path";

const [, , root, reportPath, adapterRoot] = process.argv;
const require = createRequire(join(adapterRoot, "package.json"));
const ts = require("typescript");
const report = JSON.parse(readFileSync(reportPath, "utf8"));
const files = report.modules.find(
  (module) => module.name === "web-shared",
)?.files;
if (!files?.length)
  throw new Error("self-check: web-shared has no indexed files");

const config = ts.readConfigFile(join(root, "tsconfig.json"), ts.sys.readFile);
if (config.error)
  throw new Error(
    ts.flattenDiagnosticMessageText(config.error.messageText, "\n"),
  );
const { options } = ts.parseJsonConfigFileContent(config.config, ts.sys, root);
const bindings = join(root, "bindings");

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
    if (
      dirname(target) === bindings &&
      /^gosanja_(web|map)[._]/.test(basename(target))
    ) {
      console.error(
        `self-check: runtime WASM binding import in web-shared: ${file} → ${specifier}`,
      );
      process.exitCode = 1;
    }
  }
}

if (!process.exitCode)
  console.log("web-shared WASM binding imports are type-only");
