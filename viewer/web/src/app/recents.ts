import {
  remoteSnapshotInput,
  snapshotAddress,
  type SnapshotInput,
} from "../data/input.ts";

export type RecentSnapshot =
  | { kind: "url"; label: string; address: string }
  | { kind: "file" | "folder"; label: string };

const storage = "gosanja-recent-snapshots";
const limit = 8;

export function recentSnapshot(
  input: SnapshotInput,
  label: string,
): RecentSnapshot {
  const address = snapshotAddress(input);
  if (address) {
    const url = new URL(address);
    return {
      kind: "url",
      label: url.pathname.split("/").filter(Boolean).at(-1) ?? label,
      address,
    };
  }
  const item = "files" in input ? input.files[0] : undefined;
  const slash = item?.path.indexOf("/") ?? -1;
  if (item && slash > 0)
    return { kind: "folder", label: item.path.slice(0, slash) };
  return { kind: "file", label: item?.file.name ?? label };
}

export function readRecents(): RecentSnapshot[] {
  try {
    const stored = localStorage.getItem(storage);
    if (!stored || stored.length > 16384) return [];
    const decoded: unknown = JSON.parse(stored);
    if (!Array.isArray(decoded)) return [];
    return decoded.slice(0, limit).flatMap((item): RecentSnapshot[] => {
      if (
        !item ||
        typeof item !== "object" ||
        !("label" in item) ||
        typeof item.label !== "string" ||
        !("kind" in item)
      )
        return [];
      if (item.kind === "file" || item.kind === "folder")
        return [{ kind: item.kind, label: item.label }];
      if (
        item.kind !== "url" ||
        !("address" in item) ||
        typeof item.address !== "string"
      )
        return [];
      try {
        const remote = remoteSnapshotInput(item.address, item.address);
        const address = snapshotAddress(remote);
        return address ? [{ kind: "url", label: item.label, address }] : [];
      } catch {
        return [];
      }
    });
  } catch {
    return [];
  }
}

export function saveRecent(
  entry: RecentSnapshot,
  recents: readonly RecentSnapshot[],
) {
  const same = (other: RecentSnapshot) =>
    other.kind === "url" && entry.kind === "url"
      ? other.address === entry.address
      : other.kind === entry.kind && other.label === entry.label;
  return [entry, ...recents.filter((other) => !same(other))].slice(0, limit);
}

export function persistRecents(entries: readonly RecentSnapshot[]) {
  try {
    localStorage.setItem(storage, JSON.stringify(entries));
  } catch {
    // The list still works for the current session when storage is unavailable.
  }
}
