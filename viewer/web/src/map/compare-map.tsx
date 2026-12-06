import type {
  MapDirectionKey,
  MapKey,
  MapReply,
  Observation,
  PairedMapReply,
} from "../../bindings/gosanja_web.js";
import type { HistoricalPresentation } from "./compound-map.tsx";
import { compoundGraph, mapItemTitle } from "./scene-data.ts";

type Scene = Extract<MapReply, { kind: "scene" }>;
type Pairs = PairedMapReply["items"];
type Directions = PairedMapReply["directions"];

export function directionTitle(key: MapDirectionKey) {
  return mapItemTitle(key.from) + " → " + mapItemTitle(key.to);
}

function observationText(
  observation: Observation<number>,
  format: (value: number) => string,
) {
  switch (observation.kind) {
    case "value":
      return format(observation.value);
    case "absent":
      return format(0);
    case "unavailable":
      return "–";
  }
}

export function directionCounts(
  direction: Directions[number],
  format: (value: number) => string,
) {
  if (
    direction.change !== undefined &&
    direction.previous.kind === "value" &&
    direction.current.kind === "value" &&
    direction.previous.value === direction.current.value
  )
    return format(direction.current.value);
  return (
    observationText(direction.previous, format) +
    (direction.change === undefined ? " / " : " → ") +
    observationText(direction.current, format)
  );
}

export function pairedScene(
  current: Scene,
  pair: PairedMapReply,
  format: (value: number) => string,
  areaLabel: HistoricalPresentation["areaLabel"],
) {
  const base = compoundGraph(current);
  const { ids } = base;
  const cards: MapKey[] = current.cards.map((card) => card.key);
  const directions = current.directions.map((row) => row.key);
  const pairCards = new Map<string, Pairs[number]>();
  const pairDirections = new Map<string, Directions[number]>();
  const directionIds = new Map(
    directions.map((direction, id) => [JSON.stringify(direction), id]),
  );
  const geometry: HistoricalPresentation["geometry"] = {
    items: [],
    directions: [],
  };
  const itemChange = new Map<number, "added" | "changed" | "removed">();
  const countLabels = new Map<number, string>();
  const ink = new Map<number, string>();
  const pending: { id: number; card: Scene["cards"][number] }[] = [];
  for (const row of pair.items) {
    const key = JSON.stringify(row.key);
    pairCards.set(key, row);
    let id = ids.get(key);
    if (
      id === undefined &&
      row.change === "removed" &&
      row.previous.kind === "value"
    ) {
      id = cards.push(row.key) - 1;
      ids.set(key, id);
      pending.push({ id, card: row.previous.value });
    }
    if (
      id !== undefined &&
      (row.change === "added" ||
        row.change === "removed" ||
        row.change === "changed")
    )
      itemChange.set(id, row.change);
  }
  for (const { id, card } of pending) {
    const { key } = card;
    geometry.items.push({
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
  for (const row of pair.directions) {
    const key = JSON.stringify(row.key);
    pairDirections.set(key, row);
    let id = directionIds.get(key);
    if (
      id === undefined &&
      row.change === "removed" &&
      row.previous.kind === "value"
    ) {
      const from = ids.get(JSON.stringify(row.key.from));
      const to = ids.get(JSON.stringify(row.key.to));
      if (from === undefined || to === undefined) continue;
      id = directions.push(row.key) - 1;
      directionIds.set(key, id);
      geometry.directions.push({
        id,
        from,
        to,
        count: row.previous.value,
        style_group: 0,
      });
    }
    if (id !== undefined) {
      countLabels.set(id, directionCounts(row, format));
      if (row.change === "added") ink.set(id, "--green");
      else if (row.change === "removed") ink.set(id, "--red");
    }
  }
  const history: HistoricalPresentation = {
    geometry,
    itemChange,
    directionCounts: countLabels,
    hiddenDirections: new Set(
      [...directionIds.values()].filter((id) => !countLabels.has(id)),
    ),
    areaLabel,
  };
  return {
    ...base,
    cards,
    directionKeys: directions,
    directionIds,
    pairCards,
    pairDirections,
    ink,
    history,
  };
}
