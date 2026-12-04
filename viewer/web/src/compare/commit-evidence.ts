export type Side = "old" | "new";
export type ByteRange = [number, number, number, number];
export type RevisionIds = Record<Side, string>;
export type BundleRole = Side | "diff";
export type BundleDigests = Record<
  BundleRole,
  [name: string, digest: string][]
>;

export type DefinitionAnchor = {
  definition_key: string;
  path: string;
  name: ByteRange;
  body: ByteRange | null;
  file_bytes: number;
  file_sha256: string;
};

type GitCommit = { oid: string; subject: string };
type LineCommit = GitCommit & {
  added: number;
  removed: number;
  methods: ("line_history" | "reverse_blame_deletion")[];
  file_scope: "whole_file" | "broad" | "narrow" | "unknown";
};

type EvidenceAnchor = DefinitionAnchor & {
  anchor_scope: "definition" | "whole_file" | null;
};

type Entry =
  | {
      side: Side;
      entity_key: string;
      anchor: EvidenceAnchor & { anchor_scope: "definition" | "whole_file" };
      status: "attributed";
      reason: null;
      commits: LineCommit[];
    }
  | {
      side: Side;
      entity_key: string;
      anchor: EvidenceAnchor | null;
      status: "ambiguous" | "unavailable";
      reason: EntryReason;
      commits: [];
    };

type Coverage = "complete" | "truncated" | "unavailable";
export type ChangedPath = {
  old_path: string | null;
  new_path: string | null;
  added: number | null;
  removed: number | null;
  binary: boolean;
};
export type IntervalCommit = GitCommit & {
  path_coverage: Coverage;
  paths: ChangedPath[];
};

export type CommitEvidence = {
  revisions: RevisionIds;
  revisionSource: "input" | "attachment";
  history: "first-parent-interval" | "unsupported-interval";
  interval: {
    coverage: Coverage;
    reasons: CoverageReason[];
    items: IntervalCommit[];
  };
  entries: Record<Side, ReadonlyMap<string, Entry>>;
  files: Record<Side, ReadonlyMap<string, readonly IntervalCommit[]>>;
};

export type Evidence =
  | { kind: "definitionLine"; commits: readonly LineCommit[] }
  | { kind: "file"; commits: readonly GitCommit[] }
  | { kind: "ambiguous"; reason: EntryReason }
  | { kind: "none"; reason?: EntryReason };

const MiB = 1024 * 1024;
export const evidenceByteLimit = 64 * MiB;
const digestPattern = /^[a-f0-9]{64}$/;
const utf8 = new TextEncoder();

const entryReasons = [
  "no_definition",
  "multiple_definitions",
  "file_missing",
  "source_mismatch",
  "range_invalid",
  "unsupported_history",
  "trace_failed",
  "git_output_invalid",
  "trace_limit",
  "no_line_changes",
  "line_mapping_ambiguous",
] as const;
export type EntryReason = (typeof entryReasons)[number];
const coverageReasons = [
  "commit_limit",
  "path_limit",
  "byte_limit",
  "path_unrepresentable",
  "git_read_failed",
  "git_output_invalid",
  "unsupported_interval",
] as const;
type CoverageReason = (typeof coverageReasons)[number];
const coverageStates = ["complete", "truncated", "unavailable"] as const;

type EvidenceErrorCode =
  | "invalidAttachment"
  | "attachmentBundleMismatch"
  | "attachmentRevisionMismatch"
  | "attachmentAnchorMismatch"
  | "attachmentTooLarge";

export class EvidenceError extends Error {
  readonly code: EvidenceErrorCode;

  constructor(code: EvidenceErrorCode) {
    super(code);
    this.code = code;
  }
}

function invalid(): never {
  throw new EvidenceError("invalidAttachment");
}

function object(value: unknown): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value))
    return invalid();
  return value as Record<string, unknown>;
}

function array(value: unknown, max: number): unknown[] {
  if (!Array.isArray(value) || value.length > max) return invalid();
  return value;
}

function word(value: unknown, allowEmpty = false): string {
  if (typeof value !== "string" || (!allowEmpty && !value.length))
    return invalid();
  return value;
}

function oneOf<const Value extends string>(
  value: unknown,
  choices: readonly Value[],
): Value {
  const known = choices.find((choice) => choice === value);
  return known ?? invalid();
}

function natural(value: unknown, maximum = Number.MAX_SAFE_INTEGER): number {
  if (
    typeof value !== "number" ||
    !Number.isSafeInteger(value) ||
    value < 0 ||
    value > maximum
  )
    return invalid();
  return value;
}

function nullable<T>(value: unknown, decode: (input: unknown) => T): T | null {
  return value === null ? null : decode(value);
}

function range(value: unknown): ByteRange {
  const cells = array(value, 4);
  if (cells.length !== 4) return invalid();
  const [startLine, startCol, endLine, endCol] = cells.map((v) =>
    natural(v, 0xffffffff),
  ) as ByteRange;
  if (endLine < startLine || (endLine === startLine && endCol < startCol))
    return invalid();
  return [startLine, startCol, endLine, endCol];
}

function recordedPath(value: unknown): string {
  const path = word(value);
  if (
    path.includes("\\") ||
    path.includes("\0") ||
    path.split("/").some((part) => part === "" || part === "." || part === "..")
  )
    return invalid();
  return path;
}

function anchor(value: unknown): EvidenceAnchor {
  const fields = object(value);
  const file_sha256 = word(fields.file_sha256);
  if (!digestPattern.test(file_sha256)) return invalid();
  return {
    definition_key: word(fields.definition_key),
    path: recordedPath(fields.path),
    name: range(fields.name),
    body: nullable(fields.body, range),
    file_bytes: natural(fields.file_bytes),
    file_sha256,
    anchor_scope: nullable(fields.anchor_scope, (scope) =>
      oneOf(scope, ["definition", "whole_file"]),
    ),
  };
}

function commitIdentity(
  fields: Record<string, unknown>,
  oidPattern: RegExp,
): GitCommit {
  const oid = word(fields.oid);
  const subject = word(fields.subject, true);
  if (!oidPattern.test(oid) || utf8.encode(subject).length > 4096)
    return invalid();
  return { oid, subject };
}

function definitionEntry(value: unknown, oidPattern: RegExp): Entry {
  const fields = object(value);
  const side = oneOf(fields.side, ["old", "new"]);
  const entity_key = word(fields.entity_key);
  const recorded = nullable(fields.anchor, anchor);
  const status = oneOf(fields.status, [
    "attributed",
    "ambiguous",
    "unavailable",
  ]);
  const commits = array(fields.commits, 64);
  if (status !== "attributed") {
    if (commits.length) return invalid();
    return {
      side,
      entity_key,
      anchor: recorded,
      status,
      reason: oneOf(fields.reason, entryReasons),
      commits: [],
    };
  }
  if (fields.reason !== null || !recorded?.anchor_scope || !commits.length)
    return invalid();

  const ids = new Set<string>();
  const found = commits.map((item): LineCommit => {
    const values = object(item);
    const git = commitIdentity(values, oidPattern);
    const added = natural(values.added);
    const removed = natural(values.removed);
    const methods = array(values.methods, 2).map((method) =>
      oneOf(method, ["line_history", "reverse_blame_deletion"]),
    );
    if (
      ids.has(git.oid) ||
      (added === 0 && removed === 0) ||
      methods.length === 0 ||
      new Set(methods).size !== methods.length ||
      (side === "old" && added !== 0)
    )
      return invalid();
    ids.add(git.oid);
    return {
      ...git,
      added,
      removed,
      methods,
      file_scope: oneOf(values.file_scope, [
        "whole_file",
        "broad",
        "narrow",
        "unknown",
      ]),
    };
  });
  return {
    side,
    entity_key,
    anchor: { ...recorded, anchor_scope: recorded.anchor_scope },
    status,
    reason: null,
    commits: found,
  };
}

function changedPath(value: unknown): ChangedPath {
  const fields = object(value);
  const old_path = nullable(fields.old_path, recordedPath);
  const new_path = nullable(fields.new_path, recordedPath);
  const added = nullable(fields.added, natural);
  const removed = nullable(fields.removed, natural);
  const binary = fields.binary;
  if (
    (!old_path && !new_path) ||
    typeof binary !== "boolean" ||
    (binary
      ? added !== null || removed !== null
      : added === null || removed === null)
  )
    return invalid();
  return { old_path, new_path, added, removed, binary };
}

function sameDigests(value: unknown, bound: BundleDigests) {
  const roles = object(value);
  for (const side of ["old", "new", "diff"] as const) {
    const expected = bound[side];
    const actual = roles[side];
    if (
      !Array.isArray(actual) ||
      actual.length !== expected.length ||
      !expected.every(([name, hash], index) => {
        const row: unknown = actual[index];
        return (
          Array.isArray(row) &&
          row.length === 2 &&
          row[0] === name &&
          row[1] === hash
        );
      })
    )
      throw new EvidenceError("attachmentBundleMismatch");
  }
}

export function sameAnchor(a: DefinitionAnchor, b: DefinitionAnchor) {
  return (
    a.definition_key === b.definition_key &&
    a.path === b.path &&
    a.file_bytes === b.file_bytes &&
    a.file_sha256 === b.file_sha256 &&
    a.name.every((value, index) => value === b.name[index]) &&
    (a.body === null
      ? b.body === null
      : b.body !== null &&
        a.body.every((value, index) => value === b.body?.[index]))
  );
}

export function readCommitEvidence(
  bytes: Uint8Array,
  bundles: BundleDigests,
  verifyAnchor: (
    side: Side,
    entity: string,
    anchor: DefinitionAnchor | null,
  ) => boolean,
  revisions?: RevisionIds,
): CommitEvidence {
  if (bytes.byteLength > evidenceByteLimit)
    throw new EvidenceError("attachmentTooLarge");
  if (bytes.at(-1) !== 10) return invalid();
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return invalid();
  }
  const raw = object(value);
  if (raw.format !== "gosanja-commit-evidence" || raw.version !== "1.0")
    return invalid();
  const format = oneOf(raw.object_format, ["sha1", "sha256"]);
  const oidPattern = format === "sha1" ? /^[a-f0-9]{40}$/ : digestPattern;
  word(raw.git_version);
  const ids = object(raw.revisions);
  const reported = { old: word(ids.old), new: word(ids.new) };
  if (!oidPattern.test(reported.old) || !oidPattern.test(reported.new))
    return invalid();
  if (
    revisions &&
    (revisions.old !== reported.old || revisions.new !== reported.new)
  )
    throw new EvidenceError("attachmentRevisionMismatch");
  sameDigests(raw.bundles, bundles);
  const history = oneOf(raw.history, [
    "first-parent-interval",
    "unsupported-interval",
  ]);
  const interval = object(raw.interval_commits);
  const coverage = oneOf(interval.coverage, coverageStates);
  const reasons = array(interval.reasons, coverageReasons.length).map((r) =>
    oneOf(r, coverageReasons),
  );
  const rawItems = array(interval.items, 4096);
  if (utf8.encode(JSON.stringify(interval)).byteLength > 24 * MiB)
    return invalid();

  const files = {
    old: new Map<string, IntervalCommit[]>(),
    new: new Map<string, IntervalCommit[]>(),
  };
  const commitIds = new Set<string>();
  let pathCount = 0;
  const items = rawItems.map((item): IntervalCommit => {
    const fields = object(item);
    const identity = commitIdentity(fields, oidPattern);
    if (commitIds.has(identity.oid) || identity.oid === reported.old)
      return invalid();
    commitIds.add(identity.oid);
    const paths = array(fields.paths, 16384).map(changedPath);
    pathCount += paths.length;
    if (pathCount > 200000) return invalid();
    const commit = {
      ...identity,
      path_coverage: oneOf(fields.path_coverage, coverageStates),
      paths,
    };
    for (const side of ["old", "new"] as const) {
      for (const path of new Set(
        paths.map((record) => record[side === "old" ? "old_path" : "new_path"]),
      )) {
        if (path === null) continue;
        const list = files[side].get(path);
        if (list) list.push(commit);
        else files[side].set(path, [commit]);
      }
    }
    return commit;
  });
  if (
    history === "unsupported-interval" &&
    (coverage !== "unavailable" || items.length)
  )
    return invalid();

  const entries = {
    old: new Map<string, Entry>(),
    new: new Map<string, Entry>(),
  };
  for (const item of array(raw.entries, 250000)) {
    const entry = definitionEntry(item, oidPattern);
    const index = entries[entry.side];
    if (index.has(entry.entity_key)) return invalid();
    if (!verifyAnchor(entry.side, entry.entity_key, entry.anchor))
      throw new EvidenceError("attachmentAnchorMismatch");
    index.set(entry.entity_key, entry);
  }
  return {
    revisions: reported,
    revisionSource: revisions ? "input" : "attachment",
    history,
    interval: { coverage, reasons, items },
    entries,
    files,
  };
}

export function definitionEvidence(
  attachment: CommitEvidence | undefined,
  side: Side,
  entity: string,
  anchors: readonly DefinitionAnchor[],
): Evidence {
  const entry = attachment?.entries[side].get(entity);
  if (
    !entry ||
    (entry.anchor &&
      !anchors.some(
        (expected) => entry.anchor && sameAnchor(entry.anchor, expected),
      ))
  )
    return { kind: "none" };
  if (entry.status === "ambiguous")
    return { kind: "ambiguous", reason: entry.reason };
  if (entry.status !== "attributed")
    return { kind: "none", reason: entry.reason };
  if (entry.anchor.anchor_scope === "definition")
    return { kind: "definitionLine", commits: entry.commits };
  return {
    kind: "file",
    commits: entry.commits.map(({ oid, subject }) => ({ oid, subject })),
  };
}

export function intervalFileEvidence(
  attachment: CommitEvidence | undefined,
  sources: Iterable<{ side: Side; path: string }>,
): readonly IntervalCommit[] {
  if (!attachment) return [];
  const touched = new Set<IntervalCommit>();
  for (const { side, path } of sources)
    for (const commit of attachment.files[side].get(path) ?? [])
      touched.add(commit);
  return attachment.interval.items.filter((commit) => touched.has(commit));
}

export function unindexedHistory(
  attachment: CommitEvidence,
  indexed: (side: Side, path: string) => boolean,
) {
  const paths = new Map<string, Set<string>>();
  for (const commit of attachment.interval.items) {
    for (const { old_path, new_path } of commit.paths) {
      if (
        (old_path && indexed("old", old_path)) ||
        (new_path && indexed("new", new_path))
      )
        continue;
      for (const path of [old_path, new_path]) {
        if (!path) continue;
        let history = paths.get(path);
        if (!history) paths.set(path, (history = new Set()));
        history.add(commit.oid);
      }
    }
  }
  return [...paths]
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([path, history]) => ({ path, commits: history.size }));
}
