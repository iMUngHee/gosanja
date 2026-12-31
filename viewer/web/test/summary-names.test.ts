import assert from "node:assert/strict";
import test from "node:test";
import { sharedFolder } from "../src/screens/summary/names.ts";

test("the shared folder of names is the deepest one that leaves a name to each", () => {
  for (const [names, folder] of [
    [["src/a/one.ts", "src/a/two/three.ts"], "src/a/"],
    [["src/a.ts", "src/a/one.ts"], "src/"],
    [["src/a.ts", "lib/a.ts"], ""],
    [["entry", "views"], ""],
    // A module can have any name, also one that looks like a path.
    [["/api", "lib"], ""],
    [["/", "lib"], ""],
    [["/api", "/auth"], ""],
    [["/api/one", "/api/two"], "/api/"],
    [["src/", "src/a"], ""],
    [["one"], ""],
    [[], ""],
  ] as [string[], string][])
    assert.equal(sharedFolder(names), folder, names.join());
});
