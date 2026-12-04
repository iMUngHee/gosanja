import type { ComponentChild } from "preact";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "preact/hooks";
import {
  directoryPicker,
  problemFrom,
  sourceFolderFiles,
  type Problem,
} from "../input.ts";
import { ProblemNotice } from "../notice.tsx";
import { useDisplay } from "../display-text.ts";
import { SourceText } from "../source-text.ts";
import type { Tokens } from "../source-syntax.ts";
import type { VisualAnchor } from "../../bindings/gosanja_web.js";
import { alignLines, type AlignedRow } from "./source-alignment.ts";
import type { ByteRange, Side } from "./commit-evidence.ts";
import { useCompareText } from "./messages.ts";
import type { CompareSend } from "./request.ts";
import type { CompareReply } from "./worker.ts";

export type SourceFocus = {
  path: string;
  range: ByteRange;
  body?: ByteRange;
  kind: "definition" | "reference";
};

type SelectedSource = Partial<Record<Side, SourceFocus>>;
type Attachment = Extract<
  CompareReply,
  { kind: "compareSourceResult" }
>["attachment"];

const sides = ["old", "new"] as const;
const windowLines = 80;

export function CompareSource({
  selection,
  send,
}: {
  selection: SelectedSource;
  send: CompareSend;
}) {
  const { labels, number } = useCompareText();
  const { text } = useDisplay();
  const code = useRef<HTMLDivElement>(null);
  const rails = useRef<Partial<Record<Side, HTMLDivElement>>>({});
  const [overflow, setOverflow] = useState<Record<Side, number>>({
    old: 0,
    new: 0,
  });
  const [copied, setCopied] = useState<Partial<Record<Side, boolean>>>({});
  const [folders, setFolders] = useState<
    Partial<Record<Side, ReadonlyMap<string, File>>>
  >({});
  const [wrap, setWrap] = useState(false);
  const [bodyOnly, setBodyOnly] = useState(false);
  const [offset, setOffset] = useState<number>();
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
  const selectedOld =
    (old.attachment?.evidence.anchor?.line ?? bounds.old[0]) - bounds.old[0];
  const selectedNew =
    (next.attachment?.evidence.anchor?.line ?? bounds.new[0]) - bounds.new[0];
  const anchorIndex =
    rows?.findIndex(
      (row) =>
        (old.attachment && row.old === selectedOld) ||
        (next.attachment && row.new === selectedNew),
    ) ?? Math.max(selectedOld, selectedNew);
  const start = Math.max(
    0,
    Math.min(Math.max(0, total - 1), offset ?? Math.max(0, anchorIndex - 4)),
  );
  const end = Math.min(total, start + windowLines);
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
  useEffect(() => setOffset(undefined), [selection, source, bodyOnly]);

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
      setOverflow(next);
    };
    update();
    const resize = new ResizeObserver(update);
    resize.observe(region);
    return () => resize.disconnect();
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
      return <div class="compare-code-line empty" aria-hidden="true" />;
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
    <section class="compare-source" aria-label={labels.reviewSource}>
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
      <div class="compare-source-heads">
        {sides.map((side) => {
          const focus = selection[side];
          const { attachment, problem } = sources[side];
          return (
            <div key={side} class="compare-source-head">
              <h3>{labels[side]}</h3>
              <label class="compare-source-picker">
                {labels.sourceFolder}
                <input
                  type="file"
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
            class={wrap ? "compare-code wrap" : "compare-code"}
            tabIndex={0}
            aria-label={labels.reviewSource}
          >
            {visible.map((row, index) => (
              <div class="compare-code-row" key={start + index}>
                {line("old", row.old, row.kind)}
                {line("new", row.new, row.kind)}
              </div>
            ))}
          </div>
          {!wrap && (overflow.old > 0 || overflow.new > 0) && (
            <div class="compare-code-scrollbars">
              {sides.map((side) => (
                <div
                  key={side}
                  class="compare-code-scrollbar"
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
          <footer>
            <button
              type="button"
              disabled={start === 0}
              onClick={() => setOffset(Math.max(0, start - windowLines))}
            >
              {labels.previousLines}
            </button>
            <span>
              {number.format(start + 1)}–{number.format(end)} /{" "}
              {number.format(total)}
            </span>
            <button
              type="button"
              disabled={end === total}
              onClick={() => setOffset(end)}
            >
              {labels.nextLines}
            </button>
          </footer>
        </>
      )}
    </section>
  );
}

function useAttachedSource(
  side: Side,
  focus: SourceFocus | undefined,
  folder: ReadonlyMap<string, File> | undefined,
  send: CompareSend,
): { attachment?: Attachment; problem?: Problem } {
  const [loaded, setLoaded] = useState<{
    focus: SourceFocus;
    file: File;
    attachment?: Attachment;
    problem?: Problem;
  }>();
  const file = focus && folder?.get(focus.path);
  useEffect(() => {
    if (!focus || !file) return;
    let current = true;
    const [line, column, endLine, endColumn] = focus.range;
    void send({
      kind: "compareSource",
      side,
      path: focus.path,
      file,
      source: {
        focus: {
          file: focus.path,
          line,
          column,
          end: [endLine, endColumn],
          kind: focus.kind,
        },
        inspect: undefined,
      },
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
      () => {},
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
  kind?: SourceFocus["kind"];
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
  const spans: ComponentChild[] = [];
  for (let i = 1; i < boundaries.length; i++) {
    const start = boundaries[i - 1]!;
    const end = boundaries[i]!;
    const token = tokens?.find(([from, to]) => start >= from && end <= to)?.[2];
    const marked = selected && start >= left && end <= right;
    spans.push(
      <span key={start} class={token} data-focus={marked ? kind : undefined}>
        {text.slice(start, end)}
      </span>,
    );
  }
  return (
    <div
      class="compare-code-line"
      data-change={change}
      data-selected={selected ? "true" : undefined}
    >
      <span class="compare-gutter">{number + 1}</span>
      <code data-side={side}>{spans.length ? spans : " "}</code>
    </div>
  );
}
