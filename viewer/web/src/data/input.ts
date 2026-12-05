import type {
  Admission,
  LimitName,
  Problem as ModelProblem,
} from "../../bindings/gosanja_web.js";

export type NoticeLabel =
  | "directFolder"
  | "dropFailed"
  | "dropOneFolder"
  | "duplicateFile"
  | "fileTreeFailed"
  | "fixedLimits"
  | "incompleteTable"
  | "invalidUrl"
  | "missingFile"
  | "oneBundle"
  | "readUrlFailed"
  | "relationshipSiteFailed"
  | "requestCancelled"
  | "requestFailed"
  | "savedUrlFailed"
  | "selectionFailed"
  | "snapshotFailed"
  | "snapshotRequired"
  | "sourceOpenFailed"
  | "unreadableResponse"
  | "urlQuery"
  | "workerFailed"
  | "workerTransferFailed"
  | "workerUnreadable";

export type Problem = Omit<ModelProblem, "message"> & {
  message:
    | ModelProblem["message"]
    | { label: NoticeLabel }
    | { label: "hostStatus"; status: number }
    | { label: "sourceMissingFromFolder"; count: number; path: string };
};

export type LocalFile = { path: string; file: File };
export type Input = { files: LocalFile[] } | { base: string };

export function localFiles(files: Iterable<File>): LocalFile[] {
  return Array.from(files, (file) => ({
    path: file.webkitRelativePath || file.name,
    file,
  }));
}

export function bundleFiles(
  files: LocalFile[],
  expected: readonly string[],
  withSources = false,
) {
  const byName = new Map<string, File>();
  let root: string | undefined;
  for (const { path, file } of files) {
    const parts = path.split("/");
    const name = parts.pop()!;
    const directory = parts.join("/");
    if (
      parts.length > 1 ||
      parts.some((part) => !part || part === "." || part === "..") ||
      (root !== undefined && root !== directory)
    ) {
      throw {
        kind: "mixed-root",
        message: { label: "oneBundle" },
        file: name,
      } satisfies Problem;
    }
    root = directory;
    if (
      !expected.includes(name) &&
      !(
        withSources &&
        (name === "sources.json" || /^source-[0-9a-f]{64}$/.test(name))
      )
    )
      continue;
    if (byName.has(name)) {
      throw {
        kind: "duplicate-file",
        message: { label: "duplicateFile" },
        file: name,
      } satisfies Problem;
    }
    byName.set(name, file);
  }
  for (const file of expected) {
    if (!byName.has(file)) {
      throw {
        kind: "missing-file",
        message: { label: "missingFile" },
        file,
      } satisfies Problem;
    }
  }
  return byName;
}

export async function droppedFiles(
  transfer: DataTransfer,
): Promise<LocalFile[]> {
  const entries = Array.from(transfer.items, (item) =>
    item.webkitGetAsEntry?.(),
  ).filter((entry) => entry != null);
  if (!entries.some((entry) => entry.isDirectory))
    return localFiles(transfer.files);
  if (entries.length !== 1) {
    throw {
      kind: "mixed-root",
      message: { label: "dropOneFolder" },
    } satisfies Problem;
  }
  const directory = entries[0] as FileSystemDirectoryEntry;
  const reader = directory.createReader();
  const result: LocalFile[] = [];
  for (;;) {
    const batch = await new Promise<FileSystemEntry[]>((resolve, reject) =>
      reader.readEntries(resolve, reject),
    );
    if (batch.length === 0) return result;
    for (const entry of batch) {
      if (!entry.isFile) {
        throw {
          kind: "nested-folder",
          message: { label: "directFolder" },
          file: entry.name,
        } satisfies Problem;
      }
      const file = await new Promise<File>((resolve, reject) =>
        (entry as FileSystemFileEntry).file(resolve, reject),
      );
      result.push({ path: directory.name + "/" + file.name, file });
    }
  }
}

export function baseUrl(value: string, origin: string): URL {
  const problem: Problem = {
    kind: "url",
    message: { label: "invalidUrl" },
  };
  if (!value.trim()) throw problem;
  let url: URL;
  try {
    url = new URL(value, origin);
  } catch {
    throw problem;
  }
  const localHttp =
    url.protocol === "http:" &&
    ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname);
  if (
    !(url.protocol === "https:" || localHttp) ||
    url.username ||
    url.password ||
    url.href.includes("#")
  )
    throw problem;
  if (url.href.includes("?")) {
    throw {
      kind: "url-query",
      message: { label: "urlQuery" },
    } satisfies Problem;
  }
  if (!url.pathname.endsWith("/")) url.pathname += "/";
  return url;
}

export function autoOpenSnapshot(value: string, base: string, origin: string) {
  const url = baseUrl(value, base);
  return url.origin === origin ? url.href : undefined;
}

export function sourceFolderFiles(
  files: Iterable<File>,
): ReadonlyMap<string, File> {
  const paths = new Map<string, File>();
  for (const file of files) {
    const relative = file.webkitRelativePath;
    const slash = relative.indexOf("/");
    if (slash > 0) paths.set(relative.slice(slash + 1), file);
  }
  return paths;
}

export function beyondLimit(
  file: string,
  name: LimitName,
  maximum: number,
  observed: number,
  atLeast = false,
): Problem {
  return {
    kind: "limit",
    message: { label: "fixedLimits" },
    file,
    limit: {
      name,
      maximum: String(maximum),
      observed: String(observed),
      excess: String(observed - maximum),
      at_least: atLeast,
    },
  };
}

export type ReadMember = { size: number; read: () => Promise<Uint8Array> };

export async function readSnapshot(
  input: Input,
  limits: Admission,
  ingest: (name: string, bytes: Uint8Array) => void,
  progress: (name: string, index: number, count: number, size: number) => void,
  member?: (name: string) => ReadMember | undefined,
) {
  const byName =
    !member && "files" in input
      ? bundleFiles(input.files, limits.files)
      : undefined;
  let total = 0;
  for (const [index, name] of limits.files.entries()) {
    progress(name, index, limits.files.length, total);
    const enforce = (length: number, atLeast = false) => {
      if (length > limits.table_bytes)
        throw beyondLimit(
          name,
          "tableBytes",
          limits.table_bytes,
          length,
          atLeast,
        );
      if (total + length > limits.snapshot_bytes)
        throw beyondLimit(
          name,
          "snapshotBytes",
          limits.snapshot_bytes,
          total + length,
          atLeast,
        );
    };
    const packaged = member?.(name);
    const local = byName?.get(name);
    let bytes: Uint8Array;
    if (packaged) {
      enforce(packaged.size);
      bytes = await packaged.read();
    } else if (local) {
      enforce(local.size);
      bytes = new Uint8Array(await local.arrayBuffer());
    } else if ("base" in input) {
      bytes = await fetchTable(new URL(name, input.base), name, enforce);
    } else {
      throw {
        kind: "missing-file",
        message: { label: "missingFile" },
        file: name,
      } satisfies Problem;
    }
    ingest(name, bytes);
    total += bytes.byteLength;
  }
  return total;
}

export function fetchTable(
  url: URL,
  file: string,
  enforce: (length: number, atLeast?: boolean) => void,
): Promise<Uint8Array>;
export function fetchTable(
  url: URL,
  file: string,
  enforce: (length: number, atLeast?: boolean) => void,
  optionalDescriptor: true,
): Promise<Uint8Array | undefined>;
export async function fetchTable(
  url: URL,
  file: string,
  enforce: (length: number, atLeast?: boolean) => void,
  optionalDescriptor = false,
) {
  let response: Response;
  try {
    response = await fetch(url, {
      credentials: "same-origin",
      redirect: "error",
    });
  } catch {
    throw {
      kind: "network",
      message: { label: "unreadableResponse" },
      file,
    } satisfies Problem;
  }
  if (
    optionalDescriptor &&
    (response.status === 404 ||
      (response.ok &&
        /^text\/html(?:\s*;|$)/i.test(
          response.headers.get("content-type") ?? "",
        )))
  ) {
    await response.body?.cancel().catch(() => {});
    return undefined;
  }
  if (!response.ok) {
    throw {
      kind: "http",
      message: { label: "hostStatus", status: response.status },
      file,
    } satisfies Problem;
  }
  const reader = response.body?.getReader();
  if (!reader) return new Uint8Array();
  let length = 0;
  const chunks: Uint8Array[] = [];
  try {
    for (;;) {
      let chunk: ReadableStreamReadResult<Uint8Array>;
      try {
        chunk = await reader.read();
      } catch {
        throw {
          kind: "network",
          message: { label: "incompleteTable" },
          file,
        } satisfies Problem;
      }
      if (chunk.done) break;
      length += chunk.value.byteLength;
      enforce(length, true);
      chunks.push(chunk.value);
    }
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
  if (chunks.length === 1) return chunks[0];
  const bytes = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return bytes;
}

export function problemFrom(error: unknown, fallback: NoticeLabel): Problem {
  if (
    typeof error === "object" &&
    error !== null &&
    "kind" in error &&
    typeof error.kind === "string" &&
    "message" in error &&
    typeof error.message === "object" &&
    error.message !== null &&
    ("id" in error.message || "label" in error.message)
  ) {
    return error as Problem;
  }
  return {
    kind: "unexpected",
    message: { label: fallback },
    diagnostic:
      error instanceof Error
        ? error.message
        : typeof error === "string"
          ? error
          : undefined,
  };
}

export function directoryPicker(input: HTMLInputElement | null) {
  input?.setAttribute("webkitdirectory", "");
}
