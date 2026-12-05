import type { DashboardProps } from "../../data/navigation.js";
import { useDisplay } from "../../i18n/display-text.js";
import type { DisplayMessage } from "../../../bindings/gosanja_web.js";
import { PathLabel, ScopeList } from "../../panels/details.js";

const tileLabels: Partial<Record<DisplayMessage["id"], DisplayMessage["id"]>> =
  {
    recordedFiles: "hiddenFiles",
    recordedDefinitions: "hiddenDefinitions",
    relationships: "hiddenRelationships",
    recordedGaps: "hiddenGaps",
  };

export function Dashboard({
  overview,
  rows,
  offset,
  previous,
  page,
  openItem,
  openStructure,
  openConfidence,
}: DashboardProps) {
  const { messages, text } = useDisplay();
  const tiles = overview.facts.filter(
    (fact) => tileLabels[fact.label.id] !== undefined,
  );
  return (
    <section className="dashboard panel" aria-labelledby="overview-title">
      <h1 id="overview-title">{messages.sections.Overview}</h1>
      <div className="dashboard-tiles" aria-label={messages.snapshotSummary}>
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
            <button className="tile" key={id} onClick={openConfidence}>
              {contents}
            </button>
          ) : (
            <div className="tile" key={id}>
              {contents}
            </div>
          );
        })}
      </div>
      <div className="widgets">
        <section className="widget">
          <div className="widget-heading">
            <h2>{messages.projectFiles}</h2>
            <button className="quiet" onClick={openStructure}>
              {messages.openStructure}
            </button>
          </div>
          <ul
            className="rows widget-rows"
            aria-label={messages.projectFilesAndFolders}
          >
            {rows.map((row, index) => (
              <li key={index}>
                <div>
                  <button
                    id={"preview-" + index}
                    className="text-button"
                    aria-label={text(row.label)}
                    onClick={() => openItem(row)}
                  >
                    {typeof row.label === "string" ? (
                      <PathLabel path={row.label} wrap />
                    ) : (
                      text(row.label)
                    )}
                  </button>
                  <span className="row-detail">
                    {row.detail && text(row.detail)}
                  </span>
                </div>
              </li>
            ))}
            {!!overview.unplaced_gaps && (
              <li className="muted">
                {messages.unplacedGaps(overview.unplaced_gaps)}
              </li>
            )}
          </ul>
          {rows.length === 0 && <p className="muted">{messages.noPaths}</p>}
          {(previous || overview.next !== undefined) && (
            <nav className="paging" aria-label={messages.projectFilePages}>
              <button
                className="quiet"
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
                className="quiet"
                disabled={overview.next === undefined}
                onClick={() => page(true)}
              >
                {messages.morePaths}
              </button>
            </nav>
          )}
        </section>
        <section className="widget">
          <ScopeList overview={overview} />
        </section>
      </div>
    </section>
  );
}
