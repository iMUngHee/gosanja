# The viewer is a separate Cargo workspace. References across it and the
# engine appear as external symbols, so check the declared dependencies here.
def edges($root):
    .packages[] | . as $package |
    .dependencies[] |
    {from: ($package.manifest_path | ltrimstr($root + "/") | rtrimstr("/Cargo.toml")),
     to: (.path | if . == null then . else ltrimstr($root + "/") end),
     package: .name, kind, target, source, manifest: ($package.manifest_path | ltrimstr($root + "/"))};
def members($root):
    [.packages[] | [.name, (.manifest_path | ltrimstr($root + "/") | rtrimstr("/Cargo.toml"))]];
def named_gosanja_outside($members):
    (.package == "gosanja" or (.package | startswith("gosanja-"))) and
    ([.package, .to] as $target | any($members[]; . == $target) | not);

($engine[0].workspace_root) as $root |
($engine[0] | members($root)) as $engine_members |
($viewer[0] | members($root)) as $viewer_members |
[
    ($engine[0] | edges($root) |
        select(((.to // "") | startswith("viewer/")) or named_gosanja_outside($engine_members))),
    ($viewer[0] | edges($root) |
        select((.to != null and (.to | startswith("viewer/") | not)) or named_gosanja_outside($viewer_members)))
] as $crossing |
[
    ["viewer/model", "crates/schema", "gosanja-schema", null, null],
    ["viewer/model", "crates/structure-graph", "gosanja-structure-graph", null, null],
    ["viewer/model", "crates/core", "gosanja-core", "dev", "cfg(not(target_arch = \"wasm32\"))"],
    ["viewer/web-wasm", "crates/schema", "gosanja-schema", null, null],
    ["viewer/commit-evidence", "crates/schema", "gosanja-schema", null, null]
] as $allowed |
($crossing | map(select([.from, .to, .package, .kind, .target] as $edge |
    any($allowed[]; . == $edge) | not))) as $forbidden |
if $forbidden == [] then
    "Cargo boundary passed: \($crossing | length) declared cross-workspace directions"
else
    ($forbidden[] |
        "self-check: forbidden Cargo dependency in \(.manifest): \(.from) -> \(.to // .package) (\(.kind // "normal"), \(.target // "all targets"), \(if .to then "path" else ((.source // "external") | split("+")[0]) end))\n" |
        stderr | empty),
    ("" | halt_error(1))
end
