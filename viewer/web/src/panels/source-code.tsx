import { gapHelp } from "../i18n/gap-help-copy.js";
import { useGapPresentation } from "./gap-help.js";
import { useDisplay } from "../i18n/display-text.js";
import type { CSSProperties, ReactNode } from "react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type {
  Location,
  Route,
  Row,
  VisualAnchor,
} from "../../bindings/gosanja_web.js";
import type { Send } from "../data/browser-worker.js";
import type { Tokens } from "../data/source-syntax.js";
import type { SourceText } from "../data/source-text.js";
import { AtlasIcon } from "../icons/icons.js";

const rowHeight = 19.5;
const overscan = 10;
const maximumHeight = 12_000_000;

export type SourceReferenceTarget = { href: string; open: () => void };

type Props = {
  source: SourceText;
  revision: number;
  send: Send;
  anchor?: VisualAnchor;
  kind?: Location["kind"];
  referenceTarget?: SourceReferenceTarget | null;
  match?: [start: number, length: number];
  jump?: { line: number };
  wrap: boolean;
  showGapNotes: boolean;
  markers: Row[];
  onEntity: (route: Route, focus?: Location) => void;
};

export function SourceCode({
  source,
  revision,
  send,
  anchor,
  kind,
  referenceTarget,
  match,
  jump,
  wrap,
  showGapNotes,
  markers,
  onEntity,
}: Props) {
  const { messages, text } = useDisplay();
  const gapCopy = useGapPresentation();
  const viewport = useRef<HTMLDivElement>(null);
  const windowRows = useRef<HTMLDivElement>(null);
  const [extent, setExtent] = useState({ width: 480, height: 400 });
  const [scroll, setScroll] = useState(0);
  const [expandedGaps, setExpandedGaps] = useState<ReadonlySet<number>>(
    new Set(),
  );
  const [inspectedGap, setInspectedGap] = useState<PositionedGap>();
  const [previewGap, setPreviewGap] = useState<PositionedGap>();
  const highlightedGap = previewGap ?? inspectedGap;
  const [syntax, setSyntax] = useState<{
    start: number;
    end: number;
    tokens: Tokens;
  }>();
  const last = source.starts.length - 1;
  const terminal = source.starts[last] === source.text.length;
  const anchorAtEnd = anchor?.line === last || anchor?.end?.[0] === last;
  const gapAtEnd =
    showGapNotes && markers.some((row) => row.gap_display?.line === last);
  const count =
    source.starts.length - Number(terminal && !anchorAtEnd && !gapAtEnd);
  const { markersByLine, markerWidth } = useMemo(() => {
    const index = new Map<number, Row[]>();
    for (const marker of markers) {
      const line = marker.location?.line;
      if (line === undefined) continue;
      const rows = index.get(line);
      if (rows) rows.push(marker);
      else index.set(line, [marker]);
    }
    let slots = 0;
    for (const rows of index.values()) {
      const definitions = rows.filter(
        (row) => row.location?.kind === "definition",
      ).length;
      const references = rows.some((row) => row.location?.kind === "reference");
      const gaps = rows.some((row) => row.location?.kind === "gap");
      slots = Math.max(slots, definitions + Number(references) + Number(gaps));
    }
    return {
      markersByLine: index,
      markerWidth: slots ? Math.min(slots * 12 + 4, 40) : 0,
    };
  }, [markers]);
  const gapNotes = useMemo(() => {
    const byLine = new Map<number, PositionedGap[]>();
    if (!showGapNotes) return byLine;
    for (const row of markers) {
      if (!isPositionedGap(row)) continue;
      const line = row.gap_display.line;
      const notes = byLine.get(line) ?? [];
      notes.push(row);
      byLine.set(line, notes);
    }
    for (const notes of byLine.values()) {
      notes.sort(
        (a, b) =>
          (a.gap_display.utf16 ?? -1) - (b.gap_display.utf16 ?? -1) ||
          (a.gap_display.end?.[0] ?? a.gap_display.line) -
            (b.gap_display.end?.[0] ?? b.gap_display.line) ||
          (a.gap_display.end?.[1] ?? a.gap_display.utf16 ?? -1) -
            (b.gap_display.end?.[1] ?? b.gap_display.utf16 ?? -1),
      );
    }
    return byLine;
  }, [markers, showGapNotes]);
  const variableRows = wrap || gapNotes.size > 0;
  const layout = useMemo(
    () => ({ source, wrap, gapNotes, width: extent.width }),
    [source, wrap, gapNotes, extent.width],
  );
  const [measurements, setMeasurements] = useState<{
    layout: typeof layout;
    rows: Map<number, number>;
  }>();
  const measured =
    measurements?.layout === layout ? measurements.rows : undefined;
  useLayoutEffect(() => {
    setExpandedGaps(new Set());
    setInspectedGap(undefined);
    setPreviewGap(undefined);
  }, [source]);

  useLayoutEffect(() => {
    const box = viewport.current;
    if (!box) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setExtent({ width, height });
    });
    observer.observe(box);
    return () => observer.disconnect();
  }, []);

  const offsets = useMemo(() => {
    if (!variableRows) return undefined;
    const positions = new Float64Array(count + 1);
    const columns = Math.max(1, Math.floor((extent.width - 110) / 8));
    for (let line = 0; line < count; line++) {
      let codeHeight = rowHeight;
      if (wrap) {
        const value = source.line(line);
        const indent = Math.min(Math.floor(columns / 3), indentation(value));
        const continuation = Math.max(0, value.length - columns);
        codeHeight +=
          Math.ceil(continuation / Math.max(1, columns - indent)) * rowHeight;
      }
      const annotations = gapNotes.get(line)?.length ?? 0;
      const shown = expandedGaps.has(line)
        ? annotations
        : Math.min(3, annotations);
      const estimate = codeHeight + 24 * shown + (annotations > 3 ? 24 : 0);
      positions[line + 1] = positions[line] + (measured?.get(line) ?? estimate);
    }
    return positions;
  }, [
    variableRows,
    wrap,
    source,
    extent.width,
    measured,
    count,
    gapNotes,
    expandedGaps,
  ]);

  const height = offsets?.[count] ?? count * rowHeight;
  const scrollHeight = Math.min(height, maximumHeight);
  const scale =
    height > maximumHeight
      ? (height - extent.height) / (scrollHeight - extent.height)
      : 1;
  const logicalScroll = Math.max(
    0,
    Math.min(height - extent.height, scroll * scale),
  );
  const start = Math.max(0, rowAt(logicalScroll, offsets) - overscan);
  const end = Math.min(
    count,
    rowAt(logicalScroll + extent.height, offsets) + overscan + 1,
  );
  const top = scroll + (offsets?.[start] ?? start * rowHeight) - logicalScroll;
  const jumpLine = jump?.line ?? anchor?.line;
  const gapMarks = useMemo(() => {
    const marks = new Map<number, GapMark[]>();
    for (const [line, notes] of gapNotes) {
      if (line >= end) continue;
      for (const note of notes) {
        const { utf16, end: last } = note.gap_display;
        if (utf16 === undefined || (last?.[0] ?? line) < start) continue;
        for (
          let number = Math.max(line, start);
          number <= Math.min(last?.[0] ?? line, end - 1);
          number++
        ) {
          const from = number === line ? utf16 : 0;
          const to = last
            ? number === last[0]
              ? last[1]
              : source.line(number).length
            : from;
          if (to === from && last) continue;
          const entries = marks.get(number) ?? [];
          entries.push({ from, to, inspected: note === highlightedGap });
          marks.set(number, entries);
        }
      }
    }
    return marks;
  }, [gapNotes, highlightedGap, source, start, end]);

  // Wrapped lines and gap explanations can move the anchor after the first
  // measurement. Correct that estimate until the reader scrolls independently.
  const placed = useRef<
    | { line: number; top: number; source: typeof source; jump: typeof jump }
    | undefined
  >(undefined);
  useLayoutEffect(() => {
    const box = viewport.current;
    if (!box || jumpLine === undefined) {
      placed.current = undefined;
      return;
    }
    const previous = placed.current;
    if (
      previous &&
      previous.line === jumpLine &&
      previous.source === source &&
      previous.jump === jump &&
      Math.abs(box.scrollTop - previous.top) > 1
    )
      return;
    const anchorTop = offsets?.[jumpLine] ?? jumpLine * rowHeight;
    const anchorBottom = anchorTop + rowHeight;
    if (
      !jump &&
      anchorTop >= logicalScroll &&
      anchorBottom <= logicalScroll + extent.height
    ) {
      placed.current = { line: jumpLine, top: box.scrollTop, source, jump };
      return;
    }
    const line = Math.max(0, Math.min(count - 1, jumpLine) - 4);
    const contextTop = offsets?.[line] ?? line * rowHeight;
    const space = Math.max(0, (box.clientHeight - rowHeight) / 2);
    box.scrollTop = Math.max(contextTop, anchorTop - space) / scale;
    placed.current = { line: jumpLine, top: box.scrollTop, source, jump };
    setScroll(box.scrollTop);
  }, [layout, jump, jumpLine, offsets, extent.height]);

  useLayoutEffect(() => {
    const box = viewport.current;
    if (!box || wrap) return;
    const mark = inspectedGap
      ? box.querySelector(".source-gap-inspected")
      : box.querySelector(`[data-line="${anchor?.line}"] mark`);
    if (!mark) return;
    const frame = box.getBoundingClientRect();
    const target = mark.getBoundingClientRect();
    const left = frame.left + (mark.closest("code")?.offsetLeft ?? 0);
    const right = frame.right - 12;
    if (target.left < left || target.right > right)
      box.scrollLeft += target.left - left;
  }, [wrap, anchor, inspectedGap, start, end, extent.width]);

  useLayoutEffect(() => {
    if (!variableRows || !windowRows.current) return;
    const observer = new ResizeObserver((entries) => {
      setMeasurements((previous) => {
        const rows = new Map(
          previous?.layout === layout ? previous.rows : undefined,
        );
        for (const { target, borderBoxSize } of entries) {
          const line = Number(target.getAttribute("data-line-group"));
          rows.set(line, borderBoxSize[0].blockSize);
        }
        return { layout, rows };
      });
    });
    for (const row of windowRows.current.children)
      observer.observe(row, { box: "border-box" });
    return () => observer.disconnect();
  }, [variableRows, start, end, layout]);

  useEffect(() => {
    if (start === end) return;
    let current = true;
    void send({ kind: "syntax", revision, start, lines: end - start })
      .then((reply) => {
        if (current && reply.kind === "syntax")
          setSyntax({ start, end, tokens: reply.tokens });
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [revision, send, start, end]);

  return (
    <div
      className={wrap ? "source-code wrap" : "source-code"}
      style={
        {
          "--source-marker-width": markerWidth + "px",
          "--source-line-digits": String(count).length,
          "--source-viewport-width": extent.width + "px",
        } as CSSProperties
      }
      tabIndex={0}
      ref={viewport}
      aria-label={messages.verifiedSource}
      onScroll={(event) => setScroll(event.currentTarget.scrollTop)}
    >
      <div className="source-scroll" style={{ height: scrollHeight + "px" }}>
        <div
          className="source-window"
          ref={windowRows}
          style={{ top: top + "px" }}
        >
          {Array.from({ length: end - start }, (_, index) => {
            const number = start + index;
            const line = source.line(number);
            const lineStyle:
              (CSSProperties & { "--wrap-indent": string }) | undefined = wrap
              ? { "--wrap-indent": indentation(line) + "ch" }
              : undefined;
            const evidence = markersByLine.get(number);
            const words =
              syntax && number >= syntax.start && number < syntax.end
                ? syntax.tokens[number - syntax.start]
                : undefined;
            const found =
              match && source.lineAt(match[0]) === number
                ? match[0] - source.starts[number]
                : undefined;
            const notes = gapNotes.get(number) ?? [];
            const expanded = expandedGaps.has(number);
            const noteItems = notes
              .slice(0, expanded ? undefined : 3)
              .map((note, slot) => (
                <li
                  key={slot}
                  className="source-gap-note"
                  data-inspected={highlightedGap === note || undefined}
                >
                  <button
                    type="button"
                    className="source-gap-coordinate"
                    title={gapCopy.sourceRange}
                    aria-pressed={inspectedGap === note}
                    onPointerEnter={() => setPreviewGap(note)}
                    onPointerLeave={() => setPreviewGap(undefined)}
                    onFocus={() => setPreviewGap(note)}
                    onBlur={() => setPreviewGap(undefined)}
                    onClick={() =>
                      setInspectedGap(inspectedGap === note ? undefined : note)
                    }
                  >
                    {note.location.line + 1}
                    {note.location.column === undefined
                      ? ""
                      : ":" + (note.location.column + 1)}
                  </button>{" "}
                  <strong>{gapCopy.label(note.gap_kind)}</strong>{" "}
                  {gapHelp(note.gap_kind, gapCopy.locale)[0]}
                  <small>
                    {gapCopy.producer(note.provenance[0] ?? "", note.gap_info)}
                    {note.gap_info.code && (
                      <>
                        {" "}
                        ·{" "}
                        <span className="source-gap-diagnostic">
                          {note.gap_info.code}
                        </span>
                      </>
                    )}
                  </small>
                </li>
              ));
            return (
              <div
                className="source-line-group"
                data-line-group={number}
                key={number}
              >
                <div
                  className="code-line"
                  data-line={number}
                  data-anchor={anchor?.line === number || undefined}
                  data-gap-line={
                    showGapNotes &&
                    highlightedGap?.gap_display.line === number &&
                    highlightedGap.gap_display.utf16 === undefined
                      ? true
                      : undefined
                  }
                >
                  <span className="line-markers">
                    {evidence
                      ?.filter((row) => row.location?.kind === "definition")
                      .map((row, slot) => (
                        <button
                          type="button"
                          className="line-definition"
                          key={slot}
                          aria-label={text(row.label)}
                          title={text(row.label)}
                          onClick={() => {
                            if (row.route) onEntity(row.route, row.location);
                          }}
                        >
                          <AtlasIcon name="definition" />
                        </button>
                      ))}
                    {(["reference", "gap"] as const).map((kind) => {
                      const count =
                        evidence?.filter((row) => row.location?.kind === kind)
                          .length ?? 0;
                      return count > 0 ? (
                        <span
                          key={kind}
                          className={"line-" + kind}
                          role="img"
                          title={messages.sourceMarker(kind, count)}
                          aria-label={messages.sourceMarker(kind, count)}
                        >
                          <AtlasIcon name={kind} />
                        </span>
                      ) : null;
                    })}
                  </span>
                  <span className="line-number" aria-hidden="true">
                    {number + 1}
                  </span>
                  <code style={lineStyle}>
                    {highlight(
                      messages.recordedSourcePoint,
                      line,
                      number,
                      anchor,
                      words,
                      kind,
                      found,
                      match?.[1],
                      referenceTarget,
                      messages.referenceTargetUnavailable,
                      gapMarks.get(number),
                    )}
                  </code>
                </div>
                {notes.length > 0 && (
                  <div className="source-gap-notes">
                    <ul>{noteItems.slice(0, 3)}</ul>
                    {notes.length > 3 && (
                      <button
                        type="button"
                        className="source-gap-more"
                        aria-expanded={expanded}
                        onClick={() => {
                          if (
                            expanded &&
                            inspectedGap &&
                            notes.slice(3).includes(inspectedGap)
                          )
                            setInspectedGap(undefined);
                          setExpandedGaps((previous) => {
                            const next = new Set(previous);
                            if (next.has(number)) next.delete(number);
                            else next.add(number);
                            return next;
                          });
                        }}
                      >
                        <span aria-hidden="true">▸</span>
                        {expanded
                          ? gapCopy.sourceFewer
                          : gapCopy.sourceMore(notes.length - 3)}
                      </button>
                    )}
                    {expanded && <ul>{noteItems.slice(3)}</ul>}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

function rowAt(offset: number, positions: Float64Array | undefined) {
  if (!positions) return Math.floor(offset / rowHeight);
  let first = 0;
  let last = positions.length;
  while (last - first > 1) {
    const mid = first + Math.floor((last - first) / 2);
    if (positions[mid] <= offset) first = mid;
    else last = mid;
  }
  return first;
}

function indentation(line: string) {
  let indent = 0;
  for (const character of line) {
    if (character === " ") indent++;
    else if (character === "\t") indent += 4 - (indent % 4);
    else break;
  }
  return indent;
}

type PositionedGap = Row &
  Required<Pick<Row, "gap_kind" | "gap_display" | "gap_info" | "location">>;
type GapMark = { from: number; to: number; inspected: boolean };

function isPositionedGap(row: Row): row is PositionedGap {
  return (
    row.gap_kind !== undefined &&
    row.gap_display !== undefined &&
    row.gap_info !== undefined &&
    row.location !== undefined
  );
}

function highlight(
  pointLabel: string,
  text: string,
  line: number,
  anchor: VisualAnchor | undefined,
  tokens: Tokens[number] = [],
  kind?: Location["kind"],
  found?: number,
  length = 0,
  referenceTarget?: SourceReferenceTarget | null,
  missingTarget?: string,
  gapMarks: readonly GapMark[] = [],
) {
  const selectedPoint =
    anchor?.line === line && !anchor.end ? anchor.utf16 : undefined;
  function paintGapPoint(column: number) {
    if (column === selectedPoint) return null;
    const points = gapMarks.filter(
      (gap) => gap.from === column && gap.to === column,
    );
    if (!points.length) return null;
    return (
      <span
        className={
          points.some((gap) => gap.inspected)
            ? "source-gap-point source-gap-inspected"
            : "source-gap-point"
        }
        aria-hidden="true"
        key={"point:" + column}
      />
    );
  }
  function paint(from: number, to: number) {
    let offset = from;
    const styled: ReactNode[] = [];
    const matchEnd = found === undefined ? undefined : found + length;
    function append(end: number, classes?: string) {
      if (offset >= end) return;
      if (!gapMarks.length) {
        const original = text.slice(offset, end);
        styled.push(
          classes ? (
            <span className={classes} key={offset}>
              {original}
            </span>
          ) : (
            original
          ),
        );
        offset = end;
        return;
      }
      const bounds = new Set([offset, end]);
      for (const gap of gapMarks) {
        if (gap.from > offset && gap.from < end) bounds.add(gap.from);
        if (gap.to > offset && gap.to < end) bounds.add(gap.to);
      }
      const stops = [...bounds].sort((a, b) => a - b);
      for (let i = 1; i < stops.length; i++) {
        const start = stops[i - 1];
        const stop = stops[i];
        styled.push(paintGapPoint(start));
        let decoration = "";
        for (const gap of gapMarks) {
          if (gap.from > start || gap.to < stop) continue;
          decoration = "source-gap-range";
          if (gap.inspected) {
            decoration += " source-gap-inspected";
            break;
          }
        }
        const name =
          classes && decoration
            ? classes + " " + decoration
            : decoration || classes;
        const original = text.slice(start, stop);
        styled.push(
          name ? (
            <span className={name} key={start}>
              {original}
            </span>
          ) : (
            original
          ),
        );
      }
      if (end === text.length) styled.push(paintGapPoint(end));
      offset = end;
    }
    function span(end: number, classes?: string) {
      if (
        found !== undefined &&
        matchEnd !== undefined &&
        offset < matchEnd &&
        end > found
      ) {
        append(Math.min(found, end), classes);
        append(
          Math.min(matchEnd, end),
          classes ? classes + " source-hit" : "source-hit",
        );
      }
      append(end, classes);
    }
    for (const [start, end, classes] of tokens) {
      if (end <= from) continue;
      if (start >= to) break;
      span(start);
      span(Math.min(end, to), classes);
    }
    span(to);
    return styled;
  }
  const emptyLinePoint = !text && paintGapPoint(0);
  if (emptyLinePoint) return emptyLinePoint;
  if (!anchor || line < anchor.line || line > (anchor.end?.[0] ?? anchor.line))
    return paint(0, text.length);
  if (anchor.utf16 === undefined)
    return (
      <mark className={kind === "gap" ? "gap-line" : kind}>
        {text ? paint(0, text.length) : " "}
      </mark>
    );
  const start = line === anchor.line ? anchor.utf16 : 0;
  const end = anchor.end
    ? line === anchor.end[0]
      ? anchor.end[1]
      : text.length
    : start;
  if (start === end) {
    if (anchor.end) return paint(0, text.length);
    const inspected = gapMarks.some(
      (gap) => gap.from === start && gap.to === start && gap.inspected,
    );
    return (
      <>
        {paint(0, start)}
        <mark
          className={
            "point " + (kind ?? "") + (inspected ? " source-gap-inspected" : "")
          }
          aria-label={pointLabel}
        />
        {paint(start, text.length)}
      </>
    );
  }
  return (
    <>
      {paint(0, start)}
      <mark
        className={kind}
        title={referenceTarget === null ? missingTarget : undefined}
      >
        {referenceTarget && line === anchor.line ? (
          <a
            className="source-reference-link"
            href={referenceTarget.href}
            onClick={(event) => {
              if (
                event.metaKey ||
                event.ctrlKey ||
                event.shiftKey ||
                event.altKey
              )
                return;
              event.preventDefault();
              referenceTarget.open();
            }}
          >
            {paint(start, end)}
          </a>
        ) : (
          paint(start, end)
        )}
      </mark>
      {paint(end, text.length)}
    </>
  );
}
