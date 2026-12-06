import { useId, type ReactNode } from "react";
import type {
  Location,
  MapGapKey,
  MapGapPlace,
  MapReply,
} from "../../../bindings/gosanja_web.js";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { useScopeCopy } from "../../i18n/scope-copy.ts";

export function GapReader({
  kinds,
  openKind,
  file,
  detail,
  unavailable,
  paging,
  toggleKind,
  selectFile,
  closeFile,
  openLocation,
}: {
  kinds: MapGapPlace[];
  openKind?: string;
  file?: MapGapKey;
  detail?: MapReply;
  unavailable: boolean;
  paging: ReactNode;
  toggleKind: (kind: string) => void;
  selectFile: (key: MapGapKey) => void;
  closeFile: () => void;
  openLocation: (location: Location) => void;
}) {
  const id = useId();
  const copy = useMapCopy();
  const scopeCopy = useScopeCopy();
  const { formatNumber, gapDescription, messages } = useDisplay();
  if (!kinds.length) return <p>{copy.noGaps}</p>;
  return (
    <div className="map-gap-list">
      {kinds.map((kind) => {
        const expanded = kind.kind === openKind;
        const content = id + "-" + kind.kind;
        return (
          <section key={kind.kind}>
            <h3>
              <button
                className="map-gap-kind"
                type="button"
                aria-expanded={expanded}
                aria-controls={content}
                onClick={() => toggleKind(kind.kind)}
              >
                <span>
                  {copy.gapNames[kind.kind] ?? gapDescription(kind.kind)}{" "}
                  <code className="map-gap-code">{kind.kind}</code>
                </span>
                <span>{copy.siteCount(formatNumber(kind.rows))}</span>
              </button>
            </h3>
            <div id={content} hidden={!expanded}>
              {expanded && file && (
                <header className="map-gap-current-file">
                  <button type="button" onClick={closeFile}>
                    {messages.back}
                  </button>
                  <code>{file.file ?? copy.gapNoFile}</code>
                </header>
              )}
              {expanded && !file && detail?.kind === "gaps" && (
                <ul className="map-gap-files">
                  {detail.rows.map((row) => (
                    <li key={row.file ?? ""}>
                      <button
                        className="map-gap-file"
                        type="button"
                        onClick={() =>
                          selectFile({ kind: kind.kind, file: row.file })
                        }
                      >
                        <code title={row.file}>
                          <bdi dir="ltr">{row.file ?? copy.gapNoFile}</bdi>
                        </code>
                        <span>{copy.siteCount(formatNumber(row.rows))}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {expanded && file && detail?.kind === "gap-evidence" && (
                <ul className="map-gap-locations">
                  {detail.rows.map((row, index) => {
                    const location = row.location;
                    return (
                      <li key={index}>
                        {location && (
                          <button
                            type="button"
                            onClick={() => openLocation(location)}
                          >
                            {location.file}:{formatNumber(location.line + 1)}
                          </button>
                        )}
                        {row.scope_gap ? (
                          <>
                            <code>{row.scope_gap.path}</code>
                            <small>
                              {scopeCopy.status(row.scope_gap)} ·{" "}
                              <code>{row.scope_gap.reason}</code>
                            </small>
                          </>
                        ) : (
                          <small>{row.provenance}</small>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
              {expanded && paging}
              {expanded && unavailable && (
                <p role="status">{copy.evidenceUnavailable}</p>
              )}
            </div>
          </section>
        );
      })}
    </div>
  );
}
