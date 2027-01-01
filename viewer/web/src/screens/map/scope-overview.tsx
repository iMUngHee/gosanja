import type { ReactNode } from "react";
import type { MapKey, MapReply } from "../../../bindings/gosanja_web.js";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { FileIcon } from "../../icons/file-icon.tsx";
import { AtlasIcon } from "../../icons/icons.tsx";
import type { MapItem } from "../../map/compound-painter.ts";
import { GapHelp } from "../../panels/gap-help.tsx";
import { CycleSplits } from "./cycle-splits.tsx";

type Scene = Extract<MapReply, { kind: "scene" }>;

const SHORT_LIST = 4;

/** What the map's scope holds, and where to go from it, while nothing is selected. */
export function ScopeOverview({
  scene,
  scopeId,
  cycleNote,
  title,
  choose,
  openFile,
  showAll,
  setShowAll,
}: {
  scene: Scene;
  scopeId: string;
  cycleNote?: string;
  title: (key: MapKey) => string;
  choose: (item: MapItem) => void;
  openFile: (path: string) => void;
  showAll: boolean;
  setShowAll: (showAll: boolean) => void;
}) {
  const { formatNumber, gapDescription } = useDisplay();
  const copy = useMapCopy();
  const directions = scene.directions
    .map((row, id) => ({ row, id }))
    .sort((a, b) => b.row.references - a.row.references);
  const items =
    directions.length || scene.depended_files.length
      ? []
      : scene.cards
          .map((card, id) => ({ card, id }))
          .filter(({ card }) => !card.expanded);
  const modules = scene.cards
    .map(({ key, counts }, id) => ({ key, counts, id }))
    .filter(({ key }) => key.kind === "policy-module");
  const short = <Row,>(rows: Row[]) =>
    rows.slice(0, showAll ? undefined : SHORT_LIST);
  const more = (rows: unknown[]) =>
    rows.length > SHORT_LIST && (
      <button
        type="button"
        className="map-more-dependencies"
        aria-expanded={showAll}
        onClick={() => setShowAll(!showAll)}
      >
        {showAll ? copy.showFewerDependencies : copy.showAllDependencies}
      </button>
    );
  return (
    <>
      {cycleNote && <p className="cycle-split-note">{cycleNote}</p>}
      {scene.cycle_analysis && (
        <CycleSplits
          key={scopeId}
          analysis={scene.cycle_analysis}
          directions={scene.directions}
          title={title}
          choose={(id) => choose({ kind: "edge", id })}
        />
      )}
      {modules.length > 0 && (
        <section aria-label={copy.modules}>
          <h3>{copy.modules}</h3>
          <ul className="map-evidence-rows">
            {modules.map(({ key, counts, id }) => (
              <OverviewRow
                key={title(key)}
                icon={<FileIcon path={title(key)} directory />}
                count={counts && copy.cardFileCount(formatNumber(counts.files))}
                open={() => choose({ kind: "card", id })}
              >
                {title(key)}
                {scene.card_details[id]?.description && (
                  <small className="map-part-names">
                    {scene.card_details[id].description}
                  </small>
                )}
              </OverviewRow>
            ))}
          </ul>
        </section>
      )}
      {directions.length > 0 && (
        <section aria-label={copy.largestDependencies}>
          <h3>{copy.largestDependencies}</h3>
          <ul className="map-evidence-rows">
            {short(directions).map(({ row, id }) => (
              <OverviewRow
                key={JSON.stringify(row.key)}
                icon={<AtlasIcon name="reference" />}
                count={copy.siteCount(formatNumber(row.references))}
                open={() => choose({ kind: "edge", id })}
              >
                {title(row.key.from)} → {title(row.key.to)}
              </OverviewRow>
            ))}
          </ul>
          {more(directions)}
        </section>
      )}
      {scene.depended_files.length > 0 && (
        <section aria-label={copy.dependedFiles}>
          <h3>{copy.dependedFiles}</h3>
          <ul className="map-evidence-rows">
            {scene.depended_files.map(({ item, files }) => (
              <OverviewRow
                key={item}
                icon={<FileIcon path={item} />}
                label={`${item}, ${copy.dependingFiles(formatNumber(files))}`}
                count={copy.cardFileCount(formatNumber(files))}
                open={() => openFile(item)}
              >
                {item}
              </OverviewRow>
            ))}
          </ul>
        </section>
      )}
      {items.length > 0 && (
        <section aria-label={copy.mapItems}>
          <h3>{copy.mapItems}</h3>
          <ul className="map-evidence-rows">
            {short(items).map(({ card: { key, counts }, id }) => (
              <OverviewRow
                key={JSON.stringify(key)}
                icon={
                  <FileIcon path={title(key)} directory={key.kind !== "file"} />
                }
                count={
                  counts &&
                  (key.kind === "file"
                    ? copy.cardDefinitionCount(formatNumber(counts.definitions))
                    : copy.cardFileCount(formatNumber(counts.files)))
                }
                open={() => choose({ kind: "card", id })}
              >
                {title(key)}
              </OverviewRow>
            ))}
          </ul>
          {more(items)}
        </section>
      )}
      {scene.gap_kinds.length > 0 && (
        <section aria-label={copy.gapKinds}>
          <h3>{copy.gapKinds}</h3>
          <ul className="map-scope-gap-kinds">
            {scene.gap_kinds.map((row) => (
              <GapHelp entry={row} key={row.kind}>
                <li tabIndex={0}>
                  <span>
                    {copy.gapNames[row.kind] ?? gapDescription(row.kind)}{" "}
                    <code className="map-gap-code">{row.kind}</code>
                  </span>
                  <small>{copy.siteCount(formatNumber(row.rows))}</small>
                </li>
              </GapHelp>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

function OverviewRow({
  icon,
  label,
  children,
  count,
  open,
}: {
  icon: ReactNode;
  label?: string;
  children: ReactNode;
  count?: string;
  open: () => void;
}) {
  return (
    <li>
      <button type="button" aria-label={label} title={label} onClick={open}>
        {icon}
        <span>{children}</span>
        <small>{count}</small>
        <AtlasIcon name="forward" />
      </button>
    </li>
  );
}
