import { useContext } from "react";
import type { ScopeGap } from "../../bindings/gosanja_web.js";
import { DisplayLocale } from "./display-text.ts";

const adapterNames = new Map([
  ["rust", "Rust"],
  ["go", "Go"],
  ["typescript", "TypeScript"],
]);

export function adapterName(adapter: string): string {
  return adapterNames.get(adapter) ?? adapter;
}

export function useScopeCopy() {
  const korean = useContext(DisplayLocale) === "ko";
  function reasonText(reason: string) {
    switch (reason) {
      case "scope-root-missing":
        return korean ? "폴더를 찾을 수 없음" : "Folder unavailable";
      case "adapter-not-installed":
        return korean ? "어댑터가 설치되지 않음" : "Adapter missing";
      case "adapter-describe-failed":
        return korean
          ? "어댑터 정보를 읽지 못함"
          : "Adapter could not be described";
      case "adapter-index-failed":
        return korean ? "색인 실패" : "Indexing failed";
      case "adapter-base-invalid":
        return korean ? "색인 결과를 읽지 못함" : "Index output was invalid";
      default:
        return reason;
    }
  }
  return {
    indexedBy: (adapter: string) =>
      korean
        ? `${adapterName(adapter)}로 색인함`
        : `Indexed by ${adapterName(adapter)}`,
    status: (scope: ScopeGap) =>
      `${adapterName(scope.adapter)} · ${reasonText(scope.reason)}`,
    scope: (scope: ScopeGap) => `${scope.path} (${adapterName(scope.adapter)})`,
    omitted: (paths: string[]) =>
      korean ? `${paths.join(", ")} 제외` : `Excludes ${paths.join(", ")}`,
    unavailable: (count: string) =>
      korean
        ? `색인하지 못한 범위 ${count}개`
        : `Unavailable scopes · ${count}`,
  };
}
