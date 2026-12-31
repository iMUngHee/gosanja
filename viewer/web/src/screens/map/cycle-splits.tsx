import { useState } from "react";
import type {
  MapCycleAnalysis,
  MapDirectionRow,
  MapKey,
} from "../../../bindings/gosanja_web.js";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { AtlasIcon } from "../../icons/icons.tsx";

export function CycleSplits({
  analysis: { splits, excluded_kinds },
  directions,
  title,
  choose,
}: {
  analysis: MapCycleAnalysis;
  directions: MapDirectionRow[];
  title: (key: MapKey) => string;
  choose: (direction: number) => void;
}) {
  const { formatNumber } = useDisplay();
  const copy = useMapCopy();
  const [expanded, setExpanded] = useState(false);
  return (
    <section aria-label={copy.splitDirections}>
      <h3>{copy.splitDirections}</h3>
      <p className="cycle-split-note">
        {splits.length ? copy.splitHelp : copy.noSplit}
      </p>
      {excluded_kinds.length > 0 && (
        <p className="cycle-split-note">
          {copy.cycleExclusions(excluded_kinds.join(", "))}
        </p>
      )}
      {splits.length > 0 && (
        <ul className="map-evidence-rows">
          {splits
            .slice(0, expanded ? undefined : 4)
            .map(({ direction, lost_pairs, references }) => {
              const {
                key: { from, to },
                references: total,
              } = directions[direction];
              return (
                <li key={direction}>
                  <button type="button" onClick={() => choose(direction)}>
                    <AtlasIcon name="outgoing" />
                    <span className="cycle-split-path">
                      {title(from)} → {title(to)} ·{" "}
                      {copy.siteCount(formatNumber(references))}
                      {total !== references &&
                        " " + copy.splitTotal(formatNumber(total))}
                    </span>
                    <small>{copy.fewerPairs(formatNumber(lost_pairs))}</small>
                    <AtlasIcon name="forward" />
                  </button>
                </li>
              );
            })}
        </ul>
      )}
      {splits.length > 4 && (
        <button
          type="button"
          className="map-more-dependencies"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? copy.showFewerDependencies : copy.showAllDependencies}
        </button>
      )}
    </section>
  );
}
