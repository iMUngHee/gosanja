import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [entry, fixture] = process.argv.slice(2);
const { initSync, admission, Session, BundleDirectory } = await import(
  pathToFileURL(entry)
);
initSync({
  module: await readFile(join(dirname(entry), "gosanja_web_bg.wasm")),
});
const limits = admission();
assert.equal(limits.files.length, 8);
assert.equal(limits.snapshot_bytes, 256 * 1024 * 1024);
assert.equal(limits.table_bytes, 128 * 1024 * 1024);
assert.equal(limits.records, 2_000_000);
const session = new Session();
const source = await readFile(join(dirname(fixture), "src/views.rs"));
const oldLibrary = await readFile(join(dirname(fixture), "src/lib.rs"), "utf8");
const longLine =
  "pub mod views; // " + "x".repeat(280) + " reference-at-the-end";
const library = Buffer.from(oldLibrary.replace("pub mod views;", longLine));
try {
  for (const [index, name] of limits.files.entries()) {
    let bytes = await readFile(join(fixture, name));
    if (name === "files.jsonl") {
      const files = bytes.toString().trim().split("\n").map(JSON.parse);
      const row = files.find((file) => file.path === "src/lib.rs");
      row.bytes = library.length;
      row.sha256 = createHash("sha256").update(library).digest("hex");
      bytes = Buffer.from(
        files.map((file) => JSON.stringify(file)).join("\n") + "\n",
      );
    }
    if (index === 0) session.begin(bytes);
    else session.read_table(name, bytes);
  }
  session.finish();
  const scope = {
    scope: { kind: "directory", path: "src" },
    groups: [],
    hide_tests: false,
  };
  const structure = session.structure({ ...scope, action: { kind: "view" } });
  assert.equal(structure.kind, "view");
  assert.equal(structure.view.scope.path, "src");
  const edge = structure.view.edges.find(
    (row) => !row.incoming && !row.outgoing,
  );
  assert(edge);
  assert.equal(structure.view.call_facts.status, "absent");
  assert.equal(structure.view.call_facts.observed_call_rows, false);
  assert.deepEqual(edge.independent_facts.calls, { shown: 0, hidden: 0 });
  assert.equal(
    edge.reference_kinds.reduce((sum, row) => sum + row.counts.shown, 0),
    edge.counts.shown,
  );
  assert.deepEqual(edge.role_counts, [
    { role: "roleless", counts: edge.counts },
  ]);
  assert.deepEqual(edge.provenance_counts, [
    { provenance: "core:reference-in-body", counts: edge.counts },
  ]);
  const sites = session.structure({
    ...scope,
    hint: structure.view.scope.id,
    action: {
      kind: "sites",
      edge: edge.id,
      from: edge.from,
      to: edge.to,
      offset: 0,
    },
  });
  assert.equal(sites.items.length, edge.counts.shown);
  assert(sites.items.some((item) => item.location.file === "src/lib.rs"));
  assert.deepEqual(sites.items[0].roles, []);
  assert.equal(sites.items[0].provenance, "core:reference-in-body");
  const noReadSites = session.structure({
    ...scope,
    action: {
      kind: "sites",
      edge: edge.id,
      from: edge.from,
      to: edge.to,
      offset: 0,
      role: "read",
    },
  });
  assert.equal(noReadSites.unmatched_by_role, edge.counts.shown);
  assert.equal(noReadSites.counts.shown, 0);
  assert.deepEqual(noReadSites.items, []);
  const scene = session.map({ scope: scope.scope, action: { kind: "scene" } });
  assert.equal(scene.cards.length, 2);
  assert.equal(scene.directions.length, 1);
  const arrow = scene.directions[0];
  assert.equal(arrow.references, edge.counts.shown);
  const neighborhood = (minimum_references) =>
    session.map({
      scope: scope.scope,
      minimum_references,
      action: { kind: "neighborhood", item: arrow.key.from, incoming: false },
    });
  const nearby = neighborhood(1);
  assert.equal(nearby.items, 1);
  assert.equal(nearby.references, arrow.references);
  assert.equal(nearby.outside_references, 0);
  assert.deepEqual(nearby.rows, [arrow]);
  assert.deepEqual(neighborhood(arrow.references + 1), {
    kind: "neighborhood",
    rows: [],
    items: 0,
    references: 0,
    outside_references: 0,
  });
  const evidence = session.map({
    scope: scope.scope,
    action: {
      kind: "dependencies",
      selection: { kind: "direction", direction: arrow.key },
      incoming: true,
      offset: 0,
    },
  });
  assert.equal(evidence.references, arrow.references);
  assert.deepEqual(evidence.roles, [
    { role: undefined, references: arrow.references, unlocated: 0 },
  ]);
  const exact = session.map({
    scope: scope.scope,
    action: {
      kind: "dependencies",
      selection: { kind: "direction", direction: arrow.key },
      incoming: true,
      offset: 0,
      group: evidence.rows[0].key,
    },
  });
  assert.equal(exact.total, arrow.references);
  assert(exact.rows.every((row) => row.location.file === "src/lib.rs"));
  const filtered = session.map({
    scope: scope.scope,
    roles: ["read"],
    action: { kind: "scene" },
  });
  assert.equal(filtered.hidden_role_directions, 1);
  assert.equal(filtered.hidden_directions, 1);
  assert.equal(filtered.directions.length, 0);
  const restored = session.map({
    scope: scope.scope,
    action: {
      kind: "restore-legacy",
      bookmark: {
        scope: scope.scope,
        groups: [],
        from: "path:src/lib.rs",
        to: "path:src/views.rs",
        site: 1,
        role: "roleless",
      },
    },
  });
  assert.deepEqual(restored.direction, arrow.key);
  assert.deepEqual(restored.location, sites.items[1].location);
  assert.throws(
    () =>
      session.structure({
        ...scope,
        action: {
          kind: "sites",
          edge: edge.id,
          from: edge.to,
          to: edge.from,
          offset: 0,
        },
      }),
    { kind: "structure" },
  );
  const page = session.query({
    route: { kind: "overview" },
    offset: 0,
    hide_tests: false,
  });
  assert.deepEqual(
    page.facts.find(({ label }) => label.id === "entities"),
    {
      label: { id: "entities" },
      value: { id: "number", decimal: "13" },
    },
  );
  assert.deepEqual(page.scopes[0].detail, {
    id: "layerSummary",
    base: "present",
    syntax: "absent",
    calls: "absent",
    build: "absent",
  });
  const request = {
    route: { kind: "search", text: "" },
    offset: 0,
    hide_tests: false,
  };
  assert.equal(session.query(request).total, 0);
  assert.throws(
    () => session.query({ ...request, route: { kind: "unrecognized" } }),
    { kind: "request" },
  );
  session.attach_source("src/views.rs", source);
  assert(
    session
      .source_markers(false)
      .rows.some(
        (row) => row.label === "render" && row.location?.kind === "definition",
      ),
  );
  assert.deepEqual(
    session.source_lines("src/lib.rs", library, Uint32Array.of(2)),
    [longLine],
  );
  assert.deepEqual(
    session.source_line_previews("src/lib.rs", library, Uint32Array.of(1, 2, 200))
      .snippets,
    ["", longLine, undefined],
  );
  const changed = Uint8Array.from(library);
  changed[0] ^= 1;
  assert.throws(
    () => session.source_lines("src/lib.rs", changed, Uint32Array.of(0)),
    { kind: "source", message: { id: "sourceDigestMismatch" } },
  );
  assert.throws(
    () => session.source_line_previews("src/lib.rs", changed, Uint32Array.of(0)),
    { kind: "source", message: { id: "sourceDigestMismatch" } },
  );
  assert(
    session
      .source_markers(false)
      .rows.some((row) => row.location?.file === "src/views.rs"),
  );

  const policyFixture = await readFile(
    join(fixture, "../../snapshot-structure-report/example.gj"),
  );
  const directory = new BundleDirectory(
    policyFixture.length,
    policyFixture.subarray(-limits.bundle_end_bytes),
  );
  const archive = directory.read(
    policyFixture.subarray(
      directory.offset(),
      directory.offset() + directory.size(),
    ),
  );
  directory.free();
  try {
    const member = (name) => {
      const entry = archive.member(name);
      if (!entry) return undefined;
      const body = entry.offset + entry.header_size;
      archive.check_header(name, policyFixture.subarray(entry.offset, body));
      const bytes = policyFixture.subarray(body, body + entry.size);
      archive.check_body(name, bytes);
      return bytes;
    };
    const [manifest, ...tables] = limits.report_graph_files;
    const [descriptor, report, policy] = limits.structure_files;
    for (const available of [true, false]) {
      session.begin_reported(member(manifest));
      for (const name of tables) session.read_table(name, member(name));
      session.finish_reported(
        member(descriptor),
        member(report),
        available ? member(policy) : undefined,
      );
      assert.equal(
        session.policy_state().kind,
        available ? "verified" : "unavailable",
      );
      const rootMap = session.map({
        scope: { kind: "snapshot" },
        action: { kind: "scene" },
      });
      assert(rootMap.cards.length);
      assert.equal(rootMap.active_rule !== undefined, available);
      const summary = session.summary({ limit: 4 });
      assert.equal(summary.current.files, 2);
      assert.equal(summary.current.policy !== undefined, available);
      assert.equal(
        summary.current.reference_basis,
        available ? "policy-tests" : "all",
      );
      assert.deepEqual(
        summary.current.group_gaps.map(({ scope }) => scope),
        available
          ? [
              { kind: "policy-module", rule: "rendering", name: "entry" },
              { kind: "policy-module", rule: "rendering", name: "views" },
            ]
          : [{ kind: "directory", path: "src" }],
      );
      if (available) {
        assert.equal(
          summary.current.policy.declarations.items[0].references,
          "3",
        );
        assert.equal(
          summary.current.policy.declarations.items[1].unresolved,
          "0",
        );
        assert.equal(summary.current.policy.undeclared_pairs, 0);
        assert.equal(summary.current.policy.unassigned.total, 0);
        assert.equal(summary.current.policy.first.violation, undefined);
        assert(summary.current.policy.basis.relations.includes("ref"));
      }
      const paired = session.summary_compare(session, { limit: 4 });
      assert.equal(paired.comparison.files.delta, 0);
      assert.equal(paired.comparison.inventory.files_added, 0);
      assert.equal(paired.comparison.inventory.definitions_removed, 0);
    }
  } finally {
    archive.free();
  }

  const replacement = join(fixture, "../../go-flow/expected");
  for (const [index, name] of limits.files.entries()) {
    const bytes = await readFile(join(replacement, name));
    if (index === 0) session.begin(bytes);
    else session.read_table(name, bytes);
  }
  session.finish();
  const reopened = session.structure({
    ...scope,
    scope: { kind: "directory", path: "" },
    action: { kind: "view" },
  });
  assert(reopened.view.nodes.some(({ node }) => node.path === "flow.go"));
  assert(!reopened.view.nodes.some(({ node }) => node.path === "src"));

  const tsFixture = join(dirname(dirname(fixture)), "ts-flow", "expected");
  session.begin(await readFile(join(tsFixture, "manifest.json")));
  for (const name of limits.files.slice(1)) {
    session.read_table(name, await readFile(join(tsFixture, name)));
  }
  session.finish();
  const root = { ...scope, scope: { kind: "directory", path: "" } };
  const ts = session.structure({ ...root, action: { kind: "view" } }).view;
  assert.equal(ts.call_facts.status, "partial");
  assert.equal(ts.call_facts.observed_call_rows, true);
  assert.deepEqual(ts.call_facts.layers, [
    { scope: ".", layer: "syntax", state: "present" },
    { scope: ".", layer: "calls", state: "absent" },
  ]);
  const src = ts.nodes.find(({ node }) => node.path === "src").node.id;
  const packages = ts.nodes.find(({ node }) => node.path === "packages").node
    .id;
  const direction = ts.edges.find(
    ({ from, to }) => from === src && to === packages,
  );
  assert.deepEqual(direction.counts, { shown: 11, hidden: 0 });
  assert.deepEqual(direction.independent_facts.calls, { shown: 2, hidden: 0 });
  assert.deepEqual(
    direction.reference_kinds.map(({ kind, counts }) => ({ kind, counts })),
    [
      { kind: "type", counts: { shown: 1, hidden: 0 } },
      { kind: "constant", counts: { shown: 0, hidden: 0 } },
      { kind: "other", counts: { shown: 10, hidden: 0 } },
    ],
  );
  assert.deepEqual(direction.reference_kinds[0].recorded_kinds, [
    "typescript:class",
  ]);
  assert.deepEqual(
    ts.unmapped_relation_directions.without_references.directions,
    { shown: 0, hidden: 0 },
  );
  const outside = session.structure({
    ...root,
    action: { kind: "external-relations", offset: 0 },
  });
  assert.equal(outside.kind, "external-relations");
  assert.deepEqual(outside.facts, ts.external_relation_facts);
  assert(
    outside.items.some(
      (item) => item.package.name && item.facts.calls.shown > 0,
    ),
  );
} finally {
  session.free();
}
console.log(
  "viewer: generated browser bindings open a snapshot and return typed data/errors",
);
