import type { Problem } from "../data/input.js";
import { useDisplay } from "../i18n/display-text.js";
import { Fragment } from "react";
import { useLayoutEffect, useMemo, useRef } from "react";
import { Button, Disclosure, DisclosurePanel } from "react-aria-components";
import type {
  Location,
  Route,
  Row,
  View,
  CoverageInfo,
} from "../../bindings/gosanja_web.js";
import { ProblemNotice } from "./problem-notice.js";
import { AtlasIcon } from "../icons/icons.js";
import type { RefObject } from "react";
import type { Navigation } from "../data/navigation.js";
import type { CachedSource } from "./source.js";
import { fileLine, positionLabel } from "../data/source-text.js";
import { GapHelp, useGapPresentation } from "./gap-help.js";

export type Screen = {
  route: Route;
  offset: number;
  previous: number[];
  focus?: Location;
  relationship?: string;
  owner?: Navigation["owner"];
  parent?: Navigation["parent"];
  site?: SitePosition;
};

export type SitePosition = {
  route: Extract<Route, { kind: "sites" | "related-sites" }>;
  offset: number;
  total: number;
  unavailable?: boolean;
};

export function Details({
  screen,
  source,
  previews,
  view,
  problem,
  heading,
  canGoBack,
  sourceOpen,
  sitePending,
  siteProblem,
  siteFilterNotice,
  wrapPaths,
  overview,
  go,
  back,
  rowAction,
  pageAction,
  stepSite,
  close,
}: {
  screen: Screen;
  source?: CachedSource;
  previews: ReadonlyMap<string, ReadonlyMap<number, string>>;
  view?: View;
  problem?: Problem;
  heading: RefObject<HTMLHeadingElement | null>;
  canGoBack: boolean;
  sourceOpen: boolean;
  sitePending: boolean;
  siteProblem?: Problem;
  siteFilterNotice: boolean;
  wrapPaths: boolean;
  overview: View;
  go: (route: Route, focus?: Location) => void;
  back: () => void;
  rowAction: (row: Row) => void;
  pageAction: (forward: boolean) => void;
  stepSite: (direction: -1 | 1) => void;
  close?: () => void;
}) {
  const { messages, text, kindDescription, formatNumber } = useDisplay();
  const gapCopy = useGapPresentation();
  const directory =
    screen.route.kind === "files" ? screen.route.directory : undefined;
  const sites =
    screen.route.kind === "sites" || screen.route.kind === "related-sites";
  const definitionRows = screen.route.kind === "file" ? view?.rows : undefined;
  const selectedDefinition =
    screen.parent?.route.kind === "entity"
      ? screen.parent.route["key"]
      : undefined;
  const currentSite = useRef<HTMLLIElement>(null);
  useLayoutEffect(() => {
    currentSite.current?.scrollIntoView({
      block: "nearest",
      inline: "nearest",
    });
  }, [screen.site?.offset, view]);
  return (
    <section
      className="detail-panel panel"
      aria-label={messages.selectionDetails}
    >
      <div className="detail-actions">
        {canGoBack && (
          <button className="quiet" onClick={back}>
            <AtlasIcon name="back" /> {messages.back}
          </button>
        )}
        {close && (
          <button className="quiet" onClick={close}>
            {messages.closeDetails}
          </button>
        )}
      </div>
      {problem && <ProblemNotice problem={problem} />}
      {siteFilterNotice && (
        <p role="status">{messages.relationshipSitesChanged}</p>
      )}
      {!view && !problem && <p role="status">{messages.readingSelection}</p>}
      {view && (
        <>
          {view.breadcrumb.length > 1 && (
            <nav className="breadcrumbs" aria-label={messages.entityBreadcrumb}>
              {view.breadcrumb.slice(0, -1).map((row, index) => (
                <button
                  id={"crumb-" + index}
                  className="text-button"
                  key={index}
                  onClick={() => rowAction(row)}
                >
                  {text(row.label)}
                </button>
              ))}
            </nav>
          )}
          <h2
            id="detail-title"
            className="detail-title"
            tabIndex={-1}
            ref={heading}
            aria-label={directory === "" ? undefined : text(view.title)}
          >
            {directory === "" ? (
              messages.projectFiles
            ) : screen.route.kind === "file" ||
              directory !== undefined ||
              (typeof view.title === "string" && view.title.includes("/")) ? (
              <PathLabel path={text(view.title)} wrap={wrapPaths} />
            ) : screen.route.kind === "entity" ? (
              <span className="identifier" title={text(view.title)}>
                {text(view.title)}
              </span>
            ) : (
              text(view.title)
            )}
          </h2>
          {!sourceOpen && (
            <EvidenceNav
              screen={screen}
              busy={sitePending}
              problem={siteProblem}
              step={stepSite}
            />
          )}
          {view.total !== undefined && (
            <p className="result-count" aria-live="polite">
              {screen.route.kind === "file"
                ? messages.fileDefinitionCount(view.total)
                : messages.results(view.total)}
              {view.excluded !== undefined &&
                " · " + messages.excludedByFilters(view.excluded)}
            </p>
          )}
          {screen.route.kind === "file" ? (
            <section className="file-summary" aria-label={messages.fileSummary}>
              <Facts view={view} />
            </section>
          ) : (
            <Facts view={view} />
          )}
          {view.coverage && (
            <Coverage coverage={view.coverage} wrapPaths={wrapPaths} />
          )}
          {directory === "" && <ScopeList overview={overview} />}
          {view.links.length > 0 && (
            <nav className="view-links" aria-label={messages.relatedViews}>
              {view.links.map((row, index) => (
                <button
                  id={"link-" + index}
                  className="quiet"
                  key={index}
                  onClick={() => rowAction(row)}
                >
                  {row.route?.kind === "relationships" && (
                    <AtlasIcon
                      name={row.route.incoming ? "incoming" : "outgoing"}
                    />
                  )}
                  {text(row.label)}
                  {row.count !== undefined && (
                    <span className="kind-badge">
                      {formatNumber(row.count)}
                    </span>
                  )}
                </button>
              ))}
            </nav>
          )}
          {definitionRows && (
            <section aria-label={messages.definitionsInFile}>
              <h3 className="section-title">{messages.definitionsInFile}</h3>
              <ul className="rows file-definitions">
                {definitionRows.map((row, index) => (
                  <li key={index}>
                    <button
                      className="text-button"
                      aria-current={
                        row.route?.kind === "entity" &&
                        row.route.key === selectedDefinition
                          ? "location"
                          : undefined
                      }
                      onClick={() => rowAction(row)}
                    >
                      <span className="identifier" title={text(row.label)}>
                        {text(row.label)}
                      </span>
                    </button>
                    {row.location && (
                      <span className="muted">
                        {messages.lineNumber(row.location.line + 1)}
                      </span>
                    )}
                  </li>
                ))}
              </ul>
            </section>
          )}
          {directory === undefined &&
            screen.route.kind !== "file" &&
            view.rows.length > 0 && (
              <ul className="rows" aria-label={messages.recordedResults}>
                {view.rows.map((row, index) => {
                  const label = row.relationship ? (
                    <span className="relationship-label">
                      <span title={row.relationship.source}>
                        {row.relationship.source}
                        <span aria-hidden="true"> →</span>
                      </span>
                      <span title={row.relationship.target}>
                        {row.relationship.target}
                      </span>
                    </span>
                  ) : sites && row.location ? (
                    row.container ? (
                      <span className="identifier" title={row.container}>
                        {row.container}
                      </span>
                    ) : (
                      <PathLabel
                        path={fileLine(row.location)}
                        wrap={wrapPaths}
                      />
                    )
                  ) : typeof row.label === "string" &&
                    row.label.includes("/") ? (
                    <PathLabel path={row.label} wrap={wrapPaths} />
                  ) : (
                    <span className="identifier" title={text(row.label)}>
                      {text(row.label)}
                    </span>
                  );
                  const snippet =
                    sites && row.location
                      ? source?.path === row.location.file
                        ? source.text.line(row.location.line)
                        : previews
                            .get(row.location.file)
                            ?.get(row.location.line)
                      : undefined;
                  return (
                    <li
                      key={index}
                      ref={
                        screen.site?.offset === screen.offset + index
                          ? currentSite
                          : undefined
                      }
                      aria-current={
                        screen.site?.offset === screen.offset + index
                          ? "location"
                          : undefined
                      }
                    >
                      <div>
                        {row.route || row.location || row.target ? (
                          <button
                            id={"row-" + index}
                            className="text-button"
                            aria-label={
                              row.relationship ? text(row.label) : undefined
                            }
                            onClick={() => rowAction(row)}
                          >
                            {label}
                          </button>
                        ) : (
                          <strong>{label}</strong>
                        )}
                        {row.badge && (
                          <span
                            className="kind-badge"
                            title={
                              typeof row.badge === "string"
                                ? kindDescription(row.badge)
                                : undefined
                            }
                          >
                            {text(row.badge)}
                          </span>
                        )}
                        {row.gap_kind && (
                          <>
                            <GapHelp
                              entry={{
                                kind: row.gap_kind,
                                rows: 1,
                                codes: row.gap_info?.code
                                  ? [row.gap_info.code]
                                  : undefined,
                              }}
                            >
                              <span className="kind-badge" tabIndex={0}>
                                {gapCopy.label(row.gap_kind)}
                              </span>
                            </GapHelp>
                            {row.gap_info?.code && (
                              <code className="row-detail">
                                {row.gap_info.code}
                              </code>
                            )}
                            {row.gap_info?.anchor && (
                              <span className="row-detail">
                                {gapCopy.anchorText(row.gap_info.anchor)}
                              </span>
                            )}
                            {row.gap_info?.detail && (
                              <span className="row-detail">
                                {gapCopy.recordedDetail(row.gap_info.detail)}
                              </span>
                            )}
                          </>
                        )}
                        {!sites &&
                          row.detail &&
                          row.detail !== row.location?.file && (
                            <span className="row-detail">
                              {typeof row.detail === "string" &&
                              row.detail.includes("/") &&
                              !row.detail.includes(" ") ? (
                                <PathLabel path={row.detail} wrap={wrapPaths} />
                              ) : (
                                text(row.detail)
                              )}
                            </span>
                          )}
                        {row.relationship && (
                          <span className="row-detail relationship-files">
                            <span
                              className="relationship-path"
                              title={text(row.relationship.source_file)}
                            >
                              {shortRelationshipPath(
                                text(row.relationship.source_file),
                              )}
                              <span aria-hidden="true"> →</span>
                            </span>
                            <span className="relationship-destination">
                              <span
                                className="relationship-path"
                                title={text(row.relationship.target_file)}
                              >
                                {shortRelationshipPath(
                                  text(row.relationship.target_file),
                                )}
                              </span>
                              {row.count !== undefined && (
                                <span>· {messages.siteCount(row.count)}</span>
                              )}
                            </span>
                          </span>
                        )}
                        {row.gap_count !== undefined && (
                          <span className="row-detail">
                            {messages.referenceCount(row.gap_count)}
                          </span>
                        )}
                        {snippet !== undefined && row.location && (
                          <SitePreview line={snippet} location={row.location} />
                        )}
                        {!!row.provenance.length && (
                          <details className="row-provenance">
                            <summary>{messages.evidenceSources}</summary>
                            <ul>
                              {row.provenance.map((source) => (
                                <li key={source}>
                                  <code>{source}</code>
                                </li>
                              ))}
                            </ul>
                          </details>
                        )}
                      </div>
                      {row.location &&
                        (row.route ? (
                          <button
                            id={"location-" + index}
                            className="quiet"
                            onClick={() => {
                              if (row.location)
                                go(
                                  { kind: "file", path: row.location.file },
                                  row.location,
                                );
                            }}
                          >
                            <PathLabel
                              path={positionLabel(row.location)}
                              wrap={wrapPaths}
                            />
                          </button>
                        ) : (
                          <span className="location">
                            <PathLabel
                              path={positionLabel(row.location)}
                              wrap={wrapPaths}
                            />
                          </span>
                        ))}
                    </li>
                  );
                })}
              </ul>
            )}
          {directory === undefined && view.total === 0 && (
            <p className="empty">
              {(view.excluded ?? 0) > 0
                ? messages.noFilteredRows
                : view.coverage?.status === "unavailable"
                  ? messages.noEvidence
                  : messages.noRecordedRows}
            </p>
          )}
          {directory === undefined &&
            (view.next !== undefined || screen.offset > 0) && (
              <div className="paging" aria-label={messages.resultPages}>
                <button
                  className="quiet"
                  disabled={!screen.offset}
                  onClick={() => pageAction(false)}
                >
                  {messages.previousResults}
                </button>
                <span>
                  {view.total !== undefined &&
                    messages.pageRange(
                      screen.offset + 1,
                      screen.offset + view.rows.length,
                      view.total,
                    )}
                </span>
                <button
                  className="quiet"
                  disabled={view.next === undefined}
                  onClick={() => pageAction(true)}
                >
                  {messages.moreResults}
                </button>
              </div>
            )}
        </>
      )}
    </section>
  );
}

export function EvidenceNav({
  screen,
  busy,
  problem,
  step,
}: {
  screen: Screen;
  busy: boolean;
  problem?: Problem;
  step: (direction: -1 | 1) => void;
}) {
  const { messages } = useDisplay();
  return (
    <>
      {screen.relationship && (
        <p className="row-detail">{screen.relationship}</p>
      )}
      {screen.site && (
        <nav className="paging" aria-label={messages.relationshipEvidence}>
          <button
            id="site-previous"
            className="quiet"
            aria-disabled={busy || screen.site.offset === 0}
            onClick={() => step(-1)}
          >
            {messages.previousSite}
          </button>
          <span aria-live="polite">
            {messages.sitePosition(screen.site.offset + 1, screen.site.total)}
          </span>
          <button
            id="site-next"
            className="quiet"
            aria-disabled={busy || screen.site.offset + 1 >= screen.site.total}
            onClick={() => step(1)}
          >
            {messages.nextSite}
          </button>
        </nav>
      )}
      {screen.site?.unavailable && (
        <p className="muted">{messages.locationUnavailable}</p>
      )}
      {problem && <ProblemNotice problem={problem} />}
    </>
  );
}

export function ScopeList({ overview }: { overview: View }) {
  const { messages, text } = useDisplay();
  return (
    <>
      <h2 className="section-title">{messages.indexedScopes}</h2>
      <ul className="rows" aria-label={messages.indexedScopes}>
        {overview.scopes.map((scope, index) => (
          <li key={index}>
            <strong>{text(scope.label)}</strong>
            <span className="row-detail">
              {scope.detail && text(scope.detail)}
            </span>
          </li>
        ))}
      </ul>
    </>
  );
}
export function SitePreview({
  line,
  location,
}: {
  line: string;
  location: Location;
}) {
  const { messages } = useDisplay();
  const code = useRef<HTMLElement>(null);
  const mark = useRef<HTMLElement>(null);
  const [start, end] = useMemo(() => {
    const column = location.column;
    if (column === undefined) return [undefined, undefined];
    const bytes = new TextEncoder().encode(line);
    const offset = (byte: number) =>
      byte <= bytes.length && (bytes[byte] & 0xc0) !== 0x80
        ? new TextDecoder().decode(bytes.subarray(0, byte)).length
        : undefined;
    const start = offset(column);
    if (start === undefined) return [undefined, undefined];
    const rangeEnd = location.end;
    const end =
      rangeEnd && rangeEnd[0] === location.line
        ? offset(rangeEnd[1])
        : rangeEnd
          ? line.length
          : undefined;
    const characterLength = (line.codePointAt(start) ?? 0) > 0xffff ? 2 : 1;
    return [
      start,
      end !== undefined && end > start ? end : start + characterLength,
    ];
  }, [line, location]);
  useLayoutEffect(() => {
    const box = code.current;
    if (!box) return;
    const frame = box.parentElement!;
    const update = () => {
      frame.classList.toggle("clips-start", box.scrollLeft > 1);
      frame.classList.toggle(
        "clips-end",
        box.scrollLeft + box.clientWidth + 1 < box.scrollWidth,
      );
    };
    if (mark.current) {
      const left =
        mark.current.getBoundingClientRect().left -
        box.getBoundingClientRect().left +
        box.scrollLeft;
      box.scrollLeft = Math.max(0, left - 24);
    }
    update();
    box.addEventListener("scroll", update);
    const observer = new ResizeObserver(update);
    observer.observe(box);
    return () => {
      observer.disconnect();
      box.removeEventListener("scroll", update);
    };
  }, [line, start, end]);
  return (
    <div className="site-preview-frame">
      <code
        className="site-preview"
        tabIndex={0}
        ref={code}
        aria-label={messages.sitePreview}
      >
        {start === undefined ? (
          line
        ) : (
          <>
            {line.slice(0, start)}
            <mark ref={mark}>{line.slice(start, end)}</mark>
            {line.slice(end)}
          </>
        )}
      </code>
    </div>
  );
}

function shortRelationshipPath(path: string) {
  const parts = path.split("/");
  return parts.length > 2 ? "…/" + parts.slice(-2).join("/") : path;
}

export function PathLabel({ path, wrap }: { path: string; wrap?: boolean }) {
  const parts = wrap
    ? (path.match(/[^/:]*[/:]|[^/:]+/g) ?? [])
    : path
        .split("/")
        .map((part, index, all) =>
          index + 1 < all.length ? part + "/" : part,
        );
  return (
    <span
      className={wrap ? "source-path wrap-path" : "source-path"}
      title={path}
    >
      {parts.map((part, index) => (
        <Fragment key={index}>
          <span>{part}</span>
          {index + 1 < parts.length && <wbr />}
        </Fragment>
      ))}
    </span>
  );
}

function Facts({ view }: { view: View }) {
  const { messages, text } = useDisplay();
  if (view.facts.length === 0) return null;
  const internal = new Set(["key", "provenance", "syntaxProvenance", "symbol"]);
  const list = (facts: typeof view.facts) => (
    <dl className="facts">
      {facts.map(({ label, value }) => (
        <div key={label.id}>
          <dt>{text(label)}</dt>
          <dd>
            {typeof value === "string" &&
            (label.id === "file" ||
              (label.id === "scope" && value.includes("/"))) ? (
              <PathLabel path={value} />
            ) : (
              text(value)
            )}
          </dd>
        </div>
      ))}
    </dl>
  );
  const technical = view.facts.filter((item) => internal.has(item.label.id));
  return (
    <>
      {list(view.facts.filter((item) => !internal.has(item.label.id)))}
      {!!technical.length && (
        <details>
          <summary>{messages.technicalDetails}</summary>
          {list(technical)}
        </details>
      )}
    </>
  );
}

export function Coverage({
  coverage,
  wrapPaths,
}: {
  coverage: CoverageInfo;
  wrapPaths?: boolean;
}) {
  const { messages, text, gapDescription } = useDisplay();
  const label = {
    recorded: messages.recordedCoverage,
    partial: messages.missingEvidence,
    unavailable: messages.coverageUnavailable,
  }[coverage.status];
  return (
    <Disclosure className={"coverage " + coverage.status}>
      <Button slot="trigger">{label}</Button>
      <DisclosurePanel>
        {coverage.issues > 0 && (
          <p>{messages.indexingNotes(coverage.issues)}</p>
        )}
        <ul>
          {coverage.layers.map((entry, index) => (
            <li key={index}>
              {text(entry.label)} · {text(entry.value)}
            </li>
          ))}
        </ul>
        {coverage.notes.length > 0 && (
          <ul>
            {coverage.notes.map((note, index) => (
              <li key={index}>
                {wrapPaths && note.id === "gapNote" && note.path ? (
                  <>
                    {note.code} · <PathLabel path={note.path} wrap /> ·{" "}
                    {gapDescription(note.code)}
                  </>
                ) : (
                  text(note)
                )}
              </li>
            ))}
          </ul>
        )}
        {coverage.issues > coverage.notes.length && (
          <p>{messages.browseGapRows}</p>
        )}
      </DisclosurePanel>
    </Disclosure>
  );
}
