# The viewer is a separate Cargo workspace. References across it and the
# engine appear as external symbols, so check the declared path edges here.
def edges($root):
    .packages[] | . as $package |
    .dependencies[] | select(.path != null) |
    {from: ($package.manifest_path | ltrimstr($root + "/") | rtrimstr("/Cargo.toml")),
     to: (.path | ltrimstr($root + "/")),
     package: .name, kind, target, manifest: ($package.manifest_path | ltrimstr($root + "/"))};

($engine[0].workspace_root) as $root |
[
    ($engine[0] | edges($root) | select(.to | startswith("viewer/"))),
    ($viewer[0] | edges($root) | select((.to | startswith("viewer/")) | not))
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
        "self-check: forbidden Cargo path dependency in \(.manifest): \(.from) -> \(.to) (\(.kind // "normal"), \(.target // "all targets"))\n" |
        stderr | empty),
    ("" | halt_error(1))
end
