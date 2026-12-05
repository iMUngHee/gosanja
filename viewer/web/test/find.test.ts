import assert from "node:assert/strict";
import test from "node:test";
import type { Row } from "../bindings/gosanja_web.js";
import type { Send } from "../src/data/browser-worker.ts";
import { projectSearch } from "../src/data/find.ts";

test("search keeps equally matched definitions from test paths below production", async () => {
  const definitions: Row[] = [
    {
      label: "project_name",
      provenance: [],
      location: { file: "src/project.rs", line: 3 },
    },
    {
      label: "project",
      provenance: [],
      location: { file: "tests/run.rs", line: 0 },
    },
    {
      label: "Project",
      provenance: [],
      location: { file: "src/project.rs", line: 0 },
    },
    {
      label: "project",
      provenance: [],
      location: { file: "src/witness.rs", line: 0 },
    },
  ];
  const send: Send = async (command) => {
    assert.equal(command.kind, "query");
    const { route, hide_tests } = command.query;
    const paths = ["tests/run.rs", "src/project.rs"];
    if (!hide_tests) paths.push("src/witness.rs");
    const rows: Row[] =
      route.kind === "search"
        ? definitions.filter(
            (row) =>
              typeof row.label === "string" && row.label.includes(route.text),
          )
        : paths.map((path) => ({
            label: path,
            provenance: [],
            route: { kind: "file", path },
          }));
    return {
      kind: "result",
      view: {
        title: "project",
        rows,
        facts: [],
        scopes: [],
        links: [],
        breadcrumb: [],
      },
    };
  };
  const result = await projectSearch(send)("proj");
  assert.equal(result.total, 5);
  assert.equal(result.rows[0], definitions[2]);
  assert.deepEqual(result.rows.slice(1, 3), [definitions[3], definitions[1]]);
});
