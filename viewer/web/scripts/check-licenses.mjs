import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const { packages } = JSON.parse(readFileSync("package-lock.json", "utf8"));
const approved = new Set(["Apache-2.0", "BSD-3-Clause", "ISC", "MIT"]);
const found = new Map();
const runtime = [];
for (const [path, pkg] of Object.entries(packages)) {
  if (!path) continue;
  const buildOnlyMpl =
    pkg.license === "MPL-2.0" &&
    pkg.dev === true &&
    /^node_modules\/lightningcss(?:-[a-z0-9-]+)?$/.test(path);
  // tslib uses 0BSD, a permissive licence with no conditions.
  const tslib0Bsd = path === "node_modules/tslib" && pkg.license === "0BSD";
  if (!approved.has(pkg.license) && !buildOnlyMpl && !tslib0Bsd) {
    throw new Error("Unreviewed license for " + path + ": " + pkg.license);
  }
  found.set(pkg.license, (found.get(pkg.license) ?? 0) + 1);
  // The pinned browser marker is empty and the Vite build rejects it in output.
  const emptyClientMarker =
    path === "node_modules/client-only" &&
    pkg.version === "0.0.1" &&
    pkg.license === "MIT";
  if (!pkg.dev && !emptyClientMarker)
    runtime.push({
      path,
      label:
        path.replace(/^node_modules\//, "") +
        " " +
        pkg.version +
        " (" +
        pkg.license +
        ")",
    });
}
console.log(
  "viewer npm licenses: " +
    Array.from(found)
      .sort()
      .map(([license, count]) => license + " " + count)
      .join(", "),
);

if (process.argv[2] === "--notices") {
  const manifest = process.env.GOSANJA_VIEWER_MANIFEST || "../Cargo.toml";
  const metadata = JSON.parse(
    execFileSync(
      "cargo",
      [
        "metadata",
        "--offline",
        "--locked",
        "--format-version",
        "1",
        "--filter-platform",
        "wasm32-unknown-unknown",
        "--manifest-path",
        manifest,
      ],
      { encoding: "utf8", maxBuffer: 8 * 1024 * 1024 },
    ),
  );
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const hostMacros = new Set(
    metadata.packages
      .filter((pkg) =>
        pkg.targets.some((target) => target.kind.includes("proc-macro")),
      )
      .map((pkg) => pkg.id),
  );
  const entries = new Set(["gosanja-viewer-web", "gosanja-viewer-map-wasm"]);
  const queue = metadata.packages
    .filter((pkg) => entries.has(pkg.name))
    .map((pkg) => pkg.id);
  const seen = new Set();
  for (const id of queue) {
    if (seen.has(id) || hostMacros.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((kind) => kind.kind === null)) queue.push(dep.pkg);
    }
  }
  const rust = metadata.packages
    .filter((pkg) => seen.has(pkg.id) && pkg.source)
    .map((pkg) => ({
      path: dirname(pkg.manifest_path),
      label: pkg.name + " " + pkg.version + " (" + pkg.license + ")",
    }));
  const notices = [...runtime, ...rust]
    .sort((left, right) => left.label.localeCompare(right.label))
    .map(({ path, label }) => {
      const names = readdirSync(path)
        .filter((name) => /^(COPYING|LICENSE|NOTICE)(?:[._-].*)?$/i.test(name))
        .sort();
      if (names.length === 0)
        throw new Error("No license file present for " + label);
      return (
        label +
        "\n" +
        names
          .map((name) => readFileSync(join(path, name), "utf8").trim())
          .join("\n\n")
      );
    });
  const assets = [
    [
      "Pretendard Variable 1.3.9 (OFL-1.1)",
      "src/theme/fonts/Pretendard-OFL.txt",
    ],
    ["JetBrains Mono 2.304 (OFL-1.1)", "src/theme/fonts/JetBrainsMono-OFL.txt"],
    ["Material Icon Theme 5.41.0 (MIT)", "src/icons/material/LICENSE.txt"],
  ];
  for (const [label, path] of assets) {
    notices.push(label + "\n" + readFileSync(path, "utf8").trim());
  }
  writeFileSync(
    "dist/THIRD-PARTY-NOTICES.txt",
    notices.join("\n\n" + "-".repeat(60) + "\n\n") + "\n",
  );
  console.log(
    "viewer bundled notices: " +
      runtime.length +
      " npm and " +
      rust.length +
      " Rust packages",
  );
}
