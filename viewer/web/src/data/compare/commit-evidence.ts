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

export type ReferenceSite = {
  side: Side;
  from: string;
  to: string;
  roles: readonly string[];
  path: string;
  range: ByteRange;
};

type ReferenceRecord =
  | { kind: "referenceLine"; commits: readonly ReferenceCommit[] }
  | { kind: "ambiguous" | "unavailable"; reason: EvidenceReason };
export type ReferenceCommit = GitCommit & { sites: number };
export const directionGroups = ["changed", "unconfirmed", "retained"] as const;
export type DirectionGroup = (typeof directionGroups)[number];

type Coverage = "complete" | "truncated" | "unavailable";
export type DirectionReferenceStatus = {
  ambiguous: number;
  unavailable: number;
  unrecorded: number;
  exact?: Record<Side, { unchanged: number; omitted: number }>;
};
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
  referenceSites?: {
    coverage: Coverage;
    records: ReadonlyMap<string, ReferenceRecord>;
    omitted: number;
    omissionIndex?: Record<Side, Uint8Array>;
  };
};

type ReferenceDomain = {
  count: (side: Side) => number;
  find: (site: ReferenceSite) => number | undefined;
};

export type Evidence =
  | { kind: "definitionLine"; commits: readonly LineCommit[] }
  | { kind: "file"; commits: readonly GitCommit[] }
  | ReferenceRecord
  | {
      kind: "direction";
      groups: Partial<Record<DirectionGroup, readonly ReferenceCommit[]>>;
      referenceCoverage: Coverage;
      referenceStatus: DirectionReferenceStatus;
    }
  | {
      kind: "fileContext";
      commitsCount: number;
      pathsCount: number;
      partial: boolean;
      referenceCoverage?: Coverage;
      referenceStatus?: DirectionReferenceStatus;
    }
  | {
      kind: "noRecord";
      referenceCoverage?: Coverage;
      referenceStatus?: DirectionReferenceStatus;
    }
  | { kind: "noAttachment" | "pending" | "failed" | "competitor" };

export function leadingReferenceCommit(commits: readonly ReferenceCommit[]) {
  const [first, second] = commits;
  return first && (!second || first.sites > second.sites) ? first : undefined;
}

export function summarizeReferenceEdits(
  sites: Iterable<{ retained?: boolean; commits: readonly ReferenceCommit[] }>,
): Partial<Record<DirectionGroup, ReferenceCommit[]>> {
  const groups = {
    changed: new Map<string, ReferenceCommit>(),
    unconfirmed: new Map<string, ReferenceCommit>(),
    retained: new Map<string, ReferenceCommit>(),
  };
  for (const { retained, commits } of sites) {
    const group =
      retained == null
        ? groups.unconfirmed
        : retained
          ? groups.retained
          : groups.changed;
    for (const commit of commits) {
      const total = group.get(commit.oid);
      if (total) total.sites += commit.sites;
      else group.set(commit.oid, { ...commit });
    }
  }
  return Object.fromEntries(
    directionGroups
      .filter((group) => groups[group].size)
      .map((group) => [
        group,
        [...groups[group].values()].sort(
          (a, b) => b.sites - a.sites || a.oid.localeCompare(b.oid),
        ),
      ]),
  );
}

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
const referenceReasons = [
  ...entryReasons,
  "unsupported_range",
  "unverified_movement",
  "path_coverage_incomplete",
  "entry_limit",
  "byte_limit",
] as const;
export type EvidenceReason = (typeof referenceReasons)[number];
const referenceRoles = [
  "forward-definition",
  "generated",
  "import",
  "read",
  "render",
  "test",
  "write",
] as const;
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

function lineCommit(item: unknown, oidPattern: RegExp): LineCommit {
  const fields = object(item);
  const added = natural(fields.added);
  const removed = natural(fields.removed);
  const methods = array(fields.methods, 2).map((method) =>
    oneOf(method, ["line_history", "reverse_blame_deletion"]),
  );
  if (
    (added === 0 && removed === 0) ||
    methods.length === 0 ||
    new Set(methods).size !== methods.length
  )
    return invalid();
  return {
    ...commitIdentity(fields, oidPattern),
    added,
    removed,
    methods,
    file_scope: oneOf(fields.file_scope, [
      "whole_file",
      "broad",
      "narrow",
      "unknown",
    ]),
  };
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
  const found = commits.map((item) => {
    const commit = lineCommit(item, oidPattern);
    if (ids.has(commit.oid) || (side === "old" && commit.added !== 0))
      return invalid();
    ids.add(commit.oid);
    return commit;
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

export function referenceSiteKey({
  side,
  from,
  to,
  roles,
  path,
  range,
}: ReferenceSite) {
  return JSON.stringify([side, from, to, roles, path, range]);
}

export function referenceEvidence(
  attachment: CommitEvidence | undefined,
  site: ReferenceSite,
): Evidence {
  if (!attachment) return { kind: "noAttachment" };
  return (
    attachment.referenceSites?.records.get(referenceSiteKey(site)) ?? {
      kind: "noRecord",
    }
  );
}

export function summarizeDirectionReferences(
  attachment: CommitEvidence,
  read: (
    side: Side,
    offset: number,
  ) => {
    items: readonly (ReferenceSite & { retained?: boolean; ordinal: number })[];
    matching: number;
    next?: number;
  },
) {
  const status: DirectionReferenceStatus = {
    ambiguous: 0,
    unavailable: 0,
    unrecorded: 0,
  };
  const sites = attachment.referenceSites;
  const index = sites?.omissionIndex;
  const exact = index && {
    old: { unchanged: 0, omitted: 0 },
    new: { unchanged: 0, omitted: 0 },
  };
  if (exact) status.exact = exact;
  function* attributedSites() {
    for (const side of ["old", "new"] as const) {
      let offset: number | undefined = 0;
      do {
        const page = read(side, offset);
        if (!index && !sites?.records.size) {
          status.unrecorded += page.matching;
          break;
        }
        for (const site of page.items) {
          const proof = referenceEvidence(attachment, site);
          if (proof.kind === "referenceLine")
            yield { retained: site.retained, commits: proof.commits };
          else if (proof.kind === "ambiguous" || proof.kind === "unavailable")
            status[proof.kind]++;
          else if (proof.kind === "noRecord") {
            if (index && exact)
              exact[side][
                omittedAt(index[side], site.ordinal) ? "omitted" : "unchanged"
              ]++;
            else status.unrecorded++;
          }
        }
        offset = page.next;
      } while (offset !== undefined);
    }
  }
  return { groups: summarizeReferenceEdits(attributedSites()), status };
}

function omittedAt(bits: Uint8Array, ordinal: number): boolean {
  return ((bits[Math.floor(ordinal / 8)]! >> (ordinal % 8)) & 1) !== 0;
}

function decodeOmissionIndex(
  value: unknown,
  count: ReferenceDomain["count"],
  recorded: number,
  omitted: number,
): Record<Side, Uint8Array> {
  const index = object(value);
  let total = 0;
  let set = 0;
  const read = (side: Side) => {
    const value = object(index[side]);
    const length = natural(value.recorded);
    const hex = value.omitted_bits;
    if (
      length !== count(side) ||
      typeof hex !== "string" ||
      hex.length !== 2 * Math.ceil(length / 8) ||
      /[^0-9a-f]/.test(hex)
    )
      return invalid();

    const bytes = new Uint8Array(hex.length / 2);
    for (let i = 0; i < bytes.length; i++) {
      let byte = Number.parseInt(hex.slice(2 * i, 2 * i + 2), 16);
      bytes[i] = byte;
      for (; byte !== 0; byte &= byte - 1) set++;
    }
    const usedBits = length % 8;
    if (usedBits && bytes.at(-1)! >> usedBits) return invalid();
    total += length;
    return bytes;
  };
  const bits = { old: read("old"), new: read("new") };
  if (total !== recorded || set !== omitted) return invalid();
  return bits;
}

function decodeReferenceSites(
  value: unknown,
  oidPattern: RegExp,
  references: ReferenceDomain | undefined,
  subjects: ReadonlyMap<string, string>,
  exact: boolean,
): NonNullable<CommitEvidence["referenceSites"]> {
  const section = object(value);
  const coverage = oneOf(section.coverage, coverageStates);
  const counts = object(section.counts);
  const omitted = natural(counts.omitted);
  const unchanged = natural(counts.unchanged);
  const recorded = natural(counts.recorded);
  natural(section.git_calls, 8000);
  if (utf8.encode(JSON.stringify(section)).byteLength > 16 * MiB)
    return invalid();
  const omissionIndex = exact
    ? decodeOmissionIndex(
        section.omission_index,
        references?.count ?? invalid,
        recorded,
        omitted,
      )
    : undefined;

  const records = new Map<string, ReferenceRecord>();
  const found = { attributed: 0, ambiguous: 0, unavailable: 0 };
  for (const item of array(section.items, 25000)) {
    const row = object(item);
    const roles = array(row.roles, referenceRoles.length).map((role) =>
      oneOf(role, referenceRoles),
    );
    if (roles.some((role, i) => i > 0 && roles[i - 1]! >= role))
      return invalid();
    const site: ReferenceSite = {
      side: oneOf(row.side, ["old", "new"]),
      from: word(row.from),
      to: word(row.to),
      roles,
      path: recordedPath(row.path),
      range: range(row.range),
    };
    const [line, start, endLine, end] = site.range;
    const key = referenceSiteKey(site);
    if (line !== endLine || start === end || records.has(key)) return invalid();
    const status = oneOf(row.status, [
      "attributed",
      "ambiguous",
      "unavailable",
    ]);
    const commits = array(row.commits, 1);
    let record: ReferenceRecord;
    if (status === "attributed") {
      const commit = lineCommit(commits[0], oidPattern);
      const isNew = site.side === "new";
      if (
        row.reason !== null ||
        subjects.get(commit.oid) !== commit.subject ||
        commit.added !== Number(isNew) ||
        commit.removed !== Number(!isNew) ||
        commit.methods.length !== 1 ||
        commit.methods[0] !==
          (isNew ? "line_history" : "reverse_blame_deletion")
      )
        return invalid();
      record = {
        kind: "referenceLine",
        commits: [{ oid: commit.oid, subject: commit.subject, sites: 1 }],
      };
    } else {
      if (commits.length) return invalid();
      record = { kind: status, reason: oneOf(row.reason, referenceReasons) };
    }
    const ordinal = (references?.find ?? invalid)(site);
    if (ordinal === undefined)
      throw new EvidenceError("attachmentAnchorMismatch");
    if (omissionIndex && omittedAt(omissionIndex[site.side], ordinal))
      return invalid();
    records.set(key, record);
    found[status]++;
  }
  const reasonCount = Object.entries(object(section.reasons)).reduce(
    (sum, [reason, count]) => {
      oneOf(reason, referenceReasons);
      return sum + natural(count, recorded);
    },
    0,
  );
  if (
    Object.entries(found).some(
      ([status, total]) => natural(counts[status]) !== total,
    ) ||
    recorded !== records.size + unchanged + omitted ||
    reasonCount !== found.ambiguous + found.unavailable + omitted ||
    (coverage === "complete" && omitted !== 0) ||
    (coverage === "unavailable" && (records.size !== 0 || unchanged !== 0))
  )
    return invalid();
  return { coverage, records, omitted, omissionIndex };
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
    anchor: EvidenceAnchor | null,
  ) => boolean,
  revisions?: RevisionIds,
  references?: ReferenceDomain,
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
  if (raw.format !== "gosanja-commit-evidence") return invalid();
  const version = oneOf(raw.version, ["1.0", "1.1", "1.2"]);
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
  const commitSubjects = new Map<string, string>();
  let pathCount = 0;
  const items = rawItems.map((item): IntervalCommit => {
    const fields = object(item);
    const identity = commitIdentity(fields, oidPattern);
    if (commitSubjects.has(identity.oid) || identity.oid === reported.old)
      return invalid();
    commitSubjects.set(identity.oid, identity.subject);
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
    referenceSites:
      version !== "1.0"
        ? decodeReferenceSites(
            raw.reference_sites,
            oidPattern,
            references,
            commitSubjects,
            version === "1.2",
          )
        : undefined,
  };
}

export function definitionEvidence(
  attachment: CommitEvidence | undefined,
  side: Side,
  entity: string,
  anchors: readonly DefinitionAnchor[],
): Evidence {
  if (!attachment) return { kind: "noAttachment" };
  const entry = attachment.entries[side].get(entity);
  if (
    !entry ||
    (entry.anchor &&
      !anchors.some(
        (expected) => entry.anchor && sameAnchor(entry.anchor, expected),
      ))
  )
    return { kind: "noRecord" };
  if (entry.status === "ambiguous")
    return { kind: "ambiguous", reason: entry.reason };
  if (entry.status !== "attributed")
    return { kind: "unavailable", reason: entry.reason };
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
