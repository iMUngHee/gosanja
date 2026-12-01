# Input: relations.jsonl, with $entities slurped from entities.jsonl. Output: one line per
# reference from code in one module to a definition in another, "from<TAB>to". A module is the
# top-level file or directory under a crate's src/, the directory of a Go file, or a
# top-level file or directory under the TypeScript adapter's src/ or indexer/.
# Use the current Rust adapter path on both sides when comparing across the move.
def module_of:
  if . == null then null
  elif test("^(crates/[^/]+|adapters/rust)/src/") then
    capture("^(?<m>(crates/[^/]+|adapters/rust)/src/[^/.]+)").m
    | sub("^crates/adapter-rust/"; "adapters/rust/")
  elif $language == "typescript" and test("^(src|indexer)/") then
    capture("^(?<m>(src|indexer)/[^/]+)").m | sub("\\.ts$"; "")
  else (split("/") | .[:-1] | join("/"))
  end;
($entities | map(select(.def != null) | {(.["key"]): .def.file}) | add) as $file
| inputs
| select(.rel == "ref")
| .sites[0][0] as $source
| $file[.to] as $target
| select($language != "typescript" or ([$source, $target] | all(. == null or (startswith("test/") | not))))
| ($source | module_of) as $from
| ($target | module_of) as $to
| select($from != null and $to != null and $from != $to)
| [$from, $to] | @tsv
