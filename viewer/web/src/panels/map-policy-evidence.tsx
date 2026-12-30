import { useContext } from "react";
import type {
  Location,
  MapPolicyDirection,
  ReportCountBasis,
} from "../../bindings/gosanja_web.js";
import { DisplayLocale, useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { countBasis, reportCountingCopy } from "../i18n/report-copy.ts";

export function MapPolicyEvidence({
  rule,
  evidence,
  mapReferences,
  basis,
  withoutTestFiles,
  selectedRoles,
  openSource,
}: {
  rule?: string;
  evidence: MapPolicyDirection;
  mapReferences?: number;
  basis?: ReportCountBasis;
  withoutTestFiles: boolean;
  selectedRoles: boolean;
  openSource: (location: Location) => void;
}) {
  const locale = useContext(DisplayLocale);
  const copy = useMapCopy();
  const { formatNumber } = useDisplay();
  const lines = evidence.locations.length;
  const siteNotes = [
    evidence.listed_sites > lines &&
      copy.sitesOnLines(
        formatNumber(evidence.listed_sites),
        formatNumber(lines),
      ),
    evidence.remaining_sites > 0 &&
      copy.sitesNotListed(formatNumber(evidence.remaining_sites)),
  ].filter(Boolean);
  return (
    <section className="map-policy-evidence" aria-label={copy.policy}>
      <p className="map-policy-verdict">
        {evidence.verdict && (
          <strong>{copy.policyVerdict[evidence.verdict]}</strong>
        )}
        {evidence.forbidden_with_test_permission &&
          " · " + copy.policyVerdict["test-only"]}
        {evidence.verdict && rule && " · "}
        {rule && <code>{rule}</code>}
      </p>
      <dl>
        <div>
          <dt>{copy.reportCount}</dt>
          <dd>
            {evidence.references === undefined
              ? copy.countUnavailable
              : copy.siteCount(formatNumber(BigInt(evidence.references)))}
            {evidence.references !== undefined && basis && (
              <small>
                {countBasis(
                  {
                    sites: basis.reference_site,
                    without: basis.exclude_tests ? "tests" : undefined,
                  },
                  locale,
                )}
              </small>
            )}
          </dd>
        </div>
        <div>
          <dt>{copy.mapCount}</dt>
          <dd>
            {mapReferences === undefined
              ? copy.noMapLine
              : copy.siteCount(formatNumber(mapReferences))}
            {mapReferences !== undefined && (
              <small>
                {countBasis(
                  {
                    sites: "all",
                    without: withoutTestFiles ? "test-files" : undefined,
                    roles: selectedRoles,
                  },
                  locale,
                )}
              </small>
            )}
          </dd>
        </div>
        {evidence.unplaced !== undefined && evidence.unplaced !== "0" && (
          <div>
            <dt>{copy.unresolvedTargetReferences}</dt>
            <dd>{copy.siteCount(formatNumber(BigInt(evidence.unplaced)))}</dd>
          </div>
        )}
      </dl>
      <p className="map-detail-basis">
        {basis && reportCountingCopy(basis, locale) + " "}
        {copy.mapCountBasis}
      </p>
      {evidence.locations.length > 0 && (
        <ul>
          {evidence.locations.map((location) => (
            <li key={location.file + ":" + location.line}>
              <button type="button" onClick={() => openSource(location)}>
                {location.file}:{location.line + 1}
              </button>
            </li>
          ))}
        </ul>
      )}
      {siteNotes.length > 0 && (
        <p className="map-detail-basis">{siteNotes.join(" · ")}</p>
      )}
    </section>
  );
}
