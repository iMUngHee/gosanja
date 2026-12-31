import { createContext } from "react";
import { useContext } from "react";
import type {
  DisplayMessage,
  DisplayText,
  LimitName,
} from "../../bindings/gosanja_web.js";
import type { Locale } from "./locale.ts";
import { catalogs } from "./messages.ts";

export const DisplayLocale = createContext<Locale>("en");

type Label = Exclude<
  DisplayMessage["id"],
  | "number"
  | "directorySummary"
  | "fileSummary"
  | "gapOnly"
  | "externalSummary"
  | "layerSummary"
  | "scopeLayer"
  | "layerState"
  | "gapNote"
  | "advisory"
  | "testEvidenceUnavailable"
  | "relationKinds"
  | "gapTitle"
>;

const labelPairs: Record<Label, readonly [en: string, ko: string]> = {
  attributes: ["Attributes", "속성"],
  browseTargets: ["Browse targets", "빌드 대상 찾기"],
  callLine: ["Call line", "호출 줄"],
  callObservation: ["Call observation", "호출 관측"],
  callPoint: ["Call point", "호출 지점"],
  callRange: ["Call range", "호출 범위"],
  collisionMembers: ["Collision members", "충돌 그룹의 구성원"],
  containedEntities: ["Contained entities", "포함된 엔티티"],
  declaration: ["Declaration", "선언"],
  declarations: ["Declarations", "선언 목록"],
  definitionBody: ["Definition body", "정의 본문"],
  definitionName: ["Definition name", "정의 이름"],
  directives: ["Directives", "지시문"],
  droppedLocalReferences: ["Dropped local references", "제외한 로컬 참조"],
  entities: ["Entities", "엔티티"],
  entity: ["Entity", "엔티티"],
  externalPackages: ["External packages", "외부 패키지"],
  externalSymbols: ["External symbols", "외부 심볼"],
  externalSymbol: [
    "External or unresolved symbol",
    "외부 심볼 또는 확인되지 않은 심볼",
  ],
  file: ["File", "파일"],
  fileGaps: ["File gaps", "파일의 근거 공백"],
  fileNotRecorded: ["File was not recorded", "파일이 기록되지 않았습니다"],
  files: ["Files", "파일"],
  gap: ["Gap", "근거 공백"],
  gaps: ["Gaps", "근거 공백"],
  hiddenDefinitions: ["Hidden definitions", "숨긴 정의"],
  hiddenFiles: ["Hidden files", "숨긴 파일"],
  hiddenGaps: ["Hidden gaps", "숨긴 근거 공백"],
  hiddenRelationships: ["Hidden relationships", "숨긴 관계"],
  incomingRelationships: ["Incoming relationships", "이 항목을 참조하는 곳"],
  indexedFiles: ["Indexed files", "인덱싱된 파일"],
  key: ["Key", "키"],
  kind: ["Kind", "종류"],
  language: ["Language", "언어"],
  listIndexedFiles: ["List all indexed files", "인덱싱된 파일 모두 보기"],
  noBodyRange: ["No body range recorded", "본문 범위가 기록되지 않았습니다"],
  noOutline: [
    "No outline was recorded for this entity.",
    "이 엔티티의 구문 개요가 기록되지 않았습니다.",
  ],
  noRecordedDefinition: ["No recorded definition", "기록된 정의 없음"],
  outgoingRelationships: ["Outgoing relationships", "이 항목이 참조하는 대상"],
  outline: ["Outline", "구문 개요"],
  outsideScopes: ["Outside recorded scopes", "기록된 범위 밖"],
  parentFolder: ["Parent folder", "상위 폴더"],
  parentOutline: ["Parent outline", "상위 구문 개요"],
  producer: ["Producer", "생성 도구"],
  provenance: ["Provenance", "출처"],
  qualifiers: ["Qualifiers", "한정자"],
  recordedDefinitions: ["Recorded definitions", "기록된 정의"],
  recordedFiles: ["Recorded files", "기록된 파일"],
  recordedGaps: ["Recorded gaps", "기록된 근거 공백"],
  recordedLines: ["Recorded lines", "기록된 줄 수"],
  recordedRange: ["Recorded range", "기록된 범위"],
  reference: ["Reference", "참조"],
  relatedGaps: ["Related gaps", "관련 근거 공백"],
  relationshipSites: ["Relationship sites", "관계가 나타나는 지점"],
  relationships: ["Relationships", "관계"],
  scope: ["Scope", "범위"],
  search: ["Search", "검색"],
  sites: ["Sites", "지점"],
  snapshotSchema: ["Snapshot schema", "스냅샷 스키마"],
  symbol: ["Symbol", "심볼"],
  syntaxImport: ["Syntax import", "구문에서 확인한 가져오기"],
  syntaxOutline: ["Syntax outline", "구문 개요"],
  syntaxProvenance: ["Syntax provenance", "구문 근거 출처"],
  syntaxRows: ["Syntax rows", "구문 기록"],
  targets: ["Targets", "빌드 대상"],
  testClassification: ["Test classification", "테스트 분류"],
  visibility: ["Visibility", "가시성"],
  bindingFailed: [
    "The viewer could not read data from the snapshot model.",
    "뷰어가 스냅샷 모델의 데이터를 읽지 못했습니다.",
  ],
  invalidRequest: [
    "The snapshot request has an invalid format.",
    "스냅샷 요청 형식이 잘못되었습니다.",
  ],
  viewerLimit: [
    "Input exceeds the snapshot viewer limit.",
    "스냅샷 뷰어의 입력 한도를 초과했습니다.",
  ],
  unsupportedSnapshot: [
    "This snapshot version is not supported.",
    "이 버전의 스냅샷은 지원하지 않습니다.",
  ],
  tableOrder: [
    "Snapshot tables arrived out of order.",
    "스냅샷 테이블을 읽는 순서가 잘못되었습니다.",
  ],
  unknownTable: ["Unknown snapshot table.", "알 수 없는 스냅샷 테이블입니다."],
  missingTable: [
    "A required snapshot table is missing.",
    "필수 스냅샷 테이블이 빠져 있습니다.",
  ],
  malformedInput: [
    "A snapshot file contains invalid data.",
    "스냅샷 파일에 잘못된 데이터가 있습니다.",
  ],
  countMismatch: [
    "The number of records differs from the manifest.",
    "레코드 수가 매니페스트와 다릅니다.",
  ],
  duplicateRecord: [
    "The snapshot contains a duplicate record.",
    "스냅샷에 중복 레코드가 있습니다.",
  ],
  danglingRecord: [
    "A snapshot record refers to a missing item.",
    "스냅샷 레코드가 누락된 항목을 참조합니다.",
  ],
  containmentCycle: [
    "The snapshot contains a containment cycle.",
    "스냅샷의 포함 관계에 순환이 있습니다.",
  ],
  beginSnapshot: [
    "Begin a snapshot import first.",
    "먼저 스냅샷 가져오기를 시작하세요.",
  ],
  snapshotRequired: ["Open a snapshot first.", "먼저 스냅샷을 여세요."],
  attachSource: [
    "Attach source for this file.",
    "이 파일의 원문을 첨부하세요.",
  ],
  missingSourceFile: [
    "The source file is not recorded.",
    "스냅샷에 이 원문 파일이 기록되지 않았습니다.",
  ],
  missingSourceDigest: [
    "The snapshot has no digest for this path.",
    "스냅샷에 이 경로의 해시가 없습니다.",
  ],
  sourceSizeMismatch: [
    "Source length differs from the snapshot.",
    "원문 크기가 스냅샷과 다릅니다.",
  ],
  sourceDigestMismatch: [
    "Source SHA-256 differs from the snapshot.",
    "원문의 SHA-256이 스냅샷과 다릅니다.",
  ],
  sourceInvalidUtf8: [
    "The verified source is not UTF-8.",
    "검증된 원문이 UTF-8 형식이 아닙니다.",
  ],
  sourceLimit: [
    "The source exceeds the byte limit.",
    "원문이 바이트 한도를 초과했습니다.",
  ],
  positionLine: [
    "The line is outside the source.",
    "줄 번호가 원문 범위를 벗어났습니다.",
  ],
  positionColumn: [
    "The column is outside the line or inside a character.",
    "열 번호가 줄을 벗어났거나 문자 중간을 가리킵니다.",
  ],
  positionOffset: [
    "The byte offset is outside the source.",
    "바이트 위치가 원문 범위를 벗어났습니다.",
  ],
  positionReversed: [
    "The range ends before it starts.",
    "범위의 끝이 시작보다 앞에 있습니다.",
  ],
  positionLimit: [
    "The source coordinate exceeds the position representation.",
    "원문 좌표가 표시할 수 있는 범위를 초과했습니다.",
  ],
  positionOtherFile: [
    "The reported position belongs to another file.",
    "기록된 위치는 다른 파일에 있습니다.",
  ],
  invalidQueryLimit: [
    "Page size must be between 1 and 200.",
    "한 페이지의 항목 수는 1부터 200까지입니다.",
  ],
  unknownEntity: [
    "The entity is not recorded in this snapshot.",
    "스냅샷에 이 엔티티가 기록되지 않았습니다.",
  ],
  unknownScope: [
    "The scope is not recorded in this snapshot.",
    "스냅샷에 이 범위가 기록되지 않았습니다.",
  ],
  unknownTarget: [
    "The target is not recorded in this snapshot.",
    "스냅샷에 이 빌드 대상이 기록되지 않았습니다.",
  ],
  unknownRelation: [
    "The relationship is not recorded in this snapshot.",
    "스냅샷에 이 관계가 기록되지 않았습니다.",
  ],
  unknownOutlinePath: [
    "No outline was recorded at this path.",
    "이 경로에 구문 개요가 기록되지 않았습니다.",
  ],
};

const layerLabels: Record<string, readonly [string, string]> = {
  base: ["Base", "기본 계층"],
  syntax: ["Syntax", "구문 계층"],
  calls: ["Calls", "호출 계층"],
  build: ["Build", "빌드 계층"],
};

const layerStates: Record<string, readonly [string, string]> = {
  present: ["available", "있음"],
  absent: ["unavailable", "없음"],
  failed: ["failed", "실패"],
  "not-requested": ["not requested", "요청 안 함"],
  unknown: ["unknown", "알 수 없음"],
};

const relationLabels: Record<string, readonly [string, string]> = {
  ref: ["reference", "참조"],
  call: ["call", "호출"],
  import: ["import", "가져오기"],
  implements: ["implements", "구현"],
  "impl-self-type": ["implementation self type", "구현의 자기 타입"],
  "impl-trait": ["implemented trait", "구현한 트레이트"],
  unknown: ["unknown", "알 수 없음"],
};

const gapDescriptions: Record<string, readonly [string, string]> = {
  "symbol-collision": [
    "Several definitions share a symbol",
    "여러 정의가 같은 심볼을 사용함",
  ],
  "undecodable-document": [
    "The document's position encoding is unknown",
    "문서의 위치 인코딩을 알 수 없음",
  ],
  "document-outside-root": [
    "The document has no valid path inside the indexed directory",
    "문서 경로가 색인한 폴더 안의 올바른 경로가 아님",
  ],
  "source-unavailable": [
    "The source file is missing or unreadable",
    "원문 파일이 없거나 읽을 수 없음",
  ],
  "position-out-of-range": [
    "A position is outside its line or inside a character",
    "열 위치가 줄 밖이거나 문자 중간을 가리킴",
  ],
  "unattributed-references": [
    "References could not be assigned to an enclosing definition",
    "참조를 감싸는 정의를 찾지 못함",
  ],
  "overlapping-bodies": [
    "Definition bodies overlap without nesting",
    "정의 본문이 포함 관계 없이 겹침",
  ],
  "missing-layer": [
    "The adapter did not provide this optional layer",
    "어댑터가 선택 사항인 이 계층을 제공하지 않음",
  ],
  "failed-layer": [
    "An optional layer failed or returned invalid data",
    "선택 사항인 계층이 실패했거나 잘못된 데이터를 반환함",
  ],
  unanchored: [
    "An anchor matches no definition or more than one",
    "앵커에 맞는 정의가 없거나 여러 개임",
  ],
  "open-call": [
    "A reported call could not be matched to a reference",
    "기록된 호출에 대응하는 참조를 찾지 못함",
  ],
  "opaque-region": [
    "An area could not be read by the syntax layer",
    "구문 계층이 처리하지 못한 영역이 있음",
  ],
  "unknown-build-context": [
    "Call evidence names an unreported build context",
    "호출 근거가 보고되지 않은 빌드 환경을 가리킴",
  ],
  "unknown-value": [
    "Some rows were skipped for compatibility",
    "호환성을 위해 일부 레코드를 건너뜀",
  ],
  "skipped-file": [
    "A file was left out in whole or in part",
    "파일 전체 또는 일부가 색인에서 빠짐",
  ],
  "unresolved-root": [
    "The target root could not be matched to an entity",
    "빌드 대상의 루트에 맞는 엔티티를 찾지 못함",
  ],
  "unknown-file": [
    "The build layer names a file outside its indexed documents",
    "빌드 계층이 인덱싱되지 않은 파일을 가리킴",
  ],
  "ambiguous-impl": [
    "Written implementation evidence conflicts",
    "구현에 대해 원문에 적힌 근거가 서로 충돌함",
  ],
  "layer-diagnostic": [
    "The adapter reported a diagnostic for a completed layer",
    "어댑터가 완료한 계층에 대해 진단을 보고함",
  ],
  "unresolved-module": [
    "A module specifier could not be resolved",
    "모듈 지정자가 가리키는 대상을 찾지 못함",
  ],
  "scope-unavailable": [
    "The adapter did not index this scope",
    "어댑터가 이 범위를 색인하지 못함",
  ],
  "ambiguous-scope-reference": [
    "More than one recorded definition matches this reference",
    "이 참조와 일치하는 정의가 여러 개 기록됨",
  ],
  unrecognised: [
    "This viewer does not recognize the recorded gap kind",
    "이 뷰어에서 인식할 수 없는 근거 공백 종류",
  ],
};

const kindDescriptions: Record<string, readonly [string, string]> = {
  constant: ["Constant declaration", "상수 선언"],
  function: ["Function definition", "함수 정의"],
  method: ["Method definition", "메서드 정의"],
  class: ["Class declaration", "클래스 선언"],
  interface: ["Interface declaration", "인터페이스 선언"],
  module: ["Module", "모듈"],
  file: ["Source file", "원문 파일"],
  project: ["Project target", "프로젝트 대상"],
  package: ["Package", "패키지"],
  npm: ["npm package", "npm 패키지"],
  type: ["Type declaration", "타입 선언"],
  variable: ["Variable declaration", "변수 선언"],
  struct: ["Structure declaration", "구조체 선언"],
  enum: ["Enumeration declaration", "열거형 선언"],
  recorded: ["Kind recorded in the snapshot", "스냅샷에 기록된 종류"],
};

const limits: Record<LimitName, readonly [string, string]> = {
  manifestBytes: ["Manifest bytes", "매니페스트 바이트 수"],
  snapshotBytes: ["Snapshot bytes", "스냅샷 바이트 수"],
  snapshotRecords: ["Snapshot records", "스냅샷 레코드 수"],
  tableBytes: ["Table bytes", "테이블 바이트 수"],
  recordBytes: ["Record bytes", "레코드 바이트 수"],
  sourceBytes: ["Source bytes", "원문 바이트 수"],
};

const countLabels = {
  file: ["file", "파일", "개"],
  definition: ["definition", "정의", "개"],
  gap: ["gap", "근거 공백", "건"],
  symbol: ["symbol", "심볼", "개"],
} as const;

const displayFragments = {
  unknownLanguage: ["Unknown language", "언어 미상"],
  noIndexedFile: ["no indexed file", "인덱싱된 파일 없음"],
  uncertainScope: ["scope uncertain", "범위 불명"],
  advisory: ["Advisory", "안내"],
  testClassification: ["test classification:", "테스트 분류에 필요한"],
  evidence: ["evidence", "근거"],
} as const;

function presentation(locale: Locale) {
  const index = locale === "ko" ? 1 : 0;
  const catalog = catalogs[locale];
  const { formatNumber } = catalog;
  const plurals = new Intl.PluralRules(locale);
  const listed = (value: number, kind: keyof typeof countLabels) => {
    const [noun, korean, unit] = countLabels[kind];
    return locale === "ko"
      ? `${korean} ${formatNumber(value)}${unit}`
      : `${formatNumber(value)} ${noun}${plurals.select(value) === "one" ? "" : "s"}`;
  };
  const layer = (kind: string) =>
    (layerLabels[kind] ?? layerStates.unknown)[index];
  const state = (kind: string) =>
    (layerStates[kind] ?? layerStates.unknown)[index];
  const gapDescription = (kind: string) =>
    (gapDescriptions[kind] ?? gapDescriptions.unrecognised)[index];

  function text(value: DisplayText): string {
    if (typeof value === "string") return value;
    switch (value.id) {
      case "number":
        return formatNumber(BigInt(value.decimal));
      case "directorySummary":
        return [
          listed(value.files, "file"),
          listed(value.definitions, "definition"),
          listed(value.gaps, "gap"),
        ].join(" · ");
      case "fileSummary":
        return [
          value.language ?? displayFragments.unknownLanguage[index],
          listed(value.definitions, "definition"),
          listed(value.gaps, "gap"),
        ].join(" · ");
      case "gapOnly":
        return `${listed(value.gaps, "gap")} · ${displayFragments.noIndexedFile[index]}`;
      case "externalSummary":
        return `${value.manager} · ${value.version} · ${listed(value.symbols, "symbol")}`;
      case "layerSummary":
        return (["base", "syntax", "calls", "build"] as const)
          .map((kind) => `${layer(kind)} ${state(value[kind])}`)
          .join(" · ");
      case "scopeLayer":
        return `${value.scope} · ${layer(value.layer)}`;
      case "layerState":
        return state(value.state);
      case "gapTitle":
        return gapDescription(value.code);
      case "gapNote":
        return `${value.code} · ${value.path ?? displayFragments.uncertainScope[index]} · ${gapDescription(value.code)}`;
      case "advisory":
        return `${displayFragments.advisory[index]} · ${value.code} · ${gapDescription(value.code)}`;
      case "testEvidenceUnavailable":
        return locale === "ko"
          ? `${value.scope} · ${displayFragments.testClassification[index]} ${layer(value.layer)} ${displayFragments.evidence[index]}: ${state(value.state)}`
          : `${value.scope} · ${displayFragments.testClassification[index]} ${layer(value.layer).toLowerCase()} ${displayFragments.evidence[index]} ${state(value.state)}`;
      case "relationKinds":
        return value.kinds
          .map((kind) => relationLabels[kind]?.[index] ?? kind)
          .join(" / ");
      default:
        return labelPairs[value.id][index];
    }
  }

  return {
    ...catalog,
    text,
    gapDescription,
    kindDescription: (kind: string) =>
      (Object.hasOwn(kindDescriptions, kind)
        ? kindDescriptions[kind]
        : kindDescriptions.recorded)[index],
    limitName: (name: LimitName) => limits[name][index],
  };
}

export const displayLabels = {
  labelPairs,
  layerLabels,
  layerStates,
  relationLabels,
  gapDescriptions,
  kindDescriptions,
  limits,
  countLabels,
  displayFragments,
};

export const displays = { en: presentation("en"), ko: presentation("ko") };

export function useDisplay() {
  return displays[useContext(DisplayLocale)];
}
