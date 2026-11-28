#!/bin/sh
# The live check: what the gate does not run. The Rust fixtures are regenerated, by this
# workspace's Rust adapter with the analyser it is built with, in the environment
# fixtures/regenerate.sh makes, and compared with what is checked in; the adapter's ignored
# tests run in the caller's own environment; and the Go adapter runs against the real scip-go
# and go. It needs the Go indexer and Go version named in fixtures/README.md, cargo with a
# working compiler and linker, rustup with its proxies, and inotifywait (inotify-tools); it
# installs nothing. Build and output directories go under /var/tmp.
#
# Usage: scripts/check-live.sh
set -eu
cd "$(dirname "$0")/.."

for tool in cargo rustc rustup inotifywait go scip-go; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "check-live: $tool is not on PATH; this check needs it and installs nothing" >&2
        exit 1
    fi
done

echo "cargo: $(cargo --version)"
echo "rustc: $(rustc --version)"
echo "rustup: $(rustup --version 2>/dev/null)"
# The oldest and the newest compiler release the Rust adapter's analyser is checked on.
for toolchain in 1.90.0 1.100.0; do
    if ! rustup run "$toolchain" rustc --version >/dev/null 2>&1; then
        echo "check-live: the toolchain $toolchain is not installed; this check needs it and installs nothing" >&2
        exit 1
    fi
done
echo "inotifywait: $(inotifywait --help 2>&1 | head -n 1)"
scip_go=$(scip-go --version 2>/dev/null)
go_word=$(go version | awk '{ print $3 }')
echo "scip-go: $scip_go"
echo "go: $(go version)"

# fixtures/README.md names scip-go 0.2.10 built with Go 1.27.3; a version word may carry an
# -X:<experiments> suffix.
if [ "$scip_go" != 0.2.10 ]; then
    echo "check-live: scip-go is '$scip_go'; fixtures/README.md names 0.2.10" >&2
    exit 1
fi
case $go_word in
go1.27.3 | go1.27.3-X:?*) ;;
*)
    echo "check-live: go is '$go_word'; fixtures/README.md names Go 1.27.3" >&2
    exit 1
    ;;
esac

# The checked-in indexes and snapshots are what a fresh run gives at the fixed path. The run
# writes into a scratch destination and this script compares; nothing under fixtures/ is
# written.
fresh=$(mktemp -d /var/tmp/check-live.XXXXXX)
trap 'rm -rf "$fresh"' EXIT
for run in one two; do
    if ! TMPDIR=/var/tmp fixtures/regenerate.sh --out "$fresh/rust-targets-$run" rust-targets 2>"$fresh/log"; then
        tail -n 20 "$fresh/log" >&2
        echo "check-live: rust-targets regeneration $run failed" >&2
        exit 1
    fi
done
if ! diff -r "$fresh/rust-targets-one/rust-targets" "$fresh/rust-targets-two/rust-targets" >"$fresh/diff" 2>&1; then
    echo "check-live: the two rust-targets regenerations differ:" >&2
    cat "$fresh/diff" >&2
    exit 1
fi
fixtures="rust-basic rust-flow rust-recall rust-calls rust-calls-variants rust-targets diff-basic"
# shellcheck disable=SC2086 # the fixture names are words
if ! TMPDIR=/var/tmp fixtures/regenerate.sh --out "$fresh/out" $fixtures 2>"$fresh/log"; then
    tail -n 20 "$fresh/log" >&2
    echo "check-live: fixtures/regenerate.sh failed" >&2
    exit 1
fi
differs=
for path in $(cd "$fresh/out" && find . \( -name index.scip -o -name expected \) -prune -print | sort); do
    path=${path#./}
    if ! diff -r "$fresh/out/$path" "fixtures/$path" >"$fresh/diff" 2>&1; then
        echo "check-live: a fresh run gives another fixtures/$path:" >&2
        head -n 20 "$fresh/diff" >&2
        differs=1
    fi
done
if [ -n "$differs" ]; then
    exit 1
fi
echo "fixtures/regenerate.sh $fixtures: every checked-in index and snapshot reproduced byte for byte"

cargo test --locked -p gosanja-adapter-rust --test live -- --ignored --test-threads=1

# go-flow: scip-go's index bytes vary from run to run, so a fresh run is checked by its
# snapshot, not by its index.
if ! TMPDIR=/var/tmp fixtures/regenerate.sh --out "$fresh/go" go-flow 2>"$fresh/log"; then
    tail -n 20 "$fresh/log" >&2
    echo "check-live: fixtures/regenerate.sh go-flow failed" >&2
    exit 1
fi
if ! diff -r "$fresh/go/go-flow/expected" fixtures/go-flow/expected >"$fresh/diff" 2>&1; then
    echo "check-live: a fresh run gives another fixtures/go-flow/expected:" >&2
    head -n 20 "$fresh/diff" >&2
    exit 1
fi
echo "fixtures/regenerate.sh go-flow: the checked-in snapshot reproduced byte for byte"

(cd adapters/go && GOFLAGS=-mod=readonly GOPROXY=off GOTOOLCHAIN=local GOWORK=off TMPDIR=/var/tmp \
    go test -tags live -count=1 -v -run '^TestLive' ./cmd/gosanja-adapter-go)
