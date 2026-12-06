import type {
  Admission,
  BundleDirectory,
  CompareProfile,
  CompareSession,
} from "../../../bindings/gosanja_web.js";
import { downloadBundle, type Problem, type SnapshotInput } from "../input.ts";
import {
  openLocalArchive,
  type BundleFile,
  type OriginalReader,
} from "../source-input.ts";
import type { BundleDigests, Side } from "./commit-evidence.ts";
import {
  comparisonHash,
  type ComparisonFile,
  type ComparisonProgress,
} from "./input.ts";

const sides = ["old", "new"] as const;

function problem(file: string, diagnostic: string): Problem {
  return {
    kind: "comparison-bundle",
    file,
    diagnostic,
    message: { label: "requestFailed" },
  };
}

export async function readComparisonArchive(
  input: ComparisonFile,
  limits: Admission,
  Directory: typeof BundleDirectory,
  session: CompareSession,
  diff: string[],
  profile: CompareProfile | undefined,
  progress: (state: ComparisonProgress) => void,
  measure: (phase: string) => void,
): Promise<{
  archive: BundleFile;
  bytes: number;
  digests: BundleDigests;
  originals: Partial<Record<Side, OriginalReader>>;
  snapshot: (side: Side) => SnapshotInput;
  input: ComparisonFile;
}> {
  const file =
    "file" in input
      ? input.file
      : (
          await downloadBundle(
            input.url,
            limits.bundle_bytes,
            (file, bytes, total) =>
              progress({
                role: "old",
                file,
                index: 0,
                count: 0,
                bytes,
                download: true,
                total,
              }),
          )
        ).files[0].file;
  measure("download");
  const archive = await openLocalArchive(
    file,
    limits,
    Directory,
    (directory, bytes) => directory.read_comparison(bytes),
  );

  const read = async (name: string) => {
    const member = archive.member(name);
    if (!member) throw problem(name, "Missing comparison member");
    return member.read();
  };
  try {
    session.begin_bundle(await read("comparison.json"));
    measure("directory");
    const graphs = limits.report_graph_files;
    const digests: BundleDigests = { old: [], new: [], diff: [] };
    const count = graphs.length * sides.length + diff.length;
    let index = 0;
    let bytes = 0;
    for (const role of [...sides, "diff"] as const) {
      for (const name of role === "diff" ? diff : graphs) {
        const contents = await read(`${role}-${name}`);
        session.read(role, name, contents);
        digests[role].push([name, await comparisonHash(contents)]);
        bytes += contents.length;
        progress({ role, file: name, index: index++, count, bytes });
        measure(`${role} tables`);
      }
      if (role !== "diff") {
        const [marker, report, policy] = await Promise.all(
          limits.structure_files.map((name) =>
            archive.member(`${role}-${name}`)?.read(),
          ),
        );
        session.finish_bundle_side(role, marker, report, policy);
        measure(`${role} policy`);
      }
    }
    session.finish(profile);
    measure("diff ready");

    const unused = new Set(archive.sourceNames());
    const sourceNames: Record<Side, Set<string>> = {
      old: new Set(),
      new: new Set(),
    };
    const originals: Partial<Record<Side, OriginalReader>> = {};
    for (const side of sides) {
      const member = archive.member(`${side}-sources.json`);
      if (!member) continue;
      const names = sourceNames[side];
      for (const source of session.bundled_sources(side, await member.read())
        .files) {
        if (archive.member(source.name)?.size !== source.size) {
          throw problem(
            source.name,
            "Missing original or declared size mismatch",
          );
        }
        names.add(source.name);
        unused.delete(source.name);
      }
      originals[side] = async (path) => {
        const source = session.bundled_source(side, path);
        if (!source || !names.has(source.name)) return undefined;
        return read(source.name);
      };
    }
    const extra = unused.values().next().value;
    if (extra) throw problem(extra, "Undeclared comparison original");
    measure("source sets");
    const snapshot = (side: Side): SnapshotInput => {
      const files = [
        ...graphs,
        ...limits.structure_files,
        "sources.json",
      ].flatMap((path) => {
        const file = archive.localFile(`${side}-${path}`, path);
        return file ? [{ path, file }] : [];
      });
      for (const path of sourceNames[side]) {
        const file = archive.localFile(path);
        if (file) files.push({ path, file });
      }
      return { files };
    };
    return {
      archive,
      bytes,
      digests,
      originals,
      snapshot,
      input: { file, address: "url" in input ? input.url : input.address },
    };
  } catch (error) {
    archive.close();
    throw error;
  }
}
