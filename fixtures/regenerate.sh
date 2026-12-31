#!/bin/sh
# Rebuilds the checked-in indexes of the fixtures, and the snapshots that hold the Rust
# adapter's output.
#
# Usage: fixtures/regenerate.sh [--out <dir>] [--indexes-only] [fixture...]
#   fixtures: rust-basic rust-flow rust-recall rust-calls rust-calls-variants rust-targets go-basic
#             go-flow ts-basic ts-flow diff-basic; with none given every fixture is rebuilt.
#
# Indexers record the absolute directory they ran in, so each fixture is copied to the fixed
# path /tmp/gosanja-fixtures/<fixture> and indexed there; build output never lands in the
# repository. That path is shared by every checkout on the machine, so a run holds the lock
# /tmp/gosanja-fixtures.lock for its whole length and stops if another run holds it.
#
# Without --out the checked-in files are replaced. With --out <dir> every file goes to the
# same relative path under <dir> and nothing under fixtures/ is written; the copies are
# indexed at the same fixed path, so the bytes are those of a normal run. --indexes-only
# makes no snapshot.
#
# The Rust indexes and the snapshots run in an environment the script makes: nothing of the
# caller's environment but PATH, the toolchain named in rust-toolchain.toml, and a home and a
# Cargo home made for the run that hold no configuration. Only a fixture's own Cargo
# configuration is in force, and the script stops if any directory above the copies, up to
# the file system's root, holds one. A Rust index is the base layer of this workspace's Rust
# adapter, which analyses with the rust-analyzer libraries it is built with; no rust-analyzer
# of the host is run. The TypeScript indexes are made by the scip-typescript the TypeScript
# adapter pins and patches after `npm ci` with `node indexer/pin.ts apply`.
# GOSANJA_TS_PACKAGE can name the absolute directory of a prepared copy of that
# adapter. The Go indexes are the base layer of the Go adapter, which includes
# scip-go. They show the build for linux-amd64 on any host, with cgo disabled and a
# warm Go module cache. Record the versions in fixtures/README.md.
#
# The snapshots are those of rust-flow, rust-calls, rust-targets and both sides of diff-basic, written
# by this workspace's engine with its Rust adapter, which runs the indexer itself, and that
# of go-basic, go-flow and ts-flow, written by the engine from SCIP or with the adapters.
# The engine and the adapters are built into a temporary directory. GOSANJA_BIN names a
# directory holding gosanja, gosanja-adapter-rust and gosanja-adapter-go to use instead. A
# staged snapshot of a Rust fixture or of go-flow replaces nothing unless every scope of its
# manifest has the calls layer present and its relations hold the call relation from the
# adapter's calls layer that fixtures/README.md names as the fixture's control. The go-flow and
# ts-flow snapshots require base and syntax present. Each snapshot also requires build present
# in every scope and the control file membership documented in fixtures/README.md. A fixture's
# files are put in place only once all of them are staged and checked, so a failed run leaves it
# as it was.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(dirname "$here")
root=/tmp/gosanja-fixtures
lock=$root.lock

die() {
    echo "regenerate: $*" >&2
    exit 1
}

dest=$here
indexes_only=
while [ "$#" -gt 0 ]; do
    case $1 in
    --out)
        [ "$#" -ge 2 ] || die "--out needs a directory"
        # Resolve the destination before anything is created, so that a path into fixtures/
        # is refused without leaving a directory there.
        case $2 in
        /*) out=$2 ;;
        *) out=$(pwd)/$2 ;;
        esac
        existing=$out
        rest=
        while [ ! -d "$existing" ]; do
            rest=/$(basename "$existing")$rest
            existing=$(dirname "$existing")
        done
        case $rest/ in
        */../* | */./*) die "--out: name a directory without . or .. after its existing part" ;;
        esac
        dest=$(cd "$existing" && pwd -P)$rest
        case $dest/ in
        "$(cd "$here" && pwd -P)"/*) die "--out must lie outside $here" ;;
        esac
        mkdir -p "$dest"
        shift 2
        ;;
    --indexes-only)
        indexes_only=1
        shift
        ;;
    --*) die "unknown option: $1" ;;
    *) break ;;
    esac
done

work=$(mktemp -d)
copies=
locked=
cleanup() {
    rm -rf "$work"
    for copy in $copies; do rm -rf "${root:?}/$copy"; done
    if [ -n "$locked" ]; then rm -rf "$lock"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

if ! mkdir "$lock" 2>/dev/null; then
    holder=$(cat "$lock/pid" 2>/dev/null || echo unknown)
    die "$root is in use by process $holder; if that process is gone, remove $lock"
fi
locked=1
echo $$ >"$lock/pid"

# Cargo reads the configuration of every directory above the one it runs in.
dir=$root
while :; do
    for config in "$dir/.cargo/config" "$dir/.cargo/config.toml"; do
        if [ -e "$config" ]; then
            die "$config would be in force for the copies under $root; move it away first"
        fi
    done
    [ "$dir" != / ] || break
    dir=$(dirname "$dir")
done

ts_package=${GOSANJA_TS_PACKAGE:-$repo/adapters/typescript}
ts_indexer=$ts_package/node_modules/@sourcegraph/scip-typescript/dist/src/main.js
toolchain=$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$repo/rust-toolchain.toml")
[ -n "$toolchain" ] || die "no channel in $repo/rust-toolchain.toml"
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
mkdir -p "$work/home" "$work/cargo-home" "$work/cache" "$work/config"
stage=$work/stage

# rust_env <command...>: runs a command in the environment made for the Rust fixtures.
rust_env() {
    env -i PATH="$PATH" HOME="$work/home" CARGO_HOME="$work/cargo-home" \
        RUSTUP_HOME="$rustup_home" RUSTUP_TOOLCHAIN="$toolchain" CARGO_TARGET_DIR="$work/target" \
        XDG_CACHE_HOME="$work/cache" XDG_CONFIG_HOME="$work/config" "$@"
}

# copy <fixture>: the fixture's sources at the fixed path, without its index or snapshots.
copy() {
    rm -rf "${root:?}/$1"
    mkdir -p "$root/$1"
    copies="$copies $1"
    (cd "$here/$1" && tar --exclude=./index.scip --exclude='./*/index.scip' --exclude=./expected \
        --exclude='./*/expected' -cf - .) | (cd "$root/$1" && tar -xf -)
    # The checkout may be read-only; the copy is the script's own and is removed at the end.
    chmod -R u+w "$root/$1"
}

bin=${GOSANJA_BIN:-$work/tools/debug}
# tools <package>: build the requested Cargo binary once unless supplied by GOSANJA_BIN.
tools() {
    [ -z "${GOSANJA_BIN:-}" ] && [ ! -x "$bin/$1" ] || return 0
    CARGO_TARGET_DIR=$work/tools cargo build --locked --quiet --manifest-path "$repo/Cargo.toml" \
        -p "$1" >&2
}

# rust_index <copy directory> <staged index>: the base layer's index, by the Rust adapter with
# the analyser it is built with. The adapter indexes a locked project only; a fixture without a
# lockfile gets one in the copy, and the copy is all that holds it.
analyser=
rust_index() {
    tools gosanja-adapter-rust
    [ -f "$1/Cargo.lock" ] || (cd "$1" && rust_env cargo generate-lockfile --offline >&2)
    rm -rf "$work/base"
    mkdir "$work/base"
    rust_env "$bin/gosanja-adapter-rust" index --root "$1" --out "$work/base" --layers base >&2
    status=$(grep -o '"base":{"status":"[a-z]*"' "$work/base/result.json" || true)
    [ "$status" = '"base":{"status":"ok"' ] || die "$1: the base layer is $status; nothing replaced"
    analyser=$(grep -o '"name":"rust-analyzer","version":"[^"]*"' "$work/base/result.json" |
        sed 's/.*"version":"\(.*\)"/rust-analyzer \1/')
    mkdir -p "$(dirname "$2")"
    mv "$work/base/index.scip" "$2"
}

# control <table name> <snapshot path relative to fixtures/>: the row's two keys. A key that holds
# backticks stands between double ones.
control() {
    sed -n "/^### Control $1\$/,/^### /p" "$here/README.md" | awk -F ' *[|] *' -v name="\`$2\`" '
        function bare(cell) {
            sub(/^`+ ?/, "", cell)
            sub(/ ?`+$/, "", cell)
            return cell
        }
        $2 == name { print bare($3), bare($4) }'
}

# require_layer <staged snapshot> <snapshot path relative to fixtures/> <layer>
require_layer() {
    scopes=$(grep -o '"layers":{[^}]*}' "$1/manifest.json" | wc -l)
    present=$(grep -o '"layers":{[^}]*"'"$3"'":"present"[^}]*}' "$1/manifest.json" | wc -l)
    if [ "$scopes" -eq 0 ] || [ "$scopes" -ne "$present" ]; then
        die "$2: the $3 layer is present in $present of $scopes scopes; nothing replaced"
    fi
}

# require_build <staged snapshot> <snapshot path relative to fixtures/>
require_build() {
    require_layer "$1" "$2" build
    members=$(control membership "$2")
    [ -n "$members" ] || die "$2: fixtures/README.md names no control membership; nothing replaced"
    file=${members% *}
    key=${members#* }
    if ! grep -F '"path":"'"$file"'"' "$1/files.jsonl" |
        grep -o '"targets":\[[^]]*\]' | grep -qF '"'"${key}"'"'; then
        die "$2: no build membership $file -> $key; nothing replaced"
    fi
}

# require_calls <staged snapshot> <snapshot path relative to fixtures/> <adapter>: the calls layer
# is present and holds the control relation of fixtures/README.md.
require_calls() {
    require_layer "$1" "$2" calls
    keys=$(control relations "$2")
    [ -n "$keys" ] || die "$2: fixtures/README.md names no control relation; nothing replaced"
    from=${keys% *}
    to=${keys#* }
    if ! grep -F "{\"from\":\"$from\",\"to\":\"$to\",\"rel\":\"call\"," "$1/relations.jsonl" |
        grep -qF '"src":"adapter:'"$3"'/calls"}'; then
        die "$2: no call relation $from -> $to from adapter:$3/calls; nothing replaced"
    fi
}

# snapshot <copy directory> <staged snapshot> <snapshot path relative to fixtures/>
snapshot() {
    tools gosanja
    rust_env XDG_CACHE_HOME="$work/cache" "$bin/gosanja" index --without-sources --adapter "$bin/gosanja-adapter-rust" \
        --root "$1" --out "$2" >&2
    require_calls "$2" "$3" rust
    require_build "$2" "$3"
}

# install <fixture>: moves everything staged for the fixture to the destination.
install() {
    (cd "$stage/$1" && find . -name index.scip -o -name expected -prune) | while read -r path; do
        target=$dest/$1/${path#./}
        mkdir -p "$(dirname "$target")"
        rm -rf "$target"
        mv "$stage/$1/${path#./}" "$target"
    done
}

# go_env <command...>: keep the tool search path and module cache. Use the
# fixture run's home and offline Go settings for both the adapter and the engine.
go_env() {
    env -i PATH="$PATH" HOME="$work/home" XDG_CACHE_HOME="$work/cache" \
        GOMODCACHE="$go_mod_cache" GOPROXY=off GOSUMDB=off GOENV=off GOTOOLCHAIN=local \
        GOWORK=off CGO_ENABLED=0 GOFLAGS=-mod=readonly "$@"
}

# go_snapshot <copy directory> <staged snapshot>: the Go adapter's snapshot.
go_snapshot() {
    go_env "$bin/gosanja" index --without-sources --adapter "$bin/gosanja-adapter-go" --target linux-amd64 \
        --root "$1" --out "$2" >&2
    require_layer "$2" go-flow/expected base
    require_layer "$2" go-flow/expected syntax
    require_calls "$2" go-flow/expected go
    require_build "$2" go-flow/expected
}

# ts_env <command...>: runs a command with PATH, a home of the run's and a fixed locale alone,
# as the TypeScript adapter runs its indexer.
ts_env() {
    env -i PATH="$PATH" HOME="$work/home" LANG=C LC_ALL=C TZ=UTC "$@"
}

# ts_snapshot <copy directory> <staged snapshot>: the TypeScript adapter's snapshot, with its
# base, syntax and build layers present and the control membership of fixtures/README.md.
ts_snapshot() {
    tools gosanja
    ts_env "$bin/gosanja" index --without-sources --adapter "$ts_package/bin/gosanja-adapter-typescript" \
        --root "$1" --out "$2" >&2
    require_layer "$2" ts-flow/expected base
    require_layer "$2" ts-flow/expected syntax
    require_build "$2" ts-flow/expected
}

# One Rust fixture: index, and with a snapshot path its snapshot.
rust_fixture() {
    fixture=$1
    copy "$fixture"
    rust_index "$root/$fixture" "$stage/$fixture/index.scip"
    if [ -n "${2:-}" ] && [ -z "$indexes_only" ]; then
        snapshot "$root/$fixture" "$stage/$fixture/expected" "$fixture/expected"
    fi
    install "$fixture"
    echo "$fixture: $analyser"
}

# rust-basic has no layers of the adapter's: its snapshot is what the engine makes of the index
# alone, and spec/examples/rust-basic is that snapshot again.
rust_basic() {
    copy rust-basic
    rust_index "$root/rust-basic" "$stage/rust-basic/index.scip"
    if [ -z "$indexes_only" ]; then
        tools gosanja
        rust_env "$bin/gosanja" index --without-sources --scip "$stage/rust-basic/index.scip" \
            --root "$root/rust-basic" --out "$stage/rust-basic/expected" >&2
        rust_env "$bin/gosanja" validate "$stage/rust-basic/expected" --root "$root/rust-basic" >&2
    fi
    install rust-basic
    if [ -z "$indexes_only" ] && [ "$dest" = "$here" ]; then
        rm -rf "$repo/spec/examples/rust-basic"
        cp -R "$here/rust-basic/expected" "$repo/spec/examples/rust-basic"
    fi
    echo "rust-basic: $analyser"
}

# Copies of one package, each indexed in its own directory.
rust_variants() {
    copy rust-calls-variants
    for variant in "$here"/rust-calls-variants/*/; do
        name=$(basename "$variant")
        rust_index "$root/rust-calls-variants/$name" "$stage/rust-calls-variants/$name/index.scip"
    done
    install rust-calls-variants
    echo "rust-calls-variants: $analyser"
}

# The two sides share the path dependencies under deps/, so the whole fixture is copied, and
# each side is indexed and then snapshotted from the same copy.
diff_basic() {
    copy diff-basic
    for side in old new; do
        rust_index "$root/diff-basic/$side" "$stage/diff-basic/$side/index.scip"
        if [ -z "$indexes_only" ]; then
            snapshot "$root/diff-basic/$side" "$stage/diff-basic/$side/expected" "diff-basic/$side/expected"
        fi
    done
    install diff-basic
    echo "diff-basic: $analyser"
}

# go_fixture <fixture>: stage the adapter's base layer and the fixture's snapshot.
go_fixture() {
    go_mod_cache=$(GOTOOLCHAIN=local GOWORK=off go env GOMODCACHE)
    if [ -z "${GOSANJA_BIN:-}" ] && [ ! -x "$bin/gosanja-adapter-go" ]; then
        mkdir -p "$bin"
        (cd "$repo/adapters/go" && go_env go build -o "$bin/gosanja-adapter-go" ./cmd/gosanja-adapter-go)
    fi
    copy "$1"
    rm -rf "$work/go-base"
    mkdir -p "$work/go-base" "$stage/$1"
    go_env "$bin/gosanja-adapter-go" index --root "$root/$1" --out "$work/go-base" --layers base \
        --target linux-amd64 >&2
    status=$(grep -o '"base":{"status":"[a-z]*"' "$work/go-base/result.json" || true)
    [ "$status" = '"base":{"status":"ok"' ] || die "$1: the base layer is $status; nothing replaced"
    version=$(grep -o '"name":"scip-go","version":"[^"]*"' "$work/go-base/result.json" |
        sed 's/.*"version":"\(.*\)"/scip-go \1/')
    mv "$work/go-base/index.scip" "$stage/$1/index.scip"
    if [ -z "$indexes_only" ]; then
        tools gosanja
        if [ "$1" = go-basic ]; then
            go_env "$bin/gosanja" index --without-sources --scip "$stage/$1/index.scip" \
                --root "$root/$1" --out "$stage/$1/expected" >&2
        else
            go_snapshot "$root/$1" "$stage/$1/expected"
        fi
        go_env "$bin/gosanja" validate "$stage/$1/expected" --root "$root/$1" >&2
    fi
    install "$1"
    echo "$1: $version"
}

[ "$#" -gt 0 ] || set -- rust-basic rust-flow rust-recall rust-calls rust-calls-variants rust-targets go-basic go-flow ts-basic ts-flow diff-basic
for fixture in "$@"; do
    case $fixture in
    rust-basic) rust_basic ;;
    rust-recall) rust_fixture "$fixture" ;;
    rust-flow | rust-calls | rust-targets) rust_fixture "$fixture" snapshot ;;
    rust-calls-variants) rust_variants ;;
    diff-basic) diff_basic ;;
    go-basic | go-flow) go_fixture "$fixture" ;;
    ts-basic)
        ts_env node "$ts_package/indexer/pin.ts" check
        copy ts-basic
        (cd "$root/ts-basic" && ts_env node "$ts_indexer" index --no-progress-bar >&2)
        mkdir -p "$stage/ts-basic"
        mv "$root/ts-basic/index.scip" "$stage/ts-basic/index.scip"
        install ts-basic
        echo "ts-basic: scip-typescript $(ts_env node "$ts_indexer" --version)"
        ;;
    ts-flow)
        ts_env node "$ts_package/indexer/pin.ts" check
        # The index is the adapter's base layer: the indexer's, less the Svelte document.
        copy ts-flow
        rm -rf "$work/ts-base"
        mkdir "$work/ts-base"
        ts_env "$ts_package/bin/gosanja-adapter-typescript" index --root "$root/ts-flow" \
            --out "$work/ts-base" --layers base >&2
        mkdir -p "$stage/ts-flow"
        mv "$work/ts-base/index.scip" "$stage/ts-flow/index.scip"
        if [ -z "$indexes_only" ]; then
            ts_snapshot "$root/ts-flow" "$stage/ts-flow/expected"
        fi
        install ts-flow
        echo "ts-flow: scip-typescript $(ts_env node "$ts_indexer" --version)"
        ;;
    *) die "unknown fixture: $fixture" ;;
    esac
done
