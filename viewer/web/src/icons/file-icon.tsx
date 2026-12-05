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

export function FileIcon({
  path,
  directory,
  expanded,
}: {
  path: string;
  directory?: boolean;
  expanded?: boolean;
}) {
  const extension = path
    .split("/")
    .at(-1)
    ?.match(/\.([^.]+)$/)?.[1]
    .toLowerCase();
  const source = directory
    ? expanded
      ? openFolder
      : folder
    : (extension && extensions[extension]) || file;
  return <img className="shell-file-icon" alt="" src={source} />;
}
