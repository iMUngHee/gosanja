#!/bin/sh
# Maps this repository with its own engine, before and after a change, and reports what the
# change did to the code's structure: whether every snapshot still validates and which gaps
# moved, whether a dependency now runs against the layering AGENTS.md states, which module
# pairs gained references, and which definitions are left with nothing referring to them.
#
# Every candidate must validate and pass its structure policy. Comparisons use the same
# engine and adapters on both sides, and reuse the candidate snapshot.
#
# Usage: scripts/self-check.sh [<base>]   (default: the merge base of HEAD and main)
# Needs the Rust, Go, Node/npm and WASM tools used by scripts/check.sh, plus git and jq.
set -eu
cd "$(dirname "$0")/.."

for tool in cargo git jq tar go node npm wasm-bindgen; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "self-check: $tool is not on PATH" >&2
        exit 1
    fi
done
scripts/check-node.sh
bindgen=$(wasm-bindgen --version)
if [ "$bindgen" != 'wasm-bindgen 0.2.132' ]; then
    echo "self-check: expected wasm-bindgen 0.2.132, found $bindgen" >&2
    exit 1
fi
base=${1:-$(git merge-base HEAD main)}
base=$(git rev-parse --verify "$base^{commit}")
here=$PWD
jqdir=$here/scripts/self-check

work=$(mktemp -d "${TMPDIR:-/tmp}/self-check.XXXXXX")
trap 'rm -rf "$work"' EXIT
target=${CARGO_TARGET_DIR:-$here/target}
case $target in /*) ;; *) target=$here/$target ;; esac
export CARGO_TARGET_DIR="$target"
cargo build --locked --quiet -p gosanja -p gosanja-adapter-rust
gosanja=$target/debug/gosanja
rust_adapter=$target/debug/gosanja-adapter-rust

mkdir "$work/base"
git archive "$base" | tar -x -C "$work/base"
echo "self-check: $(git rev-parse --short "$base") (base) against the working tree"

failed=0

# index ROOT OUT [ARGS...]: a snapshot of ROOT's base and syntax layers, validated.
index() {
    root=$1 out=$2
    shift 2
    if ! "$gosanja" index --root "$root" --out "$out" --layers base,syntax --without-structure-report "$@" >"$out.log" 2>&1; then
        tail -n 20 "$out.log" >&2
        echo "self-check: indexing $root failed" >&2
        exit 1
    fi
    if ! "$gosanja" validate "$out" --root "$root" >"$out.validate" 2>&1; then
        cat "$out.validate" >&2
        echo "self-check: the snapshot of $root does not validate" >&2
        exit 1
    fi
    if ! jq -e '(.scopes | length) > 0 and all(.scopes[];
        .layers.base == "present" and .layers.syntax == "present")' "$out/manifest.json" >/dev/null; then
        echo "self-check: the snapshot of $root lacks a base or syntax layer" >&2
        exit 1
    fi
}

# run_jq OUT ARGS...: jq into a file, stopping the check when jq fails, which a pipeline would
# hide from `set -e`.
run_jq() {
    out=$1
    shift
    if ! jq "$@" >"$out"; then
        echo "self-check: jq $* failed" >&2
        exit 1
    fi
}

# Inventory is independent of policy globs so a declaration cannot hide a production
# file merely by narrowing its scope. Cargo supplies the package directories.
git ls-files --cached --others --exclude-standard -z >"$work/source-paths"
git ls-files --deleted -z >"$work/deleted-paths"
cargo metadata --no-deps --locked --offline --format-version 1 >"$work/cargo-engine.json"
cargo metadata --no-deps --locked --offline --format-version 1 \
    --manifest-path viewer/Cargo.toml >"$work/cargo-viewer.json"

# Out-of-line test module declarations have no syntax rows. Verify the
# known guards before leaving their files out of the production inventory.
# The workspace snapshot also includes tests, except those disabled on this host.
rust_host=$(rustc -vV | sed -n 's/^host: //p')
: >"$work/inactive-tests"
for owner in build/cache build/scripts build/units index/files index/scip ownership; do
    source=adapters/rust/src/$owner.rs
    test_file=adapters/rust/src/$owner/tests.rs
    if [ ! -f "$test_file" ] || ! awk -v host="$rust_host" -v file="$test_file" '
        { sub(/\r$/, "") }
        /^(pub\(super\) )?mod tests;$/ {
            declarations++
            if (previous == "#[cfg(test)]" || previous == "#[cfg(all(test, unix))]") guarded++
            if (previous == "#[cfg(all(test, unix))]" && host ~ /-windows-/) print file
        }
        { previous = $0 }
        END { exit !(declarations == 1 && guarded == 1) }
    ' "$source" >>"$work/inactive-tests"; then
        echo "self-check: expected a test-only declaration for $test_file in $source" >&2
        exit 1
    fi
    printf '%s\n' "$test_file"
done >"$work/rust-adapter-test-files"

# policy NAME SOURCE_PREFIX SNAP CONFIG CARGO_METADATA GROUPING [SNAPSHOT_PREFIX]
# Inventory selection uses SOURCE_PREFIX; a snapshot taken at the repository root keeps full paths.
policy() {
    echo
    echo "== $1: structure policy"
    run_jq "$work/$1.expected.json" -n --arg area "$1" --arg prefix "$2" --arg repo "$here/" \
        --arg snapshot_prefix "${7-$2}" \
        --rawfile paths "$work/source-paths" --rawfile deleted "$work/deleted-paths" \
        --rawfile inactive_tests "$work/inactive-tests" \
        --rawfile rust_adapter_tests "$work/rust-adapter-test-files" --slurpfile cargo "$5" '
        # Git lists paths with / while native Windows Cargo uses backslashes.
        [ $cargo[0].packages[].manifest_path |
            if startswith("/") then . else split("\\") | join("/") end |
            ltrimstr($repo) | rtrimstr("Cargo.toml") ] as $packages |
        (($paths | split("\u0000") | unique) - ($deleted | split("\u0000")) -
            ($inactive_tests | split("\n"))) |
        map(. as $path | select(startswith($prefix)) |
            select(if $area == "rust-adapter" then
                endswith(".rs") and (($rust_adapter_tests | split("\n") | index($path)) == null)
            elif $area == "rust" or $area == "viewer-rust" or $area == "core" or $area == "cli" then
                endswith(".rs") and
                any($packages[]; . as $package | $path |
                    startswith($package) and (ltrimstr($package) | startswith("tests/") | not)) and
                (test("^adapters/rust/analyser/vendor/|^viewer/map-scene/proof/") | not)
            elif $area == "go" then
                endswith(".go") and (test("^adapters/go/indexer/|/testdata/|_test\\.go$") | not)
            elif $area == "typescript" then
                test("^adapters/typescript/(src/.*\\.(ts|tsx|js|jsx|mts|cts|mjs|cjs|svelte|astro)|indexer/pin\\.ts)$")
            else
                test("^viewer/web/(src/.*\\.(ts|tsx|js|jsx|mts|cts|mjs|cjs|svelte|astro)|vite\\.config\\.ts)$")
            end) | ltrimstr($snapshot_prefix))
    '
    if ! sh "$jqdir/check-policy.sh" "$gosanja" "$3" "$4" "$work/$1.policy.json" "$work/$1.expected.json" "$6"; then
        failed=1
    fi
}

# gaps OUT FILE: the row counts of a snapshot and the number of gaps of each kind, into FILE.
gaps() {
    run_jq "$2" -r '.counts as $c | "rows: files \($c.files), entities \($c.entities), relations \($c.relations), syntax \($c.syntax)"' "$1/manifest.json"
    run_jq "$work/gap-kinds" -r '.gap' "$1/gaps.jsonl"
    sort "$work/gap-kinds" | uniq -c | awk '{ print "gap " $2 ": " $1 }' >>"$2"
}

# noise SIDE OUT AGAIN_OUT: the indexer is not bound to give the same references twice
# (rust-analyzer on this workspace does not), so each side is indexed a second time and what
# differs between the two runs is reported as noise rather than as the change. Two runs that
# agree do not prove the indexer is deterministic; the noise comes and goes.
noise() {
    side=$1 one=$2 two=$3
    lines=0
    for table in relations gaps; do
        n=$(diff "$one/$table.jsonl" "$two/$table.jsonl" | grep -c '^[<>]' || true)
        lines=$((lines + n))
    done
    if [ "$lines" -gt 0 ]; then
        echo "noise: two runs on the $side differ in $lines relation and gap rows;"
        echo "differences of that size below are the indexer's, not the change's"
    else
        echo "noise: two runs on the $side agree"
    fi
}

# report NAME BASE_OUT HEAD_OUT ROOT
report() {
    name=$1 old=$2 new=$3 root=$4
    echo
    echo "== $name: function"
    noise base "$old" "$old.again"
    noise "working tree" "$new" "$new.again"
    gaps "$old" "$work/gaps.old"
    gaps "$new" "$work/gaps.new"
    diff -U0 "$work/gaps.old" "$work/gaps.new" | grep '^[-+][^-+]' || echo "no change in row counts or gaps"
    if jq -e 'select(.gap == "failed-layer")' "$new/gaps.jsonl" >/dev/null; then
        echo "a layer failed:"
        jq -c 'select(.gap == "failed-layer")' "$new/gaps.jsonl"
        failed=1
    fi
    if "$gosanja" diff "$old" "$new" --out "$work/$name.diff" >"$work/$name.diff.log" 2>&1; then
        jq -r '.counts | "diff: entities +\(.entities.added) -\(.entities.removed) ~\(.entities.changed), relations +\(.relations.added) -\(.relations.removed), rename candidates \(.candidates)"' \
            "$work/$name.diff/manifest.json"
    else
        cat "$work/$name.diff.log" >&2
        failed=1
    fi

    echo
    echo "== $name: modules whose references to another module grew"
    for side in old new; do
        if [ "$side" = old ]; then snap=$old; else snap=$new; fi
        run_jq "$work/edges.$side" -rn --arg language "$name" \
            --slurpfile entities "$snap/entities.jsonl" \
            -f "$jqdir/module-edges.jq" "$snap/relations.jsonl"
        sort "$work/edges.$side" | uniq -c | awk '{ print $2 "\t" $3 "\t" $1 }' | sort >"$work/modules.$side"
    done
    # Source code only: references from tests show how a module is tested, not how the code is
    # coupled. Largest growth first.
    awk -F'\t' 'FILENAME == ARGV[1] { old[$1 "\t" $2] = $3; next }
        $1 !~ /tests/ && $2 !~ /tests/ {
            k = $1 "\t" $2; o = (k in old) ? old[k] : 0
            if ($3 > o) print ($3 - o) "\t" $1 " -> " $2 ": " o " -> " $3
        }' "$work/modules.old" "$work/modules.new" | sort -rn | cut -f2- | head -n 25 >"$work/modules.grew"
    if [ -s "$work/modules.grew" ]; then cat "$work/modules.grew"; else echo "none"; fi
    echo "module pairs in source code: $(grep -vc tests "$work/modules.old" || true) -> $(grep -vc tests "$work/modules.new" || true)"

    echo
    echo "== $name: definitions nothing refers to, new with this change"
    for side in old new; do
        if [ "$side" = old ]; then snap=$old; else snap=$new; fi
        run_jq "$work/unref.$side" -rn --arg language "$name" \
            --slurpfile entities "$snap/entities.jsonl" \
            --slurpfile syntax "$snap/syntax.jsonl" --slurpfile relations "$snap/relations.jsonl" \
            -f "$jqdir/unreferenced.jq"
    done
    awk -F'\t' 'FILENAME == ARGV[1] { seen[$4] = 1; next } !($4 in seen) { print $1 "\t" $2 "\t" $3 }' \
        "$work/unref.old" "$work/unref.new" >"$work/unref.added"
    if [ -s "$work/unref.added" ]; then cat "$work/unref.added"; else echo "none"; fi
    echo "unreferenced in all: $(wc -l <"$work/unref.old" | tr -d ' ') -> $(wc -l <"$work/unref.new" | tr -d ' ')"
}

# The Rust workspace.
index "$work/base" "$work/rust.old" --adapter "$rust_adapter"
index "$work/base" "$work/rust.old.again" --adapter "$rust_adapter"
index "$here" "$work/rust.new" --adapter "$rust_adapter"
index "$here" "$work/rust.new.again" --adapter "$rust_adapter"

# The workspace's own code is in every Rust snapshot and rust-analyzer's vendored libraries,
# which the Rust adapter is built with, are in none: a row for a vendored file would put about
# 3,000 foreign definitions into every section below.
for snapshot in rust.old rust.old.again rust.new rust.new.again; do
    for file in adapters/rust/src/base.rs crates/core/src/lib.rs; do
        if ! jq -e --arg file "$file" 'select(.path == $file)' "$work/$snapshot/files.jsonl" >/dev/null; then
            echo "self-check: $snapshot has no file $file" >&2
            exit 1
        fi
    done
    if grep -l 'adapters/rust/analyser/vendor/' "$work/$snapshot"/*.jsonl >&2; then
        echo "self-check: $snapshot has rows for the vendored rust-analyzer libraries" >&2
        exit 1
    fi
done
report rust "$work/rust.old" "$work/rust.new" "$here"

policy rust "" "$work/rust.new" "$here/gosanja.toml" "$work/cargo-engine.json" workspace-package
policy core crates/core/src/ "$work/rust.new" "$here/crates/core/gosanja.toml" "$work/cargo-engine.json" module ""
policy cli crates/cli/src/ "$work/rust.new" "$here/crates/cli/gosanja.toml" "$work/cargo-engine.json" module ""
policy rust-adapter adapters/rust/src/ "$work/rust.new" "$here/adapters/rust/gosanja.toml" \
    "$work/cargo-engine.json" module ""
index "$here/viewer" "$work/viewer-rust.new" --adapter "$rust_adapter"
policy viewer-rust viewer/ "$work/viewer-rust.new" "$here/viewer/gosanja.toml" "$work/cargo-viewer.json" module
echo
echo "== rust and viewer-rust: Cargo workspace boundary"
scripts/check-cargo-declarations.sh "$work/cargo-engine.json" "$work/cargo-viewer.json" || failed=1

adapter_unchanged() {
    git diff --quiet "$base" -- "$1" ":(exclude)$1/gosanja.toml" || return 1
    untracked=$(git ls-files --others --exclude-standard -- "$1" ":(exclude)$1/gosanja.toml") || exit 1
    [ -z "$untracked" ]
}

go_adapter=$work/bin/gosanja-adapter-go
mkdir -p "$work/bin"
(
    cd "$here/adapters/go"
    GOFLAGS=-mod=readonly GOPROXY=off GOSUMDB=off GOWORK=off GOTOOLCHAIN=local \
        go build -o "$go_adapter" ./cmd/gosanja-adapter-go
)
index "$here/adapters/go" "$work/go.new" --adapter "$go_adapter"
policy go adapters/go/ "$work/go.new" "$here/adapters/go/gosanja.toml" "$work/cargo-engine.json" module
if adapter_unchanged adapters/go; then
    printf '\n== go: adapter sources did not change; no comparison\n'
elif [ ! -f "$work/base/adapters/go/go.mod" ]; then
    printf '\n== go: base has no adapter module; no comparison\n'
else
    index "$work/base/adapters/go" "$work/go.old" --adapter "$go_adapter"
    index "$work/base/adapters/go" "$work/go.old.again" --adapter "$go_adapter"
    index "$here/adapters/go" "$work/go.new.again" --adapter "$go_adapter"
    report go "$work/go.old" "$work/go.new" "$here/adapters/go"
fi

install_npm() (
    cd "$1"
    npm_config_logs_dir="$work/npm-logs" npm ci --offline --include=dev --ignore-scripts --no-audit --no-fund
)

# Both inputs resolve imports against their own locks. The isolated candidate
# also supplies the patched indexer that maps both sides and the viewer web root.
ts_base=$work/base/adapters/typescript
ts_new=$work/new/adapters/typescript
mkdir -p "$ts_new"
tar -C "$here/adapters/typescript" --exclude='./node_modules' -cf "$work/typescript.tar" .
tar -xf "$work/typescript.tar" -C "$ts_new"
install_npm "$ts_new"
(cd "$ts_new" && TMPDIR="$work" npm_config_logs_dir="$work/npm-logs" node indexer/pin.ts apply)
ts_adapter=$ts_new/bin/gosanja-adapter-typescript
index "$ts_new" "$work/typescript.new" --adapter "$ts_adapter" --cache "$work/ts-cache"
policy typescript adapters/typescript/ "$work/typescript.new" "$here/adapters/typescript/gosanja.toml" \
    "$work/cargo-engine.json" module

if adapter_unchanged adapters/typescript; then
    printf '\n== typescript: adapter sources did not change; no comparison\n'
elif [ ! -f "$ts_base/package-lock.json" ]; then
    printf '\n== typescript: base has no dependency lock; no comparison\n'
elif install_npm "$ts_base" >"$work/ts-base-install.log" 2>&1; then
    index "$ts_base" "$work/typescript.old" --adapter "$ts_adapter" --cache "$work/ts-cache"
    index "$ts_base" "$work/typescript.old.again" --adapter "$ts_adapter" --cache "$work/ts-cache"
    index "$ts_new" "$work/typescript.new.again" --adapter "$ts_adapter" --cache "$work/ts-cache"
    report typescript "$work/typescript.old" "$work/typescript.new" "$ts_new"
    printf '\n== typescript: reference cycles and largest sources\n'
    for side in old new; do
        snap=$work/typescript.$side
        run_jq "$work/ts-details.$side" -rn --arg side "$side" \
            --rawfile modules "$work/modules.$side" --slurpfile files "$snap/files.jsonl" \
            --slurpfile entities "$snap/entities.jsonl" -f "$jqdir/typescript-details.jq"
        cat "$work/ts-details.$side"
    done
elif grep -q ENOTCACHED "$work/ts-base-install.log"; then
    printf '\n== typescript: base locked dependency unavailable offline; no comparison\n'
else
    cat "$work/ts-base-install.log" >&2
    exit 1
fi

# Preserve the relative path to the raw icons in the isolated TypeScript input.
web=$work/web-input/viewer/web
mkdir -p "$web" "$work/web-input/docs/assets"
cp -R viewer/web/src viewer/web/package.json viewer/web/package-lock.json \
    viewer/web/tsconfig.json viewer/web/vite.config.ts "$web/"
cp -R docs/assets/icons "$work/web-input/docs/assets/"
install_npm "$web"
cargo build --offline --locked --release --target wasm32-unknown-unknown \
    --manifest-path viewer/Cargo.toml -p gosanja-viewer-web -p gosanja-viewer-map-wasm \
    --message-format=json-render-diagnostics >"$work/web-build.jsonl"
web_wasm=$(node viewer/web-wasm/tests/wasm-artifact.mjs "$work/web-build.jsonl")
map_wasm=$(node viewer/web-wasm/tests/wasm-artifact.mjs "$work/web-build.jsonl" gosanja_viewer_map_wasm)
wasm-bindgen --target web --out-dir "$web/bindings" --out-name gosanja_web "$web_wasm"
wasm-bindgen --target web --out-dir "$web/bindings" --out-name gosanja_map "$map_wasm"
run_jq "$work/web-tsconfig.json" \
    '.include += ["bindings/gosanja_web.d.ts", "bindings/gosanja_map.d.ts"]' "$web/tsconfig.json"
mv "$work/web-tsconfig.json" "$web/tsconfig.json"
index "$web" "$work/viewer-web.new" --adapter "$ts_adapter" --cache "$work/ts-cache"
policy viewer-web viewer/web/ "$work/viewer-web.new" "$here/viewer/web/gosanja.toml" \
    "$work/cargo-viewer.json" module
node "$jqdir/check-web-binding-types.mjs" "$web" "$work/viewer-web.expected.json" "$ts_new" || failed=1

exit "$failed"
