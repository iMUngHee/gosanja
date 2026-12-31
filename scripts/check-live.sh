#!/bin/sh
# Run the live checks outside the gate: fixture regeneration and the adapters' live tests.
# See docs/CONVENTIONS.md for the sections, their prerequisites and path selection.
set -eu
cd "$(dirname "$0")/.."

all_sections="rust-repeat rust-fixtures rust-live go-fixtures go-live ts-fixtures ts-live viewer-browser"

usage() {
    cat <<USAGE
Usage: scripts/check-live.sh [section... | --changed <base>]
Sections: $all_sections
With no arguments, run all sections.
USAGE
}

die() {
    echo "check-live: $*" >&2
    exit 1
}

sections=
case ${1:-} in
-h | --help)
    [ "$#" -eq 1 ] || die "$1 takes no other arguments"
    usage
    exit 0
    ;;
--changed)
    [ "$#" -eq 2 ] || die "--changed needs exactly one base commit"
    base=$(git rev-parse --verify --end-of-options "$2^{commit}") || die "invalid base commit: $2"
    # Keep both paths of a rename. Git quotes unusual path names, which select every section
    # if they cannot be matched safely.
    paths=$(git diff --cached --no-renames --name-only "$base" -- &&
        git diff --no-renames --name-only -- &&
        git ls-files --others --exclude-standard) || die "could not list changed paths"
    skip_reason="no matching paths changed since $2"
    while IFS= read -r path; do
        case $path in
        viewer/web/* | viewer/web-wasm/* | viewer/map-scene/* | viewer/map-wasm/* | viewer/model/* | \
            viewer/Cargo.* | viewer/check.sh | viewer/deny.toml | docs/assets/icons/* | \
            fixtures/rust-basic/* | fixtures/go-basic/* | fixtures/go-flow/* | fixtures/ts-basic/*)
            sections="$sections viewer-browser"
            ;;
        esac
        case $path in
        crates/* | spec/* | Cargo.toml | Cargo.lock | rust-toolchain.toml)
            sections=$all_sections
            break
            ;;
        adapters/rust/tests/*) sections="$sections rust-live" ;;
        adapters/rust/*) sections="$sections rust-repeat rust-fixtures rust-live" ;;
        adapters/go/* | fixtures/go-flow/* | scripts/scip-go-pin.sh) sections="$sections go-fixtures go-live" ;;
        fixtures/go-basic/*) sections="$sections go-fixtures" ;;
        adapters/typescript/* | fixtures/ts-flow/*)
            sections="$sections ts-fixtures ts-live"
            ;;
        fixtures/ts-basic/*) sections="$sections ts-fixtures" ;;
        fixtures/rust-targets/*) sections="$sections rust-repeat rust-fixtures" ;;
        fixtures/rust-flow/*) sections="$sections rust-fixtures rust-live" ;;
        fixtures/rust-basic/* | fixtures/rust-recall/* | fixtures/rust-calls/* | \
            fixtures/rust-calls-variants/* | fixtures/diff-basic/*)
            sections="$sections rust-fixtures"
            ;;
        fixtures/regenerate.sh | fixtures/README.md)
            sections="$sections rust-repeat rust-fixtures go-fixtures ts-fixtures"
            ;;
        "") ;;
        viewer/* | CHANGELOG.md | CONTRIBUTING.md | README.md | docs/* | .ai/* | AGENTS.md | CLAUDE.md | .claude/* | \
            scripts/check.sh | scripts/self-check.sh) ;;
        *)
            echo "check-live: no path rule for $path; running all sections"
            sections=$all_sections
            break
            ;;
        esac
    done <<PATHS
$paths
PATHS
    ;;
*)
    skip_reason="not selected on the command line"
    for section do
        case $section in
        "" | *" "*) die "unknown section: $section (see --help)" ;;
        esac
        case " $all_sections " in
        *" $section "*) sections="$sections $section" ;;
        *) die "unknown section: $section (see --help)" ;;
        esac
    done
    if [ "$#" -eq 0 ]; then sections=$all_sections; fi
    ;;
esac

selected() {
    for candidate do
        case " $sections " in
        *" $candidate "*) return 0 ;;
        esac
    done
    return 1
}

for section in $all_sections; do
    if ! selected "$section"; then
        echo "check-live: skip $section ($skip_reason)"
    fi
done
[ -n "$sections" ] || exit 0

tools="cargo rustc"
if selected rust-repeat rust-fixtures rust-live; then tools="$tools rustup"; fi
if selected rust-live go-live ts-live; then tools="$tools inotifywait"; fi
if selected go-fixtures go-live; then tools="$tools go"; fi
if selected ts-fixtures ts-live; then tools="$tools node npm git"; fi
for tool in $tools; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is not on PATH; this check needs it and installs nothing"
done

if selected ts-fixtures ts-live; then scripts/check-node.sh; fi

echo "cargo: $(cargo --version)"
echo "rustc: $(rustc --version)"
if selected rust-repeat rust-fixtures rust-live; then
    echo "rustup: $(rustup --version 2>/dev/null)"
fi
if selected rust-live; then
    # The oldest and newest compiler releases checked by the Rust adapter's live tests.
    for toolchain in 1.90.0 1.101.0; do
        rustup run "$toolchain" rustc --version >/dev/null 2>&1 ||
            die "the toolchain $toolchain is not installed; this check needs it and installs nothing"
    done
fi
if selected rust-live go-live ts-live; then
    echo "inotifywait: $(inotifywait --help 2>&1 | head -n 1)"
fi
if selected go-fixtures go-live; then
    go_version=$(go version)
    go_word=$(printf '%s\n' "$go_version" | awk '{ print $3 }')
    echo "go: $go_version"

    # The Go version word can carry an -X:<experiments> suffix.
    case $go_word in
    go1.27.3 | go1.27.3-X:?*) ;;
    *) die "go is '$go_word'; fixtures/README.md names Go 1.27.3" ;;
    esac
fi

if selected rust-repeat rust-fixtures go-fixtures ts-fixtures ts-live; then
    fresh=$(mktemp -d /var/tmp/check-live.XXXXXX)
    trap 'rm -rf "$fresh"' EXIT
    trap 'exit 1' HUP INT TERM

    if selected ts-fixtures ts-live; then
        # Keep the offline install separate from the caller's adapter and any running gate.
        ts_package=$fresh/typescript
        mkdir "$ts_package" "$fresh/npm-home"
        cp -R adapters/typescript/bin adapters/typescript/indexer adapters/typescript/src \
            adapters/typescript/package.json adapters/typescript/package-lock.json "$ts_package/"
        npm_cache=$(npm config get cache)
        (
            cd "$ts_package"
            ts_run() {
                env -i PATH="$PATH" HOME="$fresh/npm-home" TMPDIR="$fresh" \
                    npm_config_cache="$npm_cache" "$@"
            }
            echo "node: $(ts_run node --version)"
            echo "npm: $(ts_run npm --version)"
            ts_run npm ci --offline --ignore-scripts --no-audit --no-fund --engine-strict ||
                die "offline TypeScript install failed; fill npm's cache with 'npm --prefix adapters/typescript ci' if packages are missing"
            ts_run node indexer/pin.ts apply
        )
    fi

    set -- -p gosanja
    if selected rust-repeat rust-fixtures; then set -- "$@" -p gosanja-adapter-rust; fi
    echo "check-live: build shared tools"
    CARGO_TARGET_DIR="$fresh/tools" cargo build --locked --quiet "$@"
    bin=$fresh/tools/debug
    if selected go-fixtures; then
        (cd adapters/go && CGO_ENABLED=0 GOFLAGS=-mod=readonly GOPROXY=off GOWORK=off GOTOOLCHAIN=local \
            go build -o "$bin/gosanja-adapter-go" ./cmd/gosanja-adapter-go)
    fi
fi

# Rebuild at the fixed fixture paths, staging only in scratch for the comparisons.
regenerate() {
    out=$1
    shift
    if ! TMPDIR=/var/tmp GOSANJA_BIN="$bin" fixtures/regenerate.sh --out "$out" "$@" 2>"$fresh/log"; then
        tail -n 20 "$fresh/log" >&2
        die "regeneration failed: $*"
    fi
}

if selected rust-repeat; then
    echo "== rust-repeat"
    regenerate "$fresh/rust" rust-targets
    regenerate "$fresh/repeat" rust-targets
    if ! diff -r "$fresh/rust/rust-targets" "$fresh/repeat/rust-targets" >"$fresh/diff" 2>&1; then
        cat "$fresh/diff" >&2
        die "the two rust-targets regenerations differ"
    fi
    echo "rust-targets: the two regenerations matched byte for byte"
fi

if selected rust-fixtures; then
    echo "== rust-fixtures"
    set -- rust-basic rust-flow rust-recall rust-calls rust-calls-variants diff-basic
    if ! selected rust-repeat; then set -- "$@" rust-targets; fi
    regenerate "$fresh/rust" "$@"
    differs=
    for path in $(cd "$fresh/rust" && find . \( -name index.scip -o -name expected \) -prune -print | sort); do
        path=${path#./}
        if ! diff -r "$fresh/rust/$path" "fixtures/$path" >"$fresh/diff" 2>&1; then
            echo "check-live: a fresh run gives another fixtures/$path:" >&2
            head -n 20 "$fresh/diff" >&2
            differs=1
        fi
    done
    [ -z "$differs" ] || exit 1
    echo "Rust fixtures: every checked-in index and snapshot reproduced byte for byte"
fi

if selected rust-live; then
    echo "== rust-live"
    cargo test --locked -p gosanja-adapter-rust --test live -- --ignored --test-threads=1
fi

if selected go-fixtures; then
    echo "== go-fixtures"
    regenerate "$fresh/go" go-basic go-flow
    # The build in go-flow's manifest names the whole version word.
    sed "s/\"toolchain\":\"$go_word\"/\"toolchain\":\"go1.27.3\"/" "$fresh/go/go-flow/expected/manifest.json" \
        >"$fresh/manifest.json"
    mv "$fresh/manifest.json" "$fresh/go/go-flow/expected/manifest.json"
    # scip-go's index bytes vary between runs. Compare the engine snapshot.
    for fixture in go-basic go-flow; do
        if ! diff -r "$fresh/go/$fixture/expected" "fixtures/$fixture/expected" >"$fresh/diff" 2>&1; then
            head -n 20 "$fresh/diff" >&2
            die "a fresh run gives another fixtures/$fixture/expected"
        fi
        echo "$fixture: the checked-in snapshot reproduced byte for byte"
    done
    # go-flow's adapter snapshot has sidecars. Also compare the base facts
    # read directly from its checked-in and regenerated SCIP indexes.
    "$bin/gosanja" index --without-sources --scip fixtures/go-flow/index.scip --root fixtures/go-flow \
        --out "$fresh/go/base-checked"
    "$bin/gosanja" index --without-sources --scip "$fresh/go/go-flow/index.scip" --root fixtures/go-flow \
        --out "$fresh/go/base-fresh"
    if ! diff -r "$fresh/go/base-checked" "$fresh/go/base-fresh" >"$fresh/diff" 2>&1; then
        head -n 20 "$fresh/diff" >&2
        die "a fresh run gives different base facts for fixtures/go-flow/index.scip"
    fi
    echo "go-flow: the checked-in SCIP index and the fresh index have equal base snapshots"
fi

if selected go-live; then
    echo "== go-live"
    (cd adapters/go && GOFLAGS=-mod=readonly GOPROXY=off GOTOOLCHAIN=local GOWORK=off TMPDIR=/var/tmp \
        go test -tags live -count=1 -v -run '^TestLive' ./cmd/gosanja-adapter-go)
fi

if selected ts-fixtures; then
    echo "== ts-fixtures"
    GOSANJA_TS_PACKAGE="$ts_package" regenerate "$fresh/ts" ts-basic ts-flow
    # The ts-basic snapshot records only the facts in its standalone SCIP index.
    "$bin/gosanja" index --without-sources --scip "$fresh/ts/ts-basic/index.scip" --root fixtures/ts-basic \
        --out "$fresh/ts/ts-basic/expected"
    for fixture in ts-basic ts-flow; do
        for path in "$fixture/index.scip" "$fixture/expected"; do
            if ! diff -r "$fresh/ts/$path" "fixtures/$path" >"$fresh/diff" 2>&1; then
                head -n 20 "$fresh/diff" >&2
                die "a fresh run gives another fixtures/$path"
            fi
        done
        echo "$fixture: the checked-in index and snapshot reproduced byte for byte"
    done
fi

if selected ts-live; then
    echo "== ts-live"
    env -i PATH="$PATH" TMPDIR="$fresh" GOSANJA_BIN="$bin" GOSANJA_TS_PACKAGE="$ts_package" \
        node --test --test-reporter=spec adapters/typescript/test/write-isolation.live.ts
fi

if selected viewer-browser; then
    echo "== viewer-browser"
    viewer/check.sh --browser
fi
