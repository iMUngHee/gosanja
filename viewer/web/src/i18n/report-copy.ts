import type { ReportCountBasis } from "../../bindings/gosanja_web.js";
import type { Locale } from "./locale.ts";

export function reportCountingCopy(basis: ReportCountBasis, locale: Locale) {
  const t = (ko: string, en: string) => (locale === "ko" ? ko : en);
  const relations = basis.relations.join(", ");
  const sites =
    basis.reference_site === "first"
      ? t("첫 참조 위치", "the first site in each relation")
      : t("모든 참조 위치", "every site in each relation");
  const groups =
    basis.group_by === "workspace-package"
      ? t("컴파일러 패키지", "compiler package")
      : basis.group_by === "module"
        ? t("모듈", "module")
        : t("파일", "file");
  const placement =
    basis.target_placement === "unique-group"
      ? t(
          "대상이 한 그룹에 속하는 참조를 셉니다.",
          "It counts references with a uniquely assigned target group.",
        )
      : t(
          "대상 정의에 직접 연결된 참조를 셉니다.",
          "It counts references linked directly to a target definition.",
        );
  const tests = basis.exclude_tests
    ? t("테스트 참조를 제외합니다.", "It excludes test references.")
    : t("테스트 참조를 포함합니다.", "It includes test references.");
  return t(
    `보고서는 ${relations} 관계마다 ${sites}를 ${groups}별로 셉니다. ${placement} ${tests}`,
    `The report counts ${sites} for ${relations} by ${groups}. ${placement} ${tests}`,
  );
}

/**
 * Names what one reference count covers, short enough to stand beside it. A report can leave out
 * a single test reference, while a map leaves out whole test files and still counts the tests
 * written inside another file.
 */
export function countBasis(
  count: { sites: string; without?: "tests" | "test-files"; roles?: boolean },
  locale: Locale,
) {
  const t = (ko: string, en: string) => (locale === "ko" ? ko : en);
  return [
    count.sites === "first"
      ? t("관계별 첫 위치", "first site per relation")
      : t("모든 위치", "all sites"),
    count.without === "tests"
      ? t("테스트 제외", "without tests")
      : count.without === "test-files"
        ? t("테스트 파일 제외", "without test files")
        : t("테스트 포함", "with tests"),
    ...(count.roles ? [t("고른 역할만", "selected roles only")] : []),
  ].join(" · ");
}
