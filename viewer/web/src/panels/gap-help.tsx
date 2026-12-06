import { useContext, useRef, type ComponentProps, type ReactNode } from "react";
import {
  Button,
  Dialog,
  DialogTrigger,
  Focusable,
  Popover,
  Tooltip,
  TooltipTrigger,
} from "react-aria-components";
import type { GapInfo, PairedMapReply } from "../../bindings/gosanja_web.js";
import { positionLabel } from "../data/source-text.ts";
import {
  DisplayLocale,
  displayLabels,
  useDisplay,
} from "../i18n/display-text.ts";
import { gapHelp } from "../i18n/gap-help-copy.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { adapterName } from "../i18n/scope-copy.ts";
import "./gap-help.css";

type GapTotal = { kind: string; rows: number; codes?: string[] };

export function useGapPresentation() {
  const locale = useContext(DisplayLocale);
  const { formatNumber, gapDescription } = useDisplay();
  const copy = useMapCopy();
  const korean = locale === "ko";
  const label = (kind: string) => copy.gapNames[kind] ?? gapDescription(kind);
  return {
    locale,
    label,
    count: (rows: number) => copy.siteCount(formatNumber(rows)),
    codeLabel: korean ? "진단 코드" : "Diagnostic codes",
    explanationLabel: korean
      ? "색인하지 못한 곳의 종류"
      : "Unindexed places by kind",
    kindColumn: korean ? "종류" : "Kind",
    showKinds: korean ? "종류별 설명 보기" : "Show explanations by kind",
    noKinds: copy.noGaps,
    sourceToggle: korean ? "색인하지 못한 곳 설명" : "Gap explanations",
    sourceRange: korean ? "기록된 범위 강조" : "Highlight the recorded range",
    sourceMore: (remaining: number) =>
      korean
        ? "외 " + formatNumber(remaining) + "개 보기"
        : "Show " + formatNumber(remaining) + " more",
    sourceFewer: korean ? "추가 설명 접기" : "Show fewer explanations",
    unlocated: korean
      ? "줄 위치가 기록되지 않았습니다."
      : "No line was recorded.",
    unavailableSnippet: korean
      ? "이 줄의 원문을 읽을 수 없습니다."
      : "Source text for this line is unavailable.",
    producer: (provenance: string, info: GapInfo) => {
      const adapter = /^adapter:([^/]+)\/(.+)$/.exec(provenance);
      const source = adapter
        ? korean
          ? adapterName(adapter[1]) + " 어댑터"
          : adapterName(adapter[1]) + " adapter"
        : provenance.startsWith("scip:")
          ? provenance.slice(5) + (korean ? " 인덱서" : " indexer")
          : "Gosanja";
      const layer = info.layer ?? adapter?.[2];
      const layerName =
        layer && displayLabels.layerLabels[layer]?.[korean ? 1 : 0];
      return layerName ? source + " · " + layerName : source;
    },
    anchorText: (anchor: GapInfo["anchor"]) => {
      if (!anchor) return undefined;
      return (
        (korean ? "기록된 위치" : "Recorded position") +
        " · " +
        positionLabel({
          file: anchor.file,
          line: anchor.line,
          column: anchor.col,
        }) +
        (anchor.name ? " · " + anchor.name : "")
      );
    },
    recordedDetail: (detail: string | undefined) => {
      switch (detail) {
        case "reported-failed":
          return korean
            ? "계층에서 실패를 보고했습니다."
            : "The layer reported failure.";
        case "no-status":
          return korean
            ? "계층 상태가 기록되지 않았습니다."
            : "No layer status was recorded.";
        case "file-missing":
          return korean
            ? "계층 결과 파일이 없습니다."
            : "The layer result file is missing.";
        case "row-invalid":
          return korean
            ? "계층 결과의 행이 유효하지 않습니다."
            : "A row in the layer result was invalid.";
        case "base-unavailable":
          return korean
            ? "기본 계층을 사용할 수 없었습니다."
            : "The base layer was unavailable.";
        default:
          return undefined;
      }
    },
  };
}

export function GapHelp({
  entry,
  children,
  anchor,
}: {
  entry: GapTotal;
  children: ComponentProps<typeof Focusable>["children"];
  anchor?: ComponentProps<typeof Tooltip>["triggerRef"];
}) {
  const { locale, label, count, codeLabel } = useGapPresentation();
  const [what, why, action] = gapHelp(entry.kind, locale);
  return (
    <TooltipTrigger delay={450}>
      <Focusable>{children}</Focusable>
      <Tooltip
        className="gap-tooltip"
        placement="end top"
        offset={anchor ? 16 : 4}
        {...(anchor && { triggerRef: anchor })}
      >
        <strong>
          {label(entry.kind)} · {count(entry.rows)}
        </strong>
        <p>{what}</p>
        <p>{why}</p>
        <p>{action}</p>
        {!!entry.codes?.length && (
          <p>
            {codeLabel} · <code>{entry.codes.join(", ")}</code>
          </p>
        )}
      </Tooltip>
    </TooltipTrigger>
  );
}

export function GapKindList({ kinds }: { kinds: readonly GapTotal[] }) {
  const { label, count, noKinds } = useGapPresentation();
  if (!kinds.length) return <p>{noKinds}</p>;
  return (
    <ul className="gap-kind-list">
      {kinds.map((entry) => (
        <li key={entry.kind}>
          <GapHelp entry={entry}>
            <span className="gap-kind-label" tabIndex={0}>
              {label(entry.kind)}
              <small>{count(entry.rows)}</small>
            </span>
          </GapHelp>
        </li>
      ))}
    </ul>
  );
}

export function GapKindComparison({
  kinds,
  sideLabels,
}: {
  kinds: PairedMapReply["gap_kinds"];
  sideLabels: readonly [string, string];
}) {
  const { explanationLabel, kindColumn } = useGapPresentation();
  return (
    <table className="gap-kind-comparison" aria-label={explanationLabel}>
      <thead>
        <tr>
          <th scope="col">{kindColumn}</th>
          {sideLabels.map((side) => (
            <th key={side} scope="col">
              {side}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {kinds.map((row) => (
          <GapKindComparisonRow
            key={row.kind}
            row={row}
            sideLabels={sideLabels}
          />
        ))}
      </tbody>
    </table>
  );
}

function GapKindComparisonRow({
  row: { kind, observations },
  sideLabels,
}: {
  row: PairedMapReply["gap_kinds"][number];
  sideLabels: readonly [string, string];
}) {
  const anchor = useRef<HTMLTableRowElement>(null);
  const { label, count } = useGapPresentation();
  const { formatNumber } = useDisplay();
  return (
    <tr ref={anchor}>
      <th scope="row">{label(kind)}</th>
      {sideLabels.map((side, index) => {
        const entry = observations[index];
        return (
          <td key={side}>
            {entry ? (
              <GapHelp entry={entry} anchor={anchor}>
                <span
                  className="gap-kind-count"
                  aria-label={
                    label(kind) + " · " + side + " · " + count(entry.rows)
                  }
                  tabIndex={0}
                >
                  {formatNumber(entry.rows)}
                </span>
              </GapHelp>
            ) : (
              formatNumber(0)
            )}
          </td>
        );
      })}
    </tr>
  );
}

export function GapKindDisclosure({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  const { showKinds, explanationLabel } = useGapPresentation();
  return (
    <DialogTrigger>
      <Button className={className ?? "quiet"}>
        {showKinds}
        <span className="gap-disclosure-arrow" aria-hidden="true">
          ▾
        </span>
      </Button>
      <Popover className="gap-kind-popover" placement="top start">
        <Dialog aria-label={explanationLabel}>{children}</Dialog>
      </Popover>
    </DialogTrigger>
  );
}
