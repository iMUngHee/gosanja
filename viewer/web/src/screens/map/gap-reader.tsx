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
import {
  useSourcePreviews,
  type SourcePreviewOptions,
} from "../../panels/map-dependency-evidence.tsx";
import { GapHelp, useGapPresentation } from "../../panels/gap-help.tsx";

export function GapReader({
  kinds,
  openKind,
  file,
  detail,
  unavailable,
  preview,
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
  preview: SourcePreviewOptions;
  paging: ReactNode;
  toggleKind: (kind: string) => void;
  selectFile: (key: MapGapKey) => void;
  closeFile: () => void;
  openLocation: (location: Location) => void;
}) {
  const id = useId();
  const copy = useMapCopy();
  const scopeCopy = useScopeCopy();
  const { formatNumber, messages } = useDisplay();
  const {
    label,
    producer,
    recordedDetail,
    unavailableSnippet,
    unlocated,
    anchorText,
  } = useGapPresentation();
  const previews = useSourcePreviews(
    detail?.kind === "gap-evidence" ? detail.rows : undefined,
    preview,
  );
  if (!kinds.length) return <p>{copy.noGaps}</p>;
  return (
    <div className="map-gap-list">
      {kinds.map((kind) => {
        const expanded = kind.kind === openKind;
        const content = id + "-" + kind.kind;
        return (
          <section key={kind.kind}>
            <h3>
              <GapHelp entry={kind}>
                <button
                  className="map-gap-kind"
                  type="button"
                  aria-expanded={expanded}
                  aria-controls={content}
                  onClick={() => toggleKind(kind.kind)}
                >
                  <span>
                    {label(kind.kind)}{" "}
                    <code className="map-gap-code">{kind.kind}</code>
                  </span>
                  <span>{copy.siteCount(formatNumber(kind.rows))}</span>
                </button>
              </GapHelp>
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
                    const excerpt = location
                      ? previews.get(location.file)?.get(location.line)
                      : undefined;
                    const gap = row.gap_info;
                    const detailText = recordedDetail(gap.detail);
                    return (
                      <li key={index}>
                        <div
                          className="gap-location-content"
                          data-located={location ? true : undefined}
                        >
                          {location ? (
                            <button
                              type="button"
                              className="gap-location-coordinate"
                              onClick={() => openLocation(location)}
                            >
                              {location.line + 1}
                              {location.column === undefined
                                ? ""
                                : ":" + (location.column + 1)}
                            </button>
                          ) : (
                            <span>{unlocated}</span>
                          )}
                          {location &&
                            (excerpt !== undefined ? (
                              <code className="gap-location-excerpt">
                                {excerpt.trimStart()}
                              </code>
                            ) : (
                              <small>{unavailableSnippet}</small>
                            ))}
                          {row.scope_gap ? (
                            <small>
                              <code>{row.scope_gap.path}</code> ·{" "}
                              {scopeCopy.status(row.scope_gap)}
                            </small>
                          ) : (
                            <small>
                              {producer(row.provenance, gap)}
                              {gap.scope && (
                                <>
                                  {" "}
                                  · <code>{gap.scope}</code>
                                </>
                              )}
                            </small>
                          )}
                          {gap.anchor && (
                            <small>{anchorText(gap.anchor)}</small>
                          )}
                          {gap.code === "unobserved-source" && (
                            <small>{copy.unobservedSource}</small>
                          )}
                          {(gap.code || detailText) && (
                            <small>
                              {gap.code && <code>{gap.code}</code>}
                              {gap.code && detailText && " · "}
                              {detailText}
                            </small>
                          )}
                        </div>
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
