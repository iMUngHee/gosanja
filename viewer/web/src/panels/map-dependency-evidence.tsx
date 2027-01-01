import {
  Fragment,
  useEffect,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import type {
  Location,
  MapDependencyGroupKey,
  MapEvidenceGrouping,
  MapReply,
  MapSiteRow,
} from "../../bindings/gosanja_web.js";
import type { Send } from "../data/browser-worker.ts";
import { useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { FileIcon } from "../icons/file-icon.tsx";
import { AtlasIcon } from "../icons/icons.tsx";
import { SitePreview } from "./details.tsx";
import type { CachedSource } from "./source.tsx";

type Props = {
  detail?: MapReply;
  splitBasis?: string;
  unavailable: boolean;
  drawnDirection: boolean;
  filesOnly: boolean;
  grouping: MapEvidenceGrouping;
  setGrouping: (grouping: MapEvidenceGrouping) => void;
  offset: number;
  paging: ReactNode;
  selectedSite?: number;
  sourceRevision: number;
  sourceFolder: RefObject<ReadonlyMap<string, File> | undefined>;
  cachedSource: RefObject<CachedSource | undefined>;
  send: Send;
  changeGroup: (group?: MapDependencyGroupKey) => void;
  chooseSite: (site: MapSiteRow, index: number) => void;
  openTarget: (location: Location) => void;
};

export type SourcePreviewOptions = Pick<
  Props,
  "cachedSource" | "sourceFolder" | "sourceRevision" | "send"
>;

const emptyPreviews: ReadonlyMap<
  string,
  ReadonlyMap<number, string>
> = new Map();

export function useSourcePreviews(
  rows: readonly { location?: Location | null }[] | undefined,
  { cachedSource, sourceFolder, sourceRevision, send }: SourcePreviewOptions,
) {
  const [page, setPage] = useState<{
    rows: typeof rows;
    sourceRevision: typeof sourceRevision;
    send: typeof send;
    previews: typeof emptyPreviews;
  }>();
  const matchesPage = (value: typeof page) =>
    value?.rows === rows &&
    value?.sourceRevision === sourceRevision &&
    value?.send === send;

  useEffect(() => {
    let current = true;
    if (!rows?.length) return;
    const requests = new Map<string, Set<number>>();
    for (const { location } of rows) {
      if (!location) continue;
      const { file, line } = location;
      const lines = requests.get(file) ?? new Set<number>();
      lines.add(line);
      requests.set(file, lines);
    }
    for (const [path, requested] of requests) {
      const lines = [...requested];
      const cached = cachedSource.current;
      const update = (snippets: (string | null | undefined)[]) => {
        if (!current) return;
        const byLine = new Map<number, string>();
        lines.forEach((line, index) => {
          const snippet = snippets[index];
          if (typeof snippet === "string") byLine.set(line, snippet);
        });
        setPage((previous) => {
          const previews = new Map(
            matchesPage(previous) ? previous?.previews : undefined,
          );
          previews.set(path, byLine);
          return { rows, sourceRevision, send, previews };
        });
      };
      if (cached?.path === path)
        update(lines.map((line) => cached.text.previewLine(line)));
      else {
        void send({
          kind: "source-lines",
          path,
          lines,
          file: sourceFolder.current?.get(path),
        })
          .then((reply) => {
            if (reply.kind === "source-lines") update(reply.snippets);
          })
          .catch(() => {});
      }
    }
    return () => {
      current = false;
    };
  }, [rows, cachedSource, sourceFolder, sourceRevision, send]);
  return matchesPage(page) ? (page?.previews ?? emptyPreviews) : emptyPreviews;
}

export function MapDependencyEvidence({
  detail,
  splitBasis,
  unavailable,
  drawnDirection,
  filesOnly,
  grouping,
  setGrouping,
  offset,
  paging,
  selectedSite,
  sourceRevision,
  sourceFolder,
  cachedSource,
  send,
  changeGroup,
  chooseSite,
  openTarget,
}: Props) {
  const { formatNumber, messages } = useDisplay();
  const copy = useMapCopy();
  const roles: Readonly<Record<string, string>> = messages.structure.roles;
  const [opened, setOpened] = useState<string>();
  const previews = useSourcePreviews(
    detail?.kind === "sites" ? detail.rows : undefined,
    { cachedSource, sourceFolder, sourceRevision, send },
  );
  const basis = drawnDirection ? copy.drawnBasis : copy.dependencyBasis;

  return (
    <>
      {!filesOnly && (
        <div
          className="map-evidence-grouping"
          role="group"
          aria-label={copy.groupingLabel}
        >
          <span>{copy.grouping}</span>
          <button
            type="button"
            aria-pressed={grouping === "depending-file"}
            onClick={() => setGrouping("depending-file")}
          >
            {copy.dependingFile}
          </button>
          <button
            type="button"
            aria-pressed={grouping === "referenced-definition"}
            onClick={() => setGrouping("referenced-definition")}
          >
            {copy.referencedDefinition}
          </button>
        </div>
      )}
      {(!filesOnly || detail?.kind === "sites") && (
        <p className="map-detail-basis">{splitBasis ?? basis}</p>
      )}
      {unavailable && <p role="status">{copy.evidenceUnavailable}</p>}
      {!detail && !unavailable && (
        <p className="map-detail-basis" role="status">
          {messages.structure.loadingSites}
        </p>
      )}
      {(detail?.kind === "sites" ||
        (!filesOnly && detail?.kind === "dependencies")) && (
        <dl className="map-detail-roles">
          {detail.roles.map(({ role, references }) => (
            <div key={role ?? "roleless"}>
              <dt>{roles[role ?? "roleless"] ?? roles.unknown}</dt>
              <dd>{formatNumber(references)}</dd>
            </div>
          ))}
        </dl>
      )}
      {detail?.kind === "dependencies" && (
        <>
          {!filesOnly && (
            <p>
              {copy.groupTotal(
                formatNumber(detail.total),
                formatNumber(detail.references),
              )}
            </p>
          )}
          <ul className="map-evidence-rows">
            {detail.rows.map(
              ({
                key,
                label,
                references,
                unlocated,
                unplaced_targets,
                counts_in_cycle,
              }) => (
                <li key={JSON.stringify(key)}>
                  <button
                    type="button"
                    aria-expanded={false}
                    aria-label={
                      (label ?? copy.noLocation) +
                      " · " +
                      copy.siteCount(formatNumber(references))
                    }
                    onClick={() => {
                      setOpened(label ?? undefined);
                      changeGroup(key);
                    }}
                  >
                    {key.kind === "file" && key.path ? (
                      <FileIcon path={key.path} />
                    ) : (
                      <AtlasIcon name="definition" />
                    )}
                    <span>{label ?? copy.noLocation}</span>
                    <small>{copy.siteCount(formatNumber(references))}</small>
                    <span aria-hidden="true">▸</span>
                  </button>
                  {splitBasis && counts_in_cycle !== undefined && (
                    <small
                      className="map-cycle-mark"
                      data-counted={counts_in_cycle}
                    >
                      {copy.cycleTarget(counts_in_cycle)}
                    </small>
                  )}
                  {unlocated > 0 && (
                    <small>
                      {formatNumber(unlocated)} {copy.unlocated}
                    </small>
                  )}
                  {unplaced_targets > 0 && (
                    <small>
                      {copy.unplacedTargetCount(formatNumber(unplaced_targets))}
                    </small>
                  )}
                </li>
              ),
            )}
          </ul>
        </>
      )}
      {detail?.kind === "sites" && (
        <>
          <button
            type="button"
            className="map-evidence-back"
            onClick={() => changeGroup()}
          >
            ← {opened}
          </button>
          <ul className="map-site-rows">
            {detail.rows.map((site, index) => {
              const snippet =
                site.location &&
                previews.get(site.location.file)?.get(site.location.line);
              const location = site.location;
              const position =
                location &&
                location.line +
                  1 +
                  (location.column === undefined
                    ? ""
                    : ":" + (location.column + 1));
              const address = location && `${location.file}:${position}`;
              return (
                <Fragment key={index}>
                  {location &&
                    (index === 0 ||
                      detail.rows[index - 1].location?.file !==
                        location.file) && (
                      <li className="map-site-file">
                        <FileIcon path={location.file} />{" "}
                        <span>{location.file}</span>
                      </li>
                    )}
                  <li>
                    {location ? (
                      <button
                        className="map-site-place"
                        type="button"
                        aria-label={address}
                        title={address}
                        aria-current={
                          selectedSite === offset + index
                            ? "location"
                            : undefined
                        }
                        onClick={() => chooseSite(site, offset + index)}
                      >
                        <span>{position}</span>
                      </button>
                    ) : (
                      site.from
                    )}
                    {site.location && snippet !== undefined && (
                      <SitePreview line={snippet} location={site.location} />
                    )}
                    {splitBasis && site.counts_in_cycle !== undefined && (
                      <small
                        className="map-cycle-mark"
                        data-counted={site.counts_in_cycle}
                      >
                        {copy.cycleTarget(site.counts_in_cycle)}
                      </small>
                    )}
                    {site.definition && (
                      <small
                        className="map-site-definition"
                        title={
                          site.from + " → " + site.to + " · " + site.provenance
                        }
                      >
                        {site.definition.from_name} → {site.definition.to_name}
                        {site.definition.roles.length
                          ? " · " +
                            site.definition.roles
                              .map((role) => roles[role] ?? roles.unknown)
                              .join(", ")
                          : ""}
                      </small>
                    )}
                    {site.target && (
                      <button
                        className="map-site-target"
                        type="button"
                        onClick={() => {
                          if (site.target) openTarget(site.target);
                        }}
                      >
                        {copy.openTarget}
                      </button>
                    )}
                  </li>
                </Fragment>
              );
            })}
          </ul>
        </>
      )}
      {paging}
    </>
  );
}
