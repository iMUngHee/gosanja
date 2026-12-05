import type { ReactNode } from "react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  directoryPicker,
  problemFrom,
  sourceFolderFiles,
  type Problem,
} from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { useDisplay } from "../../i18n/display-text.ts";
import { SourceText } from "../../data/source-text.ts";
import type { Tokens } from "../../data/source-syntax.ts";
import type { Location, VisualAnchor } from "../../../bindings/gosanja_web.js";
import {
  alignLines,
  type AlignedRow,
} from "../../data/compare/source-alignment.ts";
import type { ByteRange, Side } from "../../data/compare/commit-evidence.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import type { CompareReply } from "../../data/compare/worker.ts";

export type SourceFocus = {
  path: string;
  range: ByteRange;
  body?: ByteRange;
  kind: "definition" | "reference";
};

type ContextSource = {
  path: string;
  kind: "context";
  range?: never;
  body?: never;
};
type FileFocus = SourceFocus | ContextSource;

type SelectedSource = Partial<Record<Side, SourceFocus>>;
type Attachment = Extract<
  CompareReply,
  { kind: "compareSourceResult" }
>["attachment"];

const sides = ["old", "new"] as const;
const lineHeight = 19.5;
const overscan = 10;
const maxScrollHeight = 12_000_000;

export function CompareSource({
  selection: picked,
  contextSides,
  send,
}: {
  selection: SelectedSource;
  contextSides: readonly Side[];
  send: CompareSend;
}) {
  const { labels } = useCompareText();
  const { text } = useDisplay();
  const code = useRef<HTMLDivElement>(null);
  const windowRows = useRef<HTMLDivElement>(null);
  const rails = useRef<Partial<Record<Side, HTMLDivElement>>>({});
  const [overflow, setOverflow] = useState<Record<Side, number>>({
    old: 0,
    new: 0,
  });
  const [copied, setCopied] = useState<Partial<Record<Side, boolean>>>({});
  const [folders, setFolders] = useState<
    Partial<Record<Side, ReadonlyMap<string, File>>>
  >({});
  const [wrap, setWrap] = useState(
    () => matchMedia("(max-width: 34rem)").matches,
  );
  const [bodyOnly, setBodyOnly] = useState(false);
  const [extent, setExtent] = useState({ width: 0, height: 0 });
  const [scroll, setScroll] = useState(0);
  const [measured, setMeasured] = useState(new Map<number, number>());
  const preserveScroll = useRef<"end" | { row: number; inset: number }>(
    undefined,
  );
  const [context, setContext] = useState<{
    picked: SelectedSource;
    side: Side;
    file?: ContextSource;
    problem?: Problem;
  }>();
  useEffect(() => {
    const side = picked.old ? "new" : "old";
    const path = picked[side === "old" ? "new" : "old"]?.path;
    if (!path || picked[side] || !contextSides.includes(side)) return;
    let current = true;
    void send({ kind: "compareHasFile", side, path }).then(
      (reply) => {
        if (current && reply.kind === "compareHasFileResult" && reply.recorded)
          setContext({ picked, side, file: { kind: "context", path } });
      },
      (error: unknown) => {
        if (current)
          setContext({
            picked,
            side,
            problem: problemFrom(error, "requestFailed"),
          });
      },
    );
    return () => {
      current = false;
    };
  }, [picked, contextSides, send]);
  const selection = useMemo<Partial<Record<Side, FileFocus>>>(
    () =>
      context?.picked === picked && context.file
        ? { ...picked, [context.side]: context.file }
        : picked,
    [context, picked],
  );
  const old = useAttachedSource("old", selection.old, folders.old, send);
  const next = useAttachedSource("new", selection.new, folders.new, send);

  const source = useMemo(
    () => ({
      old: old.attachment && new SourceText(old.attachment.text),
      new: next.attachment && new SourceText(next.attachment.text),
    }),
    [old.attachment, next.attachment],
  );
  const sources = { old, new: next };
  const bounds = useMemo(() => {
    const range = {} as Record<Side, [start: number, length: number]>;
    for (const side of sides) {
      const text = source[side];
      const count = text
        ? text.starts.length - Number(text.starts.at(-1) === text.text.length)
        : 0;
      if (bodyOnly && selection[side]?.kind === "context") {
        range[side] = [0, 0];
        continue;
      }
      const body = bodyOnly ? selection[side]?.body : undefined;
      const start = body ? Math.min(body[0], count) : 0;
      const end = body
        ? Math.min(body[2] + Number(body[3] > 0 || body[0] === body[2]), count)
        : count;
      range[side] = [start, Math.max(0, end - start)];
    }
    return range;
  }, [source, selection, bodyOnly]);

  const alignment = useMemo(() => {
    if (!source.old || !source.new) return undefined;
    if (bounds.old[1] + bounds.new[1] > 100_000)
      return { kind: "limit" } as const;
    const lines = (side: Side) => {
      const [start, length] = bounds[side];
      return Array.from({ length }, (_, index) =>
        source[side]!.line(start + index),
      );
    };
    return alignLines(lines("old"), lines("new"));
  }, [source, bounds]);

  const rows = alignment?.kind === "aligned" ? alignment.rows : undefined;
  const total = rows?.length ?? Math.max(bounds.old[1], bounds.new[1]);
  const oldLine = old.attachment?.evidence.anchor?.line;
  const newLine = next.attachment?.evidence.anchor?.line;
  const selectedOld =
    oldLine === undefined ? undefined : oldLine - bounds.old[0];
  const selectedNew =
    newLine === undefined ? undefined : newLine - bounds.new[0];
  const anchorSide =
    selection.old?.kind === "reference" || selectedNew === undefined
      ? "old"
      : "new";
  const anchorLine = anchorSide === "old" ? selectedOld : selectedNew;
  const anchorIndex =
    rows?.findIndex((row) => row[anchorSide] === anchorLine) ?? anchorLine ?? 0;

  const wrapped = useMemo(() => new WrappedRows(measured), [measured]);
  const rowTop = (row: number) =>
    row * lineHeight + (wrap ? wrapped.extraBefore(row) : 0);
  const height = rowTop(total);
  const scrollHeight = Math.min(height, maxScrollHeight);
  const scale =
    height > maxScrollHeight
      ? (height - extent.height) / (scrollHeight - extent.height)
      : 1;
  const logicalScroll = Math.max(
    0,
    Math.min(height - extent.height, scroll * scale),
  );
  function rowAt(position: number) {
    let first = 0;
    let end = total + 1;
    while (end - first > 1) {
      const middle = first + Math.floor((end - first) / 2);
      if (rowTop(middle) <= position) first = middle;
      else end = middle;
    }
    return first;
  }
  function rememberScroll(box: HTMLElement) {
    const maximum = box.scrollHeight - box.clientHeight;
    if (maximum > 0 && maximum - box.scrollTop <= 1) return "end" as const;
    const position = box.scrollTop * scale;
    const row = rowAt(position);
    return { row, inset: position - rowTop(row) };
  }
  const start = Math.max(0, rowAt(logicalScroll) - overscan);
  const end = Math.min(
    total,
    rowAt(logicalScroll + extent.height) + overscan + 1,
  );
  const visible =
    rows?.slice(start, end) ??
    Array.from({ length: end - start }, (_, index) => {
      const line = start + index;
      return {
        kind: "same",
        old: line < bounds.old[1] ? line : null,
        new: line < bounds.new[1] ? line : null,
      };
    });
  const lineWindow = (side: Side): [number, number] => {
    const positions = visible
      .map((row) => row[side])
      .filter((line) => line !== null);
    const first = positions[0];
    const last = positions.at(-1);
    return first === undefined || last === undefined
      ? [0, 0]
      : [bounds[side][0] + first, last - first + 1];
  };
  const [oldStart, oldCount] = lineWindow("old");
  const [newStart, newCount] = lineWindow("new");
  const oldTokens = useTokens("old", old.attachment, oldStart, oldCount, send);
  const newTokens = useTokens("new", next.attachment, newStart, newCount, send);

  useLayoutEffect(() => {
    const box = code.current;
    if (!box) return;
    let frame = 0;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry?.contentRect.height) return;
      const { width, height } = entry.contentRect;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() =>
        setExtent((current) =>
          current.width === width && current.height === height
            ? current
            : { width, height },
        ),
      );
    });
    observer.observe(box);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [total > 0]);

  useLayoutEffect(() => {
    const box = code.current;
    if (!box) return;
    preserveScroll.current = undefined;
    setMeasured(new Map());
    box.scrollTop = (Math.max(0, anchorIndex - 4) * lineHeight) / scale;
    setScroll(box.scrollTop);
  }, [selection, rows, total, anchorIndex, wrap]);

  useLayoutEffect(() => {
    const box = code.current;
    if (!box || !measured.size) return;
    preserveScroll.current = rememberScroll(box);
    setMeasured(new Map());
  }, [extent.width]);

  useLayoutEffect(() => {
    const box = code.current;
    const position = preserveScroll.current;
    if (!box || !position) return;
    preserveScroll.current = undefined;
    box.scrollTop =
      position === "end"
        ? box.scrollHeight
        : (rowTop(position.row) + position.inset) / scale;
    setScroll(box.scrollTop);
  }, [wrapped]);

  useLayoutEffect(() => {
    if (!wrap || !windowRows.current) return;
    const heights = new Map<number, number>();
    let frame = 0;
    const applyHeights = () => {
      frame = 0;
      const next = new Map(measured);
      let changed = false;
      for (const [row, height] of heights) {
        if (height >= lineHeight && height !== (next.get(row) ?? lineHeight)) {
          changed = true;
          next.set(row, height);
        }
      }
      heights.clear();
      if (!changed) return;
      if (code.current) preserveScroll.current = rememberScroll(code.current);
      setMeasured(next);
    };
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const row = Number(entry.target.getAttribute("data-row"));
        heights.set(row, entry.borderBoxSize[0]?.blockSize ?? lineHeight);
      }
      if (!frame) frame = requestAnimationFrame(applyHeights);
    });
    for (const row of windowRows.current.children)
      observer.observe(row, { box: "border-box" });
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [wrap, start, end, extent.width, measured]);

  function scrollSide(side: Side, offset: number) {
    code.current
      ?.querySelectorAll<HTMLElement>('code[data-side="' + side + '"]')
      .forEach((line) => {
        line.scrollLeft = offset;
      });
  }

  useLayoutEffect(() => {
    const region = code.current;
    if (!region || wrap) {
      setOverflow({ old: 0, new: 0 });
      return;
    }
    const update = () => {
      const next = { old: 0, new: 0 };
      for (const side of sides) {
        for (const line of region.querySelectorAll<HTMLElement>(
          'code[data-side="' + side + '"]',
        ))
          next[side] = Math.max(
            next[side],
            line.scrollWidth - line.clientWidth,
          );
        scrollSide(side, rails.current[side]?.scrollLeft ?? 0);
      }
      setOverflow((prior) =>
        prior.old === next.old && prior.new === next.new ? prior : next,
      );
    };
    update();
    let frame = 0;
    const resize = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(update);
    });
    resize.observe(region);
    return () => {
      resize.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [source, start, end, wrap, oldTokens, newTokens]);

  async function copy(side: Side, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setCopied((prior) => ({ ...prior, [side]: true }));
    } catch {
      setCopied((prior) => ({ ...prior, [side]: false }));
    }
  }

  const line = (
    side: Side,
    relative: number | null,
    change: AlignedRow["kind"],
  ) => {
    if (relative === null || !source[side])
      return <div className="compare-code-line empty" aria-hidden="true" />;
    const original = bounds[side][0] + relative;
    const attachment = sources[side].attachment;
    const anchor = attachment?.evidence.anchor;
    const rendered = side === "old" ? oldTokens : newTokens;
    return (
      <CodeLine
        side={side}
        number={original}
        text={source[side]!.line(original)}
        tokens={rendered?.values[original - rendered.start]}
        anchor={anchor}
        change={change}
        kind={selection[side]?.kind}
      />
    );
  };
  const hasBody = sides.some((side) => selection[side]?.body);
  return (
    <section className="compare-source" aria-label={labels.reviewSource}>
      <header>
        <h2>{labels.reviewSource}</h2>
        <label>
          <input
            type="checkbox"
            checked={bodyOnly && hasBody}
            disabled={!hasBody}
            onChange={(event) => setBodyOnly(event.currentTarget.checked)}
          />{" "}
          {labels.body}
        </label>
        <label>
          <input
            type="checkbox"
            checked={wrap}
            onChange={(event) => setWrap(event.currentTarget.checked)}
          />{" "}
          {labels.wrap}
        </label>
      </header>
      <div className="compare-source-heads">
        {sides.map((side) => {
          const focus = selection[side];
          const { attachment, problem: sourceProblem } = sources[side];
          const syntax = side === "old" ? oldTokens : newTokens;
          const problem =
            sourceProblem ??
            syntax?.problem ??
            (context?.picked === picked && context.side === side
              ? context.problem
              : undefined);
          return (
            <div key={side} className="compare-source-head">
              <h3>{labels[side]}</h3>
              <label className="compare-source-picker file-button">
                {labels.sourceFolder}
                <input
                  type="file"
                  aria-label={labels.sourceFolder}
                  ref={directoryPicker}
                  multiple
                  onChange={(event) => {
                    const files = sourceFolderFiles(
                      event.currentTarget.files ?? [],
                    );
                    setFolders((prior) => ({
                      ...prior,
                      [side]: files.size ? files : undefined,
                    }));
                  }}
                />
              </label>
              {focus && <code title={focus.path}>{focus.path}</code>}
              {focus?.kind === "context" && <small>{labels.missingSide}</small>}
              {focus?.kind === "reference" && (
                <small>
                  {labels.referenceLine} · {focus.range[0] + 1}
                </small>
              )}
              {attachment && (
                <button
                  type="button"
                  onClick={() => void copy(side, attachment.text)}
                >
                  {labels.rawCopy}
                </button>
              )}
              {attachment?.evidence.anchor_error && (
                <p role="status">{text(attachment.evidence.anchor_error)}</p>
              )}
              {copied[side] !== undefined && (
                <p role="status">
                  {copied[side] ? labels.sourceCopied : labels.sourceCopyFailed}
                </p>
              )}
              {problem ? (
                <ProblemNotice problem={problem} />
              ) : !focus ? (
                <p>
                  {selection.old || selection.new
                    ? labels.missingSide
                    : labels.selectSource}
                </p>
              ) : (
                !attachment && (
                  <p>
                    {folders[side] && !folders[side]!.has(focus.path)
                      ? labels.missingSource
                      : folders[side]?.has(focus.path)
                        ? labels.verifyingSource
                        : labels.noSource}
                  </p>
                )
              )}
            </div>
          );
        })}
      </div>
      {alignment?.kind === "limit" && <p>{labels.alignmentLimit}</p>}
      {end > start && (
        <>
          <div
            ref={code}
            className={wrap ? "compare-code wrap" : "compare-code"}
            tabIndex={0}
            aria-label={labels.reviewSource}
            onScroll={(event) => setScroll(event.currentTarget.scrollTop)}
          >
            <div
              className="compare-code-scroll"
              style={{ height: `${scrollHeight}px` }}
            >
              <div
                className="compare-code-window"
                ref={windowRows}
                style={{ top: `${scroll + rowTop(start) - logicalScroll}px` }}
              >
                {visible.map((row, index) => (
                  <div
                    className="compare-code-row"
                    data-row={start + index}
                    key={start + index}
                  >
                    {line("old", row.old, row.kind)}
                    {line("new", row.new, row.kind)}
                  </div>
                ))}
              </div>
            </div>
          </div>
          {!wrap && (overflow.old > 0 || overflow.new > 0) && (
            <div className="compare-code-scrollbars">
              {sides.map((side) => (
                <div
                  key={side}
                  className="compare-code-scrollbar"
                  tabIndex={0}
                  aria-label={labels[side] + " · " + labels.sourceScroll}
                  ref={(node) => {
                    if (node) rails.current[side] = node;
                    else delete rails.current[side];
                  }}
                  onScroll={(event) =>
                    scrollSide(side, event.currentTarget.scrollLeft)
                  }
                >
                  <div
                    style={{
                      width: overflow[side]
                        ? "calc(100% + " + overflow[side] + "px)"
                        : "100%",
                    }}
                  />
                </div>
              ))}
            </div>
          )}
        </>
      )}
    </section>
  );
}

class WrappedRows {
  private readonly offsets: [row: number, extra: number][];

  constructor(measured: ReadonlyMap<number, number>) {
    let extra = 0;
    this.offsets = [...measured]
      .sort(([a], [b]) => a - b)
      .map(([row, height]) => {
        extra += height - lineHeight;
        return [row, extra];
      });
  }

  extraBefore(row: number): number {
    let first = 0;
    let end = this.offsets.length;
    while (first < end) {
      const middle = first + Math.floor((end - first) / 2);
      if (this.offsets[middle]![0] < row) first = middle + 1;
      else end = middle;
    }
    return this.offsets[first - 1]?.[1] ?? 0;
  }
}

function useAttachedSource(
  side: Side,
  focus: FileFocus | undefined,
  folder: ReadonlyMap<string, File> | undefined,
  send: CompareSend,
): { attachment?: Attachment; problem?: Problem } {
  const [loaded, setLoaded] = useState<{
    focus: FileFocus;
    file: File;
    attachment?: Attachment;
    problem?: Problem;
  }>();
  const file = focus && folder?.get(focus.path);
  useEffect(() => {
    if (!focus || !file) return;
    let current = true;
    let target: Location | undefined;
    if (focus.kind !== "context") {
      const [line, column, endLine, endColumn] = focus.range;
      target = {
        file: focus.path,
        line,
        column,
        end: [endLine, endColumn],
        kind: focus.kind,
      };
    }
    void send({
      kind: "compareSource",
      side,
      path: focus.path,
      file,
      source: { focus: target, inspect: undefined },
    }).then(
      (reply) => {
        if (current && reply.kind === "compareSourceResult")
          setLoaded({ focus, file, attachment: reply.attachment });
      },
      (error: unknown) => {
        if (current)
          setLoaded({
            focus,
            file,
            problem: problemFrom(error, "requestFailed"),
          });
      },
    );
    return () => {
      current = false;
    };
  }, [side, file, focus, send]);
  return loaded && loaded.focus === focus && loaded.file === file ? loaded : {};
}

function useTokens(
  side: Side,
  attachment: Attachment | undefined,
  start: number,
  lines: number,
  send: CompareSend,
) {
  const [tokens, setTokens] = useState<{
    revision: number;
    start: number;
    values: Tokens;
    problem?: Problem;
  }>();
  const revision = attachment?.revision;
  useEffect(() => {
    if (revision === undefined || lines === 0) return;
    let current = true;
    void send({ kind: "compareSyntax", side, revision, start, lines }).then(
      (reply) => {
        if (current && reply.kind === "compareSyntaxResult")
          setTokens({ revision, start, values: reply.tokens });
      },
      (error: unknown) => {
        if (current)
          setTokens({
            revision,
            start,
            values: [],
            problem: problemFrom(error, "requestFailed"),
          });
      },
    );
    return () => {
      current = false;
    };
  }, [side, revision, start, lines, send]);
  return tokens?.revision === revision && tokens?.start === start
    ? tokens
    : undefined;
}

function CodeLine({
  side,
  number,
  text,
  tokens,
  anchor,
  change,
  kind,
}: {
  side: Side;
  number: number;
  text: string;
  tokens?: Tokens[number];
  anchor?: VisualAnchor;
  change: AlignedRow["kind"];
  kind?: FileFocus["kind"];
}) {
  const endLine = anchor?.end?.[0] ?? anchor?.line;
  const selected =
    anchor &&
    endLine !== undefined &&
    number >= anchor.line &&
    number <= endLine;
  const left = selected && number === anchor.line ? (anchor.utf16 ?? 0) : 0;
  const right =
    selected && number === endLine ? (anchor.end?.[1] ?? left) : text.length;
  const points = new Set([0, text.length, left, right]);
  for (const [from, to] of tokens ?? []) {
    points.add(from);
    points.add(to);
  }
  const boundaries = [...points].sort((a, b) => a - b);
  const spans: ReactNode[] = [];
  for (let i = 1; i < boundaries.length; i++) {
    const start = boundaries[i - 1]!;
    const end = boundaries[i]!;
    const token = tokens?.find(([from, to]) => start >= from && end <= to)?.[2];
    const marked = selected && start >= left && end <= right;
    spans.push(
      <span
        key={start}
        className={token}
        data-focus={marked ? kind : undefined}
      >
        {text.slice(start, end)}
      </span>,
    );
  }
  return (
    <div
      className="compare-code-line"
      data-change={change}
      data-selected={selected ? "true" : undefined}
    >
      <span className="compare-gutter">{number + 1}</span>
      <code data-side={side}>{spans.length ? spans : " "}</code>
    </div>
  );
}
