import type { Problem } from "../data/input.js";
import { useDisplay } from "../i18n/display-text.js";
import type { RefObject } from "react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type {
  Location,
  Route,
  SourceEvidence,
  SourceRequest,
} from "../../bindings/gosanja_web.js";
import type { Send } from "../data/browser-worker.js";
import { Coverage, PathLabel } from "./details.js";
import { AtlasIcon } from "../icons/icons.js";
import {
  directoryPicker,
  problemFrom,
  sourceFolderFiles,
} from "../data/input.js";
import { ProblemNotice } from "./problem-notice.js";
import { SourceCode } from "./source-code.js";
import { positionLabel, SourceText } from "../data/source-text.js";

export type CachedSource = {
  path: string;
  revision: number;
  text: SourceText;
  recordedLines: number;
};

type Props = {
  path: string;
  focus?: Location;
  send: Send;
  onEntity: (route: Route, focus?: Location) => void;
  cachedSource: RefObject<CachedSource | undefined>;
  sourceFolder: RefObject<ReadonlyMap<string, File> | undefined>;
  hasOriginals: boolean;
  wrapSource: RefObject<boolean>;
  hideTests: boolean;
  onAttachment: (source?: CachedSource) => void;
  onFolder: () => void;
};

export function SourcePane({
  path,
  focus,
  send,
  onEntity,
  cachedSource,
  sourceFolder,
  hasOriginals,
  wrapSource,
  hideTests,
  onAttachment,
  onFolder,
}: Props) {
  const { messages, text: display } = useDisplay();
  const [observation, setObservation] = useState<{
    focus?: Location;
    evidence: SourceEvidence;
  }>();
  const [problem, setProblem] = useState<Problem>();
  const [busy, setBusy] = useState(false);
  const [line, setLine] = useState(1);
  const [column, setColumn] = useState(1);
  const [attachment, setAttachment] = useState(() =>
    cachedSource.current?.path === path ? cachedSource.current : undefined,
  );
  const [query, setQuery] = useState("");
  const [hit, setHit] = useState<number>();
  const [searched, setSearched] = useState(false);
  const [selectable, setSelectable] = useState(false);
  const [wrap, setWrap] = useState(wrapSource.current);
  const [selection, setSelection] = useState<[number, number]>();
  const [copyMessage, setCopyMessage] = useState<string>();
  const [jump, setJump] = useState<{ line: number }>();
  const [markers, setMarkers] = useState<SourceEvidence["matches"]>([]);
  const textArea = useRef<HTMLTextAreaElement>(null);
  const generation = useRef(0);
  const text = attachment?.text;
  const evidence =
    observation?.focus === focus ? observation?.evidence : undefined;

  useEffect(() => {
    onAttachment(attachment);
  }, [attachment, onAttachment]);

  useEffect(() => {
    setMarkers([]);
    if (!attachment) return;
    let current = true;
    void send({ kind: "markers", hideTests })
      .then((reply) => {
        if (current && reply.kind === "markers") setMarkers(reply.rows);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [attachment, hideTests, send]);

  useEffect(() => {
    if (attachment && !evidence) {
      setJump(undefined);
      void read({ focus, inspect: undefined });
    }
  }, [attachment, focus, send]);

  useEffect(() => {
    if (cachedSource.current?.path === path) return;
    const file = sourceFolder.current?.get(path);
    if (file) void read({ focus, inspect: undefined }, file);
    else if (hasOriginals)
      void read({ focus, inspect: undefined }, undefined, true);
  }, [path, send, hasOriginals]);

  useEffect(
    () => () => {
      generation.current++;
    },
    [],
  );

  useLayoutEffect(() => {
    if (!selectable || !textArea.current || !text || !selection) return;
    const [start, end] = selection.map(
      (offset) => text.text.slice(0, offset).replaceAll("\r\n", "\n").length,
    );
    textArea.current.focus();
    textArea.current.setSelectionRange(start, end);
    const lineHeight = Number.parseFloat(
      getComputedStyle(textArea.current).lineHeight,
    );
    textArea.current.scrollTop = text.lineAt(selection[0]) * lineHeight;
    textArea.current.scrollLeft = 0;
  }, [selectable, selection, text]);

  function clearSource() {
    setAttachment(undefined);
    setObservation(undefined);
    setHit(undefined);
    setSearched(false);
    setSelectable(false);
    setSelection(undefined);
    setJump(undefined);
  }

  async function read(source: SourceRequest, file?: File, automatic = false) {
    const current = automatic ? generation.current : ++generation.current;
    if (!automatic) setProblem(undefined);
    if (file) {
      cachedSource.current = undefined;
      clearSource();
    }
    if (file || source.inspect) setBusy(true);
    try {
      const reply = await send(
        file
          ? { kind: "attach", path, file, source }
          : automatic
            ? { kind: "open-source", path, source }
            : { kind: "source", source },
      );
      if (current !== generation.current || reply.kind !== "source") return;
      setObservation({ focus: source.focus, evidence: reply.evidence });
      if (reply.attachment) {
        const verified = {
          path,
          revision: reply.attachment.revision,
          text: new SourceText(reply.attachment.text),
          recordedLines: reply.evidence.recorded_lines,
        };
        setAttachment(verified);
        cachedSource.current = verified;
      }
    } catch (error) {
      if (current === generation.current)
        setProblem(problemFrom(error, "sourceOpenFailed"));
    } finally {
      if (!automatic && current === generation.current) setBusy(false);
    }
  }

  function detach() {
    generation.current++;
    if (cachedSource.current?.path === path) cachedSource.current = undefined;
    sourceFolder.current = undefined;
    onFolder();
    clearSource();
    setProblem(undefined);
    setBusy(false);
    void send({ kind: "detach" }).catch(() => {});
  }

  function find(back: boolean) {
    if (!text || !query || busy) return;
    const next = back
      ? hit === 0
        ? -1
        : text.text.lastIndexOf(query, hit === undefined ? undefined : hit - 1)
      : text.text.indexOf(query, hit === undefined ? 0 : hit + 1);
    const found =
      next >= 0
        ? next
        : back
          ? text.text.lastIndexOf(query)
          : text.text.indexOf(query);
    setSearched(true);
    setHit(found >= 0 ? found : undefined);
    if (found < 0) return;
    setSelection([found, found + query.length]);
    setJump({ line: text.lineAt(found) });
  }

  function switchSelection() {
    if (text && !selectable) {
      const anchor = evidence?.anchor;
      const start =
        hit ??
        (anchor
          ? (text.starts[anchor.line] ?? text.text.length) + (anchor.utf16 ?? 0)
          : 0);
      const end =
        hit !== undefined
          ? hit + query.length
          : anchor?.end
            ? (text.starts[anchor.end[0]] ?? text.text.length) + anchor.end[1]
            : start;
      const range: [number, number] =
        start < end ? [start, end] : [0, text.text.length];
      setSelection(range);
      setCopyMessage(undefined);
      if (navigator.clipboard) {
        void navigator.clipboard.writeText(text.text.slice(...range)).then(
          () => setCopyMessage(messages.sourceCopied),
          () => setCopyMessage(messages.sourceCopyPrompt),
        );
      } else setCopyMessage(messages.sourceCopyPrompt);
    } else {
      setCopyMessage(undefined);
    }
    setSelectable(!selectable);
  }

  return (
    <section
      className="source"
      aria-labelledby="source-title"
      data-source-revision={attachment?.revision}
    >
      <div className="source-heading">
        <h2 id="source-title" tabIndex={-1}>
          {messages.source}
        </h2>
        <p className="muted">
          {focus?.kind && <AtlasIcon name={focus.kind} />}{" "}
          <code
            title={
              focus?.column === undefined ? undefined : messages.byteColumn
            }
          >
            <PathLabel path={focus ? positionLabel(focus) : path} />
          </code>
        </p>
        {attachment && (
          <span className="verified" role="status">
            {messages.hashVerified}
          </span>
        )}
        {attachment && (
          <span className="muted">
            {messages.lines(attachment.recordedLines)}
          </span>
        )}
      </div>
      <div className="file-actions source-toolbar">
        <label
          className="file-button secondary"
          title={attachment ? messages.replaceSource : messages.attachSource}
        >
          <AtlasIcon name="file" /> {messages.sourceFileAction}
          <input
            type="file"
            aria-label={messages.attachSource}
            disabled={busy}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              if (file) void read({ focus, inspect: undefined }, file);
            }}
          />
        </label>
        <label
          className="file-button secondary"
          title={messages.chooseSourceFolder}
        >
          <AtlasIcon name="folder" /> {messages.sourceFolderAction}
          <input
            ref={directoryPicker}
            type="file"
            multiple
            aria-label={messages.chooseSourceFolder}
            disabled={busy}
            onChange={(event) => {
              const files = sourceFolderFiles(event.currentTarget.files ?? []);
              event.currentTarget.value = "";
              if (!files.size) return;
              sourceFolder.current = files;
              onFolder();
              const file = files.get(path);
              if (file) void read({ focus, inspect: undefined }, file);
              else
                setProblem({
                  kind: "source",
                  message: {
                    label: "sourceMissingFromFolder",
                    count: files.size,
                    path,
                  },
                  file: path,
                });
            }}
          />
        </label>
        {(attachment || busy) && (
          <button className="quiet" onClick={detach}>
            {messages.detach}
          </button>
        )}
        {text && !selectable && (
          <label className="check">
            <input
              type="checkbox"
              aria-label={messages.wrapLines}
              checked={wrap}
              onChange={(event) => {
                wrapSource.current = event.currentTarget.checked;
                setWrap(wrapSource.current);
              }}
            />
            {messages.sourceWrapAction}
          </label>
        )}
        {text && (
          <button
            className="quiet"
            aria-label={
              selectable
                ? messages.showHighlightedSource
                : messages.selectAndCopy
            }
            title={
              selectable
                ? messages.showHighlightedSource
                : messages.selectAndCopy
            }
            onClick={switchSelection}
          >
            <AtlasIcon name="copy" />{" "}
            {selectable ? messages.sourceCodeAction : messages.sourceCopyAction}
          </button>
        )}
      </div>
      {busy && <p role="status">{messages.checkingSource}</p>}
      {problem && <ProblemNotice problem={problem} />}
      {!attachment && !busy && (
        <p className="muted">{messages.sourceFolderPrompt}</p>
      )}
      {attachment && text && (
        <>
          {evidence?.anchor_error && (
            <p className="problem" role="status">
              {display(evidence.anchor_error)}
            </p>
          )}
          <form
            className="source-find"
            onSubmit={(event) => {
              event.preventDefault();
              find(false);
            }}
          >
            <input
              type="search"
              aria-label={messages.findInSource}
              placeholder={messages.findInSource}
              value={query}
              onInput={(event) => {
                setQuery(event.currentTarget.value);
                setHit(undefined);
                setSearched(false);
              }}
            />
            <button
              type="button"
              className="quiet"
              aria-label={messages.previousMatch}
              title={messages.previousMatch}
              disabled={!query || busy}
              onClick={() => find(true)}
            >
              {messages.previousMatchAction}
            </button>
            <button
              className="quiet"
              aria-label={messages.nextMatch}
              title={messages.nextMatch}
              disabled={!query || busy}
            >
              {messages.nextMatchAction}
            </button>
            {searched && (
              <output>
                {hit === undefined
                  ? messages.noMatches
                  : messages.matchLine(text.lineAt(hit) + 1)}
              </output>
            )}
          </form>
          {copyMessage && <p role="status">{copyMessage}</p>}
          {selectable ? (
            <textarea
              ref={textArea}
              className="source-copy"
              aria-label={messages.fullSource}
              value={text.text}
              wrap="off"
              readOnly
              onCopy={(event) => {
                const { selectionStart, selectionEnd } = event.currentTarget;
                if (selectionStart === selectionEnd || !event.clipboardData)
                  return;
                event.clipboardData.setData(
                  "text/plain",
                  text.copiedSelection(selectionStart, selectionEnd),
                );
                event.preventDefault();
              }}
            />
          ) : (
            <SourceCode
              source={text}
              revision={attachment.revision}
              send={send}
              anchor={evidence?.anchor}
              kind={focus?.kind}
              match={hit === undefined ? undefined : [hit, query.length]}
              jump={jump}
              wrap={wrap}
              markers={markers}
              onEntity={onEntity}
            />
          )}
          <details className="source-metadata">
            <summary>{messages.sourceDetails}</summary>
            {evidence && <Coverage coverage={evidence.coverage} />}
            {text.starts.length > 0 && (
              <form
                className="point-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  setJump({ line: line - 1 });
                  void read({
                    focus,
                    inspect: { line: line - 1, utf16: column - 1 },
                  });
                }}
              >
                <label>
                  {messages.sourceLine}
                  <input
                    type="number"
                    data-source-line=""
                    value={line}
                    min={1}
                    max={text.starts.length}
                    required
                    onInput={(event) =>
                      setLine(event.currentTarget.valueAsNumber)
                    }
                  />
                </label>
                <label>
                  <span title={messages.sourceColumnUnit}>
                    {messages.sourceColumn}
                  </span>
                  <input
                    type="number"
                    value={column}
                    min={1}
                    required
                    onInput={(event) =>
                      setColumn(event.currentTarget.valueAsNumber)
                    }
                  />
                </label>
                <button className="quiet" type="submit" disabled={busy}>
                  {messages.findDefinitionAtPosition}
                </button>
              </form>
            )}
            {!!evidence?.matches.length && (
              <ul className="rows">
                {evidence.matches.map((row, index) => (
                  <li key={index}>
                    <div>
                      <button
                        id={"source-match-" + index}
                        className="text-button"
                        onClick={() => {
                          if (row.route) onEntity(row.route);
                        }}
                      >
                        {display(row.label)}
                      </button>
                      <span className="row-detail">
                        {row.detail && display(row.detail)}
                      </span>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </details>
        </>
      )}
    </section>
  );
}
