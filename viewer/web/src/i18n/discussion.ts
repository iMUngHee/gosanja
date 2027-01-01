export const discussionCopy = {
  en: {
    label: "Technical discussion",
    author: "Author’s note",
    expand: "Expand",
    collapse: "Collapse",
    invalid: "This discussion link is incomplete or invalid.",
    stale:
      "These notes belong to a different snapshot. Open the original snapshot to follow the steps.",
    question: "What does the renderer return for an empty list?",
    api: "Public API",
    apiNote:
      "The library re-exports render. This makes it available to callers without running it.",
    render: "Choose a branch",
    renderNote:
      "render checks whether the list is empty. Otherwise it formats the items with Joined.",
    empty: "Empty list",
    emptyNote:
      'empty returns the text "(none)". Changing that text also affects badge.',
  },
  ko: {
    label: "기술 논의",
    author: "작성자 설명",
    expand: "펼치기",
    collapse: "접기",
    invalid: "논의 링크가 잘렸거나 형식이 잘못됐습니다.",
    stale:
      "다른 스냅샷에 쓴 설명입니다. 원래 스냅샷을 열면 근거를 볼 수 있습니다.",
    question: "빈 목록을 렌더링하면 무엇이 표시될까?",
    api: "공개 API",
    apiNote:
      "라이브러리가 render를 외부에 공개합니다. 여기서는 함수를 실행하지 않습니다.",
    render: "조건 분기",
    renderNote:
      "render는 목록이 비었는지 확인합니다. 항목이 있으면 Joined로 묶어 표시합니다.",
    empty: "빈 목록 처리",
    emptyNote:
      'empty가 "(none)"을 돌려줍니다. 이 문구를 바꾸면 badge의 표시도 달라집니다.',
  },
};
