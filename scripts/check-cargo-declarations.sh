#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
case $# in
    0)
        scratch=$(mktemp -d)
        trap 'rm -rf "$scratch"' EXIT
        trap 'exit 1' HUP INT TERM
        cargo metadata --locked --offline --no-deps --format-version=1 >"$scratch/engine.json"
        cargo metadata --manifest-path viewer/Cargo.toml --locked --offline --no-deps --format-version=1 >"$scratch/viewer.json"
        set -- "$scratch/engine.json" "$scratch/viewer.json"
        ;;
    2) ;;
    *) echo "usage: scripts/check-cargo-declarations.sh [engine-metadata viewer-metadata]" >&2; exit 1 ;;
esac
cargo run --locked --offline --quiet -p gosanja-adapter-rust --example check_cargo_declarations -- "$@"
