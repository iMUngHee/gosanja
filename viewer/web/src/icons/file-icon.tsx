import file from "./material/file.svg";
import folder from "./material/folder.svg";
import openFolder from "./material/folder-open.svg";
import rust from "./material/rust.svg";
import typescript from "./material/typescript.svg";
import javascript from "./material/javascript.svg";
import go from "./material/go.svg";
import json from "./material/json.svg";
import markdown from "./material/markdown.svg";
import toml from "./material/toml.svg";
import css from "./material/css.svg";
import html from "./material/html.svg";
import yaml from "./material/yaml.svg";

const extensions: Readonly<Record<string, string>> = {
  rs: rust,
  ts: typescript,
  tsx: typescript,
  mts: typescript,
  cts: typescript,
  js: javascript,
  jsx: javascript,
  mjs: javascript,
  cjs: javascript,
  go,
  json,
  jsonl: json,
  md: markdown,
  toml,
  css,
  html,
  yaml,
  yml: yaml,
};

const languages = new Map([
  ["rust", rust],
  ["typescript", typescript],
  ["javascript", javascript],
  ["go", go],
]);

export function fileIconSource(
  path: string,
  directory?: boolean,
  expanded?: boolean,
  language?: string,
) {
  const extension = path
    .split("/")
    .at(-1)
    ?.match(/\.([^.]+)$/)?.[1]
    .toLowerCase();
  return directory
    ? expanded
      ? openFolder
      : folder
    : (language && languages.get(language)) ||
        (extension && extensions[extension]) ||
        file;
}

export function FileIcon({
  path,
  directory,
  expanded,
  language,
}: {
  path: string;
  directory?: boolean;
  expanded?: boolean;
  language?: string;
}) {
  const source = fileIconSource(path, directory, expanded, language);
  return <img className="shell-file-icon" alt="" src={source} />;
}
