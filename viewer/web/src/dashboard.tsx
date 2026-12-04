import { useDisplay } from "./display-text.js";
import type { DisplayMessage, Row, View } from "../bindings/gosanja_web.js";
import { PathLabel, ScopeList } from "./details.js";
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

const tileLabels: Partial<Record<DisplayMessage["id"], DisplayMessage["id"]>> =
  {
    recordedFiles: "hiddenFiles",
    recordedDefinitions: "hiddenDefinitions",
    relationships: "hiddenRelationships",
    recordedGaps: "hiddenGaps",
  };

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
  const { messages, text } = useDisplay();
  const tiles = overview.facts.filter(
    (fact) => tileLabels[fact.label.id] !== undefined,
  );
  return (
    <section class="dashboard panel" aria-labelledby="overview-title">
      <h1 id="overview-title">{messages.sections.Overview}</h1>
      <div class="dashboard-tiles" aria-label={messages.snapshotSummary}>
        {tiles.map((tile) => {
          const id = tile.label.id;
          if (typeof tile.value === "string" || tile.value.id !== "number")
            return null;
          const hidden = overview.facts.find(
            ({ label }) => label.id === tileLabels[id],
          )?.value;
          const contents = (
            <>
              <strong>{text(tile.label)}</strong>
              <data value={tile.value.decimal}>{text(tile.value)}</data>
              {typeof hidden === "object" && hidden.id === "number" && (
                <small>{messages.excluded(Number(hidden.decimal))}</small>
              )}
            </>
          );
          return id === "recordedGaps" && tile.value.decimal !== "0" ? (
            <button class="tile" key={id} onClick={openConfidence}>
              {contents}
            </button>
          ) : (
            <div class="tile" key={id}>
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
                    aria-label={text(row.label)}
                    onClick={() => openItem(row)}
                  >
                    {typeof row.label === "string" ? (
                      <PathLabel path={row.label} wrap />
                    ) : (
                      text(row.label)
                    )}
                  </button>
                  <span class="row-detail">
                    {row.detail && text(row.detail)}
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
  const { messages } = useDisplay();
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
