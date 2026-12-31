import * as path from "node:path";
import ts from "typescript";
import { COMPONENT_EXTENSIONS } from "../components.ts";
import { Refusal } from "./refusal.ts";

// scip-typescript passes this to parseJsonConfigFileContent (dist/src/Svelte.js).
const COMPONENTS: ts.FileExtensionInfo[] = COMPONENT_EXTENSIONS.map((extension) => ({
  extension,
  isMixedContent: true,
  scriptKind: ts.ScriptKind.Deferred,
}));

/** Reads a config with scip-typescript's file extensions. For the native tsconfig path,
 * mirror its loader, including the treatment of a referenced jsconfig. Discovered JavaScript
 * projects use TypeScript's defaults for the original config name. */
export function parseProject(
  config: string,
  rel: string,
  discovered: boolean,
): ts.ParsedCommandLine {
  const read = ts.readConfigFile(config, (file) => ts.sys.readFile(file));
  if (read.error) {
    // The indexer throws here and exits 1, losing every project.
    throw new Refusal("config-invalid", `${rel}: ${flatten(read.error)}`);
  }
  const javascript = path.basename(config) === "jsconfig.json";
  const directory = path.dirname(config);
  if (discovered && javascript) {
    // Use the same typed config parser as tsc. The preliminary read above also
    // rejects malformed JSON that the source-file parser recovers from.
    return ts.parseJsonSourceFileConfigFileContent(
      ts.readJsonConfigFile(config, ts.sys.readFile),
      ts.sys,
      directory,
      undefined,
      config,
      undefined,
      COMPONENTS,
    );
  }
  // readConfigFile types the parsed JSON as `any`; the adapter reads one property of it.
  const raw = read.config as { compilerOptions?: Record<string, unknown> };
  if (raw.compilerOptions !== undefined) {
    raw.compilerOptions = { ...raw.compilerOptions, ...(javascript ? jsconfigDefaults() : {}) };
  }
  return ts.parseJsonConfigFileContent(
    raw,
    ts.sys,
    directory,
    undefined,
    undefined,
    undefined,
    COMPONENTS,
  );
}

// The extensions the compiler loads as program sources under a project's options, as the
// indexer runs it: JavaScript with allowJs, which the indexer turns on when a component is
// selected, and JSON with resolveJsonModule. (TypeScript's own list is not public API.)
export function loadableExtensions(parsed: ts.ParsedCommandLine): string[] {
  const components = COMPONENT_EXTENSIONS.filter((extension) =>
    parsed.fileNames.some((file) => file.endsWith(extension)),
  );
  const extensions = [".ts", ".tsx", ".mts", ".cts"];
  if (parsed.options.allowJs === true || components.length > 0) {
    extensions.push(".js", ".jsx", ".mjs", ".cjs", ...components);
  }
  if (parsed.options.resolveJsonModule === true) extensions.push(".json");
  return extensions;
}

// The defaults scip-typescript merges into a jsconfig.json's compilerOptions, and only when the
// file has a compilerOptions object (dist/src/main.js, `defaultCompilerOptions`).
function jsconfigDefaults(): Record<string, unknown> {
  return {
    allowJs: true,
    maxNodeModuleJsDepth: 2,
    allowSyntheticDefaultImports: true,
    skipLibCheck: true,
    noEmit: true,
  };
}

export function flatten(diagnostic: ts.Diagnostic): string {
  return ts.flattenDiagnosticMessageText(diagnostic.messageText, " ");
}
