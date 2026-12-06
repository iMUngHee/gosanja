import { koreanCompare } from "./compare-catalog.ts";
import type { Catalog } from "./messages.ts";

export function korean(): Catalog {
  const numbers = new Intl.NumberFormat("ko");
  const formatNumber = (value: number | bigint) => numbers.format(value);

  const sections = {
    Overview: "개요",
    Structure: "구조도",
    Cycles: "순환",
    Rules: "규칙",
    Confidence: "신뢰도",
    Compare: "비교",
  };

  return {
    formatNumber,
    messages: {
      compare: koreanCompare,
      menu: sections,
      sections,
      unavailableMenu: {
        Cycles: "이 버전에는 순환 분석 화면이 없습니다.",
        Rules: "이 버전에는 규칙 검사 화면이 없습니다.",
      },
      panes: { Tree: "트리", Summary: "요약", Details: "상세" },
      structure: {
        map: "구조 지도",
        outside: "바깥 참조",
        properties: "지도 속성",
        legend: "범례",
        legendDirection: "의존 방향은 위에서 아래로",
        legendDirectionRight: "의존 방향은 왼쪽에서 오른쪽으로",
        edgeDirectionRight:
          "왼쪽에서 오른쪽으로 층을 읽습니다. 화살표는 참조 대상을 가리킵니다.",
        mapDirection: "지도 방향",
        topToBottom: "위에서 아래로",
        leftToRight: "왼쪽에서 오른쪽으로",
        legendCycle: "순환에서 되돌아가는 방향",
        legendShared: "공통 선",
        legendMixed: "종류가 섞인 선은 민트색",
        legendReferenceCount: "참조 수",
        relationKinds: {
          call: "호출",
          type: "타입",
          constant: "상수",
          implements: "구현",
          other: "기타",
          mixed: "혼합",
        },
        kindCounts: "기록된 관계 종류",
        kindCountsNote:
          "호출과 구현은 참조와 별도로 집계하며 같은 관계를 가리킬 수 있습니다.",
        callFacts: {
          complete: "호출 사실 기록됨",
          partial: "호출 사실 일부 기록",
          absent: "호출 사실 없음",
        },
        callCoverageGaps: (count) =>
          "기록된 호출 수집 누락 " + formatNumber(count) + "건",
        foldedFacts: "카드 안의 관계 사실",
        unmappedFacts: {
          without_references: "참조가 없는 기록된 방향",
          reference_edge_hidden: "필터로 참조가 숨겨진 기록된 방향",
        },
        callCount: (count) => "호출 " + formatNumber(count) + "건",
        implementationCount: (count) => "구현 " + formatNumber(count) + "건",
        unplacedAttribution: {
          source: "출발 위치로 귀속",
          target: "도착 위치로 귀속",
          root: "프로젝트 루트로 귀속",
        },
        unplacedFacts: "양끝을 모두 배치하지 못한 관계 사실",
        "external-relations": "외부 관계 사실",
        legendTrunk:
          "여러 방향이 공통 선을 씁니다. 선을 누르면 해당 방향을 볼 수 있습니다.",
        legendCounts: "갈래 옆 숫자는 그 방향의 참조 위치 수입니다.",
        references: (count) => "참조 " + formatNumber(count) + "곳",
        omittedFileCounts: (count) =>
          "카드 " + formatNumber(count) + "개의 파일 수 생략",
        trunkDirections: "공통 선의 방향",
        selectCard: "카드 선택",
        threshold: "최소 참조 수",
        thresholdAll: "전부",
        hiddenDirections: (count) => "숨김 " + formatNumber(count) + "개",
        outsideMore: (count) => "외 " + formatNumber(count) + "개",
        directionCount: (count) => "방향 " + formatNumber(count) + "개",
        loading: "구조를 읽는 중…",
        loadingSites: "참조 위치를 읽는 중…",
        sceneFailed:
          "지도를 그리지 못했습니다. 구조 목록은 계속 사용할 수 있습니다.",
        retry: "다시 시도",
        zoomIn: "확대",
        zoomOut: "축소",
        fit: "지도 맞춤",
        mapOptions: "지도 조작",
        scrollAcross: "지도 가로 스크롤",
        scrollDown: "지도 세로 스크롤",
        reveal: "선택 항목 찾기",
        dismissNotices: "지도 알림 닫기",
        dismissNoticeAction: "닫기",
        offscreen: (count) =>
          "카드 " +
          formatNumber(count) +
          "개가 화면 밖에 있습니다. 지도를 이동해 확인하세요.",
        omittedMapLabels: (count) =>
          "이 배율에서 라벨 " +
          formatNumber(count) +
          "개 생략. 선에 마우스를 올려 참조 수를 확인하세요.",
        selectedMapCount: (count) => "선택한 방향 · " + count,
        revealClipped:
          "읽을 수 있는 배율에서 양끝을 한꺼번에 볼 수 없습니다. 지도를 이동해 각각 확인하세요.",
        root: "프로젝트 루트",
        breadcrumb: "지도 범위",
        open: "범위 열기",
        inputs: "외부에서 사용",
        outputs: "외부를 사용",
        allEdges: "지도 간선",
        noEdges: "이 범위 안의 항목 사이에 기록된 참조가 없습니다.",
        roleFilter: "참조 역할",
        allRoles: "모든 역할",
        roles: {
          roleless: "기록된 역할 없음",
          import: "가져오기",
          write: "쓰기",
          read: "읽기",
          render: "렌더링",
          generated: "생성된 코드",
          test: "테스트",
          "forward-definition": "전방 선언",
          unknown: "알 수 없는 역할",
        },
        roleMatchedReferences: (count) =>
          "역할이 일치하는 참조 " + formatNumber(count) + "건",
        roleFilterCounts: (shown, mismatched, tests, dimmed) =>
          "참조 위치 " +
          formatNumber(shown) +
          "건 표시 · 역할 불일치 " +
          formatNumber(mismatched) +
          "건" +
          (dimmed
            ? " · 지도에서 흐린 방향 " +
              formatNumber(dimmed.map) +
              "개" +
              (dimmed.outside
                ? " · 바깥에서 흐린 방향 " + formatNumber(dimmed.outside) + "개"
                : "")
            : "") +
          (tests ? " · 테스트 필터로 숨김 " + formatNumber(tests) + "건" : ""),
        noRoleSites: "이 화살표에는 선택한 역할의 참조 위치가 없습니다.",
        recordedRoleEvidence: "기록된 역할과 출처",
        roleCountExplanation:
          "현재 테스트 필터를 적용한 화살표 전체의 개수입니다. 한 위치가 여러 역할에 들어갈 수 있습니다.",
        roleCounts: "역할별 개수",
        provenanceCounts: "출처별 개수",
        edgeDirection:
          "층은 위에서 아래로 이어집니다. 화살표는 참조 대상을 가리킵니다.",
        counts: (shown, hidden) =>
          "표시 " +
          formatNumber(shown) +
          "건 · 숨김 " +
          formatNumber(hidden) +
          "건",
        files: "파일",
        cardFiles: (count) => "파일 " + formatNumber(count) + "개",
        outsideScope: "현재 범위 밖",
        inside: "내부 참조",
        missingScope: "저장한 범위를 열 수 없어 프로젝트 루트를 표시합니다.",
        missingGroups: (count) =>
          "저장한 그룹 " + formatNumber(count) + "개를 열 수 없습니다.",
        longBookmark: "이 작업을 하면 북마크가 너무 길어집니다.",
        mapNeedsAll: "구조 지도를 열려면 빌드 대상 필터를 해제하세요.",
        sites: "참조 위치",
        target: "대상 열기",
        earlier: "이전 참조 위치",
        later: "다음 참조 위치",
        siteShort: "위치",
        earlierPage: "이전 쪽",
        nextPage: "다음 쪽",
        sitePage: (page, total) =>
          formatNumber(total) + "쪽 중 " + formatNumber(page) + "쪽",
        more: "더 보기",
        external: "외부 참조",
        unassigned: "배치되지 않은 참조",
        coverage: "참조 근거 범위",
        suggestions: "그룹 제안",
        groupsWithheld: (count) =>
          "파일이 겹쳐 제안 " + formatNumber(count) + "개를 보류했습니다.",
        applyGroup: "그룹 적용",
        removeGroup: "그룹 제거",
        dependencies: "밖에서 가져오는 정의",
        unknown: "목적지 정의를 확인하지 못함",
        neighbors: "정의의 참조 관계",
        originalEndpoints: "기록된 양끝",
        noPosition: "기록된 위치 없음",
        noRows: "기록된 항목이 없습니다.",
        selectionCleared: "현재 필터에서 선택한 참조가 제외됐습니다.",
        siteCleared: "테스트 필터가 바뀌었습니다. 참조 위치를 다시 선택하세요.",
        coverageStatus: {
          recorded: "기록됨",
          partial: "일부 기록됨",
          unavailable: "기록 없음",
        },
      },
      snapshotPicker: "스냅샷 전환",
      displayLanguage: "화면 언어",
      browserDefaultLanguage: "브라우저 기본",
      theme: "테마",
      pageTitle: "Gosanja 스냅샷 뷰어",
      openSnapshot: "스냅샷 열기",
      openDescription:
        "Gosanja 스냅샷에서 정의, 관계와 근거 공백을 살펴봅니다.",
      dropSnapshot: "스냅샷 폴더를 여기에 놓으세요",
      chooseEightFiles: "스냅샷 파일 8개를 직접 고를 수도 있습니다.",
      chooseFolder: "폴더 선택",
      chooseSnapshotFolder: "스냅샷 폴더 선택",
      chooseFiles: "파일 선택",
      chooseSnapshotFiles: "스냅샷 파일 선택",
      snapshotBaseUrl: "스냅샷 기본 URL",
      openUrl: "URL 열기",
      filesValidated: "스냅샷 파일 검증 완료",
      typicalSnapshotUrl: "https://host.example/snapshot/",
      startWorker: "스냅샷 작업을 시작하는 중…",
      cancel: "취소",
      retryInput: "마지막 입력으로 다시 시도",
      openAnother: "다른 스냅샷 열기",
      returnToSnapshot: "스냅샷으로 돌아가기",
      workerFailed:
        "스냅샷 작업을 시작할 수 없거나 리소스가 부족합니다. 다른 입력으로 시도하세요.",
      workerUnreadable: "브라우저가 스냅샷 작업의 응답을 읽지 못했습니다.",
      workerTransferFailed:
        "브라우저가 입력을 스냅샷 작업에 전달하지 못했습니다.",
      requestCancelled: "요청을 취소했습니다.",
      savedUrlFailed: "북마크에 저장된 스냅샷 URL을 열지 못했습니다.",
      externalBookmark:
        "이 북마크는 다른 사이트의 스냅샷을 가리킵니다. 주소를 확인하고 URL 열기를 선택하세요.",
      snapshotFailed: "스냅샷을 열지 못했습니다.",
      dropFailed: "놓은 폴더를 읽지 못했습니다. 파일 선택을 사용하세요.",
      readUrlFailed: "URL을 읽지 못했습니다.",
      readingFile: (file, current, total) =>
        `${file} 읽는 중 (${formatNumber(current)}/${formatNumber(total)})`,

      viewerNavigation: "뷰어 탐색",
      viewerSections: "뷰어 메뉴",
      structurePanes: "구조도 패널",
      includeTests: "테스트 포함",
      counting: "집계 중…",
      hiddenCountUnavailable: "숨긴 항목 수를 확인할 수 없습니다",
      countingHiddenFiles: "숨긴 파일 수를 세는 중…",
      fileTree: "파일 트리",
      browseSnapshot: "스냅샷 탐색",
      files: "파일",
      targets: "빌드 대상",
      entities: "엔티티",
      externals: "외부 심볼",
      gaps: "근거 공백",
      searchDefinitions: "정의 검색",
      definitionPlaceholder: "이름 또는 심볼",
      find: "검색",
      clearTarget: "대상 필터 지우기",
      parentFolder: "상위 폴더",
      directoryChildren: "폴더 안의 경로",
      openFileMarker: "파일 열기",
      directorySummary: "폴더 요약",
      readingDirectory: "폴더를 읽는 중…",
      noPaths: "이 범위에 표시할 경로가 없습니다.",
      fileTreeFailed: "파일 트리를 열지 못했습니다.",
      selectionFailed: "선택한 항목을 열지 못했습니다.",
      relationshipSiteFailed: "관계 지점을 열지 못했습니다.",
      relationshipSitesChanged:
        "테스트 표시 설정이 바뀌었습니다. 갱신된 목록에서 지점을 다시 고르세요.",

      snapshotSummary: "스냅샷 요약",
      projectFiles: "프로젝트 파일",
      openStructure: "구조도 열기",
      projectFilesAndFolders: "프로젝트 파일과 폴더",
      projectFilePages: "프로젝트 파일 페이지",
      previousPaths: "이전 경로",
      morePaths: "다음 경로",
      openRecordedGaps: "기록된 근거 공백 열기",

      back: "뒤로",
      selectionDetails: "선택 항목 상세",
      closeDetails: "상세 닫기",
      readingSelection: "선택한 항목을 읽는 중…",
      entityBreadcrumb: "엔티티 탐색 경로",
      relatedViews: "관련 항목",
      definitionsInFile: "파일 안의 정의",
      fileDefinitionCount: (count) => "정의 " + formatNumber(count) + "건",
      fileSummary: "파일 요약",
      recordedResults: "기록된 결과",
      evidenceSources: "기록 출처",
      resultPages: "결과 페이지",
      previousResults: "이전 결과",
      moreResults: "다음 결과",
      relationshipEvidence: "관계 근거",
      previousSite: "이전 지점",
      nextSite: "다음 지점",
      locationUnavailable: "이 지점의 원문 위치가 기록되지 않았습니다.",
      indexedScopes: "인덱싱 범위와 계층",
      technicalDetails: "기술 정보",
      recordedCoverage: "근거 범위",
      missingEvidence: "일부 근거가 빠져 있습니다",
      coverageUnavailable: "근거 범위를 확인할 수 없습니다",
      browseGapRows: "전체는 근거 공백 목록에서 볼 수 있습니다.",
      noFilteredRows: "현재 필터에 맞는 항목이 없습니다.",
      noEvidence: "이 항목을 확인하는 데 필요한 근거가 없습니다.",
      noRecordedRows: "일치하는 기록이 없습니다.",

      source: "원문",
      sourceEvidence: "원문 근거",
      attachSource: "원문 파일 첨부",
      sourceFileAction: "파일",
      sourceFolderAction: "폴더",
      sourceWrapAction: "줄바꿈",
      sourceCopyAction: "복사",
      sourceCodeAction: "구문 강조 원문",
      previousMatchAction: "이전",
      nextMatchAction: "다음",
      replaceSource: "원문 교체",
      chooseSourceFolder: "원문 폴더 선택",
      detach: "첨부 해제",
      checkingSource: "원문을 확인하는 중…",
      hashVerified: "SHA-256 검증 완료",
      findInSource: "원문에서 찾기",
      previousMatch: "이전 일치 항목",
      nextMatch: "다음 일치 항목",
      noMatches: "일치하는 항목이 없습니다",
      wrapLines: "긴 줄 자동 줄바꿈",
      showHighlightedSource: "구문 강조된 원문 표시",
      selectAndCopy: "원문 선택 및 복사",
      sourceCopied: "원문을 복사했습니다.",
      sourceCopyPrompt: (key: string) =>
        `원문을 선택했습니다. ${key}로 복사하세요.`,
      sourceDetails: "원문 위치와 근거 범위",
      fullSource: "검증된 전체 원문",
      verifiedSource: "검증된 원문",
      recordedSourcePoint: "기록된 원문 지점",
      referenceTargetUnavailable:
        "스냅샷에 이 참조가 가리키는 정의의 원문 위치가 없습니다.",
      sourceLine: "줄",
      sourceColumn: "열",
      byteColumn: "기록된 UTF-8 바이트 위치",
      sourceColumnUnit: "UTF-16 코드 단위로 1부터 셉니다",
      findDefinitionAtPosition: "이 위치의 정의 찾기",
      sourceOpenFailed: "원문을 열지 못했습니다.",
      sourceFolderPrompt:
        "스냅샷을 만들 때 사용한 프로젝트 폴더를 고르면 검증된 원문을 볼 수 있습니다.",
      sourceMissingFromFolder: (count, path) =>
        `브라우저에서 받은 파일 ${formatNumber(count)}개에 필요한 원문이 없습니다. ${path} 파일을 직접 첨부하거나 ${path.split("/")[0]} 항목이 있는 프로젝트 폴더를 고르세요.`,
      selectedTarget: (label) => `선택한 대상: ${label}`,
      targetFilter: "대상 필터",
      lineNumber: (line) => `${line}번 줄`,
      sourceMarker: (kind, count) =>
        `${kind === "reference" ? "참조" : "근거 공백"} ${formatNumber(count)}건`,
      sitePreview: "검증된 원문 한 줄",
      siteCount: (count) => `지점 ${formatNumber(count)}곳`,
      referenceCount: (count) => `참조 ${formatNumber(BigInt(count))}건`,
      snapshotRequired: "먼저 스냅샷을 여세요.",
      technicalDiagnostic: "기술 진단",
      copyDiagnostic: "기술 진단 복사",
      diagnosticCopied: "진단을 복사했습니다.",
      diagnosticCopyFailed: "진단을 복사하지 못했습니다.",
      requestFailed: "뷰어가 요청을 완료하지 못했습니다.",
      oneBundle: "스냅샷 폴더 한 개 또는 그 안의 파일을 고르세요.",
      duplicateFile: "같은 이름의 파일이 여러 개 있습니다.",
      missingFile: "이 파일이 없습니다. 스냅샷을 열려면 필요합니다.",
      dropOneFolder: "스냅샷 폴더는 한 번에 한 개만 놓을 수 있습니다.",
      directFolder: "스냅샷 파일을 바로 담고 있는 폴더를 고르세요.",
      invalidUrl: "HTTPS 스냅샷 기본 URL 또는 이 사이트의 경로를 입력하세요.",
      urlQuery:
        "쿼리 문자열이 없는 스냅샷 기본 URL을 입력하세요. 서명된 개별 파일은 내려받아 파일로 열 수 있습니다.",
      fixedLimits:
        "뷰어의 입력 크기 제한을 넘었습니다. 더 작은 입력으로 시도하세요.",
      unreadableResponse:
        "응답을 읽지 못했습니다. 네트워크, 호스트 URL, 허용된 출처를 확인하거나 내려받은 파일을 여세요.",
      incompleteTable:
        "테이블을 읽는 도중 응답이 끝났습니다. 다시 시도하거나 파일로 여세요.",
      hostStatus: (status) => `호스트가 HTTP ${status} 상태를 반환했습니다.`,

      filesHidden: (count) => `파일 ${formatNumber(count)}개 숨김`,
      directoryPaths: (total, excluded) =>
        `기록된 경로 ${formatNumber(total)}개${excluded ? ` · ${formatNumber(excluded)}개 숨김` : ""}`,
      unplacedGaps: (count) =>
        `파일에 배정되지 않은 근거 공백 ${formatNumber(count)}건`,
      results: (count) => `결과 ${formatNumber(count)}건`,
      lines: (count) => `${formatNumber(count)}줄`,
      excluded: (count) => `${formatNumber(count)}건 제외`,
      excludedByFilters: (count) => `필터로 ${formatNumber(count)}건 제외`,
      matchLine: (line) => `${line}번 줄에서 일치`,
      indexingNotes: (count) =>
        `선택한 항목의 근거에 대한 인덱싱 안내 ${formatNumber(count)}건`,
      pageRange: (first, last, total) =>
        `전체 ${formatNumber(total)}건 중 ${formatNumber(first)}–${formatNumber(last)}`,
      sitePosition: (current, total) =>
        `${formatNumber(current)} / ${formatNumber(total)}`,
      errorLine: (line) => ` · ${line}행`,
      limit: (name, maximum, observed, excess, atLeast) =>
        `${name} 한도는 ${maximum}입니다. 확인한 값은 ${atLeast ? "최소 " : ""}${observed}입니다. 한도를 넘은 양은 ${atLeast ? "최소 " : ""}${excess}입니다. 이 뷰어의 한도는 고정되어 있습니다.`,
    },
  };
}
