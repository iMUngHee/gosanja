import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [entry, fixture] = process.argv.slice(2);
const { initSync, admission, CompareSession } = await import(pathToFileURL(entry));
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
