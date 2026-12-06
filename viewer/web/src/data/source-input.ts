import type {
  Admission,
  BundleArchive,
  BundleDirectory,
  Session,
} from "../../bindings/gosanja_web.js";
import {
  beyondLimit,
  bundleFiles,
  fetchTable,
  type Input,
  type Problem,
  type ReadMember,
} from "./input.ts";

const descriptor = "sources.json";

type LocalMembers = {
  member: (name: string) => ReadMember | undefined;
  sourceNames: () => string[];
};

export type BundleFile = LocalMembers & {
  localFile: (name: string, as?: string) => File | undefined;
  close: () => void;
};
export type OriginalReader = (path: string) => Promise<Uint8Array | undefined>;
type PolicyAttachment = {
  descriptor?: Uint8Array;
  report?: Uint8Array;
  policy?: Uint8Array;
};

export async function openBundle(
  input: Input,
  limits: Admission,
  Directory: typeof BundleDirectory,
  signal?: AbortSignal,
): Promise<BundleFile | undefined> {
  if (!("files" in input) || input.files.length !== 1) return undefined;
  const { file } = input.files[0];
  if (!/\.gj$/i.test(file.name)) return undefined;
  const bundle = await openLocalArchive(
    file,
    limits,
    Directory,
    (directory, bytes) => directory.read(bytes),
    signal,
  );
  try {
    const marker = bundle.member("bundle.json");
    if (!marker) throw unreadable(file.name, "Missing bundle descriptor");
    await marker.read();
    await bundle.member("structure.json")?.read();
    return bundle;
  } catch (error) {
    bundle.close();
    throw error;
  }
}

export async function comparisonFile(
  input: Input,
  limits: Admission,
  Directory: typeof BundleDirectory,
) {
  if (!("files" in input) || input.files.length !== 1) return;
  const { file } = input.files[0];
  if (!/\.gj$/i.test(file.name)) return;
  let comparison: BundleFile | undefined;
  try {
    comparison = await openLocalArchive(
      file,
      limits,
      Directory,
      (directory, bytes) => directory.read_comparison(bytes),
    );
    return file;
  } catch {
    return undefined;
  } finally {
    comparison?.close();
  }
}

type Archive = Pick<
  BundleArchive,
  "member" | "source_names" | "check_header" | "check_body" | "free"
>;

export async function openLocalArchive(
  file: File,
  limits: Admission,
  Directory: typeof BundleDirectory,
  admit: (directory: BundleDirectory, bytes: Uint8Array) => Archive,
  signal?: AbortSignal,
): Promise<BundleFile> {
  if (file.size < limits.bundle_end_bytes || file.size > limits.bundle_bytes) {
    throw unreadable(file.name, "Invalid bundle size");
  }
  const read = async (offset: number, length: number) => {
    signal?.throwIfAborted();
    const bytes = await file.slice(offset, offset + length).arrayBuffer();
    signal?.throwIfAborted();
    return new Uint8Array(bytes);
  };
  const tail = await read(
    file.size - limits.bundle_end_bytes,
    limits.bundle_end_bytes,
  );
  const directory = new Directory(file.size, tail);
  const archive = await (async () => {
    try {
      return admit(directory, await read(directory.offset(), directory.size()));
    } finally {
      directory.free();
    }
  })();
  const member: LocalMembers["member"] = (name) => {
    const entry = archive.member(name);
    if (!entry) return undefined;
    const { offset, header_size, size } = entry;
    return {
      size,
      async read() {
        archive.check_header(name, await read(offset, header_size));
        const bytes = await read(offset + header_size, size);
        archive.check_body(name, bytes);
        return bytes;
      },
    };
  };
  return {
    member,
    sourceNames: () => archive.source_names(),
    localFile(name, as = name) {
      const row = archive.member(name);
      if (!row) return undefined;
      const start = row.offset + row.header_size;
      return new File([file.slice(start, start + row.size)], as);
    },
    close: () => archive.free(),
  };
}

function unreadable(file: string, diagnostic: string): Problem {
  return {
    kind: "bundle",
    file,
    diagnostic,
    message: { label: "sourceOpenFailed" },
  };
}

export async function policyAttachment(
  input: Input,
  bundle: BundleFile | undefined,
  limits: Admission,
  signal?: AbortSignal,
): Promise<PolicyAttachment | undefined> {
  const [descriptor, report, policy] = limits.structure_files;
  const files =
    "files" in input && !bundle
      ? bundleFiles(input.files, limits.files, false, limits.structure_files)
      : undefined;
  const read = async (name: string, limit: number) => {
    signal?.throwIfAborted();
    const checkSize = (size: number) => {
      if (size > limit)
        throw unreadable(
          name,
          "Structure attachment member exceeds its size limit",
        );
    };
    if ("base" in input)
      return fetchTable(
        new URL(name, input.base),
        name,
        checkSize,
        true,
        signal,
      );
    const member = bundle?.member(name);
    if (member) {
      checkSize(member.size);
      return member.read();
    }
    const file = files?.get(name);
    if (!file) return undefined;
    checkSize(file.size);
    const bytes = await file.arrayBuffer();
    signal?.throwIfAborted();
    return new Uint8Array(bytes);
  };
  const marker = await read(descriptor, limits.source_descriptor_bytes);
  const evidence = await read(report, limits.structure_report_bytes);
  const policyBytes = await read(policy, limits.structure_policy_bytes);
  if (!marker && !evidence && !policyBytes) return undefined;
  return {
    descriptor: marker,
    report: evidence,
    policy: policyBytes,
  };
}

export async function originalReader(
  input: Input,
  bundle: BundleFile | undefined,
  session: Pick<Session, "bundled_source" | "bundled_sources">,
  limits: Admission,
): Promise<OriginalReader | undefined> {
  const enforce = (
    name: string,
    limit: number,
    size: number,
    atLeast = false,
  ) => {
    if (size > limit)
      throw beyondLimit(name, "sourceBytes", limit, size, atLeast);
  };
  if ("base" in input) {
    const base = input.base;
    const bytes = await fetchTable(
      new URL(descriptor, base),
      descriptor,
      (size, atLeast) =>
        enforce(descriptor, limits.source_descriptor_bytes, size, atLeast),
      true,
    );
    if (!bytes) return undefined;
    session.bundled_sources(bytes);
    return async (path) => {
      const source = session.bundled_source(path);
      if (!source) return undefined;
      return fetchTable(new URL(source.name, base), path, (size, atLeast) =>
        enforce(path, source.size, size, atLeast),
      );
    };
  }

  let local: LocalMembers;
  if (bundle) {
    local = bundle;
  } else {
    const files = bundleFiles(input.files, limits.files, true);
    local = {
      member(name) {
        const file = files.get(name);
        return (
          file && {
            size: file.size,
            read: async () => new Uint8Array(await file.arrayBuffer()),
          }
        );
      },
      sourceNames: () =>
        Array.from(files.keys()).filter((name) => name.startsWith("source-")),
    };
  }
  const marker = local.member(descriptor);
  const actual = new Set(local.sourceNames());
  if (!marker) {
    if (actual.size)
      throw unreadable(descriptor, "Missing source-set descriptor");
    return undefined;
  }
  enforce(descriptor, limits.source_descriptor_bytes, marker.size);
  const expected = session.bundled_sources(await marker.read()).files;
  for (const source of expected) {
    if (!actual.delete(source.name))
      throw unreadable(source.name, "Missing declared source");
    if (local.member(source.name)?.size !== source.size)
      throw unreadable(source.name, "Declared source size mismatch");
  }
  const extra = actual.values().next().value;
  if (extra) throw unreadable(extra, "Orphaned source member");
  return async (path) => {
    const source = session.bundled_source(path);
    return source && local.member(source.name)?.read();
  };
}
