import type { MapKey, MapReply } from "../../bindings/gosanja_web.js";
import type { CompoundMapInput } from "../../bindings/gosanja_map.js";

type Scene = Extract<MapReply, { kind: "scene" }>;
type InputCard = CompoundMapInput["items"][number];
type InputDirection = CompoundMapInput["directions"][number];

export function mapItemTitle(key: MapKey): string {
  if (key.kind === "definition") return key.token;
  return key.kind === "policy-module"
    ? key.name
    : key.path.split("/").at(-1) || key.path;
}

/** The shortest end of each file's path that no other file in the same frame has. */
export function fileLabels(scene?: Scene) {
  const labels = new Map<string, string>();
  if (!scene) return labels;
  const open = scene.definition_file?.path;
  const frames = new Map<string, Set<string>>();
  for (const { key, parent, definition } of scene.cards) {
    const path = key.kind === "file" ? key.path : definition?.location.file;
    if (!path || path === open) continue;
    // A definition map has the files around the open one side by side.
    const frame = open === undefined && parent ? JSON.stringify(parent) : "";
    const paths = frames.get(frame) ?? new Set();
    frames.set(frame, paths.add(path));
  }
  for (const paths of frames.values()) {
    const ends = new Map<string, number>();
    for (const path of paths)
      for (const end of pathEnds(path)) ends.set(end, (ends.get(end) ?? 0) + 1);
    for (const path of paths)
      labels.set(
        path,
        pathEnds(path).find((end) => ends.get(end) === 1) ?? path,
      );
  }
  return labels;
}

/** The ends of a path at its separators, shortest first. */
function pathEnds(path: string): string[] {
  const parts = path.split("/");
  return parts.map((_, index) => parts.slice(index).join("/")).reverse();
}

export function compoundGraph(
  scene?: Scene,
  labels?: ReadonlyMap<string, string>,
) {
  const items: InputCard[] = [];
  const directions: InputDirection[] = [];
  const ids = new Map<string, number>();
  if (!scene) return { items, directions, ids };
  for (const [id, card] of scene.cards.entries())
    ids.set(JSON.stringify(card.key), id);
  for (const [id, card] of scene.cards.entries()) {
    const key = card.key;
    items.push({
      id,
      parent: card.parent ? ids.get(JSON.stringify(card.parent)) : undefined,
      container: card.expanded,
      label:
        card.definition?.name ??
        (key.kind === "file" ? labels?.get(key.path) : undefined) ??
        mapItemTitle(key),
      kind:
        key.kind === "file"
          ? "file"
          : key.kind === "definition"
            ? (card.definition?.raw_kind ?? "definition")
            : key.kind === "policy-module"
              ? "module"
              : "folder",
      ...card.counts,
    });
  }
  for (const [id, direction] of scene.directions.entries()) {
    const from = ids.get(JSON.stringify(direction.key.from));
    const to = ids.get(JSON.stringify(direction.key.to));
    if (from !== undefined && to !== undefined)
      directions.push({
        id,
        from,
        to,
        count: direction.references,
        style_group:
          direction.policy?.verdict === "violation"
            ? 1
            : direction.policy?.verdict === "test-only"
              ? 2
              : direction.policy?.verdict === "allowed"
                ? 3
                : direction.policy?.verdict === "held"
                  ? 4
                  : 0,
      });
  }
  return { items, directions, ids };
}
