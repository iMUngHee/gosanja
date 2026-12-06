import { englishCompare } from "./compare-catalog.ts";
import { korean } from "./messages.ko.ts";

const numbers = new Intl.NumberFormat("en");
const plurals = new Intl.PluralRules("en");

const formatNumber = (value: number | bigint) => numbers.format(value);

function counted(value: number, one: string, other: string) {
  return (
    formatNumber(value) + " " + (plurals.select(value) === "one" ? one : other)
  );
}

const messages = {
  compare: englishCompare,
  menu: {
    Overview: "Overview",
    Structure: "Structure",
    Cycles: "Cycles",
    Rules: "Rules",
    Confidence: "Confidence",
    Compare: "Compare",
  },
  sections: {
    Overview: "Overview",
    Structure: "Structure",
    Cycles: "Cycles",
    Rules: "Rules",
    Confidence: "Confidence",
    Compare: "Compare",
  },
  unavailableMenu: {
    Cycles: "This version has no Cycles screen.",
    Rules: "This version has no Rules screen.",
  },
  panes: { Tree: "Tree", Summary: "Summary", Details: "Details" },
  structure: {
    map: "Structure map",
    outside: "Outside references",
    properties: "Map properties",
    legend: "Legend",
    legendDirection: "Dependencies flow downward",
    legendDirectionRight: "Dependencies flow rightward",
    edgeDirectionRight:
      "Layers read from left to right. Arrows point to the referenced item.",
    mapDirection: "Map direction",
    topToBottom: "Top to bottom",
    leftToRight: "Left to right",
    legendCycle: "Cycle return direction",
    legendShared: "Shared route",
    legendMixed: "Mixed kinds in mint",
    legendReferenceCount: "Number of references",
    relationKinds: {
      call: "Call",
      type: "Type",
      constant: "Constant",
      implements: "Implementation",
      other: "Other",
      mixed: "Mixed",
    },
    kindCounts: "Recorded relationship kinds",
    kindCountsNote:
      "Calls and implementations are counted separately from references and can describe the same relationship.",
    callFacts: {
      complete: "Call facts recorded",
      partial: "Partial call facts",
      absent: "No call facts recorded",
    },
    callCoverageGaps: (count: number) =>
      counted(
        count,
        "recorded call coverage gap",
        "recorded call coverage gaps",
      ),
    foldedFacts: "Relationship facts within a card",
    unmappedFacts: {
      without_references: "Recorded directions without references",
      reference_edge_hidden:
        "Recorded directions with references hidden by the filter",
    },
    callCount: (count: number) => counted(count, "call", "calls"),
    implementationCount: (count: number) =>
      counted(count, "implementation", "implementations"),
    unplacedAttribution: {
      source: "Attributed by source",
      target: "Attributed by target",
      root: "Attributed to the root",
    },
    unplacedFacts: "Relationship facts without a placed endpoint",
    "external-relations": "External relationship facts",
    legendTrunk:
      "A shared line connects several directions. Select the line to see its directions.",
    legendCounts:
      "A number beside a branch counts references in that direction.",
    references: (count: number) => counted(count, "reference", "references"),
    omittedFileCounts: (count: number) =>
      counted(count, "card file count omitted", "card file counts omitted"),
    trunkDirections: "Directions on this shared line",
    selectCard: "Select card",
    threshold: "Minimum references",
    thresholdAll: "All",
    hiddenDirections: (count: number) => formatNumber(count) + " hidden",
    outsideMore: (count: number) => "+" + formatNumber(count) + " more",
    directionCount: (count: number) =>
      counted(count, "direction", "directions"),
    loading: "Reading structure…",
    loadingSites: "Reading reference sites…",
    sceneFailed:
      "The map could not be drawn. The structure list is still available.",
    retry: "Retry",
    zoomIn: "Zoom in",
    zoomOut: "Zoom out",
    fit: "Fit map",
    mapOptions: "Map controls",
    scrollAcross: "Scroll map horizontally",
    scrollDown: "Scroll map vertically",
    reveal: "Reveal selection",
    dismissNotices: "Dismiss map notices",
    dismissNoticeAction: "Dismiss",
    offscreen: (count: number) =>
      counted(count, "card", "cards") + " outside view. Pan to see more.",
    omittedMapLabels: (count: number) =>
      counted(count, "label omitted", "labels omitted") +
      ". Hover a line for its count.",
    selectedMapCount: (count: string) => "Selected direction · " + count,
    revealClipped:
      "Both endpoints cannot fit at readable scale. Pan to see each endpoint.",
    root: "Project root",
    breadcrumb: "Map scope",
    open: "Open scope",
    inputs: "Used from outside",
    outputs: "Uses outside",
    allEdges: "Map edges",
    noEdges: "No references between items in this scope.",
    roleFilter: "Reference role",
    allRoles: "All roles",
    roles: {
      roleless: "No recorded role",
      import: "Import",
      write: "Write",
      read: "Read",
      render: "Render",
      generated: "Generated",
      test: "Test",
      "forward-definition": "Forward definition",
      unknown: "Unknown role",
    },
    roleMatchedReferences: (count: number) =>
      formatNumber(count) +
      (count === 1
        ? " reference matches the role"
        : " references match the role"),
    roleFilterCounts: (
      shown: number,
      mismatched: number,
      tests: number,
      dimmed?: { map: number; outside: number },
    ) =>
      formatNumber(shown) +
      " sites shown · " +
      formatNumber(mismatched) +
      " role mismatches" +
      (dimmed
        ? " · " +
          formatNumber(dimmed.map) +
          (dimmed.map === 1
            ? " map direction dimmed"
            : " map directions dimmed") +
          (dimmed.outside
            ? " · " +
              formatNumber(dimmed.outside) +
              (dimmed.outside === 1
                ? " outside direction dimmed"
                : " outside directions dimmed")
            : "")
        : "") +
      (tests ? " · " + formatNumber(tests) + " hidden by the test filter" : ""),
    noRoleSites: "No sites on this arrow match this role.",
    recordedRoleEvidence: "Recorded roles and provenance",
    roleCountExplanation:
      "Counts cover the whole arrow under the current test filter. One site can count under several roles.",
    roleCounts: "By role",
    provenanceCounts: "By provenance",
    edgeDirection:
      "Layers read from top to bottom. Arrows point to the referenced item.",
    counts: (shown: number, hidden: number) =>
      formatNumber(shown) + " shown · " + formatNumber(hidden) + " hidden",
    files: "Files",
    cardFiles: (count: number) => counted(count, "file", "files"),
    outsideScope: "Outside this scope",
    inside: "Internal references",
    missingScope: "That scope is unavailable. Showing the project root.",
    missingGroups: (count: number) =>
      counted(count, "saved group unavailable", "saved groups unavailable"),
    longBookmark: "This action would make the bookmark too long.",
    mapNeedsAll: "Clear the build target filter to open the structure map.",
    sites: "Reference sites",
    target: "Open target",
    earlier: "Previous reference site",
    later: "Next reference site",
    siteShort: "Site",
    earlierPage: "Previous page",
    nextPage: "Next page",
    sitePage: (page: number, total: number) =>
      "Page " + formatNumber(page) + " of " + formatNumber(total),
    more: "More",
    external: "External references",
    unassigned: "Unassigned references",
    coverage: "Reference coverage",
    suggestions: "Grouping suggestions",
    groupsWithheld: (count: number) =>
      counted(
        count,
        "suggestion withheld due to overlap",
        "suggestions withheld due to overlap",
      ),
    applyGroup: "Apply group",
    removeGroup: "Remove group",
    dependencies: "Outgoing definitions",
    unknown: "Without a resolved definition",
    neighbors: "Definition neighbors",
    originalEndpoints: "Original endpoints",
    noPosition: "No recorded location",
    noRows: "No recorded entries.",
    selectionCleared: "The current filter removed the selected reference.",
    siteCleared: "The test filter changed. Select a reference site to open it.",
    coverageStatus: {
      recorded: "Recorded",
      partial: "Partial",
      unavailable: "Unavailable",
    },
  },
  snapshotPicker: "Switch snapshot",
  displayLanguage: "Language",
  browserDefaultLanguage: "Browser default",
  theme: "Theme",
  pageTitle: "Gosanja snapshot viewer",
  openSnapshot: "Open a snapshot",
  openDescription:
    "Browse definitions, relationships and recorded gaps in a Gosanja snapshot.",
  dropSnapshot: "Drop a snapshot folder",
  chooseEightFiles: "Or choose its eight files.",
  chooseFolder: "Choose folder",
  chooseSnapshotFolder: "Choose snapshot folder",
  chooseFiles: "Choose files",
  chooseSnapshotFiles: "Choose snapshot files",
  snapshotBaseUrl: "Snapshot base URL",
  openUrl: "Open URL",
  filesValidated: "Snapshot files validated",
  typicalSnapshotUrl: "https://host.example/snapshot/",
  startWorker: "Starting the snapshot worker…",
  cancel: "Cancel",
  retryInput: "Retry last input",
  openAnother: "Open another",
  returnToSnapshot: "Return to snapshot",
  workerFailed:
    "The snapshot worker could not start or ran out of resources. Try another input.",
  workerUnreadable:
    "The browser could not read a response from the snapshot worker.",
  workerTransferFailed:
    "The browser could not transfer the input to the worker.",
  requestCancelled: "Request cancelled.",
  savedUrlFailed: "The saved snapshot URL could not be opened.",
  externalBookmark:
    "This bookmark points to a different site. Review the address and choose Open URL to load it.",
  snapshotFailed: "The snapshot could not be opened.",
  dropFailed: "The dropped folder could not be read. Try the file chooser.",
  readUrlFailed: "The URL could not be read.",
  readingFile: (file: string, current: number, total: number) =>
    "Reading " +
    file +
    " (" +
    formatNumber(current) +
    "/" +
    formatNumber(total) +
    ")",

  viewerNavigation: "Viewer navigation",
  viewerSections: "Viewer sections",
  structurePanes: "Structure panes",
  includeTests: "Include tests",
  counting: "Counting…",
  hiddenCountUnavailable: "Hidden count unavailable",
  countingHiddenFiles: "Counting hidden files…",
  fileTree: "File tree",
  browseSnapshot: "Browse snapshot",
  files: "Files",
  targets: "Targets",
  entities: "Entities",
  externals: "Externals",
  gaps: "Gaps",
  searchDefinitions: "Search definitions",
  definitionPlaceholder: "Name or symbol",
  find: "Find",
  clearTarget: "Clear target",
  parentFolder: "Parent folder",
  directoryChildren: "Directory children",
  openFileMarker: "Open file",
  directorySummary: "Directory summary",
  readingDirectory: "Reading directory…",
  noPaths: "No paths in this selection.",
  fileTreeFailed: "The file tree could not be opened.",
  selectionFailed: "The selection could not be opened.",
  relationshipSiteFailed: "The relationship site could not be opened.",
  relationshipSitesChanged:
    "Test visibility changed. Choose a site from the updated evidence list.",

  snapshotSummary: "Snapshot summary",
  projectFiles: "Project files",
  openStructure: "Open structure",
  projectFilesAndFolders: "Project files and folders",
  projectFilePages: "Project file pages",
  previousPaths: "Previous paths",
  morePaths: "More paths",
  openRecordedGaps: "Open recorded gaps",

  back: "Back",
  selectionDetails: "Selection details",
  closeDetails: "Close details",
  readingSelection: "Reading selection…",
  entityBreadcrumb: "Entity breadcrumb",
  relatedViews: "Related views",
  definitionsInFile: "Definitions in file",
  fileDefinitionCount: (count: number) =>
    counted(count, "definition", "definitions"),
  fileSummary: "File summary",
  recordedResults: "Recorded results",
  evidenceSources: "Recorded by",
  resultPages: "Result pages",
  previousResults: "Previous results",
  moreResults: "More results",
  relationshipEvidence: "Relationship evidence",
  previousSite: "Previous site",
  nextSite: "Next site",
  locationUnavailable: "No source position was recorded for this site.",
  indexedScopes: "Indexed scopes and layers",
  technicalDetails: "Technical details",
  recordedCoverage: "Coverage",
  missingEvidence: "Some evidence is missing",
  coverageUnavailable: "Coverage unavailable",
  browseGapRows: "Open Gaps to browse the recorded gap rows.",
  noFilteredRows: "No rows match the active filters.",
  noEvidence: "The required evidence is unavailable for this selection.",
  noRecordedRows: "No matching rows were recorded.",

  source: "Source",
  sourceEvidence: "Source evidence",
  attachSource: "Attach source file",
  sourceFileAction: "File",
  sourceFolderAction: "Folder",
  sourceWrapAction: "Wrap",
  sourceCopyAction: "Copy",
  sourceCodeAction: "Highlighted source",
  previousMatchAction: "Previous",
  nextMatchAction: "Next",
  replaceSource: "Replace source",
  chooseSourceFolder: "Choose source folder",
  detach: "Detach",
  checkingSource: "Checking source…",
  hashVerified: "SHA-256 verified",
  findInSource: "Find in source",
  previousMatch: "Previous match",
  nextMatch: "Next match",
  noMatches: "No matches",
  wrapLines: "Wrap lines",
  showHighlightedSource: "Show highlighted source",
  selectAndCopy: "Select and copy source",
  sourceCopied: "Source copied.",
  sourceCopyPrompt: (key: string) => `Source selected. Press ${key} to copy.`,
  sourceDetails: "Source positions and coverage",
  fullSource: "Full verified source",
  verifiedSource: "Verified source text",
  recordedSourcePoint: "Recorded source point",
  referenceTargetUnavailable:
    "The snapshot has no source location for the referenced definition.",
  sourceLine: "Line",
  sourceColumn: "Column",
  byteColumn: "Recorded column in UTF-8 bytes",
  sourceColumnUnit: "Counted in UTF-16 code units from 1",
  findDefinitionAtPosition: "Find definition at position",
  sourceOpenFailed: "The source could not be opened.",
  sourceFolderPrompt:
    "Choose the project folder used to create this snapshot to see verified source.",
  sourceMissingFromFolder: (count: number, path: string) =>
    `The browser can supply only part of a selected folder. It supplied ${counted(count, "file", "files")} without ${path}. Choose the project folder containing ${path.split("/")[0]}, or attach the file directly.`,
  selectedTarget: (label: string) => "Target: " + label,
  targetFilter: "Target filter",
  lineNumber: (line: number) => "Line " + line,
  sourceMarker: (kind: string, count: number) =>
    counted(count, kind, kind + "s"),
  sitePreview: "Verified source line",
  siteCount: (count: number) => counted(count, "site", "sites"),
  // The binding encodes the recorded u64 as decimal to preserve every digit.
  referenceCount: (count: string) =>
    numbers.format(BigInt(count)) +
    (count === "1" ? " reference" : " references"),
  snapshotRequired: "Open a snapshot first.",
  technicalDiagnostic: "Technical diagnostic",
  copyDiagnostic: "Copy technical diagnostic",
  diagnosticCopied: "Diagnostic copied.",
  diagnosticCopyFailed: "The diagnostic could not be copied.",
  requestFailed: "The viewer could not finish this request.",
  oneBundle: "Choose one snapshot folder or its files.",
  duplicateFile: "More than one file has this name.",
  missingFile: "This required file is missing.",
  dropOneFolder: "Drop one snapshot folder at a time.",
  directFolder: "Choose the folder containing the snapshot files directly.",
  invalidUrl: "Enter an HTTPS snapshot base URL or a path on this host.",
  urlQuery:
    "Enter a bundle URL without a query. Signed object links can be downloaded separately and opened as files.",
  fixedLimits: "The viewer uses fixed input limits. Try a smaller input.",
  unreadableResponse:
    "The response could not be read. Check the network, host URL and allowed origin, or open the downloaded files.",
  incompleteTable:
    "The response ended while reading the table. Retry or open it locally.",
  hostStatus: (status: number) => "The host returned HTTP " + status + ".",

  filesHidden: (count: number) => counted(count, "file hidden", "files hidden"),
  directoryPaths: (total: number, excluded?: number) =>
    counted(total, "recorded path", "recorded paths") +
    (excluded ? " · " + formatNumber(excluded) + " excluded" : ""),
  unplacedGaps: (count: number) =>
    counted(count, "gap without a file", "gaps without a file"),
  results: (count: number) => counted(count, "result", "results"),
  lines: (count: number) => counted(count, "line", "lines"),
  excluded: (count: number) => formatNumber(count) + " excluded",
  excludedByFilters: (count: number) =>
    formatNumber(count) + " excluded by browse filters",
  matchLine: (line: number) => "Match on line " + line,
  indexingNotes: (count: number) =>
    counted(count, "indexing note describes", "indexing notes describe") +
    " what evidence is available for this selection.",
  pageRange: (first: number, last: number, total: number) =>
    formatNumber(first) +
    "–" +
    formatNumber(last) +
    " of " +
    formatNumber(total),
  sitePosition: (current: number, total: number) =>
    formatNumber(current) + " / " + formatNumber(total),
  errorLine: (line: number) => " · line " + line,
  limit: (
    name: string,
    maximum: string,
    observed: string,
    excess: string,
    atLeast: boolean,
  ) => {
    const minimum = atLeast ? "at least " : "";
    return (
      name +
      ": maximum " +
      maximum +
      ", observed " +
      minimum +
      observed +
      ", over by " +
      minimum +
      excess +
      ". The limit is fixed in this viewer."
    );
  },
};

const english = { messages, formatNumber };

export type Catalog = typeof english;

export const catalogs = { en: english, ko: korean() };
