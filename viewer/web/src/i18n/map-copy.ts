import { useContext } from "react";
import { DisplayLocale } from "./display-text.ts";
import type { MapGapPlace } from "../../bindings/gosanja_web.js";

type GapNames = Partial<Record<MapGapPlace["kind"], string>>;

const en = {
  map: "Map",
  explorer: "Explorer",
  filterTree: "Filter file tree",
  overview: "Overview",
  source: "Source",
  definitions: "Definitions",
  outgoing: "Outgoing",
  incoming: "Incoming",
  gaps: "Unindexed places",
  up: "Parent scope",
  home: "Snapshot",
  board: "Layer map",
  show: "Enter scope",
  enterRow: (name: string) => `Enter scope: ${name}`,
  wholeFile: "Whole file",
  selectedDefinition: "Selected definition",
  enterDefinition: "Open definition map",
  openDefinitionSide: (side: "old" | "new") => `Open ${side} snapshot`,
  expiredDefinition:
    "The selected definition is no longer recorded in this file.",
  hiddenDefinitionFile: "The test filter hides this file.",
  hiddenDefinitions: (count: string) => `${count} definitions hidden by tests`,
  memberCount: (count: string) => `${count} members`,
  internalReferences: (count: string) => `${count} sites within this group`,
  toggleDefinition: (name: string, expanded: boolean) =>
    expanded ? `Collapse ${name}` : `Expand ${name}`,
  revealPeer: (count: string, name: string) =>
    `Show ${name} · ${count} definitions offscreen`,
  returnToDefinition: (name: string) => `Return to ${name}`,
  shared: "Shared line",
  singleDirection: "Single dependency",
  feedbackDirection: "Feedback direction",
  noEntries: "No recorded items.",
  moreBelow: "More below",
  select: "Choose an item or dependency.",
  back: "Previous source",
  forward: "Next source",
  policy: "Structure rule report",
  reportCount: "Report",
  mapCount: "Map",
  countUnavailable: "Count unavailable",
  noMapLine: "No line",
  mapCountBasis:
    "The map counts all reference sites retained by its current filters.",
  unresolvedTargetReferences: "Target definition unresolved",
  cycle: "Cycle",
  cycleExclusions: (kinds: string) =>
    `Cycle counts exclude references to ${kinds}. The map still shows them.`,
  splitFilters:
    "Clear the role filter and set minimum references to 1 to see which directions split this cycle.",
  splitLimit:
    "This cycle is too large to check each direction here. Run gosanja structure cycles on the snapshot.",
  splitTotal: (count: string) => `(${count} total)`,
  splitBasis: (count: string, total: string) =>
    `${count} of ${total} sites ${count === "1" ? "counts" : "count"} toward this split.`,
  cycleTarget: (included: boolean): string =>
    included ? "Counted in cycle" : "Excluded from cycle",
  splitDirections: "Directions that split this cycle",
  splitHelp:
    "Removing all counted sites in one direction would leave fewer file pairs able to reach each other. Select a direction to inspect its sites.",
  noSplit: "Removing any one direction would leave this cycle connected.",
  fewerPairs: (count: string) =>
    `${count} fewer ${count === "1" ? "pair" : "pairs"}`,
  policyVerdict: {
    allowed: "Allowed",
    "test-only": "Tests only",
    violation: "Forbidden",
    held: "Held",
  },
  evidencePages: "Evidence pages",
  explorerWidth: "Explorer width",
  readerWidth: "Reader width",
  browseEvidence: "Browse evidence",
  loadingScope: "Opening map.",
  layoutFailed: (scope: string, recovered: boolean) =>
    `Could not draw ${scope}.${recovered ? " Showing the previous scope." : ""} Open a subfolder or narrow the filters.`,
  retry: "Try again",
  expiredCycle: "The saved cycle is unavailable in this scope.",
  expiredSite: "The previous reference location could not be restored.",
  canvas: {
    loading: "Opening map",
    unavailable: "The map could not be drawn.",
    fit: "Fit",
    zoomIn: "Zoom in",
    zoomOut: "Zoom out",
    zoom: "Map zoom percentage",
    down: "Top to bottom",
    right: "Left to right",
    reset: "Reset layout",
    minimap: "Minimap",
  },
  mapItems: "Map items",
  legend: "Map legend",
  widen: "Widen reader",
  lineUnit: " lines",
  policyUnavailable: (reason: string, file?: string) => {
    switch (reason) {
      case "AttachmentRead":
        return `Could not read ${file ?? "the structure report files"}.`;
      case "PartialAttachment":
        return file
          ? `Missing ${file}. The structure report is incomplete.`
          : "The structure report is incomplete.";
      case "InvalidReport":
        return "Invalid data in structure-report.json.";
      case "InvalidMembership":
        return "Invalid rule or module assignments in structure-report.json.";
      case "SnapshotMismatch":
        return "structure-report.json belongs to another snapshot.";
      case "PolicyMismatch":
        return "gosanja.toml does not match structure-report.json.";
      case "UnsupportedDescriptor":
        return "Unsupported structure.json descriptor.";
      case "UnsupportedVersion":
        return "Unsupported structure-report.json version.";
      case "ByteLimit":
        return "The structure report exceeds the size limit.";
      default:
        return "Could not verify structure-report.json.";
    }
  },
  scope: "Map scope",
  files: "files",
  unplacedCounts: "Unplaced direction counts",
  unplaced: "Unplaced",
  fileDefinitions: "Definitions in file",
  previousSource: "Previously opened source",
  previousDependencies: "Previously selected dependencies",
  gapNames: {
    "opaque-region": "Unread region",
    "open-call": "Call without a target",
    "symbol-collision": "Definitions sharing a symbol",
    "overlapping-bodies": "Overlapping bodies",
    unanchored: "Record without a definition",
  } as GapNames,
  largestDependencies: "Largest dependencies",
  dependedFiles: "Most depended-on files",
  dependingFiles: (count: string) =>
    `${count} ${count === "1" ? "file depends" : "files depend"} on it`,
  homeModule: "In module",
  homeFolder: "In folder",
  rootFolder: "Root folder",
  modules: "Modules and their roles",
  partUsers: {
    file: "Where this file is used",
    folder: "Where this folder is used",
    module: "Where this module is used",
  },
  partReliance: {
    file: "What this file depends on",
    folder: "What this folder depends on",
    module: "What this module depends on",
  },
  openPart: {
    file: "Open this file",
    folder: "Open this folder",
    module: "Open this module",
  },
  noRecordedReferences: "No references are recorded.",
  moreNames: (count: string) => `and ${count} more`,
  showAllParts: (count: string) => `Show all ${count}`,
  showAllDependencies: "Show all",
  showFewerDependencies: "Show less",
  gapsIncludeHiddenTests: "Includes hidden test files",
  noRepresentativeFile: "No representative file could be determined.",
  chooseSourceFile: "Choose a file",
  chooseInExplorer: "Choose a file in Explorer",
  gapKinds: "Unindexed places by kind",
  noGaps: "No unindexed places in this scope.",
  gapNoFile: "No recorded file",
  unobservedSource: "Check which project or build includes this file.",
  previousGapPage: "Previous results",
  nextGapPage: "Next results",
  closeFind: "Close file search",
  openFind: "Find in file",
  drawnBasis:
    "Dependencies match the test, role and minimum reference filters.",
  dependencyBasis: "Dependencies match the test and role filters.",
  groupingLabel: "Group references by",
  grouping: "Group by",
  dependingFile: "Depending file",
  referencedDefinition: "Referenced definition",
  evidenceUnavailable: "Evidence is unavailable in this scope.",
  noLocation: "No recorded location",
  unlocated: "without a location",
  unplacedTargets: "unplaced targets",
  unplacedTargetCount: (count: string) =>
    count + (count === "1" ? " unplaced target" : " unplaced targets"),
  openTarget: "Open target",
  filter: "Filter",
  filterTests: "Tests",
  referenceRoles: "Reference roles",
  minimum: "Minimum references",
  testFilesUnavailable: "All files counted · test list unavailable",
  testStatusUnavailable: "Test list unavailable",
  clearFilters: "Clear filters",
  emptyFilters: "No dependencies match these filters.",
  references: (count: string) =>
    `${count} map ${count === "1" ? "reference" : "references"}`,
  siteCount: (count: string) => `${count} ${count === "1" ? "site" : "sites"}`,
  sitesOnLines: (sites: string, lines: string) =>
    `${sites} ${sites === "1" ? "site" : "sites"} on ${lines} ${lines === "1" ? "line" : "lines"}`,
  sitesNotListed: (count: string) =>
    `${count} more ${count === "1" ? "site" : "sites"} in the report without a location`,
  cardFileCount: (count: string) =>
    `${count} ${count === "1" ? "file" : "files"}`,
  cardDefinitionCount: (count: string) =>
    `${count} ${count === "1" ? "definition" : "definitions"}`,
  mapDependencyTotal: (label: string, items: string, references: string) =>
    `${label} · ${items} map ${items === "1" ? "item" : "items"} · ${references} ${references === "1" ? "site" : "sites"}`,
  dependencyTotal: (
    label: string,
    groups: string,
    references: string,
    incoming: boolean,
  ) =>
    `${label} · ${groups} ${incoming ? (groups === "1" ? "file" : "files") : groups === "1" ? "definition" : "definitions"} · ${references} ${references === "1" ? "site" : "sites"}`,
  outsideDependencies: (label: string, references: string) =>
    `${label} beyond this scope · ${references} ${references === "1" ? "site" : "sites"}`,
  groupTotal: (groups: string, references: string) =>
    `${groups} ${groups === "1" ? "group" : "groups"} · ${references} ${references === "1" ? "site" : "sites"}`,
  hiddenTestFiles: (count: string) => `${count} test files hidden`,
  hiddenOtherRoles: (roles: string) => `Hide references other than ${roles}`,
  hiddenBelow: (minimum: string) => `Hide fewer than ${minimum} sites`,
  testImpact: (scope: string, snapshot: string) =>
    `Test files hidden · ${scope} in this scope · ${snapshot} in the snapshot`,
  filterImpact: (eligible: string, hidden: string) =>
    `${hidden} of ${eligible} dependencies hidden in this scope`,
};

const ko: typeof en = {
  map: "지도",
  explorer: "탐색기",
  filterTree: "이름으로 찾기",
  overview: "개요",
  source: "원문",
  definitions: "정의",
  outgoing: "나가는 의존",
  incoming: "들어오는 의존",
  gaps: "색인하지 못한 곳",
  up: "상위 범위",
  home: "전체",
  board: "레이어 지도",
  show: "범위 열기",
  enterRow: (name: string) => `${name} 범위 열기`,
  wholeFile: "파일 전체",
  selectedDefinition: "선택한 정의",
  enterDefinition: "정의 지도 열기",
  openDefinitionSide: (side) =>
    side === "old" ? "이전 스냅샷 열기" : "새 스냅샷 열기",
  expiredDefinition: "이 파일에 선택했던 정의가 기록되어 있지 않습니다.",
  hiddenDefinitionFile: "테스트 제외 필터로 이 파일을 숨겼습니다.",
  hiddenDefinitions: (count: string) => `테스트 정의 ${count}개 숨김`,
  memberCount: (count: string) => `멤버 ${count}개`,
  internalReferences: (count: string) => `묶음 내부 참조 ${count}곳`,
  toggleDefinition: (name: string, expanded: boolean) =>
    `${name} ${expanded ? "접기" : "펼치기"}`,
  revealPeer: (count: string, name: string) =>
    `${name} 표시 · 화면 밖 정의 ${count}개`,
  returnToDefinition: (name: string) => `${name} 다시 보기`,
  shared: "여러 의존이 합쳐진 선",
  singleDirection: "의존 하나",
  feedbackDirection: "순환을 만드는 의존",
  noEntries: "기록된 항목이 없습니다.",
  moreBelow: "아래에 더 있습니다",
  select: "항목이나 의존을 선택하세요.",
  back: "원문 뒤로",
  forward: "원문 앞으로",
  policy: "구조 규칙 보고서",
  reportCount: "보고서",
  mapCount: "지도",
  countUnavailable: "수를 확인할 수 없음",
  noMapLine: "선 없음",
  mapCountBasis: "지도는 현재 필터를 적용하고 남은 참조 위치를 모두 셉니다.",
  unresolvedTargetReferences: "대상 정의를 찾지 못함",
  cycle: "순환",
  cycleExclusions: (kinds) =>
    `순환 계산에서 ${kinds} 참조를 뺐습니다. 지도에는 그대로 표시합니다.`,
  splitFilters:
    "순환을 나누는 방향을 보려면 참조 종류 필터를 해제하고 최소 참조 수를 1로 설정하세요.",
  splitLimit:
    "이 순환은 파일과 방향이 많아 화면에서 분리 효과를 계산하기 어렵습니다. 스냅샷에 gosanja structure cycles를 실행하세요.",
  splitTotal: (count) => `(전체 ${count}곳)`,
  splitBasis: (count, total) =>
    `전체 ${total}곳 중 ${count}곳이 순환 계산에 쓰였습니다.`,
  cycleTarget: (included) =>
    included ? "순환 계산에 포함" : "순환 계산에서 제외",
  splitDirections: "순환을 나누는 방향",
  splitHelp:
    "한 방향의 참조를 모두 없앴을 때 서로 오갈 수 있는 파일 쌍이 얼마나 줄어드는지 보여 줍니다. 방향을 선택해 참조 위치를 확인하세요.",
  noSplit: "어느 한 방향을 없애도 모든 파일이 서로 오갈 수 있습니다.",
  fewerPairs: (count) => `${count}쌍 감소`,
  policyVerdict: {
    allowed: "허용",
    "test-only": "테스트만 허용",
    violation: "허용 안 함",
    held: "판정 보류",
  },
  evidencePages: "근거 페이지",
  explorerWidth: "탐색기 너비",
  readerWidth: "원문 패널 너비",
  browseEvidence: "탐색 메뉴",
  loadingScope: "지도를 여는 중",
  layoutFailed: (scope, recovered) =>
    `${scope} 지도를 그리지 못했습니다.${recovered ? " 이전 범위의 지도를 보여 줍니다." : ""} 하위 폴더를 열거나 필터로 표시할 항목을 줄이세요.`,
  retry: "다시 시도",
  expiredCycle: "이 범위에서 저장한 순환을 찾을 수 없습니다.",
  expiredSite: "이전에 선택한 참조 위치를 복원할 수 없습니다.",
  canvas: {
    loading: "지도를 여는 중",
    unavailable: "지도를 표시할 수 없습니다.",
    fit: "화면에 맞추기",
    zoomIn: "확대",
    zoomOut: "축소",
    zoom: "지도 확대 비율",
    down: "위에서 아래로",
    right: "왼쪽에서 오른쪽으로",
    reset: "자동 배치로 되돌리기",
    minimap: "미니맵",
  },
  mapItems: "지도 항목",
  legend: "지도 범례",
  widen: "넓게 보기",
  lineUnit: "줄",
  policyUnavailable: (reason, file) => {
    switch (reason) {
      case "AttachmentRead":
        return `${file ?? "구조 규칙 파일"}을 읽을 수 없습니다.`;
      case "PartialAttachment":
        return file
          ? `구조 규칙 보고서에 필요한 파일이 없습니다. ${file}`
          : "구조 규칙 보고서에 필요한 파일이 누락됐습니다.";
      case "InvalidReport":
        return "structure-report.json의 데이터가 올바르지 않습니다.";
      case "InvalidMembership":
        return "structure-report.json의 규칙 또는 모듈 배정이 올바르지 않습니다.";
      case "SnapshotMismatch":
        return "structure-report.json이 현재 스냅샷과 일치하지 않습니다.";
      case "PolicyMismatch":
        return "gosanja.toml과 structure-report.json이 일치하지 않습니다.";
      case "UnsupportedDescriptor":
        return "지원하지 않는 structure.json 형식입니다.";
      case "UnsupportedVersion":
        return "지원하지 않는 structure-report.json 버전입니다.";
      case "ByteLimit":
        return "구조 규칙 보고서가 크기 제한을 초과했습니다.";
      default:
        return "structure-report.json을 검증할 수 없습니다.";
    }
  },
  scope: "지도 범위",
  files: "파일",
  unplacedCounts: "선에 놓지 못한 참조 수",
  unplaced: "미배치",
  fileDefinitions: "파일의 정의",
  previousSource: "이전에 연 원문",
  previousDependencies: "이전에 고른 의존",
  gapNames: {
    "opaque-region": "읽지 못한 구간",
    "open-call": "대상을 찾지 못한 호출",
    "symbol-collision": "심볼이 같은 정의",
    "overlapping-bodies": "본문이 겹치는 정의",
    unanchored: "정의를 찾지 못한 기록",
  },
  largestDependencies: "참조가 많은 의존",
  dependedFiles: "가장 많이 의존받는 파일",
  dependingFiles: (count) => `파일 ${count}개가 의존`,
  homeModule: "속한 모듈",
  homeFolder: "속한 폴더",
  rootFolder: "최상위 폴더",
  modules: "모듈과 역할",
  partUsers: {
    file: "이 파일을 쓰는 곳",
    folder: "이 폴더를 쓰는 곳",
    module: "이 모듈을 쓰는 곳",
  },
  partReliance: {
    file: "이 파일이 의존하는 곳",
    folder: "이 폴더가 의존하는 곳",
    module: "이 모듈이 의존하는 곳",
  },
  openPart: {
    file: "이 파일 열기",
    folder: "이 폴더 열기",
    module: "이 모듈 열기",
  },
  noRecordedReferences: "기록된 참조가 없습니다.",
  moreNames: (count) => `외 ${count}개`,
  showAllParts: (count) => `${count}개 모두 보기`,
  showAllDependencies: "모두 보기",
  showFewerDependencies: "접기",
  gapsIncludeHiddenTests: "숨긴 테스트 파일 포함",
  noRepresentativeFile: "이 묶음의 대표 파일을 정할 수 없습니다.",
  chooseSourceFile: "파일을 고르세요",
  chooseInExplorer: "탐색기에서 파일 고르기",
  gapKinds: "색인하지 못한 곳의 종류",
  noGaps: "이 범위에는 색인하지 못한 곳이 없습니다.",
  gapNoFile: "기록된 파일 없음",
  unobservedSource: "어떤 프로젝트나 빌드에 이 파일이 포함되는지 확인하세요.",
  previousGapPage: "이전 결과",
  nextGapPage: "다음 결과",
  closeFind: "파일 찾기 닫기",
  openFind: "파일에서 찾기",
  drawnBasis: "테스트, 참조 종류, 최소 참조 수를 적용한 의존입니다.",
  dependencyBasis: "테스트와 참조 종류를 적용한 의존입니다.",
  groupingLabel: "묶는 기준",
  grouping: "묶는 기준",
  dependingFile: "의존하는 쪽",
  referencedDefinition: "가리키는 정의",
  evidenceUnavailable: "이 범위에서 근거를 찾을 수 없습니다.",
  noLocation: "기록된 위치 없음",
  unlocated: "위치 없음",
  unplacedTargets: "미배치 대상",
  unplacedTargetCount: (count: string) => "미배치 대상 " + count + "개",
  openTarget: "대상 열기",
  filter: "필터",
  filterTests: "테스트",
  referenceRoles: "참조 종류",
  minimum: "참조가 이 수보다 적은 의존 숨기기",
  testFilesUnavailable: "전체 파일 기준 · 테스트 목록 없음",
  testStatusUnavailable: "테스트 목록 없음",
  clearFilters: "필터 모두 끄기",
  emptyFilters: "필터에 맞는 의존이 없습니다.",
  references: (count) => `지도 참조 ${count}곳`,
  siteCount: (count) => `${count}곳`,
  sitesOnLines: (sites, lines) => `${sites}곳 · ${lines}행에 걸침`,
  sitesNotListed: (count) => `보고서에 위치 없이 수만 적힌 ${count}곳 더 있음`,
  cardFileCount: (count) => `파일 ${count}개`,
  cardDefinitionCount: (count) => `정의 ${count}개`,
  mapDependencyTotal: (label, items, references) =>
    `${label} · 지도 항목 ${items}개 · ${references}곳`,
  dependencyTotal: (label, groups, references, incoming) =>
    `${label} · ${incoming ? "파일" : "정의"} ${groups}개 · ${references}곳`,
  outsideDependencies: (label, references) =>
    `범위 밖 ${label} · ${references}곳`,
  groupTotal: (groups, references) => `그룹 ${groups}개 · 참조 ${references}곳`,
  hiddenTestFiles: (count) => `테스트 파일 ${count}개 숨김`,
  hiddenOtherRoles: (roles) => `${roles} 외 숨김`,
  hiddenBelow: (minimum) => `${minimum}곳 미만 숨김`,
  testImpact: (scope, snapshot) =>
    `숨긴 테스트 파일 · 이 범위 ${scope}개 · 스냅샷 전체 ${snapshot}개`,
  filterImpact: (eligible, hidden) =>
    `이 범위에서 의존 ${eligible}개 중 ${hidden}개 숨김`,
};

const mapCopy = { en, ko };

export function useMapCopy() {
  return mapCopy[useContext(DisplayLocale)];
}
