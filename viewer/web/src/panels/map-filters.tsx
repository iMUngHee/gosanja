import { useId, type RefObject } from "react";
import { Button, Dialog, DialogTrigger, Popover } from "react-aria-components";
import type { MapReply, MapRequest } from "../../bindings/gosanja_web.js";
import { mapRoles } from "../data/navigation.ts";
import { useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { AtlasIcon } from "../icons/icons.tsx";

type Roles = NonNullable<MapRequest["roles"]>;

export function MapFilters({
  scene,
  testFilesAvailable,
  boundary,
  toolbar,
  hideTests,
  roles,
  minimum,
  setHideTests,
  setRoles,
  setMinimum,
  onOpenChange,
}: {
  scene?: Extract<MapReply, { kind: "scene" }>;
  testFilesAvailable?: boolean;
  boundary?: Element;
  toolbar: RefObject<HTMLElement | null>;
  hideTests: boolean;
  roles: Roles;
  minimum: number;
  setHideTests: (hideTests: boolean) => void;
  setRoles: (roles: Roles) => void;
  setMinimum: (minimum: number) => void;
  onOpenChange: (open: boolean) => void;
}) {
  const { messages, formatNumber } = useDisplay();
  const id = useId();
  const copy = useMapCopy();
  const filter = copy.filter;
  const roleLabel = copy.referenceRoles;
  const hidden = formatNumber(scene?.hidden_directions ?? 0);
  const eligible = formatNumber(scene?.eligible_directions ?? 0);

  function clearFilters() {
    setHideTests(false);
    setRoles([]);
    setMinimum(1);
  }

  return (
    <div className="map-filters">
      {hideTests &&
        scene &&
        testFilesAvailable &&
        (scene.hidden_test_definitions ?? scene.hidden_test_files) > 0 && (
          <button type="button" onClick={() => setHideTests(false)}>
            {scene.hidden_test_definitions === undefined
              ? copy.hiddenTestFiles(formatNumber(scene.hidden_test_files))
              : copy.hiddenDefinitions(
                  formatNumber(scene.hidden_test_definitions),
                )}
          </button>
        )}
      {!!roles.length && (
        <button type="button" onClick={() => setRoles([])}>
          {copy.hiddenOtherRoles(
            roles.map((role) => messages.structure.roles[role]).join(", "),
          )}
        </button>
      )}
      {minimum > 1 && (
        <button type="button" onClick={() => setMinimum(1)}>
          {copy.hiddenBelow(formatNumber(minimum))}
        </button>
      )}
      <DialogTrigger onOpenChange={onOpenChange}>
        <Button className="map-filter-trigger" aria-label={filter}>
          <AtlasIcon name="filter" />
        </Button>
        <Popover
          placement="bottom end"
          triggerRef={toolbar}
          boundaryElement={boundary}
          className="compound-filter-popover map-filter-popover"
        >
          <Dialog aria-label={filter} className="map-filter-dialog">
            <section
              className="map-filter-section"
              role="group"
              aria-labelledby={id + "-tests"}
            >
              <h3 id={id + "-tests"}>{copy.filterTests}</h3>
              {testFilesAvailable === false ? (
                <p className="map-test-impact">{copy.testFilesUnavailable}</p>
              ) : (
                <Button
                  className="map-filter-tests"
                  aria-pressed={Boolean(testFilesAvailable && !hideTests)}
                  isDisabled={!testFilesAvailable}
                  autoFocus={testFilesAvailable}
                  onPress={() => setHideTests(!hideTests)}
                >
                  {messages.includeTests}
                </Button>
              )}
              {hideTests && testFilesAvailable !== false && (
                <p className="map-test-impact">
                  {!scene
                    ? copy.loadingScope
                    : scene.hidden_test_definitions === undefined
                      ? copy.testImpact(
                          formatNumber(scene.hidden_test_files),
                          formatNumber(scene.hidden_snapshot_test_files),
                        )
                      : [
                          copy.hiddenDefinitions(
                            formatNumber(scene.hidden_test_definitions),
                          ),
                          copy.hiddenTestFiles(
                            formatNumber(scene.hidden_test_files),
                          ),
                        ].join(" · ")}
                </p>
              )}
            </section>
            <section
              className="map-filter-section"
              role="group"
              aria-labelledby={id + "-roles"}
            >
              <h3 id={id + "-roles"}>{roleLabel}</h3>
              <div className="map-filter-roles">
                {mapRoles.map((role) => (
                  <button
                    key={role}
                    type="button"
                    role="checkbox"
                    autoFocus={!testFilesAvailable && role === mapRoles[0]}
                    aria-checked={roles.includes(role)}
                    onClick={() =>
                      setRoles(
                        roles.includes(role)
                          ? roles.filter((entry) => entry !== role)
                          : [...roles, role],
                      )
                    }
                  >
                    <span className="map-role-mark" aria-hidden="true">
                      {roles.includes(role) ? "✓" : ""}
                    </span>
                    {messages.structure.roles[role]}
                  </button>
                ))}
              </div>
            </section>
            <section
              className="map-filter-section"
              role="group"
              aria-labelledby={id + "-minimum"}
            >
              <label className="map-filter-range">
                <span id={id + "-minimum"}>{copy.minimum}</span>
                <input
                  type="range"
                  aria-labelledby={id + "-minimum"}
                  min={1}
                  max={Math.max((scene?.maximum_references ?? 1) + 1, minimum)}
                  value={minimum}
                  onChange={(event) =>
                    setMinimum(event.currentTarget.valueAsNumber)
                  }
                />
                <output>{formatNumber(minimum)}</output>
              </label>
            </section>
            <footer className="map-filter-footer">
              <p role="status">
                {scene
                  ? copy.filterImpact(eligible, hidden)
                  : copy.loadingScope}
              </p>
              <Button className="shell-button" onPress={clearFilters}>
                {copy.clearFilters}
              </Button>
            </footer>
          </Dialog>
        </Popover>
      </DialogTrigger>
      {scene &&
        scene.hidden_directions > 0 &&
        scene.directions.length === 0 && (
          <div className="map-filter-empty">
            <span role="status">{copy.emptyFilters}</span>
            <button type="button" onClick={clearFilters}>
              {copy.clearFilters}
            </button>
          </div>
        )}
    </div>
  );
}
