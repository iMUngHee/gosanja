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
  markers,
  onEntity,
}: Props) {
  const { messages, text } = useDisplay();
  const viewport = useRef<HTMLDivElement>(null);
  const windowRows = useRef<HTMLDivElement>(null);
  const [extent, setExtent] = useState({ width: 480, height: 400 });
  const [scroll, setScroll] = useState(0);
  const [measured, setMeasured] = useState(new Map<number, number>());
  const [syntax, setSyntax] = useState<{
    start: number;
    end: number;
    tokens: Tokens;
  }>();
  const last = source.starts.length - 1;
  const terminal = source.starts[last] === source.text.length;
  const anchorAtEnd = anchor?.line === last || anchor?.end?.[0] === last;
  const count = source.starts.length - Number(terminal && !anchorAtEnd);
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
    if (!wrap) return undefined;
    const positions = new Float64Array(count + 1);
    const columns = Math.max(1, Math.floor((extent.width - 110) / 8));
    for (let line = 0; line < count; line++) {
      const text = source.line(line);
      const indent = Math.min(Math.floor(columns / 3), indentation(text));
      const continuation = Math.max(0, text.length - columns);
      const estimate =
        1 + Math.ceil(continuation / Math.max(1, columns - indent));
      positions[line + 1] =
        positions[line] + (measured.get(line) ?? estimate * rowHeight);
    }
    return positions;
  }, [wrap, source, extent.width, measured, count]);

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

  useLayoutEffect(() => {
    const box = viewport.current;
    if (!box || jumpLine === undefined) return;
    const anchorTop = offsets?.[jumpLine] ?? jumpLine * rowHeight;
    const anchorBottom = offsets?.[jumpLine + 1] ?? anchorTop + rowHeight;
    if (
      !jump &&
      anchorTop >= logicalScroll &&
      anchorBottom <= logicalScroll + extent.height
    ) {
      return;
    }
    const line = Math.max(0, Math.min(count - 1, jumpLine) - 4);
    box.scrollTop = (offsets?.[line] ?? line * rowHeight) / scale;
    setScroll(box.scrollTop);
  }, [source, jump, jumpLine, wrap, extent.width]);

  useLayoutEffect(() => setMeasured(new Map()), [source, wrap, extent.width]);

  useLayoutEffect(() => {
    const box = viewport.current;
    if (!box || wrap || anchor?.line === undefined) return;
    const mark = box.querySelector(`[data-line="${anchor.line}"] mark`);
    if (!mark) return;
    const frame = box.getBoundingClientRect();
    const target = mark.getBoundingClientRect();
    const left = frame.left + (mark.closest("code")?.offsetLeft ?? 0);
    const right = frame.right - 12;
    if (target.left < left || target.right > right)
      box.scrollLeft += target.left - left;
  }, [wrap, anchor, start, end, extent.width]);

  useEffect(() => {
    if (!wrap || !windowRows.current) return;
    const observer = new ResizeObserver((entries) => {
      setMeasured((previous) => {
        const next = new Map(previous);
        for (const { target, borderBoxSize } of entries) {
          const line = Number(target.getAttribute("data-line"));
          next.set(line, borderBoxSize[0].blockSize);
        }
        return next;
      });
    });
    for (const row of windowRows.current.children)
      observer.observe(row, { box: "border-box" });
    return () => observer.disconnect();
  }, [wrap, start, end, source, extent.width]);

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
            return (
              <div
                className="code-line"
                data-line={number}
                data-anchor={anchor?.line === number || undefined}
                key={number}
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
                  )}
                </code>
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
) {
  function paint(from: number, to: number) {
    let offset = from;
    const styled: ReactNode[] = [];
    const matchEnd = found === undefined ? undefined : found + length;
    function append(end: number, classes?: string) {
      if (offset >= end) return;
      const original = text.slice(offset, end);
      styled.push(
        classes ? <span className={classes}>{original}</span> : original,
      );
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
  if (!anchor || line < anchor.line || line > (anchor.end?.[0] ?? anchor.line))
    return paint(0, text.length);
  if (anchor.utf16 === undefined)
    return <mark className={kind}>{text ? paint(0, text.length) : " "}</mark>;
  const start = line === anchor.line ? anchor.utf16 : 0;
  const end = anchor.end
    ? line === anchor.end[0]
      ? anchor.end[1]
      : text.length
    : start;
  if (start === end) {
    if (anchor.end) return paint(0, text.length);
    return (
      <>
        {paint(0, start)}
        <mark className={"point " + (kind ?? "")} aria-label={pointLabel} />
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
