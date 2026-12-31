import type { Locale } from "./locale.ts";

type Help = readonly [what: string, why: string, action: string];

const kinds: Readonly<Record<string, Readonly<Record<Locale, Help>>>> = {
  "symbol-collision": {
    en: [
      "Several definitions share a symbol.",
      "The index gave the same symbol to distinct definition sites. References point to the group.",
      "Open the definition sites and inspect the one you need.",
    ],
    ko: [
      "여러 정의에 같은 심볼이 기록됐습니다.",
      "색인에 서로 다른 정의 위치가 같은 심볼로 들어왔습니다. 참조는 그 정의 묶음을 가리킵니다.",
      "정의 위치들을 열어 필요한 대상을 원문에서 확인하세요.",
    ],
  },
  "undecodable-document": {
    en: [
      "The indexed locations in this file are unreadable.",
      "The index did not specify its position encoding.",
      "Recreate the snapshot with an indexer that specifies its position encoding.",
    ],
    ko: [
      "이 파일의 색인 위치를 읽을 수 없습니다.",
      "색인에 위치 인코딩이 지정되지 않았습니다.",
      "위치 인코딩을 명시하는 인덱서로 스냅샷을 다시 만드세요.",
    ],
  },
  "document-outside-root": {
    en: [
      "This document has no valid path inside the directory that was indexed.",
      "The index gave a path that is not allowed, such as an absolute one or ./src/a.rs, or a link leads outside that directory.",
      "Check the project root and index path if you intend to include the file.",
    ],
    ko: [
      "이 문서의 경로가 색인한 폴더 안의 올바른 경로가 아닙니다.",
      "색인에 절대 경로나 ./src/a.rs처럼 허용되지 않는 경로가 있거나, 링크가 그 폴더 밖을 가리킵니다.",
      "포함할 파일이라면 프로젝트 루트와 색인 경로를 확인하세요.",
    ],
  },
  "source-unavailable": {
    en: [
      "The source file was unavailable during indexing.",
      "The file was missing or unreadable.",
      "If you need this source, check its location and read access, then index again.",
    ],
    ko: [
      "색인할 때 원문 파일을 읽을 수 없었습니다.",
      "파일이 없거나 읽을 수 없었습니다.",
      "해당 원문이 필요하면 파일 위치와 읽기 권한을 확인한 뒤 다시 색인하세요.",
    ],
  },
  "position-out-of-range": {
    en: [
      "Records with unusable source locations were skipped.",
      "A position fell outside its line or inside a character, or a call-site file could not be read inside the project root.",
      "Check the source and paths used for indexing. If it recurs on the same source, inspect the indexer output.",
    ],
    ko: [
      "유효한 원문 위치로 옮길 수 없는 기록을 건너뛰었습니다.",
      "기록된 위치가 줄 밖이나 문자 중간을 가리키거나, 호출 위치의 파일을 프로젝트 루트 안에서 읽을 수 없었습니다.",
      "색인에 사용한 원문과 파일 경로를 확인하세요. 같은 원문에서 계속 발생하면 인덱서 출력을 확인하세요.",
    ],
  },
  "unattributed-references": {
    en: [
      "Some references could not be assigned to a definition.",
      "No eligible definition body contained those sites, so no relation row was written for them.",
      "Check the references in the source file.",
    ],
    ko: [
      "참조가 어느 정의에 속하는지 결정하지 못했습니다.",
      "참조 위치를 포함하는 유효한 정의 본문이 없어 관계 행이 기록되지 않았습니다.",
      "이 파일에서 참조 위치를 원문으로 확인하세요.",
    ],
  },
  "overlapping-bodies": {
    en: [
      "Definition body ranges overlap.",
      "The ranges overlap without strict nesting, or have identical extents. These bodies cannot own references.",
      "Inspect the overlapping bodies in source when reference ownership matters.",
    ],
    ko: [
      "정의 본문 범위가 겹칩니다.",
      "두 본문이 서로를 완전히 포함하지 않고 겹치거나 범위가 같습니다. 이 본문들은 참조를 소유할 수 없습니다.",
      "어느 정의의 참조인지 필요하면 원문에서 겹친 본문을 확인하세요.",
    ],
  },
  "missing-layer": {
    en: [
      "The requested optional layer is unavailable.",
      "This adapter does not provide the layer.",
      "Use an adapter that supports the layer if you need it.",
    ],
    ko: [
      "요청한 선택 계층의 정보가 없습니다.",
      "현재 어댑터가 이 계층을 제공하지 않습니다.",
      "이 계층이 필요하면 지원하는 어댑터를 사용하세요.",
    ],
  },
  "failed-layer": {
    en: [
      "An optional layer produced no usable result.",
      "The layer reported failure, omitted a status or required file, or emitted an invalid row.",
      "Check the diagnostic code and index log. For `base-unavailable`, investigate the base layer first.",
    ],
    ko: [
      "선택 계층의 결과를 기록하지 못했습니다.",
      "계층이 실패를 보고했거나 상태 또는 필요한 파일이 없거나 행이 유효하지 않았습니다.",
      "진단 코드와 색인 로그를 확인하세요. `base-unavailable`이면 기본 계층 문제부터 확인하세요.",
    ],
  },
  unanchored: {
    en: [
      "A record could not be attached to one definition.",
      "The recorded position or name matched zero or several definitions in the base layer.",
      "Compare the definition in source with the line, column or name in the record.",
    ],
    ko: [
      "기록을 정의 위치 하나에 연결하지 못했습니다.",
      "기록된 위치나 이름과 맞는 기본 계층 정의가 없거나 여러 개였습니다.",
      "해당 파일의 정의와 기록에 담긴 줄·열 또는 이름을 비교하세요.",
    ],
  },
  "open-call": {
    en: [
      "No target relation was recorded for this call.",
      "No reference matched the callee name token, or the callee was not written as a single name.",
      "Inspect the call in source if you need to identify its target.",
    ],
    ko: [
      "호출 대상과의 관계를 기록하지 못했습니다.",
      "호출 대상의 이름 위치에 맞는 참조가 없거나, 호출 대상이 이름 하나로 적히지 않았습니다.",
      "호출 대상이 필요하면 해당 호출의 원문을 확인하세요.",
    ],
  },
  "opaque-region": {
    en: [
      "The adapter’s syntax index lacks this region.",
      "The adapter could not read this construct. An unexpanded macro is one example.",
      "Read the source to inspect what happens in the region.",
    ],
    ko: [
      "어댑터의 구문 색인에 이 구간이 없습니다.",
      "어댑터가 이 구문을 읽지 못했습니다. 예를 들어 펼쳐지기 전의 매크로가 여기에 해당할 수 있습니다.",
      "이 구간에서 무슨 일이 일어나는지 보려면 원문을 읽으세요.",
    ],
  },
  "unknown-build-context": {
    en: [
      "Some call evidence was skipped.",
      "A call record named a build context the adapter did not report.",
      "Compare the call record with the adapter’s reported build contexts if you need to identify the build.",
    ],
    ko: [
      "호출 근거 일부를 건너뛰었습니다.",
      "호출 기록이 어댑터가 보고하지 않은 빌드 환경을 가리켰습니다.",
      "호출을 어떤 빌드에서 관찰했는지 확인하려면 호출 기록과 어댑터가 보고한 빌드 환경 목록을 비교하세요.",
    ],
  },
  "unknown-value": {
    en: [
      "Some records were skipped for compatibility.",
      "Input from a newer minor version used an enumeration value the current reader did not know.",
      "Use tools that support the input version if you need the skipped records.",
    ],
    ko: [
      "호환성을 위해 일부 기록을 건너뛰었습니다.",
      "더 새로운 마이너 버전의 입력에 현재 처리기가 모르는 열거형 값이 있었습니다.",
      "빠진 기록이 필요하면 해당 입력 버전을 지원하는 도구를 사용하세요.",
    ],
  },
  "skipped-file": {
    en: [
      "A layer left some or all information out of this file.",
      "The diagnostic code tells you why. For unobserved-source, the adapter found a source file but could not confirm its use in this index.",
      "Check the file’s diagnostic code and the adapter documentation.",
    ],
    ko: [
      "파일 전체나 일부가 색인에서 빠졌습니다.",
      "진단 코드에 이유가 나옵니다. unobserved-source는 소스 파일을 찾았지만 이번 색인에서 쓰이는지 확인하지 못했다는 뜻입니다.",
      "파일의 진단 코드와 어댑터 문서를 확인하세요.",
    ],
  },
  "unresolved-root": {
    en: [
      "A build target could not be linked to its root definition.",
      "The reported root symbol or position did not identify one retained definition.",
      "Check the build target configuration and whether its root definition is included in the project.",
    ],
    ko: [
      "빌드 대상의 시작 정의를 찾지 못했습니다.",
      "빌드 대상의 심볼 또는 위치가 색인에 남은 정의 하나와 일치하지 않았습니다.",
      "빌드 대상 설정과 시작 정의가 프로젝트에 포함되는지 확인하세요.",
    ],
  },
  "unknown-file": {
    en: [
      "Syntax or build records for this file were skipped.",
      "The layer reported a file the base index did not admit.",
      "Check whether the file is in the project scope and the base index.",
    ],
    ko: [
      "이 파일에 대한 구문 또는 빌드 기록을 건너뛰었습니다.",
      "계층이 보고한 파일이 기본 색인에 포함되지 않았습니다.",
      "해당 파일이 프로젝트 범위와 기본 색인에 들어가는지 확인하세요.",
    ],
  },
  "ambiguous-impl": {
    en: [
      "The implementation block has conflicting attribution.",
      "Its member sites disagreed on their virtual source, or target evidence for one header kind conflicted.",
      "Inspect the implementation header and member sites in source.",
    ],
    ko: [
      "이 구현 블록의 연결 대상 하나를 정하지 못했습니다.",
      "구현 멤버가 서로 다른 가상 출처를 가리키거나 같은 종류의 구현 헤더에 대한 대상 근거가 서로 충돌했습니다.",
      "구현 헤더와 멤버 위치를 원문에서 확인하세요.",
    ],
  },
  "layer-diagnostic": {
    en: [
      "The adapter reported a diagnostic for a completed layer.",
      "The code can describe missing facts or an advisory.",
      "Look up the layer and diagnostic code in the adapter documentation.",
    ],
    ko: [
      "완료된 계층에 대해 어댑터가 알려 주는 사항입니다.",
      "어댑터가 진단 코드를 남겼습니다. 코드에 따라 정보가 빠졌을 수도 있고 안내만 있을 수도 있습니다.",
      "계층과 코드의 뜻을 어댑터 문서에서 확인하세요.",
    ],
  },
  "unresolved-module": {
    en: [
      "The module named in source could not be resolved.",
      "The base-layer resolver could not resolve the module specifier at this site.",
      "Check the module path and the project’s module resolution settings, including required dependencies or generated files.",
    ],
    ko: [
      "원문에 적힌 모듈을 찾지 못했습니다.",
      "기본 계층이 원문에 적힌 모듈 지정자를 해석하지 못했습니다.",
      "표시된 모듈 경로와 프로젝트의 모듈 해석 설정을 확인하세요. 필요한 의존성이나 생성 파일이 있는지도 확인하세요.",
    ],
  },
  "scope-unavailable": {
    en: [
      "The scope has no base index.",
      "The scope root or adapter was missing, or the adapter description, indexing or base output failed.",
      "Use the recorded reason to check the path, adapter installation or index log, then index again.",
    ],
    ko: [
      "이 범위의 기본 색인이 없습니다.",
      "범위 경로 또는 어댑터가 없거나, 어댑터를 확인하는 과정이나 색인 결과에 문제가 있었습니다.",
      "표시된 이유에 따라 경로, 어댑터 설치 또는 색인 로그를 확인한 뒤 다시 색인하세요.",
    ],
  },
  "ambiguous-scope-reference": {
    en: [
      "A cross-scope reference could not be assigned to one definition.",
      "The full SCIP symbol matched several definitions or a collision group. The reference keeps its external target.",
      "Compare the source reference with the candidate definitions if you need to identify its target.",
    ],
    ko: [
      "다른 범위에 기록된 정의 하나로 참조를 연결하지 못했습니다.",
      "같은 전체 SCIP 심볼에 맞는 정의가 여러 개이거나 충돌 묶음이 있습니다. 참조는 외부 대상을 유지합니다.",
      "참조 대상이 필요하면 원문의 참조와 후보 정의를 비교하세요.",
    ],
  },
};

export function gapHelp(kind: string, locale: Locale): Help {
  if (Object.hasOwn(kinds, kind)) return kinds[kind][locale];
  return locale === "ko"
    ? [
        "이 뷰어에서 기록의 종류를 알 수 없습니다.",
        "이 뷰어가 모르는 종류가 스냅샷에 기록됐습니다.",
        "스냅샷을 만든 버전과 뷰어 버전을 확인하세요.",
      ]
    : [
        "This viewer does not recognize the recorded gap kind.",
        "The snapshot recorded a kind this viewer does not know.",
        "Check the snapshot producer and viewer versions.",
      ];
}
