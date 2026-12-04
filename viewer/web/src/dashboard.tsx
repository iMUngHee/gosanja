import { formatBrowseSummary, formatNumber, messages } from "./messages.js";
import type { Row, View } from "../bindings/gosanja_web.js";
import { ScopeList } from "./details.js";
import { AtlasIcon } from "./icons.js";

export const sections = [
  "Overview",
  "Structure",
  "Cycles",
  "Rules",
  "Confidence",
  "Compare",
] as const;
export type Section = (typeof sections)[number];

export function Brand() {
  return (
    <div class="brand">
      <AtlasIcon name="mark" />
      Gosanja
    </div>
  );
}

export function Dashboard({
  overview,
  rows,
  offset,
  previous,
  page,
  openItem,
  openStructure,
  openConfidence,
}: {
  overview: View;
  rows: Row[];
  offset: number;
  previous: boolean;
  page: (forward: boolean) => void;
  openItem: (row: Row) => void;
  openStructure: () => void;
  openConfidence: () => void;
}) {
  const tiles = overview.facts.filter((fact) =>
    [
      "Recorded files",
      "Recorded definitions",
      "Relationships",
      "Recorded gaps",
    ].includes(fact.label),
  );
  return (
    <section class="dashboard panel" aria-labelledby="overview-title">
      <h1 id="overview-title">{messages.sections.Overview}</h1>
      <div class="dashboard-tiles" aria-label={messages.snapshotSummary}>
        {tiles.map((tile) => {
          const count = formatNumber(Number(tile.value));
          const hidden = overview.facts.find(
            ({ label }) =>
              label ===
              "Hidden " + tile.label.replace("Recorded ", "").toLowerCase(),
          );
          const contents = (
            <>
              <strong>{tile.label}</strong>
              <data value={tile.value}>{count}</data>
              {hidden && (
                <small>{messages.excluded(Number(hidden.value))}</small>
              )}
            </>
          );
          return tile.label === "Recorded gaps" && tile.value !== "0" ? (
            <button class="tile" key={tile.label} onClick={openConfidence}>
              {contents}
            </button>
          ) : (
            <div class="tile" key={tile.label}>
              {contents}
            </div>
          );
        })}
      </div>
      <div class="widgets">
        <section class="widget">
          <div class="widget-heading">
            <h2>{messages.projectFiles}</h2>
            <button class="quiet" onClick={openStructure}>
              {messages.openStructure}
            </button>
          </div>
          <ul
            class="rows widget-rows"
            aria-label={messages.projectFilesAndFolders}
          >
            {rows.map((row, index) => (
              <li key={index}>
                <div>
                  <button
                    id={"preview-" + index}
                    class="text-button"
                    onClick={() => openItem(row)}
                  >
                    {row.label}
                  </button>
                  <span class="row-detail">
                    {row.detail && formatBrowseSummary(row.detail)}
                  </span>
                </div>
              </li>
            ))}
            {!!overview.unplaced_gaps && (
              <li class="muted">
                {messages.unplacedGaps(overview.unplaced_gaps)}
              </li>
            )}
          </ul>
          {rows.length === 0 && <p class="muted">{messages.noPaths}</p>}
          {(previous || overview.next !== undefined) && (
            <nav class="paging" aria-label={messages.projectFilePages}>
              <button
                class="quiet"
                disabled={!previous}
                onClick={() => page(false)}
              >
                {messages.previousPaths}
              </button>
              <span>
                {overview.total !== undefined &&
                  messages.pageRange(
                    offset + 1,
                    offset + rows.length,
                    overview.total,
                  )}
              </span>
              <button
                class="quiet"
                disabled={overview.next === undefined}
                onClick={() => page(true)}
              >
                {messages.morePaths}
              </button>
            </nav>
          )}
        </section>
        <section class="widget">
          <ScopeList overview={overview} />
        </section>
      </div>
    </section>
  );
}

export function Confidence({
  overview,
  openGaps,
}: {
  overview: View;
  openGaps: () => void;
}) {
  return (
    <section class="panel confidence" aria-labelledby="confidence-title">
      <h1 id="confidence-title">{messages.sections.Confidence}</h1>
      <ScopeList overview={overview} />
      <button class="quiet" onClick={openGaps}>
        {messages.openRecordedGaps}
      </button>
    </section>
  );
}
