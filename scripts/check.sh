#!/bin/sh
set -eu

caller_cwd=$PWD
cd "$(dirname "$0")/.."
stage() {
    printf '\n== %s\n' "$1"
}

case "$#:${1:-}" in
    0: | 1:--full) mode=full ;;
    1:--fast) mode=fast ;;
    *) echo "usage: scripts/check.sh [--fast|--full]" >&2; exit 1 ;;
esac

stage node-version
scripts/check-node.sh
stage guidance
scripts/check-guidance.sh

if [ "$mode" = fast ]; then
    channel=$(sed -n 's/^channel = "\([^"]*\)"$/\1/p' rust-toolchain.toml)
    [ -n "$channel" ] || { echo "check.sh: missing pinned Rust channel" >&2; exit 1; }
    command -v rustup >/dev/null 2>&1 ||
        { echo "check.sh: install rustup and the pinned rustfmt toolchain" >&2; exit 1; }
    export CARGO_NET_OFFLINE=true
    stage rust-format
    rustup run "$channel" cargo fmt --all -- --check
    stage cycles-format
    rustup run "$channel" cargo fmt --manifest-path tools/cycles/Cargo.toml -- --check
    stage viewer-format
    rustup run "$channel" cargo fmt --manifest-path viewer/Cargo.toml --all -- --check
    exit 0
fi

stage cargo-declarations
scripts/check-cargo-declarations.sh
stage analyser-pin
scripts/analyser-pin.sh check
stage rust-format
cargo fmt --all -- --check
stage rust-authored-attributes
cargo run --locked --offline --quiet -p gosanja-adapter-rust --example check_authored_rust
stage rust-clippy
cargo clippy --locked --workspace --all-targets -- -D warnings
stage rust-tests
cargo test --locked --workspace --all-targets
stage rust-doctests
cargo test --locked --workspace --doc
stage rust-audit
cargo deny --locked check
stage cycles
cargo deny --manifest-path tools/cycles/Cargo.toml --locked check
cargo fmt --manifest-path tools/cycles/Cargo.toml -- --check
cargo clippy --locked --manifest-path tools/cycles/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path tools/cycles/Cargo.toml
cargo run --quiet --locked --manifest-path tools/cycles/Cargo.toml -- test
viewer/check.sh

# The TypeScript adapter, in a subshell of its own. Nothing here downloads: a package missing
# from npm's cache fails the gate. Its tests run the adapter in-process, so the launcher's
# empty environment does not protect them; every command below gets an environment of the
# gate's own instead, with npm's cache the one thing read from the caller.
(
    stage adapter-node-isolation
    if ! ts_node=$(command -v node) || ! ts_npm=$(command -v npm) || ! ts_cargo=$(command -v cargo); then
        echo "check.sh: adapters/typescript needs node, npm and cargo on PATH" >&2
        exit 1
    fi

    ts_scratch=$(mktemp -d)
    trap 'rm -rf "$ts_scratch"' EXIT
    npm_cache=$("$ts_npm" config get cache)
    ts_home=$ts_scratch/home
    mkdir "$ts_home"
    # Two empty files: npm refuses one file as both its user and its global configuration.
    : >"$ts_scratch/user-npmrc"
    : >"$ts_scratch/global-npmrc"
    ts_path=$(dirname "$ts_node"):$(dirname "$ts_npm"):$(dirname "$ts_cargo"):/usr/bin:/bin
    # ts_run COMMAND...: COMMAND with the gate's environment alone. A function, so that a value
    # with a space stays one word.
    ts_run() {
        env -i PATH="$ts_path" HOME="$ts_home" LANG=C LC_ALL=C TZ=UTC \
            CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
            ${CARGO_TARGET_DIR:+CARGO_TARGET_DIR="$CARGO_TARGET_DIR"} \
            npm_config_cache="$npm_cache" npm_config_userconfig="$ts_scratch/user-npmrc" \
            npm_config_globalconfig="$ts_scratch/global-npmrc" "$@"
    }
    if ! NODE_OPTIONS=--gate-must-not-see-this ts_run "$ts_node" -e \
        'process.exit(Object.keys(process.env).some((k) => k.startsWith("NODE_")) ? 1 : 0)'; then
        echo "check.sh: a Node setting of the caller reaches the gate's node commands" >&2
        exit 1
    fi
    echo "node isolation check: no NODE_ variable of the caller reaches the gate's node commands"

    stage adapter-ts-install
    if ! ts_run "$ts_npm" --prefix adapters/typescript ci --offline --ignore-scripts --no-audit --no-fund; then
        echo "check.sh: npm's cache lacks part of the adapter's lock; fill it once with" \
            "'npm --prefix adapters/typescript ci', which needs the network" >&2
        exit 1
    fi
    cd adapters/typescript
    stage adapter-ts-pin
    ts_run "$ts_node" indexer/pin.ts apply
    stage adapter-ts-format
    ts_run node_modules/.bin/prettier --check .
    stage adapter-ts-types
    ts_run node_modules/.bin/tsc --noEmit -p .
    stage adapter-ts-lint
    ts_lint="$ts_scratch/eslint"
    mkdir "$ts_lint"
    cp tools/eslint/package.json tools/eslint/package-lock.json tools/eslint/eslint.config.mjs "$ts_lint/"
    if ! ts_run "$ts_npm" --prefix "$ts_lint" ci --offline --ignore-scripts --no-audit --no-fund --engine-strict; then
        echo "check.sh: TypeScript adapter ESLint install failed; prime the tool's lock with" >&2
        echo "npm --prefix adapters/typescript/tools/eslint ci --ignore-scripts --no-audit --no-fund" >&2
        exit 1
    fi
    ts_run "$ts_node" "$ts_lint/node_modules/eslint/bin/eslint.js" --config "$ts_lint/eslint.config.mjs" src
    stage adapter-ts-tests
    ts_run "$ts_node" --test --test-reporter=spec 'test/**/*.test.ts'
)

# The Go adapter. Nothing here downloads: a module missing from the cache fails the gate.
stage go-environment
go_needed=go1.27.3

# Until go_offline_env has run, a go command is an error: it would see the caller's settings.
# The guard comes first in the Go part, so no go command can be placed before it.
if ! real_go=$(command -v go); then
    echo "check.sh: adapters/go needs $go_needed, and there is no go on PATH" >&2
    exit 1
fi
go() {
    echo "check.sh: go $* ran before the gate isolated Go's settings" >&2
    exit 1
}

# go_version_ok WORD: whether the version word `go version` prints is go1.27.3, alone or with
# an `-X:<experiments>` suffix.
go_version_ok() {
    case $1 in
        "$go_needed" | "$go_needed"-X:?*) return 0 ;;
        *) return 1 ;;
    esac
}

for word in go1.27.3 go1.27.3-X:nodwarf5; do
    go_version_ok "$word" || { echo "check.sh: the version check refuses $word" >&2; exit 1; }
done
for word in go1.27.30 go1.26.3 go1.27.3-X:; do
    if go_version_ok "$word"; then
        echo "check.sh: the version check accepts $word" >&2
        exit 1
    fi
done
echo "go version check: accepts go1.27.3 and go1.27.3-X:nodwarf5, refuses go1.27.30, go1.26.3 and go1.27.3-X:"

# go_offline_env SCRATCH: the environment of every go command of the gate, the first ones
# included. The go command fetches a module that GONOPROXY or GOPRIVATE matches straight from
# version control even with GOPROXY=off, an empty exported value does not override the env
# file, and a go command with telemetry on can start a process that inherits all of it. So
# the go commands see a home of the gate's own under SCRATCH with telemetry off; the caller's
# env file is read once, by `go env` alone, for the module cache, GOPATH and the build cache,
# which are kept; and every other Go setting of the caller and of the env file is dropped
# (GOENV=off), Go telemetry's own overrides included: TEST_TELEMETRY_DIR names another
# telemetry directory, and GO_TELEMETRY_CHILD makes a go command act as telemetry's child.
go_offline_env() {
    unset -f go
    unset TEST_TELEMETRY_DIR GO_TELEMETRY_CHILD GO_TELEMETRY_CHILD_UPLOAD
    caller_home=${HOME:-}
    case $(uname) in
    Darwin) caller_config=$caller_home/Library/Application\ Support ;;
    *) caller_config=${XDG_CONFIG_HOME:-$caller_home/.config} ;;
    esac
    case ${GOENV:-} in
    "") env_file=$caller_config/go/env ;;
    off | /*) env_file=$GOENV ;;
    *) env_file=$caller_cwd/$GOENV ;;
    esac
    go_home=$1/home
    for config in "$go_home/.config" "$go_home/Library/Application Support"; do
        mkdir -p "$config/go/telemetry"
        echo off >"$config/go/telemetry/mode"
    done
    export CARGO_HOME="${CARGO_HOME:-$caller_home/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$caller_home/.rustup}"
    export HOME="$go_home" XDG_CONFIG_HOME="$go_home/.config"
    unset GOPRIVATE GONOPROXY GONOSUMDB GOINSECURE
    export GOFLAGS=-mod=readonly GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local GOWORK=off
    gopath=$(GOENV=$env_file go env GOPATH)
    cache=$(GOENV=$env_file go env GOMODCACHE)
    build_cache=$(GOENV=$env_file go env GOCACHE)
    # Defaults the go command derived from the gate's home are the caller's.
    if [ "$gopath" = "$go_home/go" ]; then
        gopath=$caller_home/go
    fi
    if [ "$cache" = "$go_home/go/pkg/mod" ] || [ -z "$cache" ]; then
        cache=${gopath%%:*}/pkg/mod
    fi
    case $build_cache in
    "$go_home"/*)
        case $(uname) in
        Darwin) build_cache=$caller_home/Library/Caches/go-build ;;
        *) build_cache=${XDG_CACHE_HOME:-$caller_home/.cache}/go-build ;;
        esac
        ;;
    esac
    export GOPATH="$gopath" GOMODCACHE="$cache" GOCACHE="$build_cache" GOENV=off
}

go_scratch=$(mktemp -d)
trap 'rm -rf "$go_scratch"' EXIT

# Self-test, before the gate's own go commands: a caller with private-module settings in its
# environment and its env file, telemetry on in its home and in a TEST_TELEMETRY_DIR. Every go
# command the setup starts must run in the gate's home with none of those settings exported,
# the caller's home must stay as it was, and afterwards the settings in force must be empty and
# telemetry off.
(
    test_home=$go_scratch/caller-home
    mkdir -p "$test_home/.config/go/telemetry" "$test_home/telemetry-dir" "$go_scratch/bin"
    echo on >"$test_home/.config/go/telemetry/mode"
    echo on >"$test_home/telemetry-dir/mode"
    printf 'GONOPROXY=example.invalid\nGOPRIVATE=example.invalid\n' >"$test_home/.config/go/env"
    cat >"$go_scratch/bin/go" <<EOF
#!/bin/sh
echo "\$HOME|\${GONOPROXY-}|\${GOPRIVATE-}|\${TEST_TELEMETRY_DIR-}|\${GO_TELEMETRY_CHILD-}" >>"$go_scratch/go.log"
exec "$real_go" "\$@"
EOF
    chmod +x "$go_scratch/bin/go"
    before=$(cd "$test_home" && find . | sort)
    PATH=$go_scratch/bin:$PATH HOME=$test_home GOPRIVATE=example.invalid GONOPROXY=example.invalid
    TEST_TELEMETRY_DIR=$test_home/telemetry-dir
    export PATH HOME GOPRIVATE GONOPROXY TEST_TELEMETRY_DIR
    unset XDG_CONFIG_HOME GOENV
    go_offline_env "$go_scratch/test"
    settings=$(go env GONOPROXY GOPRIVATE | tr -d '\n')
    mode=$(go telemetry)
    if [ -n "$settings" ] || [ "$mode" != off ] ||
        grep -v "^$go_scratch/test/home||||\$" "$go_scratch/go.log" >&2 ||
        [ "$(cd "$test_home" && find . | sort)" != "$before" ]; then
        echo "check.sh: the gate's go commands are not isolated from the caller's Go settings" >&2
        exit 1
    fi
)
echo "go offline check: no private-module or telemetry setting of the caller reaches the gate's go commands"

go_offline_env "$go_scratch"
if [ "$(go telemetry)" != off ]; then
    echo "check.sh: Go telemetry is not off for the gate's go commands" >&2
    exit 1
fi
word=$(go version | awk '{ print $3 }')
if ! go_version_ok "$word"; then
    echo "check.sh: adapters/go needs $go_needed, and go version reports ${word:-nothing}" >&2
    exit 1
fi
echo "go version: $word"

stage go-format
unformatted=$(gofmt -l adapters/go)
if [ -n "$unformatted" ]; then
    echo "check.sh: gofmt -l adapters/go lists files that are not formatted:" >&2
    echo "$unformatted" >&2
    exit 1
fi
echo "gofmt -l adapters/go: nothing to format"

stage go-cache
cd adapters/go
# The pin check lists every module of the graph with its details, which a download leaves out.
if ! go mod download || ! go list -m -json all >/dev/null; then
    echo "check.sh: the module cache lacks part of the adapter's module graph; fill it once with" \
        "'go mod download' and 'go list -m -json all' in adapters/go, which need the network" >&2
    exit 1
fi
# The adapter's tests run go on fixtures/go-flow, which has a module graph of its own.
if ! (cd ../../fixtures/go-flow && go mod download && go list -m -json all >/dev/null); then
    echo "check.sh: the module cache lacks part of fixtures/go-flow's module graph; fill it once with" \
        "'go mod download' and 'go list -m -json all' in fixtures/go-flow, which need the network" >&2
    exit 1
fi
stage go-pin
../../scripts/scip-go-pin.sh check
embedded_go=github.com/scip-code/scip-go
stage go-vet
go vet ./... "$embedded_go/..."
stage go-tests
go test -count=1 -v ./... "$embedded_go/internal/..."
stage go-race
if ! CGO_ENABLED=1 go test -race -count=1 -v -run '^TestConcurrentIndex$' "$embedded_go" >"$go_scratch/scip-go-race.log" 2>&1; then
    cat "$go_scratch/scip-go-race.log" >&2
    echo "check.sh: the embedded Go indexer's race test failed; the race detector needs a C compiler" >&2
    exit 1
fi
cat "$go_scratch/scip-go-race.log"
grep -q '^--- PASS: TestConcurrentIndex ' "$go_scratch/scip-go-race.log" ||
    { echo "check.sh: the embedded Go indexer's race test did not run" >&2; exit 1; }
stage go-verify
go mod verify
