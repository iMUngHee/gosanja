import type { ComponentProps, ReactNode } from "react";
import {
  Button,
  ProgressBar,
  Tooltip,
  TooltipTrigger,
} from "react-aria-components";
import type { View } from "../../bindings/gosanja_web.js";
import { useDisplay } from "../i18n/display-text.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { GapKindDisclosure, GapKindList } from "../panels/gap-help.tsx";
import { useCompareText } from "../i18n/compare-messages.ts";
import type { PairedStatus } from "../screens/compare/paired-workspace.tsx";
import type { ShellCopy } from "../i18n/shell-copy.ts";
import { AtlasIcon } from "../icons/icons.tsx";
import { shortcut } from "../ui/shortcut.ts";

function ShortcutButton({
  shortcutKey,
  ...props
}: Omit<ComponentProps<typeof Button>, "ref"> & { shortcutKey: string }) {
  return (
    <Button
      {...props}
      ref={(button) => {
        // React Aria filters aria-keyshortcuts out of its button props.
        button?.setAttribute("aria-keyshortcuts", shortcut(shortcutKey).aria);
      }}
    />
  );
}

export type ShellScreen = "map" | "summary" | "compare";
const screens = [
  { id: "map", icon: "Structure" },
  { id: "summary", icon: "Overview" },
  { id: "compare", icon: "Compare" },
] as const;

export function ViewerShell({
  children,
  copy,
  screen,
  select,
  overview,
  projectName,
  compareStatus,
  openCommand,
  openSettings,
  toggleExplorer,
  toggleReader,
  openGaps,
  scheme,
  language,
  hideTests,
  testFilesAvailable,
  toggleTests,
  drop,
  navigationAvailable,
  progress,
}: {
  children: ReactNode;
  copy: ShellCopy;
  screen: ShellScreen;
  select: (screen: ShellScreen) => void;
  overview?: View;
  projectName?: string;
  compareStatus?: PairedStatus;
  openCommand: () => void;
  openSettings: () => void;
  toggleExplorer: () => void;
  toggleReader: () => void;
  openGaps: () => void;
  scheme: string;
  language: string;
  hideTests: boolean;
  testFilesAvailable?: boolean;
  toggleTests?: () => void;
  drop: (data: DataTransfer) => void;
  navigationAvailable: boolean;
  progress?: { label: string; value?: number; maximum?: number };
}) {
  const { text, messages } = useDisplay();
  const mapCopy = useMapCopy();
  const { labels } = useCompareText();
  const paired = labels.paired;
  const missingTests = compareStatus?.testFiles?.flatMap((available, side) =>
    available ? [] : [side === 0 ? compareStatus.old : compareStatus.current],
  );
  const fact = (id: string) =>
    overview?.facts.find(({ label }) => label.id === id)?.value;
  const title = overview && (projectName ?? text(overview.title));
  const gaps = fact("gaps");
  const definitions = fact("recordedDefinitions");
  const relationships = fact("relationships");
  return (
    <div className="viewer-shell">
      <header className="shell-title">
        <div className="shell-project">
          <AtlasIcon name="mark" />
          <strong>Gosanja</strong>
          {overview && (
            <span className="shell-project-name" title={title}>
              {title}
            </span>
          )}
        </div>
        <ShortcutButton
          className="shell-command-button"
          onPress={openCommand}
          shortcutKey="K"
        >
          <AtlasIcon name="search" />
          <span>{overview ? copy.commandPlaceholder : copy.commandsOnly}</span>
          <kbd>{shortcut("K").label}</kbd>
        </ShortcutButton>
        <div className="shell-title-actions">
          {screen === "map" && overview && (
            <>
              <TooltipTrigger delay={400}>
                <ShortcutButton
                  className="shell-icon-button"
                  aria-label={copy.toggleExplorer}
                  shortcutKey="B"
                  onPress={toggleExplorer}
                >
                  <span
                    className="shell-panel-icon"
                    data-panel-side="left"
                    aria-hidden="true"
                  />
                </ShortcutButton>
                <Tooltip className="shell-tooltip">
                  {copy.toggleExplorer} <kbd>{shortcut("B").label}</kbd>
                </Tooltip>
              </TooltipTrigger>
              <TooltipTrigger delay={400}>
                <ShortcutButton
                  className="shell-icon-button"
                  aria-label={copy.toggleReader}
                  shortcutKey="J"
                  onPress={toggleReader}
                >
                  <span
                    className="shell-panel-icon"
                    data-panel-side="right"
                    aria-hidden="true"
                  />
                </ShortcutButton>
                <Tooltip className="shell-tooltip">
                  {copy.toggleReader} <kbd>{shortcut("J").label}</kbd>
                </Tooltip>
              </TooltipTrigger>
            </>
          )}
        </div>
        {progress && (
          <ProgressBar
            className="shell-title-progress"
            aria-label={progress.label}
            minValue={0}
            maxValue={progress.maximum}
            value={progress.value}
            isIndeterminate={progress.maximum === undefined}
          >
            {({ percentage }) => (
              <span
                style={
                  percentage === undefined
                    ? undefined
                    : { width: percentage + "%" }
                }
              />
            )}
          </ProgressBar>
        )}
      </header>
      <nav className="shell-rail" aria-label={messages.viewerSections}>
        {navigationAvailable &&
          screens.map(({ id, icon }) => (
            <TooltipTrigger delay={400} key={id}>
              <Button
                className="shell-icon-button"
                aria-label={copy[id]}
                aria-current={screen === id ? "page" : undefined}
                onPress={() => select(id)}
              >
                <AtlasIcon name={icon} />
              </Button>
              <Tooltip className="shell-tooltip">{copy[id]}</Tooltip>
            </TooltipTrigger>
          ))}
        <TooltipTrigger delay={400}>
          <ShortcutButton
            className="shell-icon-button shell-settings-button"
            aria-label={copy.settings}
            shortcutKey=","
            onPress={openSettings}
          >
            <AtlasIcon name="settings" />
          </ShortcutButton>
          <Tooltip className="shell-tooltip">
            {copy.settings} <kbd>{shortcut(",").label}</kbd>
          </Tooltip>
        </TooltipTrigger>
      </nav>
      <div
        className="shell-content"
        onDragOver={(event) => event.preventDefault()}
        onDrop={(event) => {
          event.preventDefault();
          drop(event.dataTransfer);
        }}
      >
        {children}
      </div>
      <footer className="shell-status">
        <div className="shell-status-facts">
          {compareStatus ? (
            <>
              <span
                className="shell-compared-snapshots"
                title={compareStatus.old + " → " + compareStatus.current}
              >
                {compareStatus.old} → {compareStatus.current}
              </span>
              {compareStatus.toolsMatch !== undefined && (
                <span>
                  {compareStatus.toolsMatch
                    ? paired.toolsMatch
                    : paired.toolsDiffer}
                </span>
              )}
              {compareStatus.layersMatch !== undefined && (
                <span>
                  {compareStatus.layersMatch
                    ? paired.layersMatch
                    : paired.layersDiffer}
                </span>
              )}
            </>
          ) : overview ? (
            <>
              <span>{copy.wholeSnapshot}</span>
              {definitions && (
                <span>
                  {copy.definitions} {text(definitions)}
                </span>
              )}
              {relationships && (
                <span>
                  {copy.relationships} {text(relationships)}
                </span>
              )}
              {gaps && (
                <Button
                  className="shell-text-button shell-gap-total"
                  onPress={openGaps}
                >
                  <AtlasIcon name="gap" /> {copy.gaps} {text(gaps)}
                </Button>
              )}
              {overview.gap_kinds && overview.gap_kinds.length > 0 && (
                <GapKindDisclosure className="shell-text-button">
                  <GapKindList kinds={overview.gap_kinds} />
                </GapKindDisclosure>
              )}
            </>
          ) : screen !== "compare" ? (
            <span>{copy.noSnapshot}</span>
          ) : null}
        </div>
        <div className="shell-status-preferences">
          {compareStatus?.testFiles ? (
            <Button
              className="shell-text-button shell-compare-tests"
              isDisabled={!compareStatus.testFiles.some(Boolean)}
              aria-pressed={
                !compareStatus.hideTests &&
                compareStatus.testFiles.some(Boolean)
              }
              aria-description={
                missingTests?.length
                  ? paired.missingTestLists(missingTests.join(", "))
                  : undefined
              }
              onPress={compareStatus.toggleTests}
            >
              {!compareStatus.testFiles.some(Boolean)
                ? mapCopy.testStatusUnavailable
                : !compareStatus.hideTests
                  ? copy.includesTests
                  : compareStatus.summaryTestBasis && missingTests?.length
                    ? paired.excludesListedTests
                    : copy.excludesTests}
            </Button>
          ) : overview && screen === "summary" ? (
            <Button
              className="shell-text-button"
              isDisabled
              aria-describedby="summary-test-basis"
            >
              {copy.summaryTestBasis}
            </Button>
          ) : overview && testFilesAvailable !== undefined ? (
            <Button
              className="shell-text-button"
              isDisabled={!testFilesAvailable || !toggleTests}
              aria-pressed={testFilesAvailable && !hideTests}
              aria-description={
                testFilesAvailable ? undefined : mapCopy.testFilesUnavailable
              }
              onPress={toggleTests}
            >
              {testFilesAvailable
                ? hideTests
                  ? copy.excludesTests
                  : copy.includesTests
                : mapCopy.testStatusUnavailable}
            </Button>
          ) : null}
          <Button className="shell-text-button" onPress={openSettings}>
            {scheme}
          </Button>
          <Button className="shell-text-button" onPress={openSettings}>
            {language}
          </Button>
        </div>
      </footer>
    </div>
  );
}
