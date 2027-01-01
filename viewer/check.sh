#!/bin/sh
set -eu
cd "$(dirname "$0")"

case ${1:-} in
    "") browser=false ;;
    --browser) browser=true ;;
    *) echo "usage: viewer/check.sh [--browser]" >&2; exit 1 ;;
esac
[ "$#" -le 1 ] || { echo "usage: viewer/check.sh [--browser]" >&2; exit 1; }

stage() {
    printf '\n== %s\n' "$1"
}
stage viewer-prerequisites
../scripts/check-node.sh

wasm_target=wasm32-unknown-unknown
wasm_libdir=$(rustc --print target-libdir --target "$wasm_target")
set -- "$wasm_libdir"/libstd-*.rlib
if [ ! -f "$1" ]; then
    echo "viewer/check.sh: install the pinned toolchain's WASM standard library with 'rustup target add $wasm_target'" >&2
    exit 1
fi
if ! command -v npm >/dev/null 2>&1; then
    echo "viewer/check.sh: npm is required for the web viewer" >&2
    exit 1
fi
bindgen_version=0.2.132
bindgen_actual=$(wasm-bindgen --version 2>/dev/null) || bindgen_actual=missing
if [ "$bindgen_actual" != "wasm-bindgen $bindgen_version" ]; then
    echo "viewer/check.sh: expected wasm-bindgen $bindgen_version, found $bindgen_actual" >&2
    echo "viewer/check.sh: install wasm-bindgen-cli $bindgen_version with 'cargo install --locked wasm-bindgen-cli --version $bindgen_version' and put it on PATH" >&2
    exit 1
fi

if ! "$browser"; then
    if ! git_version=$(git version 2>/dev/null) || ! printf '%s\n' "$git_version" | awk '
        {
            split($3, version, /[.]/)
            exit !($1 == "git" && $2 == "version" && $3 ~ /^[0-9]+[.][0-9]+([.]|$)/ &&
                (version[1] + 0 > 2 || (version[1] + 0 == 2 && version[2] + 0 >= 45)))
        }'; then
        echo "viewer/check.sh: Git 2.45 or newer is required for commit evidence tests" >&2
        exit 1
    fi
    native_target=$(rustc -vV | sed -n 's/^host: //p')
    echo "viewer: native and WASM checks"
    stage viewer-format
    cargo fmt --all -- --check
    stage viewer-clippy
    cargo clippy --locked --workspace --all-targets -- -D warnings
    stage viewer-clippy-wasm
    cargo clippy --locked --target "$wasm_target" -p gosanja-viewer-web -p gosanja-viewer-map-wasm --lib -- -D warnings
    stage viewer-tests
    cargo test --locked --workspace --all-targets
    stage viewer-doctests
    cargo test --locked --workspace --doc
    stage viewer-audit
    cargo deny --locked --target "$native_target" check
    cargo deny --locked --target "$wasm_target" check
    stage viewer-wasm-model
    if ! wasm_artifact=$(cargo build --locked -p gosanja-viewer-model --example wasm_smoke \
        --target "$wasm_target" --message-format=json-render-diagnostics); then
        printf '%s\n' "$wasm_artifact" >&2
        exit 1
    fi
    printf '%s\n' "$wasm_artifact" | node model/tests/wasm-smoke.mjs
fi

fixtures=$(cd ../fixtures && pwd)
manifest=$(pwd)/Cargo.toml
scratch=$(mktemp -d "${TMPDIR:-/tmp}/gosanja-web.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
trap 'exit 1' HUP INT TERM
web="$scratch/project/viewer/web"
mkdir -p "$scratch/npm-home" "$web" "$scratch/project/docs/assets"
cp -R web/src web/test web/scripts web/index.html web/package.json web/package-lock.json \
    web/tsconfig.json web/vite.config.ts web/.prettierignore "$web/"
cp -R ../docs/assets/icons "$scratch/project/docs/assets/"
mkdir -p "$scratch/project/fixtures/snapshot-structure-report"
cp ../fixtures/snapshot-structure-report/example.gj "$scratch/project/fixtures/snapshot-structure-report/"

npm_cache=$(npm config get cache)
node_bin=$(dirname "$(node -p 'process.execPath')")
browser_cache=${PLAYWRIGHT_BROWSERS_PATH:-"${XDG_CACHE_HOME:-$HOME/.cache}/ms-playwright"}
web_run() {
    env -i PATH="$node_bin:$PATH" HOME="$scratch/npm-home" TMPDIR="$scratch" \
        npm_config_cache="$npm_cache" PLAYWRIGHT_BROWSERS_PATH="$browser_cache" \
        GOSANJA_FIXTURES="$fixtures" GOSANJA_CAPTURE_DIR="${GOSANJA_CAPTURE_DIR:-}" \
        GOSANJA_STRUCTURE_CORPUS="${GOSANJA_STRUCTURE_CORPUS:-}" \
        GOSANJA_VIEWER_MANIFEST="$manifest" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" \
        RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" "$@"
}

stage viewer-bindings
echo "viewer: generate browser bindings"
cargo build --offline --locked --release --target "$wasm_target" \
    -p gosanja-viewer-web -p gosanja-viewer-map-wasm \
    --message-format=json-render-diagnostics > "$scratch/build.jsonl"
artifact=$(node web-wasm/tests/wasm-artifact.mjs "$scratch/build.jsonl")
wasm-bindgen --target web --out-dir "$web/bindings" --out-name gosanja_web "$artifact"
node web-wasm/tests/bindings-smoke.mjs "$web/bindings/gosanja_web.js" "$fixtures/rust-basic/expected"
node web-wasm/tests/compare-smoke.mjs "$web/bindings/gosanja_web.js" "$fixtures/diff-basic"
map_artifact=$(node web-wasm/tests/wasm-artifact.mjs "$scratch/build.jsonl" gosanja_viewer_map_wasm)
wasm-bindgen --target web --out-dir "$web/bindings" --out-name gosanja_map "$map_artifact"
node map-wasm/tests/bindings-smoke.mjs "$web/bindings/gosanja_map.js" "$web/bindings/gosanja_map_bg.wasm"

cd "$web"
stage viewer-web-install
if ! web_run npm ci --offline --ignore-scripts --no-audit --no-fund --engine-strict; then
    echo "viewer/check.sh: offline web install failed; run 'npm --prefix viewer/web ci --ignore-scripts --no-audit --no-fund' to prepare npm's cache" >&2
    exit 1
fi
if "$browser"; then
    web_run npm run build
    if ! web_run node --input-type=module -e 'import { existsSync } from "node:fs"; import { chromium } from "playwright"; process.exitCode = existsSync(chromium.executablePath()) ? 0 : 1'; then
        echo "viewer/check.sh: install the locked Chromium with 'npm --prefix viewer/web exec -- playwright install chromium'" >&2
        exit 1
    fi
    web_run npm run test:browser
else
    stage viewer-web-check
    web_run npm run check
    stage viewer-web-lint
    echo "viewer: check TypeScript for explicit any"
    web_run node_modules/.bin/oxlint -A all -D typescript/no-explicit-any src
    stage viewer-web-build
    web_run npm run build
fi
