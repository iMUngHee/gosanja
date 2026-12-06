import type {
  Admission,
  BundleDirectory,
  CompareSession,
} from "../../../bindings/gosanja_web.js";
import {
  downloadBundle,
  readSnapshot,
  type Problem,
  type SnapshotInput,
} from "../input.ts";
import {
  openBundle,
  originalReader,
  policyAttachment,
  type BundleFile,
  type OriginalReader,
} from "../source-input.ts";
import {
  snapshotIdentity,
  snapshotMemberDigest,
  type MemberDigest,
} from "../snapshot-identity.ts";
import type { Side } from "./commit-evidence.ts";
import type { ComparisonProgress } from "./input.ts";

export type SnapshotReceipt = {
  input: SnapshotInput;
  label: string;
  identity?: string;
};

export type SnapshotPair = { snapshots: Record<Side, SnapshotReceipt> };

export async function readSnapshotPair(
  pair: SnapshotPair,
  limits: Admission,
  Directory: typeof BundleDirectory,
  session: CompareSession,
  progress: (reply: ComparisonProgress) => void,
) {
  const bundles: BundleFile[] = [];
  const originals: Partial<Record<Side, OriginalReader>> = {};
  const receipts = { ...pair.snapshots };
  let bytes = 0;
  try {
    session.begin_pair();
    for (const role of ["old", "new"] as const) {
      const receipt = receipts[role];
      const input =
        "bundleUrl" in receipt.input
          ? await downloadBundle(
              receipt.input.bundleUrl,
              limits.bundle_bytes,
              (file, loaded, total) =>
                progress({
                  role,
                  file,
                  bytes: loaded,
                  total,
                  count: 0,
                  index: 0,
                  download: true,
                }),
            )
          : receipt.input;
      const bundle = await openBundle(input, limits, Directory);
      if (bundle) bundles.push(bundle);
      const policy = await policyAttachment(input, bundle, limits);
      const members: MemberDigest[] = [];
      bytes += await readSnapshot(
        input,
        { ...limits, files: limits.report_graph_files },
        async (name, content) => {
          session.read(role, name, content);
          if (globalThis.crypto?.subtle)
            members.push(await snapshotMemberDigest(name, content));
        },
        (file, index, count, loaded) =>
          progress({ role, file, index, count, bytes: bytes + loaded }),
        bundle?.member,
      );
      const identity = await snapshotIdentity(members);
      if (
        (receipt.identity && receipt.identity !== identity) ||
        (role === "new" && !("files" in receipt.input) && !receipt.identity)
      ) {
        throw {
          kind: "comparison-snapshot",
          message: { label: "requestFailed" },
          diagnostic:
            "The selected side no longer matches the opened snapshot.",
        } satisfies Problem;
      }
      session.finish_bundle_side(
        role,
        policy?.descriptor,
        policy?.report,
        policy?.policy,
      );
      try {
        originals[role] = await originalReader(
          input,
          bundle,
          {
            bundled_source: (path) => session.bundled_source(role, path),
            bundled_sources: (descriptor) =>
              session.bundled_sources(role, descriptor),
          },
          limits,
        );
      } catch (error) {
        originals[role] = async () => {
          throw error;
        };
      }
      receipts[role] = { ...receipt, identity };
    }
    session.finish_pair();
    for (const role of ["old", "new"] as const) {
      const title = session.snapshot_query(role, {
        route: { kind: "overview" },
        offset: 0,
        target: undefined,
        hide_tests: false,
      }).title;
      if (typeof title === "string") receipts[role].label = title;
    }
    return { bundles, originals, receipts, bytes };
  } catch (error) {
    for (const bundle of bundles) bundle.close();
    throw error;
  }
}
