import type { MapKey, MapReply } from "../../bindings/gosanja_web.js";
import type { CompoundMapInput } from "../../bindings/gosanja_map.js";

type Scene = Extract<MapReply, { kind: "scene" }>;
type InputCard = CompoundMapInput["items"][number];
type InputDirection = CompoundMapInput["directions"][number];

export function mapItemTitle(key: MapKey): string {
  return key.kind === "policy-module"
    ? key.name
    : key.path.split("/").at(-1) || key.path;
}

export function compoundGraph(scene?: Scene) {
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
      label: mapItemTitle(key),
      kind:
        key.kind === "file"
          ? "file"
          : key.kind === "policy-module"
            ? "module"
            : "folder",
      files: card.counts.files,
      definitions: card.counts.definitions,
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
