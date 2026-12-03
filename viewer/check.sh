#!/bin/sh
set -eu
cd "$(dirname "$0")"

wasm_target=wasm32-unknown-unknown
wasm_libdir=$(rustc --print target-libdir --target "$wasm_target")
set -- "$wasm_libdir"/libstd-*.rlib
if [ ! -f "$1" ]; then
    echo "viewer/check.sh: install the pinned toolchain's WASM standard library with 'rustup target add $wasm_target'" >&2
    exit 1
fi
if ! command -v node >/dev/null 2>&1; then
    echo "viewer/check.sh: Node is required to run the WASM smoke test" >&2
    exit 1
fi
native_target=$(rustc -vV | sed -n 's/^host: //p')
echo "viewer: native and WASM checks"
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
cargo test --locked --workspace --doc
cargo deny --locked --target "$native_target" check
cargo deny --locked --target "$wasm_target" check
if ! wasm_artifact=$(cargo build --locked --workspace --example wasm_smoke \
    --target "$wasm_target" --message-format=json-render-diagnostics); then
    printf '%s\n' "$wasm_artifact" >&2
    exit 1
fi
printf '%s\n' "$wasm_artifact" | node model/tests/wasm-smoke.mjs
