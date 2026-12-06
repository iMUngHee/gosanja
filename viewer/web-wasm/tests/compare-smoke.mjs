import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [entry, fixture] = process.argv.slice(2);
const { initSync, admission, BundleDirectory, CompareSession } = await import(pathToFileURL(entry));
initSync({ module: await readFile(join(dirname(entry), "gosanja_web_bg.wasm")) });
const compare = new CompareSession();
try {
  const overview = { route: { kind: "overview" } };
  assert.throws(() => compare.query(overview), { kind: "comparison" });
  assert.throws(() => compare.read("old", "files.jsonl", new Uint8Array()), { kind: "comparison" });
  for (const [role, folder] of [
    ["old", join(fixture, "old", "expected")],
    ["new", join(fixture, "new", "expected")],
    ["diff", join(fixture, "expected")],
  ]) {
    const files = role === "diff" ? CompareSession.diff_files() : admission().files;
    for (const name of files) compare.read(role, name, await readFile(join(folder, name)));
  }
  compare.finish();
  const view = compare.query(overview);
  assert.equal(view.kind, "overview");
  assert.deepEqual(view.overview.selected, { added: 12, removed: 7, changed: 4, rekeyed: 2 });
  assert.throws(() => compare.query({ route: { kind: "sites", side: "old", from: 2 ** 32 - 1, to: 0 } }), { kind: "request" });
  assert.equal(compare.has_file("old", "src/lib.rs"), true);

  const rows = async (file, side = "old") => (await readFile(
    join(fixture, side, "expected", file), "utf8",
  )).trimEnd().split("\n").map((row) => JSON.parse(row));
  const entities = await rows("entities.jsonl");
  const files = await rows("files.jsonl");
  const makeAnchor = (entity) => {
    const { file: path, name, body } = entity.def;
    const file = files.find((entry) => entry.path === path);
    return { definition_key: entity.key, path, name, body,
      file_bytes: file.bytes, file_sha256: file.sha256 };
  };
  const definition = entities.find((row) => row.name === "callee");
  const anchor = makeAnchor(definition);
  assert.equal(compare.verify_evidence_anchor("old", definition.key, anchor, "definition"), true);
  assert.equal(compare.verify_evidence_anchor("old", definition.key), true);
  assert.equal(compare.verify_evidence_anchor("old", "absent", anchor, "definition"), false);
  assert.equal(compare.verify_evidence_anchor("old", "absent"), false);
  assert.equal(compare.verify_evidence_anchor("new", definition.key, anchor, "definition"), false);
  assert.equal(compare.verify_evidence_anchor("old", definition.key, anchor, "whole_file"), false);
  for (const changed of [
    { definition_key: "absent" },
    { name: [0, 0, 0, 1] },
    { body: undefined },
    { file_bytes: anchor.file_bytes + 1 },
    { file_sha256: "0".repeat(64) },
    { path: "src/main.rs" },
  ]) {
    assert.equal(compare.verify_evidence_anchor("old", definition.key, { ...anchor, ...changed }, "definition"), false);
  }
  const member = entities.find((row) => row.member_of && row.def.file === "src/bin/tool.rs");
  const whole = makeAnchor(member);
  assert.equal(compare.verify_evidence_anchor("old", member.member_of, whole, "whole_file"), true);
  assert.equal(compare.verify_evidence_anchor("old", definition.key, whole, "whole_file"), false);
  assert.equal(compare.verify_evidence_anchor("old", member.member_of, whole, "definition"), false);

  const exterior = new Set((await rows("externals.jsonl")).map((row) => row.key));
  const relation = (await rows("relations.jsonl")).find(
    (row) => row.rel === "ref" && exterior.has(row.to) && row.sites.length > 1,
  );
  const [path, ...range] = relation.sites[1];
  const site = { side: "old", from: relation.from, to: relation.to, roles: relation.roles, path, range };
  assert.equal(compare.verify_reference_site(site), true);
  for (const changed of [
    { side: "new" },
    { from: definition.key },
    { to: definition.key },
    { roles: ["test"] },
    { path: "src/main.rs" },
    { range: [0, 0, 0, 1] },
  ]) assert.equal(compare.verify_reference_site({ ...site, ...changed }), false);

  const moduleEdges = compare.query({ route: { kind: "edges" } }).page.items;
  for (const side of ["old", "new"]) {
    const positions = (await rows("relations.jsonl", side))
      .filter((row) => row.rel === "ref")
      .flatMap(({ from, to, roles, sites }) => sites.map(([path, ...range]) => ({
        side, from, to, roles: [...(roles ?? [])].sort(), path, range,
      })));
    assert.equal(compare.reference_site_count(side), positions.length);
    for (const [ordinal, position] of positions.entries()) {
      assert.equal(compare.reference_site_ordinal(position), ordinal);
    }
    assert.equal(compare.reference_site_ordinal({ ...site, side, from: "absent" }), undefined);
    for (const { from, to } of moduleEdges) {
      const direction = compare.query({ route: { kind: "sites", side, from, to } });
      for (const { ordinal, test, counterpart_from, retained, ...position } of direction.page.items) {
        assert.deepEqual(position, positions[ordinal]);
      }
    }
  }

  const source = await readFile(join(fixture, "old", "src", "lib.rs"));
  assert.ok(compare.verify_source("old", "src/lib.rs", source, {}).recorded_lines > 0);
  source[0] ^= 1;
  assert.throws(() => compare.verify_source("old", "src/lib.rs", source, {}), {
    kind: "source",
    message: { id: "sourceDigestMismatch" },
  });
} finally {
  compare.free();
}
console.log("viewer: comparison bindings verify source, anchor scope, and exact reference sites");

const bundle = await readFile(join(fixture, "..", "comparison-bundle", "example.gj"));
const limits = admission();
const directory = new BundleDirectory(bundle.length, bundle.subarray(-limits.bundle_end_bytes));
const archive = directory.read_comparison(bundle.subarray(directory.offset(), directory.offset() + directory.size()));
directory.free();
const read = (name) => {
  const member = archive.member(name);
  if (!member) return undefined;
  const start = member.offset + member.header_size;
  archive.check_header(name, bundle.subarray(member.offset, start));
  const body = bundle.subarray(start, start + member.size);
  archive.check_body(name, body);
  return body;
};
const declaration = read("comparison.json");
const checked = new CompareSession();
const mismatched = new CompareSession();
const mismatchedSnapshot = new CompareSession();
try {
  checked.begin_bundle(declaration);
  const changed = JSON.parse(new TextDecoder().decode(declaration));
  const unexpectedId = "sha256:" + "0".repeat(64);
  const descriptor = (field) =>
    new TextEncoder().encode(JSON.stringify({ ...changed, [field]: unexpectedId }) + "\n");
  mismatched.begin_bundle(descriptor("diff-id"));
  mismatchedSnapshot.begin_bundle(descriptor("old-snapshot-id"));

  for (const side of ["old", "new"]) {
    for (const file of limits.report_graph_files) {
      const body = read(side + "-" + file);
      checked.read(side, file, body);
      mismatched.read(side, file, body);
      if (side === "old") mismatchedSnapshot.read(side, file, body);
    }
    const attachment = limits.structure_files.map((file) => read(side + "-" + file));
    checked.finish_bundle_side(side, ...attachment);
    mismatched.finish_bundle_side(side, ...attachment);
    if (side === "old") {
      assert.throws(() => mismatchedSnapshot.finish_bundle_side(side, ...attachment), {
        kind: "bundle",
        diagnostic: "old snapshot-id does not match comparison.json",
      });
    }
  }
  for (const file of CompareSession.diff_files()) {
    const body = read("diff-" + file);
    checked.read("diff", file, body);
    mismatched.read("diff", file, body);
  }
  checked.finish();
  assert.throws(() => mismatched.finish(), { kind: "bundle", diagnostic: "diff-id does not match comparison.json" });
  assert.deepEqual(
    checked.query({ route: { kind: "overview" } }).overview.selected,
    { added: 12, removed: 7, changed: 2, rekeyed: 2 },
  );
  const scope = { kind: "directory", path: "src" };
  const map = checked.paired_map({ scope });
  assert.deepEqual(map.item_counts, { previous: 4, current: 4, added: 0, removed: 0, changed: 3, sites_moved: 0 });
  assert.deepEqual(map.direction_counts, { previous: 3, current: 3, added: 0, removed: 0, changed: 3, sites_moved: 0 });
  const [{ key: direction, current }] = map.directions;
  const evidence = checked.paired_direction_evidence({
    map: { scope },
    side: "new",
    direction,
    grouping: "depending-file",
  }).evidence;
  assert.equal(evidence.kind, "value");
  assert.equal(evidence.value.kind, "dependencies");
  assert.equal(evidence.value.references, current.value);
  const old = checked.bundled_sources("old", read("old-sources.json")).files;
  const newer = checked.bundled_sources("new", read("new-sources.json")).files;
  assert.equal(archive.source_names().length, 8);
  const anchor = checked.bundled_source("old", "src/main.rs");
  assert.equal(anchor.name, checked.bundled_source("new", "src/main.rs").name);
  for (const [side, members] of [["old", old], ["new", newer]]) {
    assert.ok(members.some((member) => member.name === anchor.name));
    assert.ok(checked.verify_source(side, "src/main.rs", read(anchor.name), {}).recorded_lines > 0);
  }
} finally {
  checked.free();
  mismatched.free();
  mismatchedSnapshot.free();
  archive.free();
}
console.log("viewer: CLI comparison bundle checks graph and diff IDs and verifies a shared original on both sides");

const single = join(fixture, "..", "rust-basic", "expected");
const graph = await Promise.all(limits.report_graph_files.map((name) => readFile(join(single, name))));
for (const incompatible of [false, true]) {
  const paired = new CompareSession();
  try {
    paired.begin_pair();
    for (const side of ["old", "new"]) {
      for (const [index, name] of limits.report_graph_files.entries()) {
        let bytes = graph[index];
        if (incompatible && side === "old" && name === "manifest.json") {
          const manifest = JSON.parse(bytes);
          manifest.tool.version += "-incompatible";
          bytes = Buffer.from(JSON.stringify(manifest));
        }
        paired.read(side, name, bytes);
      }
      paired.finish_bundle_side(side);
    }
    paired.finish_pair();
    const map = paired.paired_map({ scope: { kind: "snapshot" } });
    assert.ok(map.item_counts.previous > 0);
    assert.equal(map.item_counts.previous, map.item_counts.current);
    assert.equal(map.item_issues.some(({ kind }) => kind === "tool"), incompatible);
    assert.equal(map.cycle_issues.some(({ kind }) => kind === "tool"), incompatible);
    assert.deepEqual(map.cycle_test_basis, ["includes-tests", "includes-tests"]);
    assert.equal(map.tools_match, !incompatible);
    assert.equal(map.layers_match, true);
    assert.equal(map.direction_counts.changed, incompatible ? undefined : 0);
    assert.equal(map.direction_counts.sites_moved, incompatible ? undefined : 0);
    assert.ok(map.items.every(({ change }) => change === (incompatible ? undefined : "retained")));
    assert.throws(() => paired.query({ route: { kind: "overview" } }), { kind: "request" });
  } finally {
    paired.free();
  }
}
console.log("viewer: paired map groups the counted sites and preserves observations for incompatible producers");
