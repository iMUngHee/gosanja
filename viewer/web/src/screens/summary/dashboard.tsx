import { GapKindDisclosure, GapKindList } from "../../panels/gap-help.tsx";
import { createContext, useContext, useState, type ReactNode } from "react";
import {
  Button,
  Link,
  Popover,
  Dialog,
  DialogTrigger,
  ProgressBar,
} from "react-aria-components";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { BuildNotice, StatePanel } from "../../ui/notice.tsx";
import type {
  SummaryCycle,
  SummaryDirection,
  SummaryFigure,
  SummaryInventoryRow,
  SummaryIssue,
  SummaryReply,
  SummaryViolation,
} from "../../../bindings/gosanja_web.js";
import type { DashboardProps, OpenMap } from "../../data/navigation.js";
import {
  directoryChangeBookmark,
  type PairedBookmark,
} from "../../data/compare/navigation.ts";
import type { SnapshotInput } from "../../data/input.js";
import { useDisplay } from "../../i18n/display-text.js";
import { DisplayLocale } from "../../i18n/display-text.js";
import { countBasis, reportCountingCopy } from "../../i18n/report-copy.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { useScopeCopy } from "../../i18n/scope-copy.ts";
import { AtlasIcon } from "../../icons/icons.tsx";
import { sharedFolder } from "./names.ts";
import "./style.css";

export type SummaryAccess = {
  result?: SummaryReply;
  previousInput?: SnapshotInput;
  previousName?: string;
  currentName?: string;
  policyProblem?: string;
  chooseBundle: () => void;
  pending: boolean;
  problem?: string;
  choosePrevious: () => void;
  openComparison?: (bookmark?: PairedBookmark) => void;
  clearPrevious: () => void;
  chooseRule: (name: string) => void;
  showMore: (limit: number) => void;
  previousPage: () => void;
  pageOffset: number;
  map: ReactNode;
};

export const SummaryAccessContext = createContext<SummaryAccess | undefined>(
  undefined,
);

const root = { kind: "snapshot" } as const;
const policyFile = "gosanja.toml";
const ruleMarks = {
  allowed: { glyph: "✓", color: "var(--green)" },
  "test-only": { glyph: "◐", color: "var(--amber)" },
  violation: { glyph: "×", color: "var(--red)" },
};

function scopeForFile(path: string) {
  const end = path.lastIndexOf("/");
  return {
    kind: "directory" as const,
    path: end < 0 ? "." : path.slice(0, end),
  };
}

/** Every folder above a file, so that the map draws the file itself. */
function foldersOf(path: string) {
  const parts = path.split("/").slice(0, -1);
  return parts.map((_, index) => ({
    kind: "directory" as const,
    path: parts.slice(0, index + 1).join("/"),
  }));
}

function Section({
  title,
  info,
  className = "",
  children,
}: {
  title: string;
  info?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section className={"summary-widget " + className}>
      <header>
        <h2>{title}</h2>
        {info && <span>{info}</span>}
      </header>
      {children}
    </section>
  );
}

function LinkRow({
  children,
  onPress,
  title,
  start = false,
}: {
  children: ReactNode;
  onPress: () => void;
  title?: string;
  start?: boolean;
}) {
  return (
    <Link
      className={start ? "summary-link summary-link-start" : "summary-link"}
      onPress={onPress}
      aria-label={title}
    >
      {children}
    </Link>
  );
}

export function Dashboard({ openMap }: DashboardProps) {
  const access = useContext(SummaryAccessContext);
  const [showRemoved, setShowRemoved] = useState(false);
  const [showObservations, setShowObservations] = useState(false);
  const locale = useContext(DisplayLocale);
  const korean = locale === "ko";
  const { messages } = useDisplay();
  const copy = useMapCopy();
  const scopeCopy = useScopeCopy();
  const {
    labels: { paired },
  } = useCompareText();
  const t = (ko: string, en: string) => (korean ? ko : en);
  const format = new Intl.NumberFormat(korean ? "ko" : "en");
  const number = (value: number | string) =>
    format.format(typeof value === "string" ? BigInt(value) : value);
  const unavailable = t("조회할 수 없음", "Unavailable");
  const noRule = t("규칙 없음", "No rule");
  const result = access?.result;
  if (!access || !result) {
    const pending = access?.pending ?? !access?.problem;
    const label = pending
      ? t("요약을 읽는 중입니다.", "Reading the summary.")
      : t("요약을 읽지 못했습니다.", "Could not read the summary.");
    return (
      <section
        className="summary-screen summary-screen-status"
        aria-busy={pending}
      >
        <header className="summary-header">
          <h1>{t("요약", "Summary")}</h1>
        </header>
        <div className="summary-status" role="status">
          <StatePanel title={label} reason={access?.problem}>
            {pending && (
              <ProgressBar
                className="shell-load-progress"
                isIndeterminate
                aria-label={label}
              >
                <span />
              </ProgressBar>
            )}
          </StatePanel>
        </div>
      </section>
    );
  }
  const active = access;
  const { current, previous, comparison } = result;
  const excludedKinds = current.cycle_excluded_kinds.length
    ? current.cycle_excluded_kinds
    : previous?.cycle_excluded_kinds;
  const scopeGaps = current.scope_gaps;
  const scopeGapNotice = scopeGaps
    ? scopeCopy.unavailable(number(scopeGaps.count)) +
      " · " +
      scopeGaps.scopes.map(scopeCopy.scope).join(", ")
    : undefined;
  const rule = current.policy;
  const unassigned = rule?.unassigned;
  const ruleRows = rule
    ? [
        ...rule.forbidden,
        ...rule.declarations.items.filter(
          (declared) =>
            !rule.forbidden.some(
              (row) => row.from === declared.from && row.to === declared.to,
            ),
        ),
      ]
    : [];
  const missingRule = !rule && !active.policyProblem;
  const noPolicyFile = t(
    `${policyFile}이 없는 스냅샷입니다.`,
    `This snapshot has no ${policyFile}.`,
  );
  const showMap = (
    scope: Parameters<OpenMap>[0],
    options?: Parameters<OpenMap>[1],
  ) => {
    const side = options?.snapshot ? previous : current;
    void openMap(scope, {
      policyRule: side?.policy?.rule,
      ...options,
      hideTests:
        options?.hideTests && side?.reference_basis === "all"
          ? false
          : options?.hideTests,
    });
  };
  const issues = (values: SummaryIssue[]) => {
    const descriptions = new Set<string>();
    for (const value of values) {
      const reason =
        value.kind === "layer"
          ? t(
              `${value.layer} 계층이 다릅니다.`,
              `The ${value.layer} layer differs.`,
            )
          : value.kind === "tool" ||
              value.kind === "adapter" ||
              value.kind === "indexer"
            ? t("색인 도구가 다릅니다.", "The indexing tools differ.")
            : value.kind === "policy-coverage"
              ? t(
                  "구조 규칙의 근거가 다릅니다.",
                  "The policy evidence differs.",
                )
              : value.kind === "policy-modules" || value.kind === "policy-rule"
                ? t("구조 규칙이 다릅니다.", "The structure rules differ.")
                : t("비교 기준이 다릅니다.", "The comparison basis differs.");
      descriptions.add(
        value.path && value.path !== "." ? value.path + " · " + reason : reason,
      );
    }
    return [...descriptions].join(" ");
  };
  const delta = (
    figure?: SummaryFigure,
    fallback?: number,
    denominator?: number,
  ) => {
    if (!figure && fallback === undefined) {
      return previous ? (
        <span className="summary-delta">
          {t(
            "이전 스냅샷의 규칙 근거를 확인할 수 없습니다.",
            "The previous snapshot has no comparable rule evidence.",
          )}
        </span>
      ) : null;
    }
    const before = figure?.previous ?? fallback;
    const change = figure?.delta;
    return (
      <span className="summary-delta">
        {change !== undefined && change !== null && (
          <strong className={change === 0 ? "summary-unchanged" : undefined}>
            {change === 0
              ? t("변화 없음", "No change")
              : (change > 0 ? "▲ " : "▼ ") + number(Math.abs(change))}
          </strong>
        )}
        {before !== undefined && (
          <span>
            {t("이전", "Previous")} {number(before)}
            {denominator === undefined ? "" : " / " + number(denominator)}
          </span>
        )}
        {figure && figure.delta == null && figure.issues.length > 0 && (
          <span>{t("증감 비교 불가", "Change unavailable")}</span>
        )}
        {!figure && fallback !== undefined && (
          <span>
            {t(
              "비교할 근거가 없습니다.",
              "Comparison evidence is unavailable.",
            )}
          </span>
        )}
      </span>
    );
  };
  const verdict = (kind?: string) =>
    !rule || (kind && rule.kind !== kind) || rule.held
      ? ""
      : rule.status === "violation"
        ? " is-violation"
        : rule.status === "no-observed-violations" && !unassigned?.total
          ? " is-allowed"
          : "";
  const policyDirection = (
    from: string,
    to: string,
    snapshot?: SnapshotInput,
  ) => {
    const policy = snapshot ? previous?.policy : rule;
    if (policy)
      showMap(root, {
        snapshot,
        hideTests: policy.basis?.exclude_tests ?? false,
        panel: "incoming",
        selection: { kind: "policy-direction", rule: policy.rule, from, to },
      });
  };
  const openViolation = (row: SummaryViolation, snapshot?: SnapshotInput) =>
    policyDirection(row.from, row.to, snapshot);
  const listed = (shown: string[], total: number) =>
    shown.join(", ") +
    (total > shown.length
      ? " " +
        t(
          `외 ${number(total - shown.length)}개`,
          `and ${number(total - shown.length)} more`,
        )
      : "");
  const violationName = (row: SummaryViolation) => {
    if (row.kind !== "cycle")
      return (
        <code>
          {row.from} → {row.to}
        </code>
      );
    const folder = sharedFolder(row.members);
    const names = listed(
      row.members.slice(0, 5).map((name) => name.slice(folder.length)),
      row.members.length,
    );
    return folder ? (
      <span className="summary-item-label">
        <code>{folder.slice(0, -1)}</code> <small>{names}</small>
      </span>
    ) : (
      <code>{names}</code>
    );
  };
  const openCycle = (cycle: SummaryCycle, snapshot?: SnapshotInput) =>
    showMap(
      { kind: "cycle", id: cycle.id, parent: root },
      { hideTests: true, snapshot },
    );
  const openCycleChange = (cycle: SummaryCycle, side: "old" | "new") => {
    if (active.openComparison)
      active.openComparison({
        scope: root,
        hideTests: current.reference_basis !== "all",
        policyRule: current.policy?.rule,
        cycle: { side, id: cycle.id },
      });
    else openCycle(cycle, side === "old" ? active.previousInput : undefined);
  };
  const cycleFiles = (cycle: SummaryCycle) =>
    t("파일", "Files") + " " + number(cycle.files);
  const cycleMembers = (cycle: SummaryCycle) =>
    listed(cycle.first_files, cycle.files);
  const cycleName = (cycle: SummaryCycle) =>
    [cycleFiles(cycle), cycle.directory, cycleMembers(cycle)].join(" · ");
  const cycleLabel = (cycle: SummaryCycle) => (
    <span className="summary-item-label">
      <code>{cycle.directory}</code> <small>{cycleMembers(cycle)}</small>
    </span>
  );
  const fileLabel = (path: string) => {
    const directory = scopeForFile(path).path;
    return (
      <span className="summary-file-label">
        <code>{path.split("/").at(-1)}</code>
        <small title={directory}>
          <bdi dir="ltr">{directory}</bdi>
        </small>
      </span>
    );
  };
  const openFile = (file: string, incoming: boolean) =>
    showMap(scopeForFile(file), {
      selection: { kind: "file", path: file },
      panel: incoming ? "incoming" : "source",
      hideTests: incoming,
    });
  const openInventory = (row: SummaryInventoryRow, snapshot?: SnapshotInput) =>
    showMap(scopeForFile(row.file), {
      snapshot,
      selection:
        row.definition === undefined
          ? { kind: "file", path: row.file }
          : { kind: "definition", key: row.definition },
      panel: "source",
      hideTests: false,
    });
  function openDefinitionMap(
    path: string,
    anchor?: string,
    snapshot?: SnapshotInput,
  ) {
    showMap(
      {
        kind: "file",
        path,
        parent: scopeForFile(path),
        view: anchor ? { kind: "focused", anchor } : { kind: "whole" },
      },
      { snapshot, panel: "source", hideTests: false },
    );
  }
  const mapAction = (title: string, onPress: () => void) => (
    <button
      type="button"
      className="summary-definition-action"
      aria-label={`${copy.enterDefinition} · ${title}`}
      title={copy.enterDefinition}
      onClick={onPress}
    >
      <AtlasIcon name="definition" />
    </button>
  );
  const inventoryRow = (row: SummaryInventoryRow, snapshot?: SnapshotInput) => (
    <div className="summary-definition-row" key={row.definition ?? row.file}>
      <LinkRow title={row.file} onPress={() => openInventory(row, snapshot)}>
        <code>{row.definition ?? row.file}</code>
      </LinkRow>
      {row.definition_token &&
        mapAction(row.definition ?? row.file, () =>
          openDefinitionMap(row.file, row.definition_token, snapshot),
        )}
    </div>
  );
  const directoryBookmark = (row: SummaryDirection) =>
    directoryChangeBookmark(
      row,
      current.reference_basis !== "all",
      current.policy?.rule,
    );
  function openDirectoryCollection(collection: "added" | "removed") {
    active.openComparison?.({
      scope: { kind: "directory", path: "." },
      hideTests: current.reference_basis !== "all",
      policyRule: current.policy?.rule,
      collection,
    });
  }
  const openDirectory = (row: SummaryDirection, snapshot?: SnapshotInput) => {
    const { scope, expanded, selection } = directoryBookmark(row);
    showMap(scope, {
      snapshot,
      hideTests: true,
      panel: "outgoing",
      expanded,
      selection: { kind: "direction", direction: selection.direction },
    });
  };
  const openUnassigned = (path: string) =>
    showMap(root, {
      hideTests: false,
      panel: "incoming",
      expanded: foldersOf(path),
      selection: { kind: "file", path },
    });
  const unassignedNote = () => {
    const before = comparison?.policy?.unassigned.previous;
    const name = rule?.first.unassigned?.split("/").at(-1);
    if (!unassigned || !name)
      return before
        ? t(
            `모듈에 없는 파일 0개 · 이전 ${number(before)}개`,
            `0 files in no module · previously ${number(before)}`,
          )
        : undefined;
    const others = unassigned.total - 1;
    return (
      t(
        `모듈에 없는 파일 ${number(unassigned.total)}개 · ${name}`,
        `${number(unassigned.total)} ${others ? "files" : "file"} in no module · ${name}`,
      ) +
      (others
        ? t(` 외 ${number(others)}개`, ` and ${number(others)} more`)
        : "") +
      (before === undefined || before === unassigned.total
        ? ""
        : t(` · 이전 ${number(before)}개`, ` · previously ${number(before)}`))
    );
  };
  const controls = t("비교할 스냅샷 고르기", "Choose a snapshot to compare");
  const violationCount = rule?.violations.total;
  const fileCycleRule =
    !!rule &&
    rule.kind !== "allowed-dependencies" &&
    rule.basis?.group_by === "file";
  const opaqueRows = current.gap_kinds.find(
    (row) => row.kind === "opaque-region",
  )?.rows;
  const unknownCount =
    rule?.kind === "allowed-dependencies" ? rule.undeclared_pairs : undefined;
  const tiles = [
    {
      name: t("구조 규칙 위반", "Structure rule violations"),
      value: violationCount,
      missingRule,
      note: rule?.rule ?? active.policyProblem ?? noPolicyFile,
      caution: unassignedNote(),
      className: verdict(),
      action: () =>
        rule?.first.violation
          ? openViolation(rule.first.violation)
          : rule?.first.unassigned
            ? openUnassigned(rule.first.unassigned)
            : showMap(root),
      change: delta(
        comparison?.policy?.violations,
        previous?.policy?.violations.total,
      ),
    },
    {
      name: t("순환에 든 파일", "Files in cycles"),
      value: current.cycle_files,
      denominator: current.cycle_endpoints,
      note:
        t(
          `참조로 이어진 파일 ${number(current.cycle_endpoints)}개 중 · 순환 ${number(current.cycle_groups)}개 · 최대 ${number(current.largest_cycle)}개 파일`,
          `of ${number(current.cycle_endpoints)} files linked by references · ${number(current.cycle_groups)} cycles · largest ${number(current.largest_cycle)} files`,
        ) + (fileCycleRule ? "" : " · " + noRule),
      className: fileCycleRule ? verdict() : "",
      action: () =>
        current.first_cycle
          ? openCycle(current.first_cycle)
          : showMap(root, { hideTests: true }),
      change: delta(
        comparison?.cycle_files,
        previous?.cycle_files,
        previous?.cycle_endpoints,
      ),
    },
    {
      name: t("규칙에 없는 모듈 간 의존", "Undeclared module dependencies"),
      value: unknownCount,
      missingRule,
      note: !rule
        ? (active.policyProblem ?? noPolicyFile)
        : rule.kind !== "allowed-dependencies"
          ? noRule
          : rule.undeclared_observation_rows !== rule.undeclared_pairs
            ? t(
                `모듈 쌍 ${number(rule.undeclared_pairs)}개 · 관측 ${number(rule.undeclared_observation_rows)}행`,
                `${number(rule.undeclared_pairs)} module pairs · ${number(rule.undeclared_observation_rows)} observation rows`,
              )
            : rule.rule,
      className: verdict("allowed-dependencies"),
      action: () => {
        const row = rule?.first.undeclared;
        if (row) policyDirection(row.from, row.to);
        else showMap(root);
      },
      change:
        rule?.kind === "allowed-dependencies"
          ? delta(
              comparison?.policy?.undeclared,
              previous?.policy?.undeclared_pairs,
            )
          : null,
    },
    {
      name: t("색인하지 못한 곳", "Unindexed places"),
      value: current.gaps,
      note:
        scopeGapNotice ??
        (opaqueRows === undefined
          ? t("스냅샷 전체 · 규칙 없음", "Whole snapshot · No rule")
          : t("읽지 못한 구간", "Unindexed regions") +
            " " +
            number(opaqueRows) +
            " · " +
            noRule),
      className: "",
      action: () => showMap(root, { panel: "gaps" }),
      change: delta(comparison?.gaps, previous?.gaps),
    },
  ];
  const firstToCheck = () => {
    const named = (name: string, what: ReactNode) => (
      <>
        {name} {what}
      </>
    );
    const violation = comparison?.policy?.added[0] ?? rule?.first.violation;
    if (violation)
      return {
        text: named(
          violation.kind === "cycle-regression"
            ? t("늘어난 순환", "Cycle regression")
            : violation.kind === "cycle"
              ? t("금지된 순환", "Refused cycle")
              : copy.policyVerdict.violation,
          violationName(violation),
        ),
        action: () => openViolation(violation),
      };
    const file = rule?.first.unassigned;
    if (file)
      return { text: unassignedNote(), action: () => openUnassigned(file) };
    if (rule?.held || rule?.status === "indeterminate") {
      const held = rule.held && rule.first.held;
      return held
        ? {
            text: named(
              t("보류", "Held"),
              <code>
                {held.from} → {held.to}
              </code>,
            ),
            action: () => policyDirection(held.from, held.to),
          }
        : {
            text: (
              <>
                {t("판정 보류", "Verdict held")} <code>{rule.rule}</code>
              </>
            ),
            action: () =>
              showMap(root, rule.held ? { panel: "gaps" } : undefined),
          };
    }
    const cycle = current.first_cycle;
    if (cycle)
      return {
        text: (
          <>
            {t("가장 큰 순환", "Largest cycle")} · {cycleFiles(cycle)} ·{" "}
            <code>{cycle.directory}</code>
          </>
        ),
        action: () => openCycle(cycle),
      };
    if (current.gaps > 0)
      return {
        text: t(
          `색인하지 못한 곳 ${number(current.gaps)}`,
          `Unindexed places ${number(current.gaps)}`,
        ),
        action: () => showMap(root, { panel: "gaps" }),
      };
  };
  const first = firstToCheck();
  const more = (total: number, count: number) =>
    count > 0 &&
    total > active.pageOffset + count && (
      <Button className="summary-more" onPress={() => active.showMore(count)}>
        {t(
          `${number(total - active.pageOffset - count)}개 더 보기`,
          `Show ${number(total - active.pageOffset - count)} more`,
        )}
      </Button>
    );
  const support = (reasons: SummaryIssue[]) => (
    <p className="summary-note">
      {unavailable} · {issues(reasons)}
    </p>
  );
  const affected = comparison
    ? [
        { name: t("순환", "Cycles"), issues: comparison.cycle_files.issues },
        {
          name: t("색인하지 못한 곳", "Unindexed places"),
          issues: comparison.gaps.issues,
        },
        {
          name: t("폴더 간 의존", "Directory dependencies"),
          issues: comparison.directory_directions.issues,
        },
        {
          name: t("파일·정의", "Files and definitions"),
          issues: comparison.files.issues,
        },
        {
          name: t("의존받는 파일", "Depending files"),
          issues: comparison.fan_in_issues,
        },
        {
          name: t("구조 규칙 위반", "Structure violations"),
          issues: comparison.policy?.violations.issues ?? [],
        },
        {
          name: t("규칙에 없는 의존", "Undeclared dependencies"),
          issues: comparison.policy?.undeclared.issues ?? [],
        },
      ].filter((row) => row.issues.length > 0)
    : [];
  const compatibility = affected.flatMap((row) => row.issues);
  const referenceBasis =
    current.reference_basis === "policy-tests"
      ? t(
          "요약의 순환, 의존, 지도 미리보기는 구조 규칙에 따라 테스트 파일을 제외합니다.",
          "Summary cycles, dependencies and the map preview exclude test files using the structure rule.",
        )
      : current.reference_basis === "snapshot-tests"
        ? t(
            "요약과 지도 미리보기는 테스트 파일을 제외합니다. 순환에서는 일반 파일 안의 테스트 참조도 뺍니다.",
            "Summary and the map preview exclude the test files recorded in the index. Cycles also exclude marked test references inside other files.",
          )
        : t(
            "이 스냅샷에는 테스트 파일 목록이 없습니다. 모든 파일을 셉니다.",
            "This snapshot has no test file list. All files are counted.",
          );
  const cycleCount = comparison?.cycle_groups;
  const basis = rule?.basis;
  const caption =
    basis &&
    reportCountingCopy(basis, locale) +
      " " +
      t(
        "대상 패키지가 알려진 외부 참조 중 정의를 찾지 못한 참조는 마지막 열에 따로 셉니다.",
        "The last column counts external references to known packages whose definitions could not be resolved.",
      );
  return (
    <section
      className={"summary-screen" + (comparison ? " summary-mode-pair" : "")}
      aria-labelledby="summary-title"
    >
      <header className="summary-header">
        <h1 id="summary-title">{t("요약", "Summary")}</h1>
        {previous && (
          <span className="summary-pair">
            <kbd>{active.previousName}</kbd> → <kbd>{active.currentName}</kbd>
          </span>
        )}
        {previous && active.openComparison && (
          <Button
            className="summary-control"
            isDisabled={active.pending}
            onPress={() =>
              active.openComparison?.({
                scope: root,
                hideTests: current.reference_basis !== "all",
                policyRule: current.policy?.rule,
              })
            }
          >
            {t("비교 화면에서 보기", "Open in Compare")}
          </Button>
        )}
        <span className="summary-metadata">
          {current.builds.length > 0 && !result.build_changes.length && (
            <>
              {t("빌드", "Build")} <bdi>{current.builds.join(" · ")}</bdi>{" "}
              ·{" "}
            </>
          )}
          {t("스냅샷", "Snapshot")} {current.schema} ·{" "}
          {current.indexers.join(" · ") || current.tool}
          {current.layers.length > 0 && " · " + current.layers.join(", ")}
        </span>
        {active.pageOffset > 0 && (
          <Button className="summary-control" onPress={active.previousPage}>
            {t("이전 항목", "Previous rows")}
          </Button>
        )}
        {current.rules.length > 1 ? (
          <DialogTrigger>
            <Button className="summary-control">
              {rule?.rule ?? t("구조 규칙", "Structure rules")}
            </Button>
            <Popover className="summary-popover">
              <Dialog aria-label={t("구조 규칙", "Structure rules")}>
                {(close) =>
                  current.rules.map((name) => (
                    <Button
                      key={name}
                      onPress={() => {
                        active.chooseRule(name);
                        close.close();
                      }}
                    >
                      {name}
                    </Button>
                  ))
                }
              </Dialog>
            </Popover>
          </DialogTrigger>
        ) : (
          rule && <span className="summary-applied">{policyFile}</span>
        )}
        {previous &&
          !active.pending &&
          !active.problem &&
          !compatibility?.length && (
            <div className="summary-pair-actions">
              <Button
                className="summary-control"
                onPress={active.choosePrevious}
              >
                {controls}
              </Button>
              <Button
                className="summary-control"
                onPress={active.clearPrevious}
              >
                {t("비교 닫기", "Clear comparison")}
              </Button>
            </div>
          )}
      </header>
      <BuildNotice
        changes={result.build_changes}
        title={paired.buildsDiffer}
        reason={paired.buildEffect}
      />
      <p id="summary-test-basis" className="summary-test-basis">
        {scopeGapNotice && <span>{scopeGapNotice} · </span>}
        {referenceBasis}{" "}
        {current.reference_basis !== "all" &&
          t(
            "테스트 포함 여부는 지도에서 바꿀 수 있습니다.",
            "Change whether to include tests in Map.",
          )}
      </p>
      <div className="summary-grid">
        {first && (
          <Link className="summary-first" onPress={first.action}>
            <strong>{t("먼저 볼 것", "Check first")}</strong>
            <span className="summary-first-text">{first.text}</span>
            <span aria-hidden="true">↗</span>
          </Link>
        )}
        <div className="summary-tiles">
          {tiles.map((tile) => (
            <Link
              className={"summary-tile" + tile.className}
              key={tile.name}
              onPress={tile.action}
            >
              <span>{tile.name}</span>
              <b>
                {tile.missingRule ? (
                  <span className="summary-no-rule">{noRule}</span>
                ) : tile.value === undefined ? (
                  <small>{unavailable}</small>
                ) : (
                  number(tile.value)
                )}
                {tile.denominator !== undefined && (
                  <small> / {number(tile.denominator)}</small>
                )}
              </b>
              {tile.change}
              <span className="summary-tile-note">{tile.note}</span>
              {tile.caution && (
                <span className="summary-tile-caution">{tile.caution}</span>
              )}
            </Link>
          ))}
        </div>
        {(!previous ||
          active.pending ||
          active.problem ||
          (compatibility && compatibility.length > 0)) && (
          <div className="summary-compare-offer">
            <span role="status">
              {active.problem ??
                (active.pending
                  ? t(
                      "이전 스냅샷을 읽는 중입니다.",
                      "Reading the previous snapshot.",
                    )
                  : compatibility?.length
                    ? t("증감 비교 불가", "Change unavailable") +
                      " · " +
                      affected.map((row) => row.name).join(", ") +
                      " · " +
                      issues(compatibility)
                    : t(
                        "이전 스냅샷과 비교하면 새 위반, 순환과 의존의 변화를 볼 수 있습니다.",
                        "Compare with a previous snapshot to inspect changes in violations, cycles, and dependencies.",
                      ))}
            </span>
            <Button className="summary-control" onPress={active.choosePrevious}>
              {controls}
            </Button>
            {(previous || active.pending) && (
              <Button
                className="summary-control"
                onPress={active.clearPrevious}
              >
                {active.pending
                  ? messages.cancel
                  : t("비교 닫기", "Clear comparison")}
              </Button>
            )}
          </div>
        )}
        <Section
          className="summary-span-half"
          title={t("순환", "Cycles")}
          info={
            cycleCount?.delta != null &&
            comparison?.cycle_files_added !== undefined
              ? t(
                  `새로 든 파일 ${number(comparison.cycle_files_added)} · 빠진 파일 ${number(comparison.cycle_files_removed ?? 0)} · 순환 ${number(cycleCount.previous)}개 → ${number(cycleCount.current)}개`,
                  `${number(comparison.cycle_files_added)} entered · ${number(comparison.cycle_files_removed ?? 0)} left · cycles ${number(cycleCount.previous)} → ${number(cycleCount.current)}`,
                )
              : undefined
          }
        >
          {!!excludedKinds?.length && (
            <p className="summary-note">
              {copy.cycleExclusions(excludedKinds.join(", "))}
            </p>
          )}
          {comparison?.cycle_rows ? (
            <>
              {comparison.cycle_rows.items.map((entry) => {
                const target = entry.current ?? entry.previous;
                if (!target) return null;
                const old = entry.previous;
                const current = entry.current;
                const changed = entry.files_delta;
                const state =
                  old && current
                    ? changed
                      ? t(
                          `${number(old.files)}개 → ${number(current.files)}개`,
                          `${number(old.files)} → ${number(current.files)} files`,
                        )
                      : old.id === current.id
                        ? t("변화 없음", "No change")
                        : t("구성 파일 변경", "Member files changed")
                    : entry.kind === "added"
                      ? t("새로 생김", "Added")
                      : entry.kind === "removed"
                        ? t("없어짐", "Removed")
                        : t("대응을 확인할 수 없음", "No unique match");
                const currentName = t("현재 순환", "Current cycle");
                const previousName = t("이전 순환", "Previous cycle");
                return (
                  <div
                    className={"summary-cycle-pair summary-cycle-" + entry.kind}
                    key={
                      entry.kind +
                      ":" +
                      (entry.current ? "current:" : "previous:") +
                      target.id
                    }
                  >
                    <LinkRow
                      title={[
                        current ? currentName : previousName,
                        cycleName(target),
                        state,
                      ].join(" · ")}
                      onPress={() =>
                        openCycleChange(target, current ? "new" : "old")
                      }
                    >
                      <span>{cycleFiles(target)}</span>
                      {cycleLabel(target)}
                    </LinkRow>
                    {old && current && (
                      <LinkRow
                        title={[previousName, cycleName(old), state].join(
                          " · ",
                        )}
                        onPress={() => openCycleChange(old, "old")}
                      >
                        {changed ? (
                          <>
                            {number(old.files)} → {number(current.files)}
                            <strong className="summary-count-change">
                              {changed > 0 ? "▲" : "▼"}{" "}
                              {number(Math.abs(changed))}
                            </strong>
                          </>
                        ) : (
                          <span
                            className={
                              old.id === current.id
                                ? "summary-unchanged"
                                : undefined
                            }
                          >
                            {state}
                          </span>
                        )}
                      </LinkRow>
                    )}
                    {entry.kind !== "matched" && <span>{state}</span>}
                  </div>
                );
              })}
              {more(
                comparison.cycle_rows.total,
                comparison.cycle_rows.items.length,
              )}
            </>
          ) : (
            <>
              {comparison && support(comparison.cycle_groups.issues)}
              {current.cycles.items.map((cycle) => (
                <LinkRow
                  key={cycle.id}
                  title={cycleName(cycle)}
                  start
                  onPress={() => openCycle(cycle)}
                >
                  <span>{cycleFiles(cycle)}</span>
                  {cycleLabel(cycle)}
                </LinkRow>
              ))}
              {current.cycles.total === 0 && (
                <p className="summary-note">
                  {t(
                    "이 기준에서 순환이 없습니다.",
                    "No cycles on this basis.",
                  )}
                </p>
              )}
              {more(current.cycles.total, current.cycles.items.length)}
            </>
          )}
        </Section>
        {comparison ? (
          <>
            <Section
              className={
                "summary-span-half" +
                (comparison.directories_added?.total === 0 &&
                comparison.directories_removed?.total === 0
                  ? " summary-empty-widget"
                  : "")
              }
              title={t("폴더 간 의존 변화", "Directory dependency changes")}
              info={
                <span className="summary-directory-controls">
                  {number(comparison.directory_directions.previous)} →{" "}
                  {number(comparison.directory_directions.current)}
                  {comparison.directories_added && (
                    <Button
                      className="summary-control"
                      onPress={() => openDirectoryCollection("added")}
                      isDisabled={
                        comparison.directories_added.total === 0 ||
                        !active.openComparison
                      }
                    >
                      {t("새 의존", "Added dependencies")} ·{" "}
                      {number(comparison.directories_added.total)}
                    </Button>
                  )}
                  {showRemoved &&
                    comparison.directories_removed &&
                    active.openComparison && (
                      <Button
                        className="summary-control"
                        onPress={() => openDirectoryCollection("removed")}
                      >
                        {t("없어진 의존 비교", "Compare removed dependencies")}
                      </Button>
                    )}
                  {comparison.directories_removed && (
                    <Button
                      className="summary-control"
                      aria-expanded={showRemoved}
                      isDisabled={comparison.directories_removed.total === 0}
                      onPress={() => setShowRemoved(!showRemoved)}
                    >
                      {t("없어진 의존", "Removed dependencies")} ·{" "}
                      {number(comparison.directories_removed.total)}
                    </Button>
                  )}
                </span>
              }
            >
              {comparison.directories_added &&
              comparison.directories_removed ? (
                <>
                  {[
                    {
                      rows: comparison.directories_added,
                      mark: "+",
                    },
                    {
                      rows: comparison.directories_removed,
                      mark: "−",
                      snapshot: active.previousInput,
                    },
                  ].map(({ rows, mark, snapshot }) => {
                    const removed = mark === "−";
                    if (removed && !showRemoved) return null;
                    return (
                      <div key={mark} className="summary-change-list">
                        {rows.items.map((row) => (
                          <LinkRow
                            key={row.from + "\n" + row.to}
                            start
                            onPress={() =>
                              active.openComparison
                                ? active.openComparison(directoryBookmark(row))
                                : openDirectory(row, snapshot)
                            }
                          >
                            <span
                              className={
                                removed ? "summary-removed" : "summary-added"
                              }
                            >
                              {mark}
                            </span>
                            <code>
                              {row.from} → {row.to}
                            </code>
                          </LinkRow>
                        ))}
                        {more(rows.total, rows.items.length)}
                      </div>
                    );
                  })}
                </>
              ) : (
                support(comparison.directory_directions.issues)
              )}
            </Section>
            <Section
              className={
                "summary-span-half" +
                (comparison.fan_in_growth?.total ? "" : " summary-empty-widget")
              }
              title={t(
                "의존받는 파일 수가 가장 많이 늘어난 파일",
                "Largest increases in depending files",
              )}
            >
              {comparison.fan_in_growth ? (
                <>
                  {comparison.fan_in_growth.items.map((row) => (
                    <div className="summary-definition-row" key={row.file}>
                      <LinkRow onPress={() => openFile(row.file, true)}>
                        {fileLabel(row.file)}
                        <span>
                          {number(row.previous)} → {number(row.current)}{" "}
                          <strong className="summary-count-change">
                            ▲ {number(row.increase)}
                          </strong>
                        </span>
                      </LinkRow>
                      {mapAction(row.file, () => openDefinitionMap(row.file))}
                    </div>
                  ))}
                  {comparison.fan_in_growth.total === 0 && (
                    <p className="summary-note">
                      {t("늘어난 파일이 없습니다.", "No increases.")}
                    </p>
                  )}
                  {more(
                    comparison.fan_in_growth.total,
                    comparison.fan_in_growth.items.length,
                  )}
                </>
              ) : (
                support(comparison.fan_in_issues)
              )}
            </Section>
            {(["files", "definitions"] as const).map((kind) => {
              const figure = comparison[kind];
              const inventory = comparison.inventory;
              const addedCount =
                kind === "files"
                  ? inventory?.files_added
                  : inventory?.definitions_added;
              const removedCount =
                kind === "files"
                  ? inventory?.files_removed
                  : inventory?.definitions_removed;
              return (
                <Section
                  key={kind}
                  className={
                    "summary-span-quarter summary-inventory" +
                    (addedCount || removedCount ? "" : " summary-empty-widget")
                  }
                  title={
                    kind === "files"
                      ? t("파일", "Files")
                      : t("정의", "Definitions")
                  }
                  info={`${number(figure.previous)} → ${number(figure.current)}`}
                >
                  {inventory ? (
                    <>
                      <p className="summary-note">
                        <span
                          className={addedCount ? "summary-added" : undefined}
                        >
                          {t("추가", "Added")} {number(addedCount ?? 0)}
                        </span>
                        {" · "}
                        <span
                          className={
                            removedCount ? "summary-removed" : undefined
                          }
                        >
                          {t("삭제", "Removed")} {number(removedCount ?? 0)}
                        </span>
                      </p>
                      {inventory.groups.map((group) => {
                        const added =
                          kind === "files"
                            ? group.files_added
                            : group.definitions_added;
                        const removed =
                          kind === "files"
                            ? group.files_removed
                            : group.definitions_removed;
                        return (
                          (added.total > 0 || removed.total > 0) && (
                            <DialogTrigger key={group.module || group.kind}>
                              <Button className="summary-inventory-row">
                                <code>
                                  {group.module ??
                                    (group.kind === "ambiguous"
                                      ? t("모듈 여러 개", "Multiple modules")
                                      : t("모듈 미지정", "No module"))}
                                </code>
                                <span>
                                  {added.total > 0 && (
                                    <span className="summary-added">
                                      +{number(added.total)}
                                    </span>
                                  )}
                                  {added.total > 0 &&
                                    removed.total > 0 &&
                                    " · "}
                                  {removed.total > 0 && (
                                    <span className="summary-removed">
                                      −{number(removed.total)}
                                    </span>
                                  )}
                                </span>
                              </Button>
                              <Popover
                                className="summary-popover summary-inventory-popover"
                                placement="bottom end"
                              >
                                <Dialog
                                  aria-label={
                                    group.module ??
                                    t("항목 변화", "Item changes")
                                  }
                                >
                                  <h3>{t("추가", "Added")}</h3>
                                  {added.items.map((row) => inventoryRow(row))}
                                  {more(added.total, added.items.length)}
                                  <h3>{t("삭제", "Removed")}</h3>
                                  {removed.items.map((row) =>
                                    inventoryRow(row, active.previousInput),
                                  )}
                                  {more(removed.total, removed.items.length)}
                                </Dialog>
                              </Popover>
                            </DialogTrigger>
                          )
                        );
                      })}
                    </>
                  ) : (
                    support(figure.issues)
                  )}
                </Section>
              );
            })}
          </>
        ) : (
          <Section
            className="summary-span-half summary-map-preview"
            title={
              rule ? t("모듈 지도", "Module map") : t("폴더 지도", "Folder map")
            }
            info={
              <Link
                className="summary-map-link"
                onPress={() => showMap(root, { hideTests: true })}
              >
                {t("지도에서 보기", "Open in Map")} ↗
              </Link>
            }
          >
            {active.map}
          </Section>
        )}
        <Section
          className={
            "summary-span-half" + (rule ? "" : " summary-empty-widget")
          }
          title={t("구조 규칙", "Structure rules")}
          info={rule?.rule}
        >
          {rule ? (
            <>
              {rule.kind === "allowed-dependencies" ? (
                <div className="summary-rules-scroll">
                  <table className="summary-rules">
                    <caption>
                      {caption ??
                        t(
                          "보고서에 세는 기준이 없습니다.",
                          "The report has no counting basis.",
                        )}
                    </caption>
                    <thead>
                      <tr>
                        <th>{t("허용", "Permission")}</th>
                        <th>{t("의존", "Dependency")}</th>
                        <th>
                          {t("보고서 참조", "Report references")}
                          {basis && (
                            <small>
                              {countBasis(
                                {
                                  sites: basis.reference_site,
                                  without: basis.exclude_tests
                                    ? "tests"
                                    : undefined,
                                },
                                locale,
                              )}
                            </small>
                          )}
                        </th>
                        <th>
                          {t("지도 참조", "Map references")}
                          <small>
                            {countBasis(
                              {
                                sites: "all",
                                without:
                                  current.reference_basis === "all"
                                    ? undefined
                                    : "test-files",
                              },
                              locale,
                            )}
                          </small>
                        </th>
                        <th>
                          {t(
                            "대상 정의를 찾지 못함",
                            "Target definition unresolved",
                          )}
                        </th>
                      </tr>
                    </thead>
                    <tbody>
                      {ruleRows.map((row) => {
                        const verdict =
                          row.kind === "forbidden"
                            ? "violation"
                            : row.held
                              ? "held"
                              : row.scope === "test"
                                ? "test-only"
                                : "allowed";
                        const mark =
                          verdict === "held" ? undefined : ruleMarks[verdict];
                        return (
                          <tr key={row.from + "\n" + row.to + row.scope}>
                            <td>
                              {mark && (
                                <span
                                  aria-hidden="true"
                                  style={{ color: mark.color }}
                                >
                                  {mark.glyph}
                                  {"\u00a0"}
                                </span>
                              )}
                              {verdict === "violation"
                                ? copy.policyVerdict.violation +
                                  (row.scope === "test"
                                    ? " · " + copy.policyVerdict["test-only"]
                                    : "")
                                : verdict === "held"
                                  ? t("보류", "Held")
                                  : verdict === "test-only"
                                    ? t("테스트만", "Tests only")
                                    : t("허용", "Allowed")}
                            </td>
                            <td>
                              <Link
                                onPress={() =>
                                  policyDirection(row.from, row.to)
                                }
                              >
                                <code className="summary-rule-pair">
                                  <span className="summary-rule-module">
                                    {row.from}
                                  </span>{" "}
                                  <span className="summary-rule-target">
                                    →{" "}
                                    <span className="summary-rule-module">
                                      {row.to}
                                    </span>
                                  </span>
                                </code>
                              </Link>
                            </td>
                            <td>
                              {row.references === undefined
                                ? copy.countUnavailable
                                : number(row.references)}
                            </td>
                            <td className="summary-count-basis">
                              {row.map_references === undefined
                                ? t("선 없음", "No line")
                                : row.references !== undefined &&
                                    BigInt(row.references) ===
                                      BigInt(row.map_references)
                                  ? t("같음", "Same")
                                  : number(row.map_references)}
                            </td>
                            <td>
                              {row.unresolved === undefined
                                ? copy.countUnavailable
                                : number(row.unresolved)}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              ) : (
                <p className="summary-note">
                  {rule.kind === "no-cycles"
                    ? t(
                        "이 규칙은 순환을 모두 금지합니다. 순환을 만들지 않는 의존은 허용합니다.",
                        "This rule refuses every cycle. Dependencies that close none are allowed.",
                      )
                    : t(
                        "이 규칙은 이전 스냅샷보다 순환이 늘어나는 것을 금지합니다.",
                        "This rule refuses more cycles than the previous snapshot has.",
                      )}
                </p>
              )}
              {more(rule.declarations.total, rule.declarations.items.length)}
              {rule.observations.total > 0 && (
                <Button
                  className="summary-more"
                  aria-expanded={showObservations}
                  onPress={() => setShowObservations(!showObservations)}
                >
                  {t("관측 근거 보기", "Observed evidence")} ·{" "}
                  {t(
                    number(rule.observations.total) + "행",
                    number(rule.observations.total) +
                      (rule.observations.total === 1 ? " row" : " rows"),
                  )}
                </Button>
              )}
              {showObservations &&
                rule.observations.items.map((row) => (
                  <LinkRow
                    key={row.from + "\n" + row.to + row.scope + row.kind}
                    onPress={() => policyDirection(row.from, row.to)}
                  >
                    <code>
                      {row.from} → {row.to}
                    </code>
                    <span>
                      {row.kind === "unresolved-external"
                        ? t(
                            "대상 정의를 찾지 못함",
                            "Target definition unresolved",
                          )
                        : row.declared
                          ? t("참조", "References")
                          : t("규칙에 없음", "Undeclared")}{" "}
                      {row.references !== undefined && number(row.references)}
                    </span>
                  </LinkRow>
                ))}
              {showObservations &&
                more(rule.observations.total, rule.observations.items.length)}
              {rule.violations.items.map((row, index) => (
                <LinkRow
                  start
                  key={row.from + "\n" + row.to + row.scope + index}
                  onPress={() => openViolation(row)}
                >
                  <span>
                    {row.kind === "cycle"
                      ? t("금지된 순환", "Refused cycle")
                      : t("위반", "Violation")}
                  </span>
                  {violationName(row)}
                </LinkRow>
              ))}
              {more(rule.violations.total, rule.violations.items.length)}
              {rule.unassigned.items.length > 0 && (
                <div className="summary-rules-unassigned">
                  <p className="summary-note">
                    {t(
                      "규칙의 범위에 들지만 보고서가 어느 모듈에도 넣지 않은 파일입니다. 이 파일을 거치는 의존은 판정하지 않습니다.",
                      "These files are in the rule's scope, but the report places them in none of its modules. Dependencies through them are not judged.",
                    )}
                  </p>
                  {rule.unassigned.items.map((path) => (
                    <LinkRow
                      key={path}
                      title={path}
                      onPress={() => openUnassigned(path)}
                    >
                      {fileLabel(path)}
                    </LinkRow>
                  ))}
                  {more(rule.unassigned.total, rule.unassigned.items.length)}
                </div>
              )}
              {comparison?.policy?.added.map((row) => (
                <LinkRow
                  start
                  key={"new:" + row.kind + row.from + row.to + row.scope}
                  onPress={() => openViolation(row)}
                >
                  <span>{t("새 위반", "New violation")}</span>
                  {violationName(row)}
                </LinkRow>
              ))}
              {comparison?.policy?.removed.map((row) => (
                <LinkRow
                  start
                  key={"gone:" + row.kind + row.from + row.to + row.scope}
                  onPress={() => openViolation(row, active.previousInput)}
                >
                  <span>
                    {t("더는 보고되지 않는 위반", "No longer reported")}
                  </span>
                  {violationName(row)}
                </LinkRow>
              ))}
            </>
          ) : (
            <p className="summary-note">
              {active.policyProblem ??
                t(
                  "이 스냅샷에는 구조 규칙이 없습니다.",
                  "This snapshot has no structure rules.",
                )}
              {active.policyProblem ? (
                <>
                  {" "}
                  <Button
                    className="summary-control"
                    onPress={active.chooseBundle}
                  >
                    {t("스냅샷 묶음(.gj) 열기", "Open snapshot bundle (.gj)")}
                  </Button>
                </>
              ) : (
                <>
                  {" "}
                  <Link
                    href="https://github.com/iMUngHee/gosanja/blob/main/docs/structure-policy.md"
                    target="_blank"
                    rel="noreferrer"
                  >
                    {t("구조 규칙 문서", "Structure rules documentation")}
                  </Link>
                </>
              )}
            </p>
          )}
        </Section>
        <Section
          className="summary-span-quarter"
          title={t("가장 많이 의존받는 파일", "Most depended-on files")}
          info={t(
            "이 파일에 의존하는 파일 수",
            "Files that depend on this file",
          )}
        >
          {current.fan_in.items.map((row) => (
            <div className="summary-definition-row" key={row.item}>
              <LinkRow
                title={row.item}
                onPress={() => openFile(row.item, true)}
              >
                {fileLabel(row.item)}
                <meter
                  aria-hidden="true"
                  max={current.fan_in.items[0]?.files || 1}
                  value={row.files}
                />
                <span>{number(row.files)}</span>
              </LinkRow>
              {mapAction(row.item, () => openDefinitionMap(row.item))}
            </div>
          ))}
          {current.fan_in.total === 0 && (
            <p className="summary-note">
              {t(
                "이 기준에서 파일 간 의존이 없습니다.",
                "No file dependencies on this basis.",
              )}
            </p>
          )}
          {more(current.fan_in.total, current.fan_in.items.length)}
        </Section>
        <Section
          className={
            "summary-span-quarter summary-gap-ranking" +
            (current.group_gaps.length ? "" : " summary-empty-widget")
          }
          title={
            rule
              ? t("모듈별 색인하지 못한 곳", "Unindexed places by module")
              : t("폴더별 색인하지 못한 곳", "Unindexed places by folder")
          }
        >
          {current.group_gaps.map((row) => (
            <LinkRow
              key={row.name}
              onPress={() => showMap(row.scope, { panel: "gaps" })}
            >
              <code>{row.name}</code>
              <meter
                aria-hidden="true"
                max={current.group_gaps[0]?.gaps || 1}
                value={row.gaps}
              />
              <span>{number(row.gaps)}</span>
            </LinkRow>
          ))}
          {current.gap_kinds.length > 0 && (
            <GapKindDisclosure className="summary-more">
              <GapKindList kinds={current.gap_kinds} />
            </GapKindDisclosure>
          )}
          {current.group_gaps.length === 0 && (
            <p className="summary-note">
              {rule
                ? t(
                    "구조 규칙에 모듈이 없습니다.",
                    "No modules are defined by a verified structure rule.",
                  )
                : t("하위 폴더가 없습니다.", "No subfolders.")}
            </p>
          )}
        </Section>
      </div>
    </section>
  );
}
