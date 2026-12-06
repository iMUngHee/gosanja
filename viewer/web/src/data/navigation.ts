import type {
  Location,
  MapKey,
  MapScope,
  MapSelectionKey,
  MapRequest,
  Route,
  StructureRole,
  StructureScope,
  Row,
  View,
} from "../../bindings/gosanja_web.js";
import type { SnapshotInput } from "./input.ts";

export type StructureBookmark = {
  scope: StructureScope;
  groups: string[];
  edge?: { from: string; to: string };
  site?: number;
  role?: StructureRole;
};

export const structureRoles = [
  "roleless",
  "import",
  "write",
  "read",
  "render",
  "generated",
  "test",
  "forward-definition",
  "unknown",
] as const satisfies readonly StructureRole[];

export type MapDirection = "down" | "right";

export const mapRoles = [
  "import",
  "write",
  "read",
  "render",
  "generated",
  "test",
  "forward-definition",
  "unknown",
] as const satisfies NonNullable<MapRequest["roles"]>;

export type MapBookmark = {
  scope: MapScope;
  selection?: MapSelectionKey;
  expanded?: MapKey[];
  roles?: NonNullable<MapRequest["roles"]>;
  minimum?: number;
  panel?: "source" | "definitions" | "outgoing" | "incoming" | "gaps";
};

export type MapOpenOptions = Omit<MapBookmark, "scope"> & {
  hideTests?: boolean;
  snapshot?: SnapshotInput;
};

export type OpenMap = (
  scope: MapScope,
  options?: MapOpenOptions,
) => Promise<boolean>;

export type Navigation = {
  section: "Overview" | "Structure" | "Confidence";
  directory: string;
  route: Route;
  offset: number;
  focus?: Location;
  owner?: Extract<Route, { kind: "entity" | "external" }>;
  parent?: { route: Route; offset: number; focus?: Location };
  site?: {
    route: Extract<Route, { kind: "sites" | "related-sites" }>;
    offset: number;
    total: number;
  };
  hideTests?: boolean;
  target?: string;
  structure?: StructureBookmark;
  map?: MapBookmark;
};

export const navigationLimit = 8192;

export const sections = [
  "Overview",
  "Structure",
  "Cycles",
  "Rules",
  "Confidence",
  "Compare",
] as const;
export type Section = (typeof sections)[number];

export type DashboardProps = {
  overview: View;
  rows: Row[];
  offset: number;
  previous: boolean;
  page: (forward: boolean) => void;
  openItem: (row: Row) => void;
  openStructure: () => void;
  openConfidence: () => void;
  openMap: OpenMap;
};
