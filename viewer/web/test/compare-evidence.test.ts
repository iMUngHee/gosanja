import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import type { CompareReference } from "../bindings/gosanja_web.js";
import {
  definitionEvidence,
  intervalFileEvidence,
  leadingReferenceCommit,
  readCommitEvidence,
  referenceEvidence,
  referenceSiteKey,
  sameAnchor,
  summarizeReferenceEdits,
  summarizeDirectionReferences,
  unindexedHistory,
  type BundleDigests,
  type CommitEvidence,
  type DefinitionAnchor,
  type ReferenceSite,
} from "../src/compare/commit-evidence.ts";
import { readComparison } from "../src/compare/input.ts";

const hash = "a".repeat(64);
const oldOid = "1".repeat(40);
const newOid = "2".repeat(40);
const authored = "A recorded subject";
const oldFiles = [
  "manifest.json",
  "files.jsonl",
  "entities.jsonl",
  "externals.jsonl",
  "targets.jsonl",
  "relations.jsonl",
  "syntax.jsonl",
  "gaps.jsonl",
];
const diffFiles = [
  "manifest.json",
  "entities.jsonl",
  "externals.jsonl",
  "relations.jsonl",
  "candidates.jsonl",
];

const digests: BundleDigests = {
  old: oldFiles.map((name) => [name, hash]),
  new: oldFiles.map((name) => [name, hash]),
  diff: diffFiles.map((name) => [name, hash]),
};

test("direction coverage includes ambiguous and unavailable sites after the first page", () => {
  const makeSites = (side: "old" | "new"): CompareReference[] =>
    Array.from({ length: 205 }, (_, line) => ({
      side,
      from: "caller",
      to: "callee",
      roles: [],
      path: "src/main.rs",
      range: [line, 0, line, 1],
      test: false,
      counterpart_from: undefined,
      retained: false,
    }));
  const sites = { old: makeSites("old"), new: makeSites("new") };
  const attachment: CommitEvidence = {
    revisions: { old: oldOid, new: newOid },
    revisionSource: "input",
    history: "first-parent-interval",
    interval: { coverage: "complete", reasons: [], items: [] },
    entries: { old: new Map(), new: new Map() },
    files: { old: new Map(), new: new Map() },
    referenceSites: {
      coverage: "truncated",
      omitted: 1,
      records: new Map([
        [
          referenceSiteKey(sites.old[204]!),
          { kind: "ambiguous", reason: "unverified_movement" },
        ],
        [
          referenceSiteKey(sites.new[203]!),
          { kind: "unavailable", reason: "file_missing" },
        ],
        [
          referenceSiteKey(sites.new[0]!),
          {
            kind: "referenceLine",
            commits: [{ oid: newOid, subject: authored, sites: 1 }],
          },
        ],
      ]),
    },
  };
  const queries: [string, number][] = [];
  const result = summarizeDirectionReferences(attachment, (side, offset) => {
    queries.push([side, offset]);
    const items = sites[side].slice(offset, offset + 200);
    const next = offset + items.length;
    return {
      items,
      matching: sites[side].length,
      next: next < sites[side].length ? next : undefined,
    };
  });
  assert.deepEqual(queries, [
    ["old", 0],
    ["old", 200],
    ["new", 0],
    ["new", 200],
  ]);
  assert.deepEqual(result, {
    groups: { changed: [{ oid: newOid, subject: authored, sites: 1 }] },
    status: { ambiguous: 1, unavailable: 1, unrecorded: 407 },
  });
});

const anchor: DefinitionAnchor = {
  definition_key: "written",
  path: "src/new.rs",
  name: [1, 3, 1, 10],
  body: [1, 0, 2, 1],
  file_bytes: 19,
  file_sha256: hash,
};

function asBytes(value: unknown) {
  return new TextEncoder().encode(JSON.stringify(value) + "\n");
}

function input() {
  return {
    format: "gosanja-commit-evidence",
    version: "1.0",
    object_format: "sha1",
    git_version: "2.56.0",
    history: "first-parent-interval",
    revisions: { old: oldOid, new: newOid },
    bundles: structuredClone(digests),
    entries: [
      {
        side: "new",
        entity_key: "group",
        anchor: { ...anchor, anchor_scope: "definition" },
        status: "attributed",
        reason: null as string | null,
        commits: [
          {
            oid: newOid,
            subject: authored,
            added: 1,
            removed: 0,
            methods: ["line_history"],
            file_scope: "narrow",
          },
        ],
      },
    ],
    interval_commits: {
      coverage: "complete",
      reasons: [],
      items: [
        {
          oid: newOid,
          subject: authored,
          path_coverage: "complete",
          paths: [
            {
              old_path: "src/old.rs",
              new_path: anchor.path,
              added: 1,
              removed: 0,
              binary: false,
            },
          ],
        },
      ],
    },
  };
}

const verify = (side: string, key: string, raw: DefinitionAnchor | null) =>
  side === "new" && key === "group" && raw !== null && sameAnchor(raw, anchor);

test("distinguishes 1.2 attachments from malformed evidence", () => {
  assert.throws(
    () =>
      readCommitEvidence(
        asBytes({ ...input(), version: "1.2" }),
        digests,
        verify,
      ),
    { code: "unsupportedAttachmentVersion" },
  );
  assert.throws(
    () =>
      readCommitEvidence(asBytes({ ...input(), version: {} }), digests, verify),
    { code: "invalidAttachment" },
  );
});

test("joins an exact group anchor and retains independent, side-scoped file history", () => {
  const stored = readCommitEvidence(asBytes(input()), digests, verify);
  const result = definitionEvidence(stored, "new", "group", [anchor]);
  assert.equal(result.kind, "definitionLine");
  if (result.kind === "definitionLine") {
    assert.equal(result.commits[0]?.oid, newOid);
    assert.equal(result.commits[0]?.added, 1);
  }
  assert.deepEqual(
    definitionEvidence(stored, "new", "group", [
      { ...anchor, name: [1, 4, 1, 10] },
    ]),
    { kind: "noRecord" },
  );
  assert.equal(stored.revisionSource, "attachment");
  assert.deepEqual(
    intervalFileEvidence(stored, [
      { side: "old", path: "src/old.rs" },
      { side: "new", path: anchor.path },
    ]).map(({ oid }) => oid),
    [newOid],
  );
  assert.deepEqual(
    intervalFileEvidence(stored, [{ side: "old", path: anchor.path }]),
    [],
  );
});

test("keeps whole-file and ambiguous claims distinct from definition lines", () => {
  const value = input();
  value.entries[0]!.anchor.anchor_scope = "whole_file";
  const bound = readCommitEvidence(
    asBytes(value),
    digests,
    verify,
    value.revisions,
  );
  assert.deepEqual(definitionEvidence(bound, "new", "group", [anchor]), {
    kind: "file",
    commits: [{ oid: newOid, subject: authored }],
  });
  assert.equal(bound.revisionSource, "input");
  value.entries[0]!.status = "ambiguous";
  value.entries[0]!.reason = "line_mapping_ambiguous";
  value.entries[0]!.commits = [];
  assert.deepEqual(
    definitionEvidence(
      readCommitEvidence(asBytes(value), digests, verify),
      "new",
      "group",
      [anchor],
    ),
    {
      kind: "ambiguous",
      reason: "line_mapping_ambiguous",
    },
  );
});

test("refuses a swapped bundle, incorrect anchor or revision, and duplicate entry", () => {
  const reordered = input();
  reordered.bundles.diff.reverse();
  assert.throws(() => readCommitEvidence(asBytes(reordered), digests, verify), {
    code: "attachmentBundleMismatch",
  });
  assert.throws(
    () =>
      readCommitEvidence(asBytes(input()), digests, verify, {
        old: oldOid,
        new: oldOid,
      }),
    { code: "attachmentRevisionMismatch" },
  );
  const misplaced = input();
  misplaced.entries[0]!.anchor = {
    ...misplaced.entries[0]!.anchor,
    file_bytes: 90,
  };
  assert.throws(() => readCommitEvidence(asBytes(misplaced), digests, verify), {
    code: "attachmentAnchorMismatch",
  });
  const repeated = input();
  repeated.entries.push(repeated.entries[0]!);
  assert.throws(() => readCommitEvidence(asBytes(repeated), digests, verify), {
    code: "invalidAttachment",
  });
});

test("reference evidence uses all fields of the recorded site key", () => {
  const site: ReferenceSite = {
    side: "new",
    from: "group~2",
    to: "external@3.2",
    roles: ["import", "read"],
    path: anchor.path,
    range: [1, 3, 1, 10],
  };
  const value = {
    ...input(),
    version: "1.1",
    reference_sites: {
      coverage: "complete",
      counts: {
        recorded: 3,
        unchanged: 1,
        attributed: 1,
        ambiguous: 1,
        unavailable: 0,
        omitted: 0,
      },
      reasons: { unverified_movement: 1 },
      git_calls: 4,
      items: [
        {
          ...site,
          status: "attributed",
          reason: null,
          commits: input().entries[0]!.commits,
        },
        {
          ...site,
          range: [1, 15, 1, 22],
          status: "ambiguous",
          reason: "unverified_movement",
          commits: [],
        },
      ],
    },
  };
  const stored = readCommitEvidence(
    asBytes(value),
    digests,
    verify,
    undefined,
    () => true,
  );
  assert.deepEqual(referenceEvidence(stored, site), {
    kind: "referenceLine",
    commits: [{ oid: newOid, subject: authored, sites: 1 }],
  });
  assert.deepEqual(
    referenceEvidence(stored, { ...site, range: [1, 15, 1, 22] }),
    {
      kind: "ambiguous",
      reason: "unverified_movement",
    },
  );
  for (const changed of [
    { side: "old" as const },
    { from: "group" },
    { to: "external" },
    { roles: ["read", "import"] },
    { path: "src/other.rs" },
    { range: [1, 3, 1, 9] as ReferenceSite["range"] },
  ])
    assert.deepEqual(referenceEvidence(stored, { ...site, ...changed }), {
      kind: "noRecord",
    });
  assert.throws(
    () =>
      readCommitEvidence(
        asBytes(value),
        digests,
        verify,
        undefined,
        () => false,
      ),
    {
      code: "attachmentAnchorMismatch",
    },
  );
  value.reference_sites.counts.unchanged = 0;
  assert.throws(
    () =>
      readCommitEvidence(
        asBytes(value),
        digests,
        verify,
        undefined,
        () => true,
      ),
    {
      code: "invalidAttachment",
    },
  );
});

test("hashes three local bundles in canonical order without reinterpreting their bytes", async () => {
  const file = (root: string, name: string, bytes: string) => ({
    path: root + "/" + name,
    file: new File([bytes], name),
  });
  const make = (root: string, names: string[]) => ({
    files: names.map((name, index) =>
      file(root, name, index ? "" : root + "\r\n"),
    ),
  });
  const admission = {
    files: oldFiles,
    snapshot_bytes: 100,
    table_bytes: 100,
    record_bytes: 100,
    records: 100,
    source_bytes: 100,
  };
  const progress: number[] = [];
  const admitted: string[] = [];
  const opened = await readComparison(
    {
      old: make("before", oldFiles),
      new: make("after", oldFiles),
      diff: make("diff", diffFiles),
    },
    admission,
    diffFiles,
    (side, name) => admitted.push(side + "/" + name),
    ({ index }) => progress.push(index),
  );
  assert.equal(admitted.length, 21);
  assert.deepEqual(
    progress,
    Array.from({ length: 21 }, (_, index) => index),
  );
  assert.equal(opened.bytes, 21);
  assert.deepEqual(opened.digests.old[0], [
    "manifest.json",
    createHash("sha256").update("before\r\n").digest("hex"),
  ]);
  assert.deepEqual(opened.digests.diff[4], [
    "candidates.jsonl",
    createHash("sha256").digest("hex"),
  ]);
});

test("outside-path history checks both sides of each rename", () => {
  const stored = readCommitEvidence(asBytes(input()), digests, verify);
  const indexedNew = (side: string, path: string) =>
    side === "new" && path === anchor.path;
  assert.deepEqual(unindexedHistory(stored, indexedNew), []);
  const indexedOld = (side: string, path: string) =>
    side === "old" && path === "src/old.rs";
  assert.deepEqual(unindexedHistory(stored, indexedOld), []);
  assert.deepEqual(
    unindexedHistory(stored, () => false),
    [
      { path: anchor.path, commits: 1 },
      { path: "src/old.rs", commits: 1 },
    ],
  );
});
test("direction summaries keep retained edits out of additions and removals and suppress tied leads", () => {
  const first = { oid: oldOid, subject: "First change", sites: 1 };
  const second = { oid: newOid, subject: "Second change", sites: 1 };
  const grouped = summarizeReferenceEdits([
    { retained: false, commits: [first] },
    { retained: false, commits: [second] },
    { retained: true, commits: [first] },
    { retained: true, commits: [first] },
    { commits: [second] },
  ]);
  assert.deepEqual(grouped, {
    changed: [first, second],
    retained: [{ ...first, sites: 2 }],
    unconfirmed: [second],
  });
  assert.equal(leadingReferenceCommit(grouped.changed!), undefined);
  const leading = summarizeReferenceEdits([
    { retained: false, commits: [first] },
    { retained: false, commits: [first] },
    { retained: false, commits: [second] },
  ]).changed!;
  assert.deepEqual(leadingReferenceCommit(leading), { ...first, sites: 2 });
});
