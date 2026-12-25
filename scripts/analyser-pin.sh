#!/bin/sh
# The pinned rust-analyzer libraries: what is checked in, and that Cargo builds exactly that.
#
# Usage: scripts/analyser-pin.sh check    run by scripts/check.sh; fetches nothing a locked
#                                         build would not
#        scripts/analyser-pin.sh vendor   rebuilds adapters/rust/analyser/vendor from crates.io
#                                         and the patches; needs the network and curl
# Needs cargo, jq, patch, tar and sha256sum or shasum. adapters/rust/analyser/README.md has the
# procedure for moving the pin.
set -eu
cd "$(dirname "$0")/.."
dir=adapters/rust/analyser
pin=$dir/pin.toml

fail() {
    echo "analyser-pin: $*" >&2
    exit 1
}

for tool in cargo jq patch tar; do
    command -v "$tool" >/dev/null 2>&1 || fail "$tool is not on PATH"
done
# sha256 FILE: the file's SHA-256 in hexadecimal. GNU coreutils has sha256sum; macOS has shasum.
if command -v sha256sum >/dev/null 2>&1; then
    sha256() { sha256sum <"$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
    sha256() { shasum -a 256 <"$1" | cut -d' ' -f1; }
else
    fail "neither sha256sum nor shasum is on PATH"
fi

# value KEY: the string `KEY = "..."` holds in pin.toml, which keeps one such line per key.
value() {
    sed -n "s/^$1 = \"\\(.*\\)\"\$/\\1/p" "$pin"
}
# table NAME: the `key = "value"` lines of pin.toml's [NAME] table, as `key value`.
table() {
    awk -v want="[$1]" '
        /^\[/ { inside = ($0 == want); next }
        inside && /^[^#]*=/ {
            key = $1; gsub(/"/, "", key)
            line = $0; sub(/^[^=]*= *"/, "", line); sub(/"[^"]*$/, "", line)
            print key, line
        }' "$pin"
}
# filled NAME FILE: the [NAME] table into FILE. An empty table is an error: every check that
# reads one would pass on nothing.
filled() {
    table "$1" >"$2"
    [ -s "$2" ] || fail "$pin has no entries under [$1]"
}
# digest DIR: one hash over every file's path and content under DIR.
digest() {
    (
        cd "$1"
        find . -type f | LC_ALL=C sort >"$scratch/files"
        while read -r file; do
            printf '%s  %s\n' "$(sha256 "$file")" "$file"
        done <"$scratch/files"
    ) >"$scratch/digest"
    sha256 "$scratch/digest"
}
# patches CRATE FILE: the crate's patch files into FILE, in the order they are applied.
patches() {
    for file in "$dir"/patches/"$1"-*.patch; do
        if [ -f "$file" ]; then echo "$file"; fi
    done >"$2.unsorted"
    LC_ALL=C sort "$2.unsorted" >"$2"
}

version=$(value version)
[ -n "$version" ] || fail "$pin has no version"

check() {
    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"' EXIT
    for name in crates vendored patches licences exceptions; do
        filled "$name" "$scratch/$name"
    done

    # What is checked in is the published crates plus the patches, and nothing else.
    while read -r crate pristine; do
        [ -d "$dir/vendor/$crate" ] || fail "$dir/vendor/$crate is missing"
        grep -q "^$crate " "$scratch/crates" || fail "$crate has no checksum under [crates] in $pin"
        cp -R "$dir/vendor/$crate" "$scratch/$crate"
        patches "$crate" "$scratch/applied"
        [ -s "$scratch/applied" ] || fail "no patch for $crate under $dir/patches"
        LC_ALL=C sort -r "$scratch/applied" >"$scratch/reversed"
        while read -r file; do
            patch -R -f -s -p1 -d "$scratch/$crate" <"$file" >/dev/null ||
                fail "$file does not come off $dir/vendor/$crate cleanly"
        done <"$scratch/reversed"
        found=$(digest "$scratch/$crate")
        [ "$found" = "$pristine" ] ||
            fail "$dir/vendor/$crate without its patches is not $crate $version as published"
    done <"$scratch/vendored"
    for entry in "$dir"/vendor/*; do
        grep -q "^$(basename "$entry") " "$scratch/vendored" ||
            fail "$entry is not a crate $pin lists under [vendored]"
    done
    for file in "$dir"/patches/*; do
        name=$(basename "$file")
        awk -v name="$name" '$1 == name { found = 1 } END { exit !found }' "$scratch/patches" ||
            fail "$name is not listed in $pin"
    done
    while read -r name sum; do
        [ -f "$dir/patches/$name" ] || fail "$dir/patches/$name, which $pin lists, is missing"
        [ "$(sha256 "$dir/patches/$name")" = "$sum" ] ||
            fail "$dir/patches/$name differs from the one $pin records"
        crate=${name%%-[0-9]*}
        grep -q "^$crate " "$scratch/vendored" || fail "$name is for $crate, which is not vendored"
    done <"$scratch/patches"
    for name in LICENSE-MIT LICENSE-APACHE; do
        sum=$(awk -v name="$name" '$1 == name { print $2 }' "$scratch/licences")
        [ -f "$dir/$name" ] || fail "$dir/$name is missing"
        [ "$(sha256 "$dir/$name")" = "$sum" ] || fail "$dir/$name is not the pinned commit's"
    done
    stated=$(sed -n 's/^pub const VERSION: &str = "\(.*\)";$/\1/p' adapters/rust/src/index/load.rs)
    [ "$stated" = "$version+gosanja.$(value patch_set)" ] ||
        fail "adapters/rust/src/index/load.rs names the analyser $stated, not $version+gosanja.$(value patch_set)"
    for bound in lowest highest; do
        name=$(echo "$bound" | tr '[:lower:]' '[:upper:]')
        stated=$(sed -n "s/^pub(super) const $name: (u32, u32) = (\\([0-9]*\\), \\([0-9]*\\));\$/\\1.\\2/p" \
            adapters/rust/src/base/toolchain.rs)
        [ "$stated" = "$(value "toolchain_$bound")" ] ||
            fail "adapters/rust/src/base/toolchain.rs has $stated as the $bound release, $pin $(value "toolchain_$bound")"
    done
    [ "$(sha256 "$dir/rust-analyzer.lock")" = "$(value lock_sha256)" ] ||
        fail "$dir/rust-analyzer.lock is not the pinned commit's Cargo.lock"

    # What Cargo builds: the vendored crates from their paths, the rest from crates.io at the pin.
    cargo metadata --locked --format-version 1 >"$scratch/metadata.json"
    cut -d' ' -f1 "$scratch/vendored" >"$scratch/names"
    vendor="$(pwd -P)/$dir/vendor/"
    raw=-r
    case $(uname -s) in
        MINGW*|MSYS*)
            # Cargo emits native Windows paths. Keep jq's package list LF-only for comm.
            vendor=$(cygpath -w "$vendor")
            raw=-br
            ;;
    esac
    jq "$raw" --arg version "$version" --arg root "$vendor" --rawfile names "$scratch/names" '
        ($names | split("\n") | map(select(. != ""))) as $names
        | (.workspace_members) as $members
        | [.packages[] | select(.name | startswith("ra_ap_"))] as $libraries
        | ($names - [$libraries[].name] | map("\(.) is vendored and is not part of the build")[]),
          ($libraries[]
           | if (.name as $name | $names | index($name)) then
               select(.source != null or (.manifest_path | startswith($root) | not)
                   or (.id as $id | $members | index($id)))
               | "\(.name) is not built from \($root)"
             else
               select(.version != $version or .source != "registry+https://github.com/rust-lang/crates.io-index")
               | "\(.name) \(.version) is not \($version) from crates.io"
             end)' "$scratch/metadata.json" >"$scratch/wrong"
    [ ! -s "$scratch/wrong" ] || fail "$(cat "$scratch/wrong")"

    # Every package the libraries pull in is at a version rust-analyzer itself locks, or is a
    # listed exception; and every listed exception is one that is needed.
    jq "$raw" '
        (.resolve.nodes | map({(.id): .dependencies}) | add) as $edges
        | (.packages | map({(.id): .}) | add) as $packages
        | [.packages[] | select(.name | startswith("ra_ap_")) | .id] as $start
        | { seen: [], todo: $start }
        | until(.todo | length == 0;
            .todo[0] as $id
            | if (.seen | index($id)) then .todo |= .[1:]
              else .seen += [$id] | .todo = (.todo[1:] + ($edges[$id] // [])) end)
        | .seen[] | $packages[.] | select(.name | startswith("ra_ap_") | not)
        | "\(.name) \(.version)"' "$scratch/metadata.json" >"$scratch/closure.unsorted"
    [ -s "$scratch/closure.unsorted" ] || fail "the libraries pull in no package, which cannot be"
    LC_ALL=C sort -u "$scratch/closure.unsorted" >"$scratch/closure"
    awk '/^name = /{ gsub(/"/, "", $3); name = $3 } /^version = "/{ gsub(/"/, "", $3); print name, $3 }' \
        "$dir/rust-analyzer.lock" >"$scratch/reference.unsorted"
    [ -s "$scratch/reference.unsorted" ] || fail "$dir/rust-analyzer.lock names no package"
    LC_ALL=C sort -u "$scratch/reference.unsorted" >"$scratch/reference"
    LC_ALL=C comm -23 "$scratch/closure" "$scratch/reference" >"$scratch/moved.pairs"
    tr ' ' '@' <"$scratch/moved.pairs" >"$scratch/moved"
    cut -d' ' -f1 "$scratch/exceptions" >"$scratch/allowed.unsorted"
    LC_ALL=C sort -u "$scratch/allowed.unsorted" >"$scratch/allowed"
    LC_ALL=C comm -23 "$scratch/moved" "$scratch/allowed" >"$scratch/unlisted"
    [ ! -s "$scratch/unlisted" ] ||
        fail "not at a version rust-analyzer locks and not an exception in $pin: $(tr '\n' ' ' <"$scratch/unlisted")"
    LC_ALL=C comm -13 "$scratch/moved" "$scratch/allowed" >"$scratch/stale"
    [ ! -s "$scratch/stale" ] ||
        fail "listed as an exception in $pin and not needed: $(tr '\n' ' ' <"$scratch/stale")"
    count=$(wc -l <"$scratch/closure")
    echo "analyser pin: rust-analyzer libraries $version, patch set $(value patch_set)," \
        "$((count)) packages checked"
}

vendor() {
    command -v curl >/dev/null 2>&1 || fail "curl is not on PATH"
    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"' EXIT
    filled crates "$scratch/crates"
    while read -r crate sum; do
        url=https://static.crates.io/crates/$crate/$crate-$version.crate
        curl --fail --silent --show-error --location --output "$scratch/$crate.crate" "$url"
        [ "$(sha256 "$scratch/$crate.crate")" = "$sum" ] || fail "$url is not the file $pin records"
        mkdir "$scratch/$crate"
        tar -xzf "$scratch/$crate.crate" -C "$scratch/$crate" --strip-components 1
        echo "$crate as published, for [vendored] in $pin: $(digest "$scratch/$crate")"
        patches "$crate" "$scratch/applied"
        while read -r file; do
            patch -f -s -p1 -d "$scratch/$crate" <"$file"
        done <"$scratch/applied"
        rm -rf "$dir/vendor/$crate"
        mkdir -p "$dir/vendor"
        mv "$scratch/$crate" "$dir/vendor/$crate"
    done <"$scratch/crates"
}

case ${1:-} in
check) check ;;
vendor) vendor ;;
*)
    echo "usage: scripts/analyser-pin.sh check|vendor" >&2
    exit 2
    ;;
esac
