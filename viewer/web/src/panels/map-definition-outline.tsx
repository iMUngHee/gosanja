import type { MapOutlineRow, Row } from "../../bindings/gosanja_web.js";
import { useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";

export function MapDefinitionOutline({
  rows,
  outline,
  open,
}: {
  rows: Row[];
  outline: ReadonlyMap<string, MapOutlineRow>;
  open: (row: Row) => void;
}) {
  const { text, formatNumber } = useDisplay();
  const copy = useMapCopy();
  const entries = rows.flatMap((row) =>
    row.route?.kind === "entity"
      ? [{ row, key: row.route.key, facts: outline.get(row.route.key) }]
      : [],
  );
  type Entry = (typeof entries)[number];
  const visible = new Set(entries.map(({ key }) => key));
  const fields = new Map<string, Entry[]>();
  for (const entry of entries) {
    const parent = entry.facts?.parent;
    if (!parent) continue;
    const siblings = fields.get(parent.key) ?? [];
    siblings.push(entry);
    fields.set(parent.key, siblings);
  }

  function definition({ row, facts }: Entry) {
    const location = facts?.location ?? row.location;
    const kind = row.badge && text(row.badge);
    return (
      <button
        className="map-outline-row"
        type="button"
        onClick={() => open(row)}
      >
        <span
          className="map-outline-kind"
          data-kind={kind}
          title={kind}
          aria-hidden="true"
        >
          {kind}
        </span>
        <span>{text(row.label)}</span>
        {location && (
          <span aria-hidden="true" className="map-outline-location">
            {location.line + 1}
            {location.end && location.end[0] > location.line
              ? "–" + (location.end[0] + 1)
              : ""}
          </span>
        )}
        {facts && (
          <span aria-hidden="true" className="map-outline-count">
            <span title={copy.incoming}>← {formatNumber(facts.incoming)}</span>{" "}
            <span title={copy.outgoing}>→ {formatNumber(facts.outgoing)}</span>
          </span>
        )}
      </button>
    );
  }

  function fieldList(children: Entry[]) {
    return (
      <ul className="map-outline-fields">
        {children.map((entry) => (
          <li key={entry.key}>{definition(entry)}</li>
        ))}
      </ul>
    );
  }

  return (
    <ul className="map-detail-rows">
      {entries.map((entry) => {
        const parent = entry.facts?.parent;
        if (parent) {
          const siblings = fields.get(parent.key);
          return (
            !visible.has(parent.key) &&
            siblings?.[0] === entry && (
              <li key={parent.key}>
                <p className="map-outline-parent">{parent.name}</p>
                {fieldList(siblings)}
              </li>
            )
          );
        }
        const children = fields.get(entry.key);
        return (
          <li key={entry.key}>
            {definition(entry)}
            {children && fieldList(children)}
          </li>
        );
      })}
    </ul>
  );
}
