import { formatNumber, messages } from "./messages.js";
import { Fragment } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";
import type {
  Location,
  Problem,
  Route,
  Row,
  View,
  CoverageInfo,
} from "../bindings/gosanja_web.js";
import { ProblemNotice } from "./notice.js";
import { AtlasIcon } from "./icons.js";
import type { RefObject } from "preact";
import type { Navigation } from "./address.js";
import type { CachedSource } from "./source.js";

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
  definitions,
  view,
  problem,
  heading,
  canGoBack,
  sourceOpen,
  sitePending,
  siteProblem,
  siteFilterNotice,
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
  definitions?: View;
  view?: View;
  problem?: Problem;
  heading: RefObject<HTMLHeadingElement | null>;
  canGoBack: boolean;
  sourceOpen: boolean;
  sitePending: boolean;
  siteProblem?: Problem;
  siteFilterNotice: boolean;
  overview: View;
  go: (route: Route, focus?: Location) => void;
  back: () => void;
  rowAction: (row: Row) => void;
  pageAction: (forward: boolean) => void;
  stepSite: (direction: -1 | 1) => void;
  close?: () => void;
}) {
  const directory =
    screen.route.kind === "files" ? screen.route.directory : undefined;
  const sites =
    screen.route.kind === "sites" || screen.route.kind === "related-sites";
  const selectedDefinition =
    screen.route.kind === "entity"
      ? screen.route.key
      : screen.owner?.kind === "entity"
        ? screen.owner.key
        : undefined;
  const fileDefinitions = screen.route.kind === "file" ? view : definitions;
  const selectedLocation = view?.rows.find(
    (row) => row.location?.kind === "definition",
  )?.location;
  const definitionRows =
    fileDefinitions &&
    screen.route.kind === "entity" &&
    view &&
    selectedLocation &&
    !fileDefinitions.rows.some(
      (row) =>
        row.route?.kind === "entity" && row.route.key === selectedDefinition,
    )
      ? [
          ...fileDefinitions.rows,
          {
            label: view.title,
            route: screen.route,
            location: selectedLocation,
            provenance: [],
          },
        ].sort((a, b) => (a.location?.line ?? 0) - (b.location?.line ?? 0))
      : fileDefinitions?.rows;
  const currentSite = useRef<HTMLLIElement>(null);
  useLayoutEffect(() => {
    currentSite.current?.scrollIntoView({
      block: "nearest",
      inline: "nearest",
    });
  }, [screen.site?.offset, view]);
  return (
    <section class="detail-panel panel" aria-label={messages.selectionDetails}>
      <div class="detail-actions">
        {canGoBack && (
          <button class="quiet" onClick={back}>
            <AtlasIcon name="back" /> {messages.back}
          </button>
        )}
        {close && (
          <button class="quiet" onClick={close}>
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
            <nav class="breadcrumbs" aria-label={messages.entityBreadcrumb}>
              {view.breadcrumb.slice(0, -1).map((row, index) => (
                <button
                  id={"crumb-" + index}
                  class="text-button"
                  key={index}
                  onClick={() => rowAction(row)}
                >
                  {row.label}
                </button>
              ))}
            </nav>
          )}
          <h2
            id="detail-title"
            class="detail-title"
            tabIndex={-1}
            ref={heading}
          >
            {directory === "" ? (
              messages.projectFiles
            ) : screen.route.kind === "file" || directory !== undefined ? (
              <PathLabel path={view.title} />
            ) : (
              view.title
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
            <p class="result-count" aria-live="polite">
              {messages.results(view.total)}
              {view.excluded !== undefined &&
                " · " + messages.excludedByFilters(view.excluded)}
            </p>
          )}
          {screen.route.kind === "file" ? (
            <section class="file-summary" aria-label={messages.fileSummary}>
              <Facts view={view} />
            </section>
          ) : (
            <Facts view={view} />
          )}
          {view.coverage && <Coverage coverage={view.coverage} />}
          {directory === "" && <ScopeList overview={overview} />}
          {view.links.length > 0 && (
            <nav class="view-links" aria-label={messages.relatedViews}>
              {view.links.map((row, index) => (
                <button
                  id={"link-" + index}
                  class="quiet"
                  key={index}
                  onClick={() => rowAction(row)}
                >
                  {row.route?.kind === "relationships" && (
                    <AtlasIcon
                      name={row.route.incoming ? "incoming" : "outgoing"}
                    />
                  )}
                  {row.label}
                  {row.count !== undefined && (
                    <span class="kind-badge">{formatNumber(row.count)}</span>
                  )}
                </button>
              ))}
            </nav>
          )}
          {definitionRows && (
            <section aria-label={messages.definitionsInFile}>
              <h3 class="section-title">{messages.definitionsInFile}</h3>
              <ul class="rows file-definitions">
                {definitionRows.map((row, index) => (
                  <li key={index}>
                    <button
                      class="text-button"
                      aria-current={
                        row.route?.kind === "entity" &&
                        row.route.key === selectedDefinition
                          ? "location"
                          : undefined
                      }
                      onClick={() => rowAction(row)}
                    >
                      {row.label}
                    </button>
                    {row.location && (
                      <span class="muted">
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
              <ul class="rows" aria-label={messages.recordedResults}>
                {view.rows.map((row, index) => {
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
                            class="text-button"
                            onClick={() => rowAction(row)}
                          >
                            {sites && row.location ? (
                              (row.container ?? fileLine(row.location))
                            ) : row.label.includes("/") ? (
                              <PathLabel path={row.label} />
                            ) : (
                              row.label
                            )}
                          </button>
                        ) : (
                          <strong>{row.label}</strong>
                        )}
                        {row.badge && (
                          <span class="kind-badge">
                            {row.badge.replace(
                              /\bref\b/g,
                              messages.referenceKind,
                            )}
                          </span>
                        )}
                        {row.detail && row.detail !== row.location?.file && (
                          <span class="row-detail">{row.detail}</span>
                        )}
                        {snippet !== undefined && (
                          <code class="site-preview">{snippet}</code>
                        )}
                        {!!row.provenance.length && (
                          <details class="row-provenance">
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
                            class="quiet"
                            onClick={() => {
                              if (row.location)
                                go(
                                  { kind: "file", path: row.location.file },
                                  row.location,
                                );
                            }}
                          >
                            <PathLabel path={positionLabel(row.location)} />
                          </button>
                        ) : (
                          <span class="location">
                            <PathLabel path={positionLabel(row.location)} />
                          </span>
                        ))}
                    </li>
                  );
                })}
              </ul>
            )}
          {directory === undefined && view.total === 0 && (
            <p class="empty">
              {(view.excluded ?? 0) > 0
                ? messages.noFilteredRows
                : view.coverage?.status === "unavailable"
                  ? messages.noEvidence
                  : messages.noRecordedRows}
            </p>
          )}
          {directory === undefined &&
            (view.next !== undefined || screen.previous.length > 0) && (
              <div class="paging" aria-label={messages.resultPages}>
                <button
                  class="quiet"
                  disabled={!screen.previous.length}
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
                  class="quiet"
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
  return (
    <>
      {screen.relationship && <p class="row-detail">{screen.relationship}</p>}
      {screen.site && (
        <nav class="paging" aria-label={messages.relationshipEvidence}>
          <button
            id="site-previous"
            class="quiet"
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
            class="quiet"
            aria-disabled={busy || screen.site.offset + 1 >= screen.site.total}
            onClick={() => step(1)}
          >
            {messages.nextSite}
          </button>
        </nav>
      )}
      {screen.site?.unavailable && (
        <p class="muted">{messages.locationUnavailable}</p>
      )}
      {problem && <ProblemNotice problem={problem} />}
    </>
  );
}

export function ScopeList({ overview }: { overview: View }) {
  return (
    <>
      <h2 class="section-title">{messages.indexedScopes}</h2>
      <ul class="rows" aria-label={messages.indexedScopes}>
        {overview.scopes.map((scope, index) => (
          <li key={index}>
            <strong>{scope.label}</strong>
            <span class="row-detail">{scope.detail}</span>
          </li>
        ))}
      </ul>
    </>
  );
}
export function positionLabel(location: Location) {
  return (
    fileLine(location) +
    (location.column === undefined ? "" : ":" + (location.column + 1))
  );
}

function fileLine(location: Location) {
  return location.file + ":" + (location.line + 1);
}

export function PathLabel({ path }: { path: string }) {
  const parts = path.split("/");
  return (
    <span class="source-path" title={path}>
      {parts.map((part, index) => (
        <Fragment key={index}>
          <span>
            {part}
            {index + 1 < parts.length ? "/" : ""}
          </span>
          {index + 1 < parts.length && <wbr />}
        </Fragment>
      ))}
    </span>
  );
}

function Facts({ view }: { view: View }) {
  if (view.facts.length === 0) return null;
  const internal = ["Key", "Provenance", "Syntax provenance", "Symbol"];
  const list = (facts: typeof view.facts) => (
    <dl class="facts">
      {facts.map((item) => (
        <div key={item.label}>
          <dt>{item.label}</dt>
          <dd>
            {/^(Recorded |Hidden |Sites$)/.test(item.label) &&
            /^\d+$/.test(item.value)
              ? formatNumber(Number(item.value))
              : item.value}
          </dd>
        </div>
      ))}
    </dl>
  );
  const technical = view.facts.filter((item) => internal.includes(item.label));
  return (
    <>
      {list(view.facts.filter((item) => !internal.includes(item.label)))}
      {!!technical.length && (
        <details>
          <summary>{messages.technicalDetails}</summary>
          {list(technical)}
        </details>
      )}
    </>
  );
}

export function Coverage({ coverage }: { coverage: CoverageInfo }) {
  const label = {
    recorded: messages.recordedCoverage,
    partial: messages.missingEvidence,
    unavailable: messages.coverageUnavailable,
  }[coverage.status];
  return (
    <details class={"coverage " + coverage.status}>
      <summary>{label}</summary>
      {coverage.issues > 0 && <p>{messages.indexingNotes(coverage.issues)}</p>}
      <ul>
        {coverage.layers.map((entry, index) => (
          <li key={index}>
            {entry.label}: {entry.value}
          </li>
        ))}
      </ul>
      {coverage.notes.length > 0 && (
        <ul>
          {coverage.notes.map((note, index) => (
            <li key={index}>{note}</li>
          ))}
        </ul>
      )}
      {coverage.issues > coverage.notes.length && (
        <p>{messages.browseGapRows}</p>
      )}
    </details>
  );
}
