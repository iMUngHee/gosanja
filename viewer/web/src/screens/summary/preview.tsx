import { useEffect, useMemo, useState } from "react";
import {
  Button,
  Disclosure,
  DisclosurePanel,
  Link,
} from "react-aria-components";
import type { MapReply } from "../../../bindings/gosanja_web.js";
import type { Send } from "../../data/browser-worker.js";
import type { OpenMap } from "../../data/navigation.js";
import { useMapCopy } from "../../i18n/map-copy.js";
import { CompoundMap } from "../../map/compound-map.js";
import { compoundGraph, mapItemTitle } from "../../map/scene-data.js";

type Scene = Extract<MapReply, { kind: "scene" }>;
const root = { kind: "snapshot" } as const;
const noop = () => {};

export function SummaryPreview({
  send,
  rule,
  hideTests,
  theme,
  openMap,
  korean,
}: {
  send: Send;
  rule?: string;
  hideTests: boolean;
  theme: string;
  openMap: OpenMap;
  korean: boolean;
}) {
  const [scene, setScene] = useState<Scene>();
  const [failed, setFailed] = useState(false);
  const copy = useMapCopy();
  const listLabel = korean ? "지도 항목 목록" : "Map items";
  const graph = useMemo(() => compoundGraph(scene), [scene]);
  const number = useMemo(
    () => new Intl.NumberFormat(korean ? "ko" : "en").format,
    [korean],
  );
  const staticPresentation = useMemo(
    () => ({
      ink: new Map<number, string>(),
      verdicts: new Map<number, string>(),
      icon: new Map<number, HTMLImageElement>(),
      pins: [],
    }),
    [],
  );
  useEffect(() => {
    let active = true;
    setFailed(false);
    setScene(undefined);
    void send({
      kind: "map",
      query: {
        scope: root,
        policy_rule: rule,
        hide_tests: hideTests,
        action: { kind: "scene" },
      },
    }).then(
      (reply) => {
        if (active && reply.kind === "map" && reply.result.kind === "scene")
          setScene(reply.result);
      },
      () => {
        if (active) setFailed(true);
      },
    );
    return () => {
      active = false;
    };
  }, [send, rule, hideTests]);
  if (!scene)
    return (
      <p className="summary-note" role="status">
        {failed ? copy.canvas.unavailable : copy.canvas.loading}
      </p>
    );
  return (
    <div className="summary-preview">
      <div className="summary-preview-canvas" aria-hidden="true" inert>
        <CompoundMap
          {...staticPresentation}
          items={graph.items}
          directions={graph.directions}
          flow="down"
          toggleDirection={noop}
          canReset={false}
          scope="summary-preview"
          fitAll
          showCardCounts
          alwaysLabels={false}
          formatNumber={number}
          label={{ map: copy.map, sites: copy.siteCount, ...copy.canvas }}
          onPins={noop}
          onUnplacedLabels={noop}
          onSelect={noop}
          onShared={noop}
          enter={noop}
          describe={() => []}
          theme={theme}
        />
      </div>
      <Disclosure className="summary-preview-disclosure">
        <Button slot="trigger" className="summary-more">
          {listLabel}
        </Button>
        <DisclosurePanel>
          <nav className="summary-preview-links" aria-label={copy.scope}>
            {scene.cards
              .filter((card) => !card.expanded)
              .map((card) => {
                const key = card.key;
                return (
                  <Link
                    key={JSON.stringify(key)}
                    onPress={() => {
                      if (key.kind === "policy-module" && rule) {
                        void openMap(
                          { kind: "policy-module", rule, name: key.name },
                          { hideTests, policyRule: rule },
                        );
                      } else if (
                        key.kind === "directory" ||
                        key.kind === "module-directory"
                      ) {
                        void openMap(
                          { kind: "directory", path: key.path },
                          { hideTests, policyRule: rule },
                        );
                      } else if (key.kind === "file") {
                        const separator = key.path.lastIndexOf("/");
                        const directory =
                          separator < 0 ? "." : key.path.slice(0, separator);
                        void openMap(
                          { kind: "directory", path: directory },
                          {
                            selection: { kind: "file", path: key.path },
                            hideTests,
                            policyRule: rule,
                          },
                        );
                      }
                    }}
                  >
                    {mapItemTitle(key)}
                  </Link>
                );
              })}
          </nav>
        </DisclosurePanel>
      </Disclosure>
    </div>
  );
}
