import {
  readCompareAddress,
  restorePairedAddress,
  writePairedAddress,
} from "./compare-address.ts";
import type { PairedBookmark } from "../data/compare/navigation.ts";
import { DisplayLocale, useDisplay } from "../i18n/display-text.js";
import type { SnapshotPolicy } from "../data/worker.ts";
import { useMapCopy } from "../i18n/map-copy.ts";
import { preferredLocale } from "../i18n/locale.js";
import type { Locale } from "../i18n/locale.js";
import { catalogs } from "../i18n/messages.ts";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { DisplayText, Row, View } from "../../bindings/gosanja_web.js";
import {
  remoteSnapshotInput,
  snapshotAddress,
  autoOpenSnapshot,
  directoryPicker,
  droppedFiles,
  localFiles,
  problemFrom,
} from "../data/input.js";
import type { Problem, SnapshotInput } from "../data/input.js";
import { Snapshot, type WorkspaceAction } from "../screens/map/snapshot.js";
import {
  Dashboard,
  SummaryAccessContext,
} from "../screens/summary/dashboard.js";
import { SummaryPicker } from "../screens/summary/picker.js";
import { SummaryPreview } from "../screens/summary/preview.js";
import { useSummary } from "../screens/summary/state.js";
import type {
  MapDirection,
  MapOpenOptions,
  Navigation,
  OpenMap,
} from "../data/navigation.js";
import type { Location, MapScope } from "../../bindings/gosanja_web.js";
import { themes, type Theme } from "../theme/schemes.js";
import {
  applyPalette,
  defaultPalette,
  readPalette,
  writePalette,
  type Palette,
} from "../theme/palette.ts";
import { projectSearch } from "../data/find.ts";
import { shellCopy } from "../i18n/shell-copy.ts";
import { ViewerShell, type ShellScreen } from "./shell.tsx";
import { CommandDialog, type Command } from "../panels/command.tsx";
import { Settings } from "../panels/settings.tsx";
import { SnapshotOpen, SnapshotUrl } from "../panels/snapshot-open.tsx";
import {
  ProblemNotice,
  useProblemDescription,
} from "../panels/problem-notice.js";
import {
  persistRecents,
  readRecents,
  recentSnapshot,
  saveRecent,
  type RecentSnapshot,
} from "./recents.ts";
import {
  readAddress,
  writeAddress,
  writeLanguage,
  writeMapDirection,
  writeSummaryChoice,
} from "./address.js";
import { BrowserWorker } from "../data/browser-worker.js";
import type { Progress } from "../data/browser-worker.js";
import {
  CompareEntry,
  type CompareEntryHandle,
} from "../screens/compare/entry.tsx";
import type { CachedSource } from "../panels/source.js";
import type { PairedStatus } from "../screens/compare/paired-workspace.tsx";
import { shortcut } from "../ui/shortcut.ts";
import example from "../../../../fixtures/snapshot-structure-report/example.gj?url";
import { DiscussionBar } from "./discussion-bar.tsx";
import "./shell.css";

const exampleInput = { bundleUrl: new URL(example, document.baseURI).href };

const initialMap = (): Navigation => ({
  section: "Structure",
  directory: "",
  route: { kind: "files", directory: "" },
  offset: 0,
});
const pairedHistory = { read: restorePairedAddress, write: writePairedAddress };

function restorePalette(theme: Theme): Palette {
  const encoded = new URLSearchParams(location.search).get("colors");
  const custom = encoded ? readPalette(encoded)?.palette : undefined;
  if (custom) return { name: "Custom", custom };
  let previous;
  try {
    previous = readPalette(
      localStorage.getItem("gosanja-custom-colours") ?? "",
    )?.palette;
  } catch {
    // A browser may disable persistent storage.
  }
  return { name: theme, custom: previous ?? defaultPalette.custom };
}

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
      <Viewer locale={locale} language={language} setLanguage={setLanguage} />
    </DisplayLocale.Provider>
  );
}

function Viewer({
  locale,
  language,
  setLanguage,
}: {
  locale: Locale;
  language: Locale | undefined;
  setLanguage: (language: Locale | undefined) => void;
}) {
  const { messages, text, formatNumber } = useDisplay();
  const copy = shellCopy[locale];
  const [comparing, setComparing] = useState(
    () => new URL(location.href).searchParams.get("mode") === "compare",
  );
  const compareEntry = useRef<CompareEntryHandle>(null);
  const [compareStatus, setCompareStatus] = useState<PairedStatus>();
  const explicitLanguage = useRef<Locale | "auto" | undefined>(undefined);
  const [bookmark] = useState(readAddress);
  const [documentId] = useState(() =>
    crypto.getRandomValues(new Uint32Array(4)).join("-"),
  );
  const [palette, setPalette] = useState(() => restorePalette(bookmark.theme));
  const theme = palette.name === "Custom" ? palette.custom.base : palette.name;
  const [counts, setCounts] = useState(
    () => new URLSearchParams(location.search).get("counts") !== "0",
  );
  const [alwaysMapLabels, setAlwaysMapLabels] = useState(
    () => new URLSearchParams(location.search).get("map-labels") === "1",
  );
  const [activeSection, setActiveSection] = useState<Navigation["section"]>(
    bookmark.navigation?.section ?? "Structure",
  );
  const [statusHideTests, setStatusHideTests] = useState(
    bookmark.navigation?.hideTests ?? false,
  );
  const [testFilesAvailable, setTestFilesAvailable] = useState<boolean>();
  const [overlay, setOverlay] = useState<"command" | "settings" | "url">();
  const [action, setAction] = useState<WorkspaceAction>();
  const actionId = useRef(0);
  const fileInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  const previousFocus = useRef<HTMLElement | null>(null);
  const [mapDirection, setMapDirection] = useState(bookmark.mapDirection);
  const worker = useRef<BrowserWorker | undefined>(undefined);
  const preparedWorker = useRef<Worker | undefined>(undefined);
  const candidate = useRef<BrowserWorker | undefined>(undefined);
  const [parked, setParked] = useState(false);
  const generation = useRef(0);
  const input = useRef<SnapshotInput | undefined>(undefined);
  const inputIndex = useRef<number | undefined>(undefined);
  const originalSelection = useRef(bookmark.navigation);
  const base = useRef<string | undefined>(undefined);
  const navigation = useRef(bookmark.navigation);
  const [initialNavigation, setInitialNavigation] = useState<Navigation>();
  const [navigationRevision, setNavigationRevision] = useState(0);
  const cachedSource = useRef<CachedSource | undefined>(undefined);
  const sourceFolder = useRef<ReadonlyMap<string, File> | undefined>(undefined);
  const wrapSource = useRef(false);
  const [history, setHistory] = useState<
    { input: SnapshotInput; title: DisplayText }[]
  >([]);
  const [overview, setOverview] = useState<View>();
  const [hasOriginals, setHasOriginals] = useState(false);
  const [snapshotIdentity, setSnapshotIdentity] = useState<string>();
  const [policy, setPolicy] = useState<SnapshotPolicy>();
  const mapCopy = useMapCopy();
  const [externalBookmark, setExternalBookmark] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const [recentEntries, setRecentEntries] = useState(readRecents);
  const [progress, setProgress] = useState<Progress>();
  const errorNotice = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [url, setUrl] = useState(bookmark.snapshot ?? "");
  const [summaryPicker, setSummaryPicker] = useState(false);
  const [comparisonPicker, setComparisonPicker] = useState(false);
  const [summaryNeedsInput, setSummaryNeedsInput] = useState(false);
  const summaryFiles = useRef(new Map<number, SnapshotInput>());
  const summaryRecents = useRef(new Map<SnapshotInput, SnapshotInput>());
  const activeSnapshot = useRef<SnapshotInput | undefined>(undefined);
  const [summaryRestore, setSummaryRestore] = useState<
    | {
        input?: SnapshotInput;
        address?: string;
        local?: boolean;
      }
    | undefined
  >(() => ({
    address: bookmark.summaryPrevious,
    local: bookmark.summaryLocal,
  }));
  const summary = useSummary(
    worker.current?.send,
    activeSection === "Overview" && !comparing && !parked,
  );
  const summaryProblem = useProblemDescription(summary.problem);

  useEffect(() => {
    if (
      !summaryRestore ||
      !worker.current ||
      busy ||
      parked ||
      activeSection !== "Overview"
    )
      return;
    setSummaryRestore(undefined);
    if (summaryRestore.input) {
      setSummaryNeedsInput(false);
      void summary.choosePrevious(summaryRestore.input);
    } else if (summaryRestore.address) {
      try {
        const automatic = autoOpenSnapshot(
          summaryRestore.address,
          document.baseURI,
          location.origin,
        );
        if (automatic) {
          setSummaryNeedsInput(false);
          void summary.choosePrevious(
            remoteSnapshotInput(automatic, document.baseURI),
          );
        } else {
          summary.clearPrevious();
          setSummaryNeedsInput(true);
        }
      } catch {
        summary.clearPrevious();
        setSummaryNeedsInput(true);
      }
    } else {
      summary.clearPrevious();
      setSummaryNeedsInput(Boolean(summaryRestore.local));
    }
  }, [
    activeSection,
    busy,
    parked,
    summaryRestore,
    summary.choosePrevious,
    summary.clearPrevious,
  ]);

  async function compareSummaryWith(next: SnapshotInput) {
    const current = activeSnapshot.current;
    setSummaryNeedsInput(false);
    if (
      (await summary.choosePrevious(next)) &&
      current &&
      current === activeSnapshot.current
    ) {
      summaryRecents.current.set(current, next);
      const id = summaryFiles.current.size + 1;
      summaryFiles.current.set(id, next);
      writeSummaryChoice(id, snapshotAddress(next));
    }
  }

  async function openComparisonPair(
    previous: SnapshotInput,
    bookmark?: PairedBookmark,
    expectedPrevious?: string,
  ) {
    const current = activeSnapshot.current;
    if (!current || !overview) return;
    cancelOpen();
    const generationAtOpen = generation.current;
    setBusy(true);
    try {
      const opened = await compareEntry.current?.launch(
        {
          snapshots: {
            old: {
              input: previous,
              label: recentSnapshot(previous, "").label,
              identity: expectedPrevious,
            },
            new: {
              input: current,
              label: text(overview.title),
              identity: snapshotIdentity,
            },
          },
        },
        bookmark,
      );
      if (
        opened &&
        current === activeSnapshot.current &&
        generationAtOpen === generation.current
      )
        selectMode(true);
    } catch (error) {
      if (generationAtOpen === generation.current)
        setProblem(problemFrom(error, "snapshotFailed"));
    } finally {
      if (generationAtOpen === generation.current) setBusy(false);
    }
  }

  function closeSummaryComparison() {
    setSummaryNeedsInput(false);
    summary.clearPrevious(summary.loading);
    if (!summary.loading) writeSummaryChoice();
  }

  useEffect(() => {
    persistRecents(recentEntries);
  }, [recentEntries]);

  const navigate = useCallback(
    (next: Navigation, replace = false) => {
      if (comparing || parked) return;
      const previous = navigation.current;
      const advance =
        previous &&
        (previous.section !== next.section ||
          previous.hideTests !== next.hideTests ||
          previous.target !== next.target ||
          previous.offset !== next.offset ||
          JSON.stringify(previous.structure) !==
            JSON.stringify(next.structure) ||
          JSON.stringify(previous.map) !== JSON.stringify(next.map) ||
          JSON.stringify(previous.route) !== JSON.stringify(next.route) ||
          JSON.stringify(previous.focus) !== JSON.stringify(next.focus) ||
          previous.site?.offset !== next.site?.offset);
      navigation.current = next;
      setActiveSection(next.section);
      setStatusHideTests(next.hideTests ?? false);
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
    [theme, documentId, comparing, parked],
  );

  useEffect(() => {
    if (!bookmark.snapshot && !comparing) {
      try {
        const prepared = makeSnapshotWorker();
        preparedWorker.current = prepared;
        prepared.addEventListener(
          "error",
          () => {
            if (preparedWorker.current !== prepared) return;
            preparedWorker.current = undefined;
            prepared.terminate();
          },
          { once: true },
        );
      } catch {
        // Opening an input retries worker construction and reports any error.
      }
    }
    return () => {
      preparedWorker.current?.terminate();
      worker.current?.close();
      candidate.current?.close();
    };
  }, []);
  useEffect(() => {
    if (!bookmark.snapshot) return;
    try {
      const saved = autoOpenSnapshot(
        bookmark.snapshot,
        document.baseURI,
        location.origin,
      );
      if (saved) void open(remoteSnapshotInput(saved, document.baseURI), false);
      else setExternalBookmark(true);
    } catch (error) {
      setProblem(problemFrom(error, "savedUrlFailed"));
    }
  }, []);

  useLayoutEffect(() => {
    if (!overview && problem) errorNotice.current?.focus();
  }, [overview, problem]);

  useLayoutEffect(() => {
    applyPalette(palette, document.documentElement);
    if (comparing) {
      const url = new URL(location.href);
      if (theme === themes[0]) url.searchParams.delete("theme");
      else url.searchParams.set("theme", theme);
      if (url.href !== location.href)
        globalThis.history.replaceState(globalThis.history.state, "", url);
    } else if (overview && !parked)
      writeAddress(
        theme,
        base.current,
        navigation.current,
        "replace",
        inputIndex.current,
        documentId,
      );
    const address = new URL(location.href);
    if (palette.name === "Custom")
      address.searchParams.set("colors", writePalette(palette.custom));
    else address.searchParams.delete("colors");
    if (counts) address.searchParams.delete("counts");
    else address.searchParams.set("counts", "0");
    if (alwaysMapLabels) address.searchParams.set("map-labels", "1");
    else address.searchParams.delete("map-labels");
    if (address.href !== location.href)
      globalThis.history.replaceState(globalThis.history.state, "", address);
    try {
      localStorage.setItem(
        "gosanja-custom-colours",
        writePalette(palette.custom),
      );
    } catch {
      // The current URL retains the scheme while browser storage is unavailable.
    }
  }, [theme, palette, counts, alwaysMapLabels, overview, comparing, parked]);

  useEffect(() => {
    function restoreAddress(event: PopStateEvent) {
      const saved = readAddress();
      const index =
        event.state?.documentId === documentId &&
        typeof event.state.input === "number"
          ? event.state.input
          : undefined;
      setPalette(restorePalette(saved.theme));
      setCounts(new URLSearchParams(location.search).get("counts") !== "0");
      setAlwaysMapLabels(
        new URLSearchParams(location.search).get("map-labels") === "1",
      );
      setActiveSection(saved.navigation?.section ?? "Structure");
      setStatusHideTests(saved.navigation?.hideTests ?? false);
      setAction(undefined);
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
      cancelOpen();
      setComparing(restoredCompare);
      if (restoredCompare) {
        compareEntry.current?.restore();
        return;
      }
      setUrl(saved.snapshot ?? "");
      const summaryId =
        event.state?.documentId === documentId
          ? event.state.summaryInput
          : undefined;
      setSummaryRestore({
        input:
          typeof summaryId === "number"
            ? summaryFiles.current.get(summaryId)
            : undefined,
        address: saved.summaryPrevious,
        local: saved.summaryLocal,
      });
      navigation.current = saved.navigation;
      if (
        saved.navigation &&
        overview &&
        saved.snapshot === base.current &&
        (saved.snapshot !== undefined || index === inputIndex.current)
      ) {
        setParked(false);
        setExternalBookmark(false);
        setInitialNavigation(saved.navigation);
        setNavigationRevision((revision) => revision + 1);
        return;
      }
      originalSelection.current = saved.navigation;
      const previous = index === undefined ? undefined : history[index];
      const visitedUrl = history.find(
        (entry) => snapshotAddress(entry.input) === saved.snapshot,
      );
      const known = saved.snapshot
        ? visitedUrl
        : previous && "files" in previous.input
          ? previous
          : undefined;
      setParked(true);
      if (known) void open(known.input, false);
      else {
        input.current = undefined;
        setExternalBookmark(false);
        if (saved.snapshot) {
          try {
            const automatic = autoOpenSnapshot(
              saved.snapshot,
              document.baseURI,
              location.origin,
            );
            if (automatic)
              void open(
                remoteSnapshotInput(automatic, document.baseURI),
                false,
              );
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

  function cancelOpen() {
    generation.current++;
    compareEntry.current?.cancelPending();
    candidate.current?.close();
    candidate.current = undefined;
    setBusy(false);
    setProgress(undefined);
    setProblem(undefined);
  }

  async function open(
    next: SnapshotInput,
    record = true,
    expectedIdentity?: string,
  ) {
    cancelOpen();
    setExternalBookmark(false);
    const current = generation.current;
    input.current = next;
    setBusy(true);
    performance.clearMarks("gosanja:snapshot-start");
    performance.clearMarks("gosanja:snapshot-ready");
    performance.mark("gosanja:snapshot-start");
    try {
      const snapshotWorker = preparedWorker.current ?? makeSnapshotWorker();
      preparedWorker.current = undefined;
      const browser = new BrowserWorker(snapshotWorker, (reply) => {
        if (current === generation.current && reply.slot !== "previous")
          setProgress(reply);
      });
      candidate.current = browser;
      const reply = await browser.send({
        kind: "open",
        input: next,
        inspectComparison: !expectedIdentity,
      });
      if (current === generation.current && reply.kind === "comparison-file") {
        candidate.current = undefined;
        browser.close();
        const address = snapshotAddress(next);
        if (
          (await compareEntry.current?.launch({ file: reply.file, address })) &&
          current === generation.current
        )
          selectMode(true);
        return;
      }
      if (current === generation.current && reply.kind === "loaded") {
        if (expectedIdentity && reply.identity !== expectedIdentity)
          throw {
            kind: "comparison-snapshot",
            message: { label: "requestFailed" },
            diagnostic: "The selected side no longer matches the comparison.",
          } satisfies Problem;
        candidate.current = undefined;
        worker.current?.close();
        worker.current = browser;
        activeSnapshot.current = next;
        setSummaryNeedsInput(false);
        if (record) setSummaryRestore(undefined);
        cachedSource.current = undefined;
        sourceFolder.current = undefined;
        base.current = snapshotAddress(next);
        const start = originalSelection.current ?? initialMap();
        navigation.current = start;
        setInitialNavigation(start);
        setActiveSection(start.section);
        setStatusHideTests(start.hideTests ?? false);
        setTestFilesAvailable(undefined);
        setAction(undefined);
        originalSelection.current = undefined;
        const knownIndex = history.findIndex((entry) => entry.input === next);
        inputIndex.current = knownIndex < 0 ? history.length : knownIndex;
        setHistory((previous) =>
          previous.some((entry) => entry.input === next)
            ? previous
            : [...previous, { input: next, title: reply.view.title }],
        );
        if (base.current !== exampleInput.bundleUrl) {
          const recent = recentSnapshot(next, text(reply.view.title));
          setRecentEntries((previous) => saveRecent(recent, previous));
        }
        if (record) {
          writeAddress(
            theme,
            base.current,
            navigation.current,
            "push",
            inputIndex.current,
            documentId,
            comparing,
          );
          if (comparing) setComparing(false);
        }
        setParked(false);
        setNavigationRevision((revision) => revision + 1);
        setHasOriginals(reply.hasOriginals);
        setSnapshotIdentity(reply.identity);
        setPolicy(reply.policy);
        setOverview(reply.view);
        performance.mark("gosanja:snapshot-ready", {
          detail: { bytes: reply.bytes, linearBytes: reply.linear_bytes },
        });
      }
    } catch (error) {
      if (current === generation.current) {
        candidate.current?.close();
        candidate.current = undefined;
        setProblem(problemFrom(error, "snapshotFailed"));
      }
    } finally {
      if (current === generation.current) setBusy(false);
    }
  }

  async function openMapSelection(
    scope: MapScope,
    {
      snapshot,
      hideTests = navigation.current?.hideTests ?? false,
      ...map
    }: MapOpenOptions = {},
    expectedIdentity?: string,
    focus?: Location,
  ) {
    const directory = scope.kind === "directory" ? scope.path : "";
    const file =
      scope.kind === "file"
        ? scope.path
        : map.selection?.kind === "file"
          ? map.selection.path
          : undefined;
    const next: Navigation = {
      section: "Structure",
      directory,
      route: file ? { kind: "file", path: file } : { kind: "files", directory },
      offset: 0,
      focus,
      hideTests,
      map: { scope, ...map },
    };
    if (snapshot) {
      originalSelection.current = next;
      await open(snapshot, true, expectedIdentity);
      if (originalSelection.current === next)
        originalSelection.current = undefined;
      return navigation.current === next;
    }
    navigate(next);
    setInitialNavigation(next);
    setNavigationRevision((revision) => revision + 1);
    return true;
  }
  const openMap: OpenMap = openMapSelection;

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
          route:
            section === "Confidence"
              ? { kind: "gaps", file: undefined, entity: undefined }
              : { kind: "files", directory: "" },
          offset: 0,
          hideTests: navigation.current?.hideTests ?? false,
        };
        navigation.current = next;
        setActiveSection(next.section);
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

  const search = useMemo(
    () =>
      !comparing && overview && !parked && worker.current
        ? projectSearch(worker.current.send)
        : undefined,
    [comparing, overview, parked],
  );
  const screen: ShellScreen = comparing
    ? "compare"
    : activeSection === "Overview"
      ? "summary"
      : "map";
  const requestAction = (kind: Exclude<WorkspaceAction["kind"], "result">) =>
    setAction({ id: ++actionId.current, kind });
  const closeOverlay = () => {
    setOverlay(undefined);
    requestAnimationFrame(() => {
      previousFocus.current?.focus();
    });
  };
  const showOverlay = (next: "command" | "settings" | "url") => {
    if (!overlay)
      previousFocus.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
    setOverlay(next);
  };
  const showFiles = () => fileInput.current?.click();
  const showFolder = () => folderInput.current?.click();
  const openExample = () =>
    void openMapSelection(
      { kind: "directory", path: "src" },
      {
        snapshot: exampleInput,
        selection: { kind: "file", path: "src/views.rs" },
        panel: "source",
      },
      undefined,
      { file: "src/views.rs", line: 3 },
    );
  const reopen = (entry: RecentSnapshot) => {
    if (entry.kind === "url")
      void open(remoteSnapshotInput(entry.address, document.baseURI));
    else if (entry.kind === "folder") showFolder();
    else showFiles();
  };
  const submitUrl = () => {
    try {
      const next = remoteSnapshotInput(url, document.baseURI);
      closeOverlay();
      void open(
        next,
        !(parked && snapshotAddress(next) === readAddress().snapshot),
      );
    } catch (error) {
      closeOverlay();
      setProblem(problemFrom(error, "readUrlFailed"));
    }
  };
  const changeScreen = (next: ShellScreen) => {
    if (screen === next) return;
    setAction(undefined);
    if (next === "compare") selectMode(true);
    else if (overview || comparing)
      selectMode(false, next === "summary" ? "Overview" : "Structure");
  };
  const changeLanguage = (selected?: Locale) => {
    explicitLanguage.current = selected ?? "auto";
    writeLanguage(selected);
    setLanguage(selected);
  };
  const changeDirection = (direction: MapDirection) => {
    writeMapDirection(direction);
    setMapDirection(direction);
  };
  const toggleDirection = () =>
    changeDirection(mapDirection === "right" ? "down" : "right");
  const openResult = (row: Row) => {
    setAction({ id: ++actionId.current, kind: "result", row });
  };
  const chosenSummaryInput = summary.previous?.input;
  const priorSummaryInput =
    activeSnapshot.current &&
    summaryRecents.current.get(activeSnapshot.current);
  const currentSummaryName =
    summary.current?.current.project ??
    (activeSnapshot.current && overview
      ? recentSnapshot(activeSnapshot.current, text(overview.title)).label
      : undefined);
  const summaryLanguage = locale === "ko";
  const summaryTheme = theme + JSON.stringify(palette.custom.colors);
  const summaryAccess = {
    result: summary.current,
    previousInput: chosenSummaryInput,
    previousName:
      summary.current?.previous?.project ??
      (chosenSummaryInput
        ? recentSnapshot(chosenSummaryInput, "").label
        : undefined),
    currentName: currentSummaryName,
    policyProblem:
      policy?.kind === "unavailable"
        ? mapCopy.policyUnavailable(policy.reason, policy.attachmentFile)
        : undefined,
    chooseBundle: showFiles,
    pending: summary.loading,
    problem: summary.problem
      ? summaryProblem
      : summaryNeedsInput
        ? summaryLanguage
          ? "이전 스냅샷을 다시 골라 주세요."
          : "Choose the previous snapshot again."
        : undefined,
    choosePrevious: () => setSummaryPicker(true),
    openComparison: chosenSummaryInput
      ? (bookmark?: PairedBookmark) => {
          const projection = summary.current;
          void openComparisonPair(
            chosenSummaryInput,
            {
              ...(bookmark ?? { scope: { kind: "snapshot" } }),
              summaryTestBasis: true,
              hideTests: [projection?.previous, projection?.current].some(
                (side) => side && side.reference_basis !== "all",
              ),
            },
            summary.previous?.identity,
          );
        }
      : undefined,
    clearPrevious: closeSummaryComparison,
    chooseRule: summary.chooseRule,
    showMore: summary.showMore,
    previousPage: summary.previousPage,
    pageOffset: summary.pageOffset,
    map:
      worker.current && screen === "summary" ? (
        <SummaryPreview
          send={worker.current.send}
          rule={summary.current?.current.policy?.rule}
          hideTests={summary.current?.current.reference_basis !== "all"}
          theme={summaryTheme}
          openMap={openMap}
          korean={summaryLanguage}
        />
      ) : null,
  };
  const workspaceCommands = [
    ["explorer", copy.toggleExplorer, shortcut("B").label, "b", true],
    ["reader", copy.toggleReader, shortcut("J").label, "j", true],
    ["zoom-in", messages.structure.zoomIn, "+", "+", false],
    ["zoom-out", messages.structure.zoomOut, "-", "-", false],
    ["fit", messages.structure.fit, "0", "0", false],
    ["up", messages.parentFolder, "Backspace", "backspace", false],
    ["previous-site", messages.previousSite, "[", "[", false],
    ["next-site", messages.nextSite, "]", "]", false],
    ["find", messages.findInSource, shortcut("F").label, "f", true],
    ["line", messages.sourceLine, shortcut("G").label, "g", true],
    ["clear", copy.clearSelection, "Esc", "escape", false],
  ] as const;
  const commands: Command[] = [
    { id: "open-file", title: copy.openFile, action: showFiles },
    { id: "open-folder", title: copy.openFolder, action: showFolder },
    { id: "open-url", title: copy.openUrl, action: () => showOverlay("url") },
    {
      id: "compare",
      title: copy.compareWith,
      action: () =>
        screen === "summary" ? setSummaryPicker(true) : changeScreen("compare"),
    },
    {
      id: "settings",
      title: copy.settings,
      shortcut: shortcut(",").label,
      action: () => showOverlay("settings"),
    },
    ...history
      .slice(-5)
      .reverse()
      .map((entry, index) => ({
        id: "recent-" + index,
        title: text(entry.title),
        detail: copy.recents,
        action: () => {
          void open(entry.input);
        },
      })),
    ...(overview && !parked && screen === "map"
      ? [
          ...workspaceCommands.map(([id, title, shortcut]) => ({
            id,
            title,
            shortcut,
            action: () => requestAction(id),
          })),
          {
            id: "direction",
            title: copy.mapDirection,
            shortcut: "D",
            action: toggleDirection,
          },
        ]
      : []),
  ];

  const keydown = useEffectEvent((event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing || event.altKey) return;
    const modified = event.ctrlKey || event.metaKey;
    const { key: pressed } = event;
    const key = pressed.toLowerCase();
    if (modified && (key === "k" || key === ",")) {
      event.preventDefault();
      showOverlay(key === "k" ? "command" : "settings");
      return;
    }
    if (overlay || !overview || screen !== "map") return;
    if (
      !modified &&
      event.target instanceof HTMLElement &&
      (event.target.isContentEditable ||
        event.target.matches("input, textarea, select"))
    )
      return;
    const workspaceCommand = workspaceCommands.find(
      ([, , , trigger, ctrl]) => trigger === key && ctrl === modified,
    );
    if (workspaceCommand) {
      event.preventDefault();
      requestAction(workspaceCommand[0]);
    } else if (!modified && key === "d") {
      event.preventDefault();
      toggleDirection();
    }
  });
  useEffect(() => {
    const listen = (event: KeyboardEvent) => keydown(event);
    document.addEventListener("keydown", listen);
    return () => document.removeEventListener("keydown", listen);
  }, []);
  useEffect(() => {
    if (externalBookmark) showOverlay("url");
  }, [externalBookmark]);

  const progressText = progress
    ? "download" in progress
      ? progress.file + " · " + formatNumber(progress.bytes) + " B"
      : messages.readingFile(progress.file, progress.index + 1, progress.count)
    : undefined;
  const completed =
    progress && ("download" in progress ? progress.bytes : progress.index);
  const maximum =
    progress && ("download" in progress ? progress.total : progress.count);
  return (
    <ViewerShell
      copy={copy}
      screen={screen}
      select={changeScreen}
      overview={!comparing && !parked ? overview : undefined}
      projectName={
        base.current === exampleInput.bundleUrl ? copy.exampleName : undefined
      }
      compareStatus={comparing ? compareStatus : undefined}
      openCommand={() => showOverlay("command")}
      openSettings={() => showOverlay("settings")}
      toggleExplorer={() => requestAction("explorer")}
      toggleReader={() => requestAction("reader")}
      openGaps={() => void openMap({ kind: "snapshot" }, { panel: "gaps" })}
      scheme={palette.name === "Custom" ? copy.custom : palette.name}
      language={locale === "ko" ? "한국어" : "English"}
      hideTests={statusHideTests}
      testFilesAvailable={testFilesAvailable}
      toggleTests={
        activeSection === "Structure" && !navigation.current?.target
          ? () => requestAction("tests")
          : undefined
      }
      drop={(data) => {
        void onDrop(data);
      }}
      navigationAvailable={Boolean(!parked && overview) || comparing}
      progress={
        busy
          ? { label: progressText ?? copy.opening, value: completed, maximum }
          : undefined
      }
    >
      <input
        aria-label={copy.openFile}
        type="file"
        ref={fileInput}
        multiple
        hidden
        onChange={(event) => {
          const files = event.currentTarget.files;
          if (files?.length) {
            void open({ files: localFiles(files) });
            event.currentTarget.value = "";
          }
        }}
      />
      <input
        aria-label={copy.openFolder}
        type="file"
        ref={(element) => {
          folderInput.current = element;
          if (element) directoryPicker(element);
        }}
        multiple
        hidden
        onChange={(event) => {
          const files = event.currentTarget.files;
          if (files?.length) {
            void open({ files: localFiles(files) });
            event.currentTarget.value = "";
          }
        }}
      />
      <SummaryPicker
        open={summaryPicker}
        korean={summaryLanguage}
        recent={
          priorSummaryInput
            ? {
                name: recentSnapshot(priorSummaryInput, "").label,
                input: priorSummaryInput,
              }
            : undefined
        }
        onClose={() => setSummaryPicker(false)}
        onChoose={(input) => {
          void compareSummaryWith(input);
        }}
      />
      <SummaryPicker
        open={comparisonPicker}
        korean={summaryLanguage}
        recent={
          priorSummaryInput
            ? {
                name: recentSnapshot(priorSummaryInput, "").label,
                input: priorSummaryInput,
              }
            : undefined
        }
        onClose={() => setComparisonPicker(false)}
        onChoose={(input) => void openComparisonPair(input)}
      />
      <div
        hidden={!comparing}
        className="application compare-application shell-host shell-compare-host"
      >
        <div className="app-workspace compare-app-workspace">
          <CompareEntry
            launchRef={compareEntry}
            onStatus={setCompareStatus}
            currentSnapshotName={currentSummaryName}
            choosePrevious={
              activeSnapshot.current
                ? () => setComparisonPicker(true)
                : undefined
            }
            openSide={async (
              input,
              identity,
              target,
              hideTests,
              definition,
            ) => {
              const options = {
                snapshot: input,
                panel: "source" as const,
                hideTests,
              };
              if (!target) {
                await openMapSelection({ kind: "snapshot" }, options, identity);
                return;
              }
              const slash = target.path.lastIndexOf("/");
              const parent = {
                kind: "directory" as const,
                path: slash < 0 ? "." : target.path.slice(0, slash),
              };
              await openMapSelection(
                definition
                  ? {
                      kind: "file",
                      path: target.path,
                      parent,
                      view: { kind: "focused", anchor: definition },
                    }
                  : parent,
                definition
                  ? options
                  : {
                      ...options,
                      selection: { kind: "file", path: target.path },
                    },
                identity,
                target.focus,
              );
            }}
            theme={
              theme +
              (palette.name === "Custom" ? writePalette(palette.custom) : "")
            }
            visible={comparing}
            earlierAddress={readCompareAddress}
            pairedHistory={pairedHistory}
          />
        </div>
      </div>
      <div hidden={comparing} className="shell-host">
        {overview && worker.current && (
          <div
            className="shell-host"
            hidden={parked}
            inert={busy || Boolean(problem)}
          >
            {activeSection === "Structure" && (
              <DiscussionBar
                locale={locale}
                identity={snapshotIdentity}
                example={base.current === exampleInput.bundleUrl}
                focus={initialNavigation?.focus}
                open={({ file, line }) => {
                  const slash = file.lastIndexOf("/");
                  void openMapSelection(
                    {
                      kind: "directory",
                      path: slash < 0 ? "." : file.slice(0, slash),
                    },
                    {
                      selection: { kind: "file", path: file },
                      panel: "source",
                    },
                    undefined,
                    { file, line: line - 1 },
                  );
                }}
              />
            )}
            <SummaryAccessContext.Provider value={summaryAccess}>
              <Snapshot
                key={navigationRevision}
                overview={overview}
                Summary={Dashboard}
                send={worker.current.send}
                initial={initialNavigation}
                onNavigate={navigate}
                onTestFilesAvailable={setTestFilesAvailable}
                openMap={openMap}
                cachedSource={cachedSource}
                sourceFolder={sourceFolder}
                hasOriginals={hasOriginals}
                snapshotIdentity={snapshotIdentity}
                policy={policy}
                wrapSource={wrapSource}
                mapDirection={mapDirection}
                toggleDirection={toggleDirection}
                action={action}
                showCounts={counts}
                alwaysMapLabels={alwaysMapLabels}
                theme={summaryTheme}
              />
            </SummaryAccessContext.Provider>
          </div>
        )}
        {(!overview || parked || busy || problem) && (
          <div
            className={overview && !parked ? "shell-replacement" : "shell-host"}
          >
            <SnapshotOpen
              copy={copy}
              files={showFiles}
              folder={showFolder}
              openUrl={() => showOverlay("url")}
              openExample={openExample}
              recents={recentEntries.map((entry) => ({
                label: entry.label,
                detail:
                  entry.kind === "url"
                    ? new URL(entry.address).hostname
                    : copy.reopenLocal,
                kind: entry.kind,
                open: () => reopen(entry),
              }))}
              dragging={dragging}
              onDrag={setDragging}
              onDrop={(data) => {
                void onDrop(data);
              }}
              busy={busy}
              notice={
                problem && (
                  <div tabIndex={-1} ref={errorNotice}>
                    <ProblemNotice
                      problem={problem}
                      contextInDetails
                      description={
                        input.current &&
                        snapshotAddress(input.current) ===
                          exampleInput.bundleUrl &&
                        problem.kind === "network"
                          ? copy.exampleOffline
                          : undefined
                      }
                    />
                  </div>
                )
              }
              retry={() => {
                if (input.current === exampleInput) openExample();
                else if (input.current) void open(input.current, !parked);
                else {
                  setProblem(undefined);
                  showOverlay("url");
                }
              }}
              cancel={cancelOpen}
              retaining={Boolean(overview && !parked)}
              message={progressText}
              completed={completed}
              maximum={maximum}
            />
          </div>
        )}
      </div>
      {overlay === "command" && (
        <CommandDialog
          copy={copy}
          open
          onClose={closeOverlay}
          commands={commands}
          search={search}
          openResult={openResult}
        />
      )}
      {overlay === "url" && (
        <SnapshotUrl
          copy={copy}
          open
          onClose={closeOverlay}
          url={url}
          setUrl={setUrl}
          submit={submitUrl}
          confirmation={
            externalBookmark ? messages.externalBookmark : undefined
          }
        />
      )}
      {overlay === "settings" && (
        <Settings
          copy={copy}
          open
          onClose={closeOverlay}
          palette={palette}
          setPalette={setPalette}
          language={language}
          setLanguage={changeLanguage}
          direction={mapDirection}
          setDirection={changeDirection}
          counts={counts}
          setCounts={setCounts}
          alwaysMapLabels={alwaysMapLabels}
          setAlwaysMapLabels={setAlwaysMapLabels}
          restore={() => {
            setPalette(defaultPalette);
            setCounts(true);
            setAlwaysMapLabels(false);
            changeLanguage();
            changeDirection("down");
          }}
        />
      )}
    </ViewerShell>
  );
}

function makeSnapshotWorker() {
  return new Worker(new URL("../data/worker.ts", import.meta.url), {
    type: "module",
  });
}
