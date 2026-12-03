import { messages } from "./messages.js";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "preact/hooks";
import type { Problem, View } from "../bindings/gosanja_web.js";
import {
  baseUrl,
  directoryPicker,
  droppedFiles,
  localFiles,
  problemFrom,
} from "./input.js";
import type { Input } from "./input.js";
import { Snapshot } from "./snapshot.js";
import { Brand } from "./dashboard.js";
import { ProblemNotice } from "./notice.js";
import { AtlasIcon } from "./icons.js";
import { readAddress, themes, writeAddress } from "./address.js";
import type { Navigation } from "./address.js";
import type { Command, Payload, Reply } from "./worker.js";
import type { CachedSource } from "./source.js";

export type Send = (
  command: Payload<Command>,
) => Promise<Exclude<Reply, { kind: "progress" | "error" }>>;
type Progress = Extract<Reply, { kind: "progress" }>;

class BrowserWorker {
  private worker = new Worker(new URL("./worker.ts", import.meta.url), {
    type: "module",
  });
  private sequence = 0;
  private closed?: Problem;
  private pending = new Map<
    number,
    {
      resolve: (reply: Awaited<ReturnType<Send>>) => void;
      reject: (problem: Problem) => void;
    }
  >();

  constructor(progress: (reply: Progress) => void) {
    this.worker.onmessage = ({ data }: MessageEvent<Reply>) => {
      const request = this.pending.get(data.id);
      if (!request) return;
      if (data.kind === "progress") {
        progress(data);
        return;
      }
      this.pending.delete(data.id);
      if (data.kind === "error") request.reject(data.problem);
      else request.resolve(data);
    };
    this.worker.onerror = () => this.close(messages.workerFailed);
    this.worker.onmessageerror = () => this.close(messages.workerUnreadable);
  }

  send: Send = (command) => {
    if (this.closed) return Promise.reject(this.closed);
    const id = ++this.sequence;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.worker.postMessage({ ...command, id });
      } catch {
        this.pending.delete(id);
        reject({
          kind: "worker",
          message: messages.workerTransferFailed,
        } satisfies Problem);
      }
    });
  };

  close(message = messages.requestCancelled) {
    if (this.closed) return;
    this.closed = { kind: "worker", message };
    this.worker.terminate();
    for (const request of this.pending.values()) request.reject(this.closed);
    this.pending.clear();
  }
}

export function App() {
  const [bookmark] = useState(readAddress);
  const [theme, setTheme] = useState(bookmark.theme);
  const worker = useRef<BrowserWorker | undefined>(undefined);
  const generation = useRef(0);
  const input = useRef<Input | undefined>(undefined);
  const originalSelection = useRef(bookmark.navigation);
  const base = useRef<string | undefined>(undefined);
  const navigation = useRef(bookmark.navigation);
  const [initialNavigation, setInitialNavigation] = useState<Navigation>();
  const [navigationRevision, setNavigationRevision] = useState(0);
  const cachedSource = useRef<CachedSource | undefined>(undefined);
  const sourceFolder = useRef<ReadonlyMap<string, File> | undefined>(undefined);
  const chooserReturn = useRef<
    | {
        input: Input;
        navigation?: Navigation;
        sourceFolder?: ReadonlyMap<string, File>;
      }
    | undefined
  >(undefined);
  const wrapSource = useRef(false);
  const [history, setHistory] = useState<{ input: Input; title: string }[]>([]);
  const [overview, setOverview] = useState<View>();
  const [problem, setProblem] = useState<Problem>();
  const [progress, setProgress] = useState<Progress>();
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [url, setUrl] = useState(bookmark.snapshot ?? "");

  const navigate = useCallback(
    (next: Navigation) => {
      const previous = navigation.current;
      const advance =
        previous &&
        (previous.section !== next.section ||
          previous.hideTests !== next.hideTests ||
          previous.target?.id !== next.target?.id ||
          previous.offset !== next.offset ||
          JSON.stringify(previous.route) !== JSON.stringify(next.route) ||
          JSON.stringify(previous.focus) !== JSON.stringify(next.focus) ||
          previous.site?.offset !== next.site?.offset);
      navigation.current = next;
      writeAddress(theme, base.current, next, advance ? "push" : "replace");
    },
    [theme],
  );

  useEffect(() => () => worker.current?.close(), []);
  useEffect(() => {
    if (!bookmark.snapshot) return;
    try {
      const saved = baseUrl(bookmark.snapshot, document.baseURI);
      if (saved.origin === location.origin) void open({ base: saved.href });
    } catch (error) {
      setProblem(problemFrom(error, messages.savedUrlFailed));
    }
  }, []);

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    if (overview) writeAddress(theme, base.current, navigation.current);
  }, [theme, overview]);

  useEffect(() => {
    function restoreAddress() {
      const saved = readAddress();
      setTheme(saved.theme);
      setUrl(saved.snapshot ?? "");
      navigation.current = saved.navigation;
      if (saved.navigation && overview && saved.snapshot === base.current) {
        setInitialNavigation(saved.navigation);
        setNavigationRevision((revision) => revision + 1);
        return;
      }
      originalSelection.current = saved.navigation;
      const previous = history.find(
        (entry) => "base" in entry.input && entry.input.base === saved.snapshot,
      );
      base.current = undefined;
      if (previous) void open(previous.input);
      else reset();
    }
    window.addEventListener("popstate", restoreAddress);
    return () => window.removeEventListener("popstate", restoreAddress);
  }, [overview, history]);

  function reset() {
    generation.current++;
    worker.current?.close();
    worker.current = undefined;
    cachedSource.current = undefined;
    sourceFolder.current = undefined;
    setOverview(undefined);
    setBusy(false);
    setProgress(undefined);
    setProblem(undefined);
  }

  async function open(next: Input) {
    reset();
    const current = generation.current;
    input.current = next;
    setBusy(true);
    performance.clearMarks("gosanja:snapshot-start");
    performance.clearMarks("gosanja:snapshot-ready");
    performance.mark("gosanja:snapshot-start");
    try {
      const browser = new BrowserWorker((reply) => {
        if (current === generation.current) setProgress(reply);
      });
      worker.current = browser;
      const reply = await browser.send({ kind: "open", input: next });
      if (current === generation.current && reply.kind === "loaded") {
        if (chooserReturn.current?.input === next)
          sourceFolder.current = chooserReturn.current.sourceFolder;
        chooserReturn.current = undefined;
        base.current = "base" in next ? next.base : undefined;
        navigation.current = originalSelection.current;
        setInitialNavigation(originalSelection.current);
        originalSelection.current = undefined;
        setHistory((previous) =>
          previous.some((entry) => entry.input === next)
            ? previous
            : [...previous, { input: next, title: reply.view.title }],
        );
        setOverview(reply.view);
        performance.mark("gosanja:snapshot-ready", {
          detail: { bytes: reply.bytes, linearBytes: reply.linear_bytes },
        });
      }
    } catch (error) {
      if (current === generation.current) {
        worker.current?.close();
        setProblem(problemFrom(error, messages.snapshotFailed));
      }
    } finally {
      if (current === generation.current) setBusy(false);
    }
  }

  async function onDrop(transfer: DataTransfer | null) {
    if (!transfer || busy) return;
    try {
      await open({ files: await droppedFiles(transfer) });
    } catch (error) {
      setProblem(problemFrom(error, messages.dropFailed));
    }
  }

  return (
    <>
      {!overview && (
        <header class="masthead">
          <Brand />
        </header>
      )}
      {overview && worker.current ? (
        <Snapshot
          key={navigationRevision}
          overview={overview}
          send={worker.current.send}
          initial={initialNavigation}
          onNavigate={navigate}
          cachedSource={cachedSource}
          sourceFolder={sourceFolder}
          wrapSource={wrapSource}
          snapshotPicker={
            <select
              aria-label={messages.snapshotPicker}
              class="theme-picker"
              value={String(
                history.findIndex((entry) => entry.input === input.current),
              )}
              onChange={(event) => {
                const entry = history[Number(event.currentTarget.value)];
                if (entry) void open(entry.input);
              }}
            >
              {history.map((entry, index) => (
                <option key={index} value={index}>
                  {entry.title}
                </option>
              ))}
            </select>
          }
          themePicker={
            <select
              aria-label={messages.theme}
              class="theme-picker"
              value={theme}
              onChange={(event) => {
                setTheme(themes[event.currentTarget.selectedIndex]);
              }}
            >
              {themes.map((name) => (
                <option key={name}>{name}</option>
              ))}
            </select>
          }
          openAnother={() => {
            if (input.current) {
              chooserReturn.current = {
                input: input.current,
                navigation: navigation.current,
                sourceFolder: sourceFolder.current,
              };
            }
            input.current = undefined;
            base.current = undefined;
            navigation.current = undefined;
            writeAddress(theme, undefined, undefined, "push");
            reset();
          }}
        />
      ) : (
        <main class="open-page">
          <section class="open-card" aria-labelledby="open-title">
            <h1 id="open-title">{messages.openSnapshot}</h1>
            <p>{messages.openDescription}</p>
            <div
              class={dragging ? "drop-zone dragging" : "drop-zone"}
              onDragOver={(event) => {
                event.preventDefault();
                if (!busy) setDragging(true);
              }}
              onDragLeave={() => setDragging(false)}
              onDrop={(event) => {
                event.preventDefault();
                setDragging(false);
                void onDrop(event.dataTransfer);
              }}
            >
              <strong>{messages.dropSnapshot}</strong>
              <span>{messages.chooseEightFiles}</span>
              <div class="file-actions">
                <label class="file-button">
                  <AtlasIcon name="open" />
                  {messages.chooseFolder}
                  <input
                    aria-label={messages.chooseSnapshotFolder}
                    type="file"
                    ref={directoryPicker}
                    multiple
                    disabled={busy}
                    onChange={(event) => {
                      if (event.currentTarget.files?.length)
                        void open({
                          files: localFiles(event.currentTarget.files),
                        });
                    }}
                  />
                </label>
                <label class="file-button secondary">
                  {messages.chooseFiles}
                  <input
                    aria-label={messages.chooseSnapshotFiles}
                    type="file"
                    multiple
                    disabled={busy}
                    onChange={(event) => {
                      if (event.currentTarget.files?.length)
                        void open({
                          files: localFiles(event.currentTarget.files),
                        });
                    }}
                  />
                </label>
              </div>
            </div>
            <form
              class="url-form"
              onSubmit={(event) => {
                event.preventDefault();
                try {
                  void open({ base: baseUrl(url, document.baseURI).href });
                } catch (error) {
                  setProblem(problemFrom(error, messages.readUrlFailed));
                }
              }}
            >
              <label for="base-url">{messages.snapshotBaseUrl}</label>
              <div class="input-action">
                <input
                  id="base-url"
                  value={url}
                  onInput={(event) => setUrl(event.currentTarget.value)}
                  placeholder={messages.typicalSnapshotUrl}
                  disabled={busy}
                  autoComplete="off"
                />
                <button type="submit" disabled={busy || !url.trim()}>
                  {messages.openUrl}
                </button>
              </div>
            </form>
            {busy && (
              <div class="load-status">
                <div role="status">
                  {progress
                    ? messages.readingFile(
                        progress.file,
                        progress.index + 1,
                        progress.count,
                      )
                    : messages.startWorker}
                </div>
                <progress
                  aria-label={messages.filesValidated}
                  max={progress?.count || 8}
                  value={progress?.index ?? 0}
                />
                <button type="button" onClick={reset}>
                  {messages.cancel}
                </button>
              </div>
            )}
            {problem && <ProblemNotice problem={problem} />}
            {chooserReturn.current && !busy && (
              <button
                class="quiet"
                type="button"
                onClick={() => {
                  const previous = chooserReturn.current;
                  if (previous) {
                    originalSelection.current = previous.navigation;
                    void open(previous.input);
                  }
                }}
              >
                {messages.returnToSnapshot}
              </button>
            )}
            {!busy && input.current && (
              <button
                class="quiet"
                type="button"
                onClick={() => {
                  if (input.current) void open(input.current);
                }}
              >
                {messages.retryInput}
              </button>
            )}
          </section>
        </main>
      )}
    </>
  );
}
