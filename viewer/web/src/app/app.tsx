import { readCompareAddress, writeCompareAddress } from "./compare-address.ts";
import type {
  CompareHistoryAccess,
  CompareHistoryEntry,
} from "../data/compare/navigation.ts";
import { DisplayLocale, useDisplay } from "../i18n/display-text.js";
import { localeFrom, preferredLocale } from "../i18n/locale.js";
import type { Locale } from "../i18n/locale.js";
import { catalogs } from "../i18n/messages.ts";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { DisplayText, View } from "../../bindings/gosanja_web.js";
import {
  baseUrl,
  autoOpenSnapshot,
  directoryPicker,
  droppedFiles,
  localFiles,
  problemFrom,
} from "../data/input.js";
import type { Input, Problem } from "../data/input.js";
import { Snapshot } from "../screens/map/snapshot.js";
import { Brand } from "./brand.js";
import { Dashboard } from "../screens/summary/dashboard.js";
import { sections, type Navigation } from "../data/navigation.js";
import { themes } from "../theme/schemes.js";
import { ProblemNotice } from "../panels/problem-notice.js";
import { AtlasIcon } from "../icons/icons.js";
import {
  readAddress,
  writeAddress,
  writeLanguage,
  writeMapDirection,
} from "./address.js";
import { BrowserWorker } from "../data/browser-worker.js";
import type { Progress } from "../data/browser-worker.js";
import { CompareEntry } from "../screens/compare/entry.tsx";
import { useCompareText } from "../i18n/compare-messages.ts";
import type { CompareProgress } from "../data/browser-worker.js";
import type { CachedSource } from "../panels/source.js";

export function App() {
  const [language, setLanguage] = useState(() => readAddress().language);
  const [browserLanguage, setBrowserLanguage] = useState(() =>
    preferredLocale(navigator.languages),
  );
  useEffect(() => {
    const update = () =>
      setBrowserLanguage(preferredLocale(navigator.languages));
    window.addEventListener("languagechange", update);
    return () => window.removeEventListener("languagechange", update);
  }, []);
  const locale = language ?? browserLanguage;
  useLayoutEffect(() => {
    document.documentElement.lang = locale;
    document.title = catalogs[locale].messages.pageTitle;
  }, [locale]);
  return (
    <DisplayLocale.Provider value={locale}>
      <Viewer language={language} setLanguage={setLanguage} />
    </DisplayLocale.Provider>
  );
}

function Viewer({
  language,
  setLanguage,
}: {
  language: Locale | undefined;
  setLanguage: (language: Locale | undefined) => void;
}) {
  const { messages, text } = useDisplay();
  const { labels: comparisonLabels } = useCompareText();
  const [comparing, setComparing] = useState(
    () => new URL(location.href).searchParams.get("mode") === "compare",
  );
  const compareRestore =
    useRef<(entry: CompareHistoryEntry) => void>(undefined);
  const [compareHistory] = useState<CompareHistoryAccess>(() => ({
    read: () => ({
      address: readCompareAddress(),
      receipt: globalThis.history.state,
    }),
    write: writeCompareAddress,
    onRestore(restore) {
      compareRestore.current = restore;
      return () => {
        if (compareRestore.current === restore)
          compareRestore.current = undefined;
      };
    },
  }));
  const [compareWorker, setCompareWorker] = useState<BrowserWorker>();
  const [compareProgress, setCompareProgress] = useState<CompareProgress>();
  const explicitLanguage = useRef<Locale | "auto" | undefined>(undefined);
  const [bookmark] = useState(readAddress);
  const [documentId] = useState(() =>
    crypto.getRandomValues(new Uint32Array(4)).join("-"),
  );
  const [theme, setTheme] = useState(bookmark.theme);
  const [mapDirection, setMapDirection] = useState(bookmark.mapDirection);
  const worker = useRef<BrowserWorker | undefined>(undefined);
  const generation = useRef(0);
  const input = useRef<Input | undefined>(undefined);
  const inputIndex = useRef<number | undefined>(undefined);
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
  const [history, setHistory] = useState<
    { input: Input; title: DisplayText }[]
  >([]);
  const [overview, setOverview] = useState<View>();
  const [hasOriginals, setHasOriginals] = useState(false);
  const [externalBookmark, setExternalBookmark] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const [progress, setProgress] = useState<Progress>();
  const errorNotice = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [url, setUrl] = useState(bookmark.snapshot ?? "");

  const navigate = useCallback(
    (next: Navigation, replace = false) => {
      if (comparing) return;
      const previous = navigation.current;
      const advance =
        previous &&
        (previous.section !== next.section ||
          previous.hideTests !== next.hideTests ||
          previous.target !== next.target ||
          previous.offset !== next.offset ||
          JSON.stringify(previous.structure) !==
            JSON.stringify(next.structure) ||
          JSON.stringify(previous.route) !== JSON.stringify(next.route) ||
          JSON.stringify(previous.focus) !== JSON.stringify(next.focus) ||
          previous.site?.offset !== next.site?.offset);
      navigation.current = next;
      const sameSite =
        previous &&
        next.site &&
        JSON.stringify(previous.route) === JSON.stringify(next.route);
      writeAddress(
        theme,
        base.current,
        next,
        advance && !sameSite && !replace ? "push" : "replace",
        inputIndex.current,
        documentId,
      );
    },
    [theme, documentId, comparing],
  );

  useEffect(() => () => worker.current?.close(), []);
  useEffect(() => {
    if (!bookmark.snapshot) return;
    try {
      const saved = autoOpenSnapshot(
        bookmark.snapshot,
        document.baseURI,
        location.origin,
      );
      if (saved) void open({ base: saved }, false);
      else setExternalBookmark(true);
    } catch (error) {
      setProblem(problemFrom(error, "savedUrlFailed"));
    }
  }, []);

  useLayoutEffect(() => {
    if (!overview && problem) errorNotice.current?.focus();
  }, [overview, problem]);

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    if (comparing) {
      const url = new URL(location.href);
      if (theme === themes[0]) url.searchParams.delete("theme");
      else url.searchParams.set("theme", theme);
      if (url.href !== location.href)
        globalThis.history.replaceState(globalThis.history.state, "", url);
    } else if (overview)
      writeAddress(
        theme,
        base.current,
        navigation.current,
        "replace",
        inputIndex.current,
        documentId,
      );
  }, [theme, overview, comparing]);

  useEffect(() => {
    function restoreAddress(event: PopStateEvent) {
      const saved = readAddress();
      const index =
        event.state?.documentId === documentId &&
        typeof event.state.input === "number"
          ? event.state.input
          : undefined;
      setTheme(saved.theme);
      setMapDirection(saved.mapDirection);
      const selection = explicitLanguage.current;
      const restoredLanguage =
        selection === "auto" ? undefined : (saved.language ?? selection);
      if (saved.language !== restoredLanguage) {
        writeLanguage(restoredLanguage);
      }
      setLanguage(restoredLanguage);
      const restoredCompare =
        new URLSearchParams(location.search).get("mode") === "compare";
      setComparing(restoredCompare);
      if (restoredCompare) {
        compareRestore.current?.({
          address: readCompareAddress(),
          receipt: event.state,
        });
        return;
      }
      setUrl(saved.snapshot ?? "");
      navigation.current = saved.navigation;
      if (
        saved.navigation &&
        overview &&
        saved.snapshot === base.current &&
        (saved.snapshot !== undefined || index === inputIndex.current)
      ) {
        setInitialNavigation(saved.navigation);
        setNavigationRevision((revision) => revision + 1);
        return;
      }
      originalSelection.current = saved.navigation;
      const previous = index === undefined ? undefined : history[index];
      const visitedUrl = history.find(
        (entry) => "base" in entry.input && entry.input.base === saved.snapshot,
      );
      const known = saved.snapshot
        ? visitedUrl
        : previous && "files" in previous.input
          ? previous
          : undefined;
      base.current = undefined;
      if (known) void open(known.input, false);
      else {
        input.current = undefined;
        inputIndex.current = undefined;
        setExternalBookmark(false);
        reset();
        if (saved.snapshot) {
          try {
            const automatic = autoOpenSnapshot(
              saved.snapshot,
              document.baseURI,
              location.origin,
            );
            if (automatic) void open({ base: automatic }, false);
            else setExternalBookmark(true);
          } catch (error) {
            setProblem(problemFrom(error, "savedUrlFailed"));
          }
        }
      }
    }
    window.addEventListener("popstate", restoreAddress);
    return () => window.removeEventListener("popstate", restoreAddress);
  }, [overview, history, documentId, setLanguage]);

  function reset() {
    generation.current++;
    worker.current?.close();
    worker.current = undefined;
    cachedSource.current = undefined;
    sourceFolder.current = undefined;
    setOverview(undefined);
    setHasOriginals(false);
    setBusy(false);
    setProgress(undefined);
    setProblem(undefined);
  }

  async function open(next: Input, record = true) {
    reset();
    setExternalBookmark(false);
    const current = generation.current;
    input.current = next;
    setBusy(true);
    performance.clearMarks("gosanja:snapshot-start");
    performance.clearMarks("gosanja:snapshot-ready");
    performance.mark("gosanja:snapshot-start");
    try {
      const browser = new BrowserWorker(
        new Worker(new URL("../data/worker.ts", import.meta.url), {
          type: "module",
        }),
        (reply) => {
          if (current === generation.current) setProgress(reply);
        },
      );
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
        const knownIndex = history.findIndex((entry) => entry.input === next);
        inputIndex.current = knownIndex < 0 ? history.length : knownIndex;
        setHistory((previous) =>
          previous.some((entry) => entry.input === next)
            ? previous
            : [...previous, { input: next, title: reply.view.title }],
        );
        if (record)
          writeAddress(
            theme,
            base.current,
            navigation.current,
            "push",
            inputIndex.current,
            documentId,
          );
        setHasOriginals(reply.hasOriginals);
        setOverview(reply.view);
        performance.mark("gosanja:snapshot-ready", {
          detail: { bytes: reply.bytes, linearBytes: reply.linear_bytes },
        });
      }
    } catch (error) {
      if (current === generation.current) {
        worker.current?.close();
        setProblem(problemFrom(error, "snapshotFailed"));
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
      setProblem(problemFrom(error, "dropFailed"));
    }
  }

  function selectMode(value: boolean, section?: Navigation["section"]) {
    const url = new URL(location.href);
    if (value) url.searchParams.set("mode", "compare");
    else {
      url.searchParams.delete("mode");
      for (const name of [...url.searchParams.keys()]) {
        if (name.startsWith("compare")) url.searchParams.delete(name);
      }
      if (section && overview) {
        const next: Navigation = {
          section,
          directory: "",
          route: { kind: "files", directory: "" },
          offset: 0,
          hideTests: navigation.current?.hideTests ?? false,
        };
        navigation.current = next;
        setInitialNavigation(next);
        setNavigationRevision((revision) => revision + 1);
        url.searchParams.set("view", JSON.stringify(next));
      }
    }
    if (url.href !== location.href)
      globalThis.history.pushState(
        { input: inputIndex.current, documentId },
        "",
        url,
      );
    setComparing(value);
  }

  useEffect(() => {
    if (!comparing || compareWorker) return;
    setCompareWorker(
      new BrowserWorker(
        new Worker(new URL("../data/worker.ts", import.meta.url), {
          type: "module",
        }),
        () => {},
        setCompareProgress,
      ),
    );
  }, [comparing, compareWorker]);
  useEffect(() => () => compareWorker?.close(), [compareWorker]);

  const compareButton = (
    <button type="button" onClick={() => selectMode(true)}>
      {comparisonLabels.title}
    </button>
  );
  const themePicker = (
    <select
      aria-label={messages.theme}
      className="theme-picker"
      value={theme}
      onChange={(event) => setTheme(themes[event.currentTarget.selectedIndex])}
    >
      {themes.map((name) => (
        <option key={name}>{name}</option>
      ))}
    </select>
  );

  const languagePicker = (
    <label className="language-picker">
      <span>{messages.displayLanguage}</span>
      <select
        className="theme-picker"
        value={language ?? "auto"}
        onChange={(event) => {
          const selected = localeFrom(event.currentTarget.value);
          explicitLanguage.current = selected ?? "auto";
          writeLanguage(selected);
          setLanguage(selected);
        }}
      >
        <option value="auto">{messages.browserDefaultLanguage}</option>
        <option value="en" lang="en">
          {"English"}
        </option>
        <option value="ko" lang="ko">
          {"한국어"}
        </option>
      </select>
    </label>
  );

  const snapshotContent = (
    <>
      {!overview && (
        <header className="masthead">
          <Brand />
          {languagePicker}
          {compareButton}
        </header>
      )}
      {overview && worker.current ? (
        <Snapshot
          key={navigationRevision}
          overview={overview}
          brand={<Brand />}
          Summary={Dashboard}
          send={worker.current.send}
          initial={initialNavigation}
          onNavigate={navigate}
          cachedSource={cachedSource}
          sourceFolder={sourceFolder}
          hasOriginals={hasOriginals}
          wrapSource={wrapSource}
          snapshotPicker={
            <select
              aria-label={messages.snapshotPicker}
              className="theme-picker"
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
                  {text(entry.title)}
                </option>
              ))}
            </select>
          }
          openCompare={() => selectMode(true)}
          languagePicker={languagePicker}
          themePicker={themePicker}
          mapDirection={mapDirection}
          onMapDirection={(direction) => {
            writeMapDirection(direction);
            setMapDirection(direction);
          }}
          openAnother={() => {
            if (input.current) {
              chooserReturn.current = {
                input: input.current,
                navigation: navigation.current,
                sourceFolder: sourceFolder.current,
              };
            }
            input.current = undefined;
            inputIndex.current = undefined;
            base.current = undefined;
            navigation.current = undefined;
            writeAddress(theme, undefined, undefined, "push");
            reset();
          }}
        />
      ) : (
        <main className="open-page">
          <section className="open-card" aria-labelledby="open-title">
            <h1 id="open-title">{messages.openSnapshot}</h1>
            <p>{messages.openDescription}</p>
            <div
              className={dragging ? "drop-zone dragging" : "drop-zone"}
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
              <div className="file-actions">
                <label className="file-button">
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
                <label className="file-button secondary">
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
              className="url-form"
              onSubmit={(event) => {
                event.preventDefault();
                try {
                  void open({ base: baseUrl(url, document.baseURI).href });
                } catch (error) {
                  setProblem(problemFrom(error, "readUrlFailed"));
                }
              }}
            >
              <label htmlFor="base-url">{messages.snapshotBaseUrl}</label>
              <div className="input-action">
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
              <div className="load-status">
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
            {externalBookmark && (
              <p role="status">{messages.externalBookmark}</p>
            )}
            {problem && (
              <div tabIndex={-1} ref={errorNotice}>
                <ProblemNotice problem={problem} />
              </div>
            )}
            {chooserReturn.current && !busy && (
              <button
                className="quiet"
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
                className="quiet"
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

  return (
    <>
      {compareWorker && (
        <div hidden={!comparing}>
          <div className="application compare-application">
            <header className="masthead app-bar">
              <Brand />
              <div className="app-actions">
                {themePicker}
                {languagePicker}
                {!overview && (
                  <button type="button" onClick={() => selectMode(false)}>
                    {messages.openSnapshot}
                  </button>
                )}
              </div>
            </header>
            <aside className="app-rail" aria-label={messages.viewerNavigation}>
              <nav aria-label={messages.viewerSections}>
                {sections.map((entry) => {
                  const reason =
                    entry === "Cycles" || entry === "Rules"
                      ? messages.unavailableMenu[entry]
                      : undefined;
                  return (
                    <div className="nav-item" key={entry}>
                      <button
                        type="button"
                        className="nav-link"
                        aria-current={entry === "Compare" ? "page" : undefined}
                        aria-disabled={reason ? true : undefined}
                        aria-describedby={
                          reason ? "compare-nav-reason-" + entry : undefined
                        }
                        onClick={() => {
                          if (
                            entry === "Overview" ||
                            entry === "Structure" ||
                            entry === "Confidence"
                          )
                            selectMode(false, entry);
                        }}
                      >
                        <AtlasIcon name={entry} />
                        {messages.menu[entry]}
                      </button>
                      {reason && (
                        <span
                          className="nav-reason"
                          id={"compare-nav-reason-" + entry}
                        >
                          {reason}
                        </span>
                      )}
                    </div>
                  );
                })}
              </nav>
            </aside>
            <div className="app-workspace compare-app-workspace">
              <CompareEntry
                send={compareWorker.compare}
                progress={compareProgress}
                theme={theme}
                visible={comparing}
                addressHistory={compareHistory}
              />
            </div>
          </div>
        </div>
      )}
      <div
        hidden={comparing}
        style={comparing ? undefined : { display: "contents" }}
      >
        {snapshotContent}
      </div>
    </>
  );
}
