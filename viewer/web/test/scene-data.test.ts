import assert from "node:assert/strict";
import test from "node:test";
import { compoundGraph, fileLabels } from "../src/map/scene-data.ts";

type Scene = NonNullable<Parameters<typeof fileLabels>[0]>;
type Card = Pick<Scene["cards"][number], "key" | "parent">;

const file = (path: string, parent?: string): Card => ({
  key: { kind: "file", path },
  ...(parent && { parent: { kind: "directory", path: parent } }),
});
const scene = (cards: Card[], fields: Partial<Scene> = {}) =>
  ({ cards, directions: [], ...fields }) as unknown as Scene;
const labels = (value: Scene) =>
  compoundGraph(value, fileLabels(value)).items.map(({ label }) => label);

test("files of one name in a flat map carry the shortest path that tells them apart", () => {
  assert.deepEqual(
    labels(
      scene([
        file("index.ts"),
        file("src/context.ts"),
        file("src/helper/index.ts"),
        file("src/jsx/dom/index.ts"),
        file("src/jsx/index.ts"),
        file("src/middleware/jsx/index.ts"),
      ]),
    ),
    [
      "index.ts",
      "context.ts",
      "helper/index.ts",
      "dom/index.ts",
      "src/jsx/index.ts",
      "middleware/jsx/index.ts",
    ],
  );
});

test("a frame already tells files of one name apart", () => {
  assert.deepEqual(
    labels(scene([file("a/index.ts", "a"), file("b/index.ts", "b")])),
    ["index.ts", "index.ts"],
  );
});

test("a definition map names the files around the open one", () => {
  const within = (path: string) =>
    ({
      key: { kind: "definition", token: path },
      parent: { kind: "file", path },
      definition: { location: { file: path } },
    }) as Card;
  const open = scene(
    ["a/lib.rs", "b/lib.rs", "c/lib.rs"].flatMap((path) => [
      file(path),
      within(path),
    ]),
    { definition_file: { path: "c/lib.rs" } } as Partial<Scene>,
  );
  assert.deepEqual(
    [...fileLabels(open)],
    [
      ["a/lib.rs", "a/lib.rs"],
      ["b/lib.rs", "b/lib.rs"],
    ],
  );
});
