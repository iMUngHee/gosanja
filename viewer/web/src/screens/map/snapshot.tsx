import type { Problem } from "../../data/input.js";
import { useDisplay } from "../../i18n/display-text.js";
import type { ComponentType } from "react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { RefObject } from "react";
import { CompoundWorkspace } from "./compound-workspace.tsx";
import type {
  Location,
  MapCycleRow,
  PolicyState,
  Route,
  Row,
  View,
} from "../../../bindings/gosanja_web.js";
import type { Send } from "../../data/browser-worker.js";
import type { DashboardProps, Section } from "../../data/navigation.js";
import { Confidence } from "../../panels/confidence.js";
import { Details, EvidenceNav, PathLabel } from "../../panels/details.js";
import type { Screen, SitePosition } from "../../panels/details.js";
import { problemFrom } from "../../data/input.js";
import { ProblemNotice } from "../../panels/problem-notice.js";
import { AtlasIcon } from "../../icons/icons.js";
import { Button } from "react-aria-components";
import { SourcePane } from "../../panels/source.js";
import type { CachedSource } from "../../panels/source.js";
import type {
  MapDirection,
  Navigation,
  OpenMap,
} from "../../data/navigation.js";
import { navigationLimit } from "../../data/navigation.js";

const rootFiles: Route = { kind: "files", directory: "" };
const allGaps: Route = { kind: "gaps", file: undefined, entity: undefined };
const lookups: [
  "files" | "targets" | "entities" | "externals" | "gaps",
  Route,
][] = [
  ["files", rootFiles],
  ["targets", { kind: "targets" }],
  ["entities", { kind: "entities", parent: undefined }],
  ["externals", { kind: "externals" }],
  ["gaps", allGaps],
];

type Pane = "Tree" | "Map" | "Summary" | "Details";
type StructureDrawer = "tree" | "outside" | "properties" | "details";
type Directory = { path: string; offset: number; previous: number[] };
const projectRoot: Directory = { path: "", offset: 0, previous: [] };
export type WorkspaceAction =
  | {
      id: number;
      kind:
        | "explorer"
        | "reader"
        | "tests"
        | "gaps"
        | "zoom-in"
        | "zoom-out"
        | "fit"
        | "clear"
        | "up"
        | "next-site"
        | "previous-site"
        | "find"
        | "line";
    }
  | { id: number; kind: "result"; row: Row };

export function Snapshot({
  overview,
  Summary,
  send,
  initial,
  onNavigate,
  onTestFilesAvailable,
  openMap,
  cachedSource,
  sourceFolder,
  hasOriginals,
  snapshotIdentity,
  policy,
  wrapSource,
  mapDirection,
  toggleDirection,
  action,
  showCounts,
  alwaysMapLabels,
  theme,
}: {
  overview: View;
  Summary: ComponentType<DashboardProps>;
  send: Send;
  initial?: Navigation;
  onNavigate: (navigation: Navigation, replace?: boolean) => void;
  onTestFilesAvailable: (available: boolean) => void;
  openMap: OpenMap;
  cachedSource: RefObject<CachedSource | undefined>;
  sourceFolder: RefObject<ReadonlyMap<string, File> | undefined>;
  hasOriginals: boolean;
  snapshotIdentity?: string;
  policy?: PolicyState;
  wrapSource: RefObject<boolean>;
  mapDirection: MapDirection;
  toggleDirection: () => void;
  action?: WorkspaceAction;
  showCounts: boolean;
  alwaysMapLabels: boolean;
  theme: string;
}) {
  const { messages, text } = useDisplay();
  const [section, setSection] = useState<Section>(
    initial?.section ?? "Structure",
  );
  const [pane, setPane] = useState<Pane>(
    initial?.route.kind === "entity" && !initial.focus
      ? "Details"
      : initial?.section === "Structure" &&
          !initial.target &&
          !initial.focus &&
          initial.route.kind === "files"
        ? "Map"
        : "Summary",
  );
  const [drawer, setDrawer] = useState(
    initial?.section === "Overview" && initial.route.kind !== "files",
  );
  const [structureDrawer, setStructureDrawer] = useState<
    StructureDrawer | undefined
  >(() => {
    if (initial?.section !== "Structure" || initial.target) return;
    if (initial.structure?.edge) return "properties";
    if (
      initial.route.kind !== "files" &&
      (initial.route.kind !== "file" || initial.offset)
    )
      return "details";
  });
  const [sourceOpen, setSourceOpen] = useState(
    initial?.section === "Structure" &&
      (initial.route.kind === "file" ||
        !!initial.focus ||
        (initial.route.kind === "relationships" &&
          initial.parent?.route.kind === "entity" &&
          !!initial.parent.focus)),
  );
  const [directory, setDirectory] = useState<Directory>({
    ...projectRoot,
    path: initial?.directory ?? "",
  });
  const [tree, setTree] = useState<View | undefined>(overview);
  const [treeProblem, setTreeProblem] = useState<Problem>();
  const [treePending, setTreePending] = useState(false);
  const [screen, setScreen] = useState<Screen>({
    route: initial?.route ?? rootFiles,
    offset: initial?.offset ?? 0,
    focus: initial?.focus,
    owner: initial?.owner,
    parent: initial?.parent,
    site: initial?.site,
    previous: [],
  });
  const [view, setView] = useState<View>();
  const [ownerView, setOwnerView] = useState<{ route: Route; view: View }>();
  const [attached, setAttached] = useState<CachedSource>();
  const [folderRevision, setFolderRevision] = useState(0);
  const [previews, setPreviews] = useState(
    new Map<string, Map<number, string>>(),
  );
  const [problem, setProblem] = useState<Problem>();
  const [target, setTarget] = useState(initial?.target);
  const [structure, setStructure] = useState(initial?.structure);
  const [hideTests, setHideTests] = useState(initial?.hideTests ?? false);
  const [cycles, setCycles] = useState<MapCycleRow[]>([]);
  const [hidden, setHidden] = useState<number | undefined>(0);
  const [hiddenPending, setHiddenPending] = useState(false);
  const [bookmarkTooLong, setBookmarkTooLong] = useState(false);
  const [sitePending, setSitePending] = useState(false);
  const [siteProblem, setSiteProblem] = useState<Problem>();
  const [siteFilterNotice, setSiteFilterNotice] = useState(false);
  const trail = useRef<
    {
      screen: Screen;
      directory: Directory;
      section: Section;
      pane: Pane;
      drawer: boolean;
      pageLength: number;
      sourceOpen: boolean;
      focusId?: string;
    }[]
  >([]);
  const siteGeneration = useRef(0);
  const restore = useRef<string | undefined>(undefined);
  const heading = useRef<HTMLHeadingElement>(null);
  const workspace = useRef<HTMLElement>(null);
  const focusDetail = useRef(false);
  const replaceNavigation = useRef(true);
  const owner =
    screen.owner ??
    (screen.route.kind === "relationships" ||
    screen.route.kind === "related-sites"
      ? { kind: "entity" as const, key: screen.route.key }
      : undefined);
  const ownerIdentity = JSON.stringify(owner);
  const sourceFocus =
    screen.focus ??
    (screen.route.kind === "relationships" &&
    screen.parent?.route.kind === "entity"
      ? screen.parent.focus
      : undefined) ??
    (screen.route.kind === "entity"
      ? view?.rows.find((row) => row.location?.kind === "definition")?.location
      : ownerIdentity === JSON.stringify(ownerView?.route)
        ? ownerView?.view.rows.find(
            (row) => row.location?.kind === "definition",
          )?.location
        : undefined);
  const openFile =
    sourceFocus?.file ??
    (screen.route.kind === "file" ? screen.route.path : undefined);
  const sourceVisible = !!openFile && (!!target || sourceOpen);
  const entityFile = view?.facts.find(
    (fact) => fact.label.id === "file",
  )?.value;
  const selectedFile =
    openFile ??
    (screen.route.kind === "entity"
      ? (screen.focus?.file ??
        (typeof entityFile === "string" ? entityFile : undefined))
      : undefined);
  const siteList =
    screen.route.kind === "sites" || screen.route.kind === "related-sites";
  const parentRoute =
    screen.parent?.route ??
    (screen.route.kind === "related-sites"
      ? {
          kind: "relationships" as const,
          key: screen.route.key,
          incoming: screen.route.incoming,
        }
      : owner) ??
    (screen.route.kind === "files"
      ? screen.route.directory
        ? {
            kind: "files" as const,
            directory: screen.route.directory.split("/").slice(0, -1).join("/"),
          }
        : undefined
      : screen.route.kind === "entity" && openFile
        ? { kind: "file" as const, path: openFile }
        : { kind: "files" as const, directory: directory.path });

  useLayoutEffect(() => workspace.current?.focus(), []);

  useEffect(() => {
    if (section !== "Overview") return;
    let current = true;
    setCycles([]);
    void send({
      kind: "map",
      query: {
        scope: { kind: "snapshot" },
        hide_tests: hideTests,
        action: { kind: "cycles", offset: 0 },
      },
    })
      .then((reply) => {
        if (current && reply.kind === "map" && reply.result.kind === "cycles")
          setCycles(reply.result.rows);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [section, hideTests, send]);

  function navigationFor(): Navigation | undefined {
    if (
      section === "Overview" ||
      section === "Structure" ||
      section === "Confidence"
    )
      return {
        section,
        directory: directory.path,
        route: section === "Overview" && !drawer ? rootFiles : screen.route,
        offset: screen.offset,
        focus: screen.focus,
        owner: screen.owner,
        parent: screen.parent,
        site: screen.site,
        hideTests,
        target,
        structure,
      };
  }

  useLayoutEffect(() => {
    if (section === "Structure" && !target) return;
    const entry = navigationFor();
    if (entry) onNavigate(entry, replaceNavigation.current);
    replaceNavigation.current = false;
  }, [
    section,
    directory.path,
    screen,
    hideTests,
    target,
    drawer,
    structure,
    onNavigate,
  ]);

  useEffect(() => {
    if (!owner) return;
    let current = true;
    void send({
      kind: "query",
      query: { route: owner, offset: 0, target, hide_tests: hideTests },
    })
      .then((reply) => {
        if (current && reply.kind === "result")
          setOwnerView({ route: owner, view: reply.view });
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [ownerIdentity, send, target, hideTests]);

  useEffect(() => {
    if (
      !siteList ||
      !view?.total ||
      !view.rows.length ||
      (screen.route.kind !== "related-sites" && screen.route.kind !== "sites")
    )
      return;
    const savedIndex = (screen.site?.offset ?? screen.offset) - screen.offset;
    const index =
      savedIndex >= 0 && savedIndex < view.rows.length ? savedIndex : 0;
    const selected = view.rows[index];
    const relationship =
      typeof selected.detail === "string" ? selected.detail : undefined;
    if (
      screen.site?.total === view.total &&
      screen.site.offset === screen.offset + index &&
      JSON.stringify(screen.focus) === JSON.stringify(selected.location) &&
      screen.relationship === relationship
    )
      return;
    setScreen({
      ...screen,
      focus: selected.location,
      relationship,
      site: {
        route: screen.route,
        offset: screen.offset + index,
        total: view.total,
        unavailable: !selected.location,
      },
    });
  }, [view, screen, siteList]);

  useEffect(() => {
    setPreviews(new Map());
    if (!siteList || !view || !sourceFolder.current) return;
    const folder = sourceFolder.current;
    const linesByFile = new Map<string, Set<number>>();
    for (const row of view.rows) {
      if (!row.location) continue;
      const { file, line } = row.location;
      if (file === attached?.path || !folder.has(file)) continue;
      const lines = linesByFile.get(file);
      if (lines) lines.add(line);
      else linesByFile.set(file, new Set([line]));
    }
    let current = true;
    void (async () => {
      for (const [path, recorded] of linesByFile) {
        const file = folder.get(path);
        if (!current || !file) return;
        const lines = [...recorded];
        try {
          const reply = await send({ kind: "source-lines", path, file, lines });
          if (current && reply.kind === "source-lines") {
            const values = new Map(
              lines.map((line, index) => [line, reply.snippets[index]]),
            );
            setPreviews((previous) => new Map(previous).set(path, values));
          }
        } catch {
          // The independently verified snippet is optional for this row.
        }
      }
    })();
    return () => {
      current = false;
    };
  }, [siteList, view, folderRevision, attached, send]);

  useEffect(() => {
    if (section !== "Overview" && !target) return;
    let current = true;
    setTreeProblem(undefined);
    if (!directory.path && !directory.offset && !hideTests && !target) {
      setTree(overview);
      setTreePending(false);
      return;
    }
    setTreePending(true);
    void send({
      kind: "query",
      query: {
        route:
          section === "Overview"
            ? { kind: "overview" }
            : { kind: "files", directory: directory.path },
        offset: directory.offset,
        target,
        hide_tests: hideTests,
      },
    })
      .then((reply) => {
        if (current && reply.kind === "result") setTree(reply.view);
      })
      .catch((error: unknown) => {
        if (current) setTreeProblem(problemFrom(error, "fileTreeFailed"));
      })
      .finally(() => {
        if (current) setTreePending(false);
      });
    return () => {
      current = false;
    };
  }, [section, directory, hideTests, target, send, overview]);

  useEffect(() => {
    if (section !== "Structure" && !drawer && section !== "Confidence") return;
    let current = true;
    setProblem(undefined);
    setView(undefined);
    void send({
      kind: "query",
      query: {
        route: screen.route,
        offset: screen.offset,
        hide_tests: hideTests,
        target,
      },
    })
      .then((reply) => {
        if (current && reply.kind === "result") setView(reply.view);
      })
      .catch((error: unknown) => {
        if (current) setProblem(problemFrom(error, "selectionFailed"));
      });
    return () => {
      current = false;
    };
  }, [screen.route, screen.offset, send, target, hideTests, section, drawer]);

  useEffect(() => {
    let current = true;
    if (!hideTests) {
      setHidden(0);
      setHiddenPending(false);
      return;
    }
    setHiddenPending(true);
    void send({
      kind: "query",
      query: {
        route: { kind: "flat-files" },
        offset: 0,
        hide_tests: true,
        target: undefined,
      },
    })
      .then((reply) => {
        if (current && reply.kind === "result") setHidden(reply.view.excluded);
      })
      .catch(() => {
        if (current) setHidden(undefined);
      })
      .finally(() => {
        if (current) setHiddenPending(false);
      });
    return () => {
      current = false;
    };
  }, [hideTests, send]);

  useLayoutEffect(() => {
    if (!focusDetail.current) return;
    const saved = restore.current && document.getElementById(restore.current);
    if (!saved && !view) return;
    if (saved && saved.offsetParent === null) {
      const panel = saved.closest(".panel");
      if (
        !target &&
        section === "Structure" &&
        panel?.classList.contains("tree-panel") &&
        structureDrawer !== "tree"
      ) {
        setStructureDrawer("tree");
        return;
      }
      if (panel?.classList.contains("detail-panel") && pane !== "Details") {
        setPane("Details");
        return;
      }
      if (
        target &&
        panel?.classList.contains("tree-panel") &&
        pane !== "Tree"
      ) {
        setPane("Tree");
        return;
      }
    }
    focusDetail.current = false;
    restore.current = undefined;
    if (saved) saved.focus();
    else heading.current?.focus();
  }, [view, tree, section, pane, target, structureDrawer]);

  useEffect(() => {
    if (!selectedFile || section !== "Structure") return;
    const slash = selectedFile.lastIndexOf("/");
    const parent = slash < 0 ? "" : selectedFile.slice(0, slash);
    setDirectory((previous) =>
      previous.path === parent
        ? previous
        : { path: parent, offset: 0, previous: [] },
    );
  }, [selectedFile, section]);

  function resetSite() {
    siteGeneration.current++;
    setSitePending(false);
    setSiteProblem(undefined);
    setSiteFilterNotice(false);
  }

  function choose(next: Section) {
    resetSite();
    setSection(next);
    setDrawer(false);
    trail.current = [];
    setView(undefined);
    if (next === "Overview") {
      setDirectory(projectRoot);
    } else if (next === "Structure") {
      setPane(target ? "Summary" : "Map");
      setStructureDrawer(undefined);
      setSourceOpen(false);
      setScreen({
        route: { kind: "files", directory: directory.path },
        offset: 0,
        previous: [],
      });
    } else if (next === "Confidence") {
      setScreen({ route: allGaps, offset: 0, previous: [] });
    }
  }

  function go(
    route: Route,
    location?: Location,
    site?: SitePosition,
    relationship?: string,
    offset = 0,
  ) {
    navigate({
      route,
      offset,
      previous: [],
      focus: location,
      site,
      relationship,
      owner:
        route.kind === "relationships" ||
        route.kind === "related-sites" ||
        route.kind === "sites"
          ? screen.route.kind === "entity" || screen.route.kind === "external"
            ? screen.route
            : owner
          : undefined,
      parent:
        site && siteList
          ? screen.parent
          : { route: screen.route, offset: screen.offset, focus: screen.focus },
    });
  }

  function navigate(next: Screen, keepPane = false) {
    trail.current.push({
      screen,
      directory,
      section,
      pane,
      drawer,
      pageLength: view?.rows.length ?? 0,
      sourceOpen,
      focusId: document.activeElement?.id || undefined,
    });
    show(next, keepPane);
  }

  function show(next: Screen, keepPane = false) {
    resetSite();
    if (
      next.owner &&
      view &&
      JSON.stringify(next.owner) === JSON.stringify(screen.route)
    ) {
      setOwnerView({ route: next.owner, view });
    }
    if (next.route !== screen.route || next.offset !== screen.offset)
      setView(undefined);
    setScreen(next);
    const path =
      next.focus?.file ??
      (next.route.kind === "file" ? next.route.path : undefined);
    if (path) {
      const slash = path.lastIndexOf("/");
      setDirectory({
        path: slash < 0 ? "" : path.slice(0, slash),
        offset: 0,
        previous: [],
      });
      setSection("Structure");
      setDrawer(false);
      setSourceOpen(true);
    } else if (section === "Overview") setDrawer(true);
    if (!keepPane) {
      setPane(path ? "Summary" : "Details");
      focusDetail.current = true;
      if (
        !target &&
        (path || section === "Structure") &&
        next.route.kind !== "file" &&
        next.route.kind !== "files"
      )
        setStructureDrawer("details");
    }
  }

  function back() {
    if (!parentRoute) return;
    const entry = trail.current.pop();
    restore.current = entry?.focusId;
    const parent = screen.parent;
    show({
      route: parentRoute,
      offset: parent?.offset ?? 0,
      focus: parent?.focus,
      owner:
        parentRoute.kind === "relationships" ||
        parentRoute.kind === "related-sites"
          ? owner
          : undefined,
      parent: entry?.screen.parent,
      previous: [],
    });
    setSourceOpen(
      entry?.sourceOpen ?? (!!parent?.focus || parentRoute.kind === "file"),
    );
    if (parentRoute.kind === "files") {
      setDirectory({ path: parentRoute.directory, offset: 0, previous: [] });
      setPane("Summary");
    }
  }

  function folder(path: string) {
    const scope = {
      scope: { kind: "directory" as const, path },
      groups: structure?.groups ?? [],
      role: structure?.role,
    };
    const route = { kind: "files" as const, directory: path };
    if (
      !acceptBookmark({
        structure: scope,
        directory: path,
        route,
        offset: 0,
        focus: undefined,
        parent: {
          route: screen.route,
          offset: screen.offset,
          focus: screen.focus,
        },
      })
    )
      return;
    setDirectory({ path, offset: 0, previous: [] });
    setStructure(scope);
    go(route);
    setPane(target ? "Summary" : "Map");
  }

  function acceptBookmark(changes: Partial<Navigation>) {
    const current = navigationFor();
    const accepted =
      !!current &&
      JSON.stringify({ ...current, ...changes }).length < navigationLimit;
    setBookmarkTooLong(!accepted);
    return accepted;
  }

  function openStructureSource(
    location: Location | { file: string },
    intent: "site" | "neighbor" | "open" = "open",
  ) {
    const current = structure ?? {
      scope: { kind: "directory" as const, path: directory.path },
      groups: [],
    };
    const next: Screen = {
      route:
        intent === "neighbor" && screen.route.kind === "entity"
          ? screen.route
          : { kind: "file", path: location.file },
      offset: 0,
      previous: [],
      focus: "line" in location ? location : undefined,
      parent: {
        route: screen.route,
        offset: screen.offset,
        focus: screen.focus,
      },
    };
    if (
      !acceptBookmark({
        section: "Structure",
        directory: location.file.slice(
          0,
          Math.max(0, location.file.lastIndexOf("/")),
        ),
        structure: current,
        route: next.route,
        offset: next.offset,
        focus: next.focus,
        parent: next.parent,
        owner: undefined,
        site: undefined,
      })
    )
      return;
    replaceNavigation.current = intent === "site";
    setStructure(current);
    navigate(next, true);
  }

  function showRow(row: Row) {
    if (row.target) {
      setTarget(row.target);
      setDirectory(projectRoot);
      go(rootFiles);
      setPane("Summary");
    } else if (row.route) {
      if (section === "Structure" && row.route.kind === "files")
        folder(row.route.directory);
      else
        go(
          row.route,
          row.route.kind === "file" || row.route.kind === "entity"
            ? row.location
            : undefined,
          undefined,
          row.route.kind === "sites" || row.route.kind === "related-sites"
            ? text(row.label)
            : undefined,
          row.offset ?? 0,
        );
    } else if (row.location) {
      const index = view?.rows.indexOf(row) ?? -1;
      const site =
        (screen.route.kind === "sites" ||
          screen.route.kind === "related-sites") &&
        index >= 0 &&
        view?.total !== undefined
          ? {
              route: screen.route,
              offset: screen.offset + index,
              total: view.total,
            }
          : undefined;
      go(
        site
          ? site.route
          : screen.route.kind === "entity" && row.location.kind === "definition"
            ? screen.route
            : { kind: "file", path: row.location.file },
        row.location,
        site,
        site
          ? typeof row.detail === "string"
            ? row.detail
            : screen.relationship
          : undefined,
        site ? screen.offset : 0,
      );
    }
  }

  async function stepSite(direction: -1 | 1) {
    const site = screen.site;
    if (!site || sitePending) return;
    const offset = site.offset + direction;
    if (offset < 0 || offset >= site.total) return;
    const generation = ++siteGeneration.current;
    setSitePending(true);
    try {
      const reply = await send({
        kind: "query",
        query: {
          route: site.route,
          offset,
          target,
          hide_tests: hideTests,
        },
      });
      if (generation !== siteGeneration.current || reply.kind !== "result")
        return;
      const focus = reply.view.rows[0]?.location;
      const caption = reply.view.rows[0]?.detail;
      const withinPage = offset - screen.offset;
      const visibleInList =
        withinPage >= 0 && withinPage < (view?.rows.length ?? 0);
      const next: Screen = {
        ...screen,
        route: site.route,
        focus,
        offset: visibleInList ? screen.offset : offset,
        previous: [],
        relationship:
          typeof caption === "string" ? caption : screen.relationship,
        site: { ...site, offset, unavailable: !focus },
      };
      const list = trail.current.at(-1);
      if (list && list.screen.route === site.route) {
        const withinOriginalPage = offset - list.screen.offset;
        if (withinOriginalPage >= 0 && withinOriginalPage < list.pageLength) {
          list.focusId = "row-" + withinOriginalPage;
        } else {
          list.screen = { ...list.screen, offset, previous: [] };
          list.focusId = "row-0";
        }
      }
      if (next.offset !== screen.offset) setView(reply.view);
      if (!focus || !openFile) {
        restore.current = direction < 0 ? "site-previous" : "site-next";
        focusDetail.current = true;
      }
      setScreen(next);
      setSitePending(false);
    } catch (error) {
      if (generation === siteGeneration.current) {
        setSiteProblem(problemFrom(error, "relationshipSiteFailed"));
        setSitePending(false);
      }
    }
  }

  function detailsPage(forward: boolean) {
    if (forward && view?.next === undefined) return;
    const offset = forward
      ? view!.next!
      : (screen.previous.at(-1) ?? view?.previous ?? 0);
    const previous = forward
      ? [...screen.previous, screen.offset]
      : screen.previous.slice(0, -1);
    setView(undefined);
    setScreen({ ...screen, offset, previous });
    focusDetail.current = true;
  }

  function treePage(forward: boolean) {
    if (forward && tree?.next === undefined) return;
    const offset = forward ? tree!.next! : (directory.previous.at(-1) ?? 0);
    const previous = forward
      ? [...directory.previous, directory.offset]
      : directory.previous.slice(0, -1);
    setDirectory({ path: directory.path, offset, previous });
  }

  function closeDrawer() {
    setDrawer(false);
    const saved = trail.current[0]?.focusId;
    trail.current = [];
    if (saved) document.getElementById(saved)?.focus();
  }

  function toggleTests() {
    resetSite();
    const hiding = !hideTests;
    setHiddenPending(hiding);
    if (!hiding) setHidden(0);
    if (structure?.edge && structure.site !== undefined) {
      setStructure({ ...structure, site: undefined });
    }
    setHideTests(hiding);
    setDirectory({ ...directory, offset: 0, previous: [] });
    if (screen.site) {
      setSiteFilterNotice(true);
      setPane("Details");
      setScreen({
        route: screen.site.route,
        offset: 0,
        previous: [],
      });
    } else setScreen({ ...screen, offset: 0, previous: [] });
  }

  useEffect(() => {
    if (
      !action ||
      action.kind === "clear" ||
      (section === "Structure" && !target)
    )
      return;
    switch (action.kind) {
      case "explorer":
        if (section === "Structure") {
          if (target)
            setPane((previous) => (previous === "Tree" ? "Summary" : "Tree"));
          else
            setStructureDrawer((previous) =>
              previous === "tree" ? undefined : "tree",
            );
        }
        break;
      case "reader":
        if (openFile) setSourceOpen((previous) => !previous);
        break;
      case "gaps":
        choose("Confidence");
        go(allGaps);
        break;
      case "result": {
        const path =
          action.row.location?.file ??
          (action.row.route?.kind === "file"
            ? action.row.route.path
            : undefined);
        if (!path) {
          showRow(action.row);
          break;
        }
        const parent = path.slice(0, Math.max(0, path.lastIndexOf("/")));
        if (action.row.route?.kind === "entity" && action.row.location) {
          go(action.row.route, action.row.location);
        } else {
          openStructureSource(action.row.location ?? { file: path });
        }
        setDirectory({ path: parent, offset: 0, previous: [] });
        setStructure({
          scope: { kind: "directory", path: parent },
          groups: structure?.groups ?? [],
        });
        setSourceOpen(true);
        setPane("Map");
        break;
      }
      case "up":
        if (section === "Structure" && directory.path)
          folder(
            directory.path.slice(
              0,
              Math.max(0, directory.path.lastIndexOf("/")),
            ),
          );
        break;
      case "next-site":
      case "previous-site":
        if (screen.site) void stepSite(action.kind === "next-site" ? 1 : -1);
        else
          workspace.current
            ?.querySelector<HTMLButtonElement>(
              `[data-map-shortcut="${action.kind}"]`,
            )
            ?.click();
        break;
      case "find":
      case "line":
        if (openFile) {
          setSourceOpen(true);
          const selector =
            action.kind === "find"
              ? ".source-find input"
              : "[data-source-line]";
          requestAnimationFrame(() => {
            const field =
              workspace.current?.querySelector<HTMLInputElement>(selector);
            const details = field?.closest("details");
            if (details) details.open = true;
            field?.focus();
          });
        }
        break;
      default: {
        workspace.current
          ?.querySelector<HTMLButtonElement>(
            `[data-map-shortcut="${action.kind}"]`,
          )
          ?.click();
      }
    }
  }, [action]);

  const details = (
    <Details
      screen={screen}
      view={view}
      problem={
        section === "Structure" && !target && screen.route.kind === "files"
          ? undefined
          : problem
      }
      heading={heading}
      overview={overview}
      canGoBack={!!parentRoute && !sourceVisible}
      source={attached}
      previews={previews}
      sourceOpen={sourceVisible}
      sitePending={sitePending}
      siteProblem={siteProblem}
      siteFilterNotice={siteFilterNotice}
      wrapPaths={section === "Overview" || section === "Confidence"}
      go={go}
      back={back}
      rowAction={showRow}
      pageAction={detailsPage}
      stepSite={stepSite}
      close={section === "Overview" ? closeDrawer : undefined}
    />
  );

  return (
    <div className="application shell-host">
      <main
        className="app-workspace"
        aria-label={messages.sections[section]}
        ref={workspace}
        tabIndex={-1}
      >
        {(section !== "Structure" || target) && (
          <div className="shell-snapshot-filters">
            <Button
              className="shell-button"
              aria-pressed={!hideTests}
              onPress={toggleTests}
            >
              <AtlasIcon name="filter" />
              {messages.includeTests}
            </Button>
            <span
              className="hidden-count"
              role="status"
              aria-busy={hiddenPending}
            >
              {hiddenPending
                ? messages.countingHiddenFiles
                : hidden === undefined
                  ? messages.hiddenCountUnavailable
                  : messages.filesHidden(hidden)}
            </span>
          </div>
        )}
        {bookmarkTooLong && (
          <p className="bookmark-warning" role="status">
            {messages.structure.longBookmark}
          </p>
        )}
        {section === "Overview" && (
          <div
            className={
              drawer ? "dashboard-layout has-drawer" : "dashboard-layout"
            }
          >
            <div className="map-summary-bridge">
              <Summary
                overview={tree ?? overview}
                rows={tree?.rows ?? []}
                offset={directory.offset}
                previous={directory.previous.length > 0}
                page={(forward) => treePage(forward)}
                openItem={showRow}
                openStructure={() =>
                  void openMap({ kind: "snapshot" }, { hideTests })
                }
                openConfidence={() =>
                  void openMap({ kind: "snapshot" }, { panel: "gaps" })
                }
                openMap={openMap}
              />
              {!!cycles.length && (
                <nav
                  className="panel map-summary-cycles"
                  aria-label={messages.sections.Cycles}
                >
                  <strong>{messages.sections.Cycles}</strong>
                  <ul>
                    {cycles.map((cycle) => (
                      <li key={cycle.id}>
                        <button
                          type="button"
                          className="quiet"
                          onClick={() => {
                            void openMap(
                              {
                                kind: "cycle",
                                id: cycle.id,
                                parent: { kind: "snapshot" },
                              },
                              { hideTests },
                            );
                          }}
                        >
                          {cycle.directory || messages.structure.root} ·{" "}
                          {cycle.files}
                        </button>
                      </li>
                    ))}
                  </ul>
                </nav>
              )}
            </div>
            {drawer && details}
          </div>
        )}
        {section === "Structure" && !target && (
          <CompoundWorkspace
            send={send}
            initial={initial}
            onNavigate={onNavigate}
            onTestFilesAvailable={onTestFilesAvailable}
            cachedSource={cachedSource}
            sourceFolder={sourceFolder}
            hasOriginals={hasOriginals}
            snapshotIdentity={snapshotIdentity}
            policy={policy}
            openTarget={showRow}
            wrapSource={wrapSource}
            mapDirection={mapDirection}
            toggleDirection={toggleDirection}
            action={action}
            showCounts={showCounts}
            alwaysMapLabels={alwaysMapLabels}
            theme={theme}
          />
        )}
        {section === "Structure" && target && (
          <div
            className={
              "structure-layout show-" +
              pane.toLowerCase() +
              (openFile ? " source-evidence-open" : "")
            }
          >
            <nav
              className="panel"
              aria-label={messages.structurePanes}
              aria-busy={treePending}
            >
              {treeProblem && <ProblemNotice problem={treeProblem} />}
              {lookups.map(([name, route]) => (
                <button key={name} className="quiet" onClick={() => go(route)}>
                  {messages[name]}
                </button>
              ))}
              {tree && (
                <ul className="rows">
                  {tree.rows.map((row, index) => (
                    <li key={index}>
                      <button
                        className="text-button"
                        onClick={() => showRow(row)}
                      >
                        <PathLabel path={text(row.label)} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {directory.previous.length || tree?.next !== undefined ? (
                <div className="paging">
                  <button
                    className="quiet"
                    disabled={!directory.previous.length}
                    onClick={() => treePage(false)}
                  >
                    {messages.previousPaths}
                  </button>
                  <button
                    className="quiet"
                    disabled={tree?.next === undefined}
                    onClick={() => treePage(true)}
                  >
                    {messages.morePaths}
                  </button>
                </div>
              ) : null}
            </nav>
            {openFile && (
              <section className="source-panel panel">
                <EvidenceNav
                  screen={screen}
                  busy={sitePending}
                  problem={siteProblem}
                  step={stepSite}
                />
                <SourcePane
                  key={openFile}
                  path={openFile}
                  focus={sourceFocus}
                  send={send}
                  onEntity={go}
                  cachedSource={cachedSource}
                  sourceFolder={sourceFolder}
                  hasOriginals={hasOriginals}
                  wrapSource={wrapSource}
                  hideTests={hideTests}
                  onAttachment={setAttached}
                  onFolder={() => setFolderRevision((previous) => previous + 1)}
                />
              </section>
            )}
            {details}
          </div>
        )}
        {section === "Confidence" && (
          <div className="confidence-layout">
            <Confidence overview={overview} openGaps={() => go(allGaps)} />
            {details}
          </div>
        )}
      </main>
    </div>
  );
}
