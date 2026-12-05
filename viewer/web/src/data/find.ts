import type { Row, Route } from "../../bindings/gosanja_web.js";
import type { Send } from "./browser-worker.ts";

export type SearchMatches = { rows: Row[]; total: number };
const resultLimit = 24;
// Older snapshots may lack test facts. Use conventional test paths only to
// break search ties, independently of the snapshot's evidence filter.
const testPath =
  /(?:^|\/)(?:tests|__tests__)(?:\/|$)|(?:^|\/)tests\.rs$|(?:\.test|\.spec|_test)\.[^/]+$/;

export function projectSearch(send: Send) {
  const query = async (route: Route, offset = 0, hideTests = false) => {
    const reply = await send({
      kind: "query",
      query: { route, offset, target: undefined, hide_tests: hideTests },
    });
    if (reply.kind === "result") return reply.view;
  };

  async function listFiles(hideTests: boolean) {
    let offset: number | undefined = 0;
    const files: Row[] = [];
    while (offset !== undefined) {
      const page = await query({ kind: "flat-files" }, offset, hideTests);
      if (!page) break;
      files.push(...page.rows.filter(({ route }) => route?.kind === "file"));
      offset = page.next;
    }
    return files;
  }

  let index: Promise<{ files: Row[]; production: Set<string> }> | undefined;
  return async (text: string, signal?: AbortSignal): Promise<SearchMatches> => {
    index ??= Promise.all([listFiles(false), listFiles(true)])
      .then(([files, filtered]) => ({
        files,
        production: new Set(
          filtered.flatMap(({ route }) =>
            route?.kind === "file" ? [route.path] : [],
          ),
        ),
      }))
      .catch((error: unknown) => {
        index = undefined;
        throw error;
      });
    const name = text.toLowerCase();
    const symbols = new Set<Row | string>();
    const definitions: Row[] = [];
    function accept(row: Row) {
      const id = row.route?.kind === "entity" ? row.route.key : row;
      if (symbols.has(id)) return;
      symbols.add(id);
      definitions.push(row);
    }
    async function collect(needle: string, matches: (row: Row) => boolean) {
      let offset: number | undefined = 0;
      while (offset !== undefined) {
        signal?.throwIfAborted();
        const page = await query({ kind: "search", text: needle }, offset);
        if (!page) break;
        for (const row of page.rows) if (matches(row)) accept(row);
        offset = page.next;
      }
    }
    // The model's existing search preserves case. Query both cases of one
    // character before matching the folded names here, and keep key matches
    // from the full query even when the displayed name differs.
    const character = Array.from(text)[0] ?? "";
    const candidates = new Set([
      character.toLowerCase(),
      character.toUpperCase(),
    ]);
    const [{ files, production }] = await Promise.all([
      index,
      collect(text, () => true),
      ...[...candidates]
        .filter((needle) => needle !== text)
        .map((needle) =>
          collect(
            needle,
            (row) =>
              typeof row.label === "string" &&
              row.label.toLowerCase().includes(name),
          ),
        ),
    ]);
    const rank = (row: Row): [number, number, number, string, string] => {
      const file = row.route?.kind === "file" ? row.route.path : undefined;
      const path = file ?? row.location?.file;
      const label = file
        ? file.slice(file.lastIndexOf("/") + 1)
        : typeof row.label === "string"
          ? row.label
          : "";
      const folded = label.toLowerCase();
      const fit =
        folded === name
          ? 0
          : folded.startsWith(name)
            ? 1
            : folded.includes(name)
              ? 2
              : 3;
      const placement =
        path === undefined
          ? 2
          : Number(!production.has(path) || testPath.test(path));
      return [fit, folded.length, placement, folded, path ?? ""];
    };
    const compare = (left: Row, right: Row) => {
      const a = rank(left);
      const b = rank(right);
      return (
        a[0] - b[0] ||
        a[1] - b[1] ||
        a[2] - b[2] ||
        (a[3] < b[3] ? -1 : a[3] > b[3] ? 1 : 0) ||
        (a[4] < b[4] ? -1 : a[4] > b[4] ? 1 : 0)
      );
    };
    signal?.throwIfAborted();
    const matchingFiles = files.filter(
      ({ route }) =>
        route?.kind === "file" && route.path.toLowerCase().includes(name),
    );
    return {
      rows: [...definitions, ...matchingFiles]
        .sort(compare)
        .slice(0, resultLimit),
      total: definitions.length + matchingFiles.length,
    };
  };
}
