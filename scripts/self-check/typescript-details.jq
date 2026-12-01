# Input: source-module edge counts as TSV and the snapshot's files and entities.
def reachable($graph; $start):
  {todo: [$start], seen: {}}
  | until(.todo == [];
      .todo[0] as $next
      | .todo |= .[1:]
      | if .seen[$next] then .
        else .seen[$next] = true | .todo += ($graph[$next] // [])
        end)
  | .seen | keys;

def source: startswith("test/") | not;

($modules | split("\n") | map(select(length > 0) | split("\t"))
 | group_by(.[0]) | map({key: .[0][0], value: map(.[1])}) | from_entries) as $graph
| ($graph | keys | map(. as $node | {key: $node, value: reachable($graph; $node)}) | from_entries) as $reach
| ([$reach | to_entries[] | .key as $root
     | [.value[] as $peer | select(($reach[$peer] // []) | index($root)) | $peer]
     | select(length > 1)] | unique) as $cycles
| ("\($side) reference cycles: " + (if $cycles == [] then "none" else ($cycles | map(join(", ")) | join("; ")) end)),
  "\($side) largest files:",
  ($files | map(select(.path | source)) | sort_by(-.lines, .path) | .[:5][]
   | "  \(.lines) \(.path)"),
  "\($side) largest callable bodies:",
  ($entities | map(select(.role == "callable" and .def.body != null and (.def.file | source))
   | .def.body as $r
   | {lines: ($r[2] - $r[0] + (if $r[3] == 0 and $r[2] > $r[0] then 0 else 1 end)),
      file: .def.file, line: (.def.name[0] + 1), name})
   | sort_by(-.lines, .file, .line, .name) | .[:5][]
   | "  \(.lines) \(.file):\(.line) \(.name)")
