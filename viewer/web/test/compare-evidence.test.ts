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
} from "../src/data/compare/commit-evidence.ts";
import { readComparison } from "../src/data/compare/input.ts";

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
      ordinal: line,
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

test("rejects malformed evidence versions", () => {
  assert.throws(
    () =>
      readCommitEvidence(asBytes({ ...input(), version: {} }), digests, verify),
    { code: "invalidAttachment" },
  );
});

const countedSite: ReferenceSite = {
  side: "old",
  from: "caller",
  to: "callee",
  roles: ["read"],
  path: "src/lib.rs",
  range: [0, 1, 0, 2],
};

function countedEvidence() {
  return {
    ...input(),
    version: "1.2",
    reference_sites: {
      coverage: "truncated",
      counts: {
        recorded: 19,
        unchanged: 15,
        omitted: 3,
        attributed: 0,
        ambiguous: 1,
        unavailable: 0,
      },
      reasons: { unverified_movement: 1, entry_limit: 3 },
      git_calls: 0,
      items: [
        {
          ...countedSite,
          status: "ambiguous",
          reason: "unverified_movement",
          commits: [],
        },
      ],
      omission_index: {
        old: { recorded: 9, omitted_bits: "8001" },
        new: { recorded: 10, omitted_bits: "0100" },
      },
    },
  };
}

const countedDomain = {
  count: (side: ReferenceSite["side"]) => (side === "old" ? 9 : 10),
  find: (site: ReferenceSite) =>
    referenceSiteKey(site) === referenceSiteKey(countedSite) ? 0 : undefined,
};

test("1.2 validates exact side ordinals and all bitmap admission invariants", () => {
  const read = (value: ReturnType<typeof countedEvidence>) =>
    readCommitEvidence(
      asBytes(value),
      digests,
      verify,
      undefined,
      countedDomain,
    );
  assert.equal(
    referenceEvidence(read(countedEvidence()), countedSite).kind,
    "ambiguous",
  );

  for (const [label, mutate] of Object.entries({
    truncated: (s) => {
      s.omission_index.old.omitted_bits = "81";
    },
    paddedLength: (s) => {
      s.omission_index.old.omitted_bits = "800100";
    },
    uppercase: (s) => {
      s.omission_index.old.omitted_bits = "A000";
    },
    nonHex: (s) => {
      s.omission_index.old.omitted_bits = "8g01";
    },
    padding: (s) => {
      s.omission_index.old.omitted_bits = "8002";
    },
    sideTotal: (s) => {
      s.omission_index.old = { recorded: 17, omitted_bits: "800100" };
      s.omission_index.new = { recorded: 2, omitted_bits: "01" };
    },
    globalTotal: (s) => {
      s.counts.recorded++;
      s.counts.unchanged++;
    },
    popcount: (s) => {
      s.omission_index.old.omitted_bits = "8000";
    },
    duplicateKey: (s) => {
      s.items.push(s.items[0]!);
      s.counts.ambiguous++;
      s.reasons.unverified_movement++;
    },
    retainedOverlap: (s) => {
      s.omission_index.old.omitted_bits = "0101";
    },
  } satisfies Record<
    string,
    (section: ReturnType<typeof countedEvidence>["reference_sites"]) => void
  >)) {
    const value = countedEvidence();
    mutate(value.reference_sites);
    assert.throws(() => read(value), { code: "invalidAttachment" }, label);
  }
  const wrongSite = countedEvidence();
  wrongSite.reference_sites.items[0]!.to = "different";
  assert.throws(() => read(wrongSite), { code: "attachmentAnchorMismatch" });
  const wrongBundle = countedEvidence();
  wrongBundle.bundles = structuredClone(digests);
  wrongBundle.bundles.old[5]![1] = "b".repeat(64);
  assert.throws(() => read(wrongBundle), { code: "attachmentBundleMismatch" });
});

test("1.2 counts bitmap omissions on filtered pages with no retained items", () => {
  const value = countedEvidence();
  value.reference_sites.items = [];
  value.reference_sites.counts.ambiguous = 0;
  value.reference_sites.counts.unchanged = 16;
  value.reference_sites.reasons.unverified_movement = 0;
  const attachment = readCommitEvidence(
    asBytes(value),
    digests,
    verify,
    undefined,
    countedDomain,
  );
  const pages = {
    old: [0, 7, 8],
    new: [0, 1],
  };
  function summarize(hideTests: boolean) {
    return summarizeDirectionReferences(attachment, (side, offset) => {
      const visible = pages[side].filter(
        (ordinal) => !hideTests || ordinal !== 0,
      );
      const ordinal = visible[offset]!;
      return {
        items: [{ ...countedSite, side, ordinal }],
        matching: visible.length,
        next: offset + 1 < visible.length ? offset + 1 : undefined,
      };
    });
  }
  assert.deepEqual(summarize(false).status.exact, {
    old: { unchanged: 1, omitted: 2 },
    new: { unchanged: 1, omitted: 1 },
  });
  assert.deepEqual(summarize(true).status.exact, {
    old: { unchanged: 0, omitted: 2 },
    new: { unchanged: 1, omitted: 0 },
  });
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
    { find: () => 0, count: () => 3 },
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
      readCommitEvidence(asBytes(value), digests, verify, undefined, {
        find: () => undefined,
        count: () => 3,
      }),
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
