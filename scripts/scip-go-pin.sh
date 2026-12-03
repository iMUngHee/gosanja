#!/bin/sh
# Verify the embedded Go indexer offline, or reproduce it in a new directory.
set -eu

fail() {
    echo "scip-go-pin: $*" >&2
    exit 1
}

case "$#: ${1:-}" in
"1: check" | "2: vendor") ;;
*) fail "usage: scripts/scip-go-pin.sh check | vendor <new-directory>" ;;
esac

caller=$PWD
cd "$(dirname "$0")/.."
repo=$(pwd -P)
dir=$repo/adapters/go/indexer
tree=$dir/scip-go
pin=$dir/pin.json
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

if command -v sha256sum >/dev/null 2>&1; then
    sha256() { sha256sum <"$1" | cut -d ' ' -f 1; }
elif command -v shasum >/dev/null 2>&1; then
    sha256() { shasum -a 256 <"$1" | cut -d ' ' -f 1; }
else
    fail "neither sha256sum nor shasum is on PATH"
fi

module=$(jq -er .module "$pin")
version=$(jq -er .version "$pin")
patched_version=${version#v}+gosanja.$(jq -er .patch_set "$pin")
jq -er '.patches | keys[] as $name | $name + " " + .[$name]' "$pin" >"$scratch/patches"
for file in "$dir"/patches/*; do
    name=${file##*/}
    awk -v name="$name" '$1 == name { found = 1 } END { exit !found }' "$scratch/patches" ||
        fail "$name is missing from the pin"
done
while read -r name expected; do
    file=$dir/patches/$name
    [ -f "$file" ] && [ "$(sha256 "$file")" = "$expected" ] ||
        fail "$name differs from the pin"
done <"$scratch/patches"

# Hash the entire pristine tree, including names, and check the selected source list.
check_pristine() (
    cd "$1"
    [ -z "$(find . ! -type f ! -type d -print)" ] || fail "the pristine tree contains a special file"
    find . -type f -print | LC_ALL=C sort | sed 's|^\./||' >"$scratch/paths"
    cmp -s "$scratch/paths" "$dir/upstream-files.txt" || fail "the pristine file list differs from the pin"
    while IFS= read -r file; do
        printf '%s  ./%s\n' "$(sha256 "$file")" "$file"
    done <"$scratch/paths" >"$scratch/digest"
    [ "$(sha256 "$scratch/digest")" = "$(jq -er .pristine_sha256 "$pin")" ] ||
        fail "the pristine tree differs from $module@$version"
)

if [ "$1" = vendor ]; then
    case $2 in
    /*) dest=$2 ;;
    *) dest=$caller/$2 ;;
    esac
    [ ! -e "$dest" ] && [ ! -L "$dest" ] || fail "$dest already exists"
    (cd "$repo/adapters/go" && GOWORK=off go mod download -json "$module@$version") >"$scratch/download"
    jq -e --arg version "$version" --arg sum "$(jq -er .sum "$pin")" --arg commit "$(jq -er .commit "$pin")" '
        .Version == $version and .Sum == $sum and (.Origin.Hash // $commit) == $commit
    ' "$scratch/download" >/dev/null || fail "module download does not match the pin"
    source=$(jq -er .Dir "$scratch/download")
    while IFS= read -r file; do
        mkdir -p "$scratch/source/$(dirname "$file")"
        cp "$source/$file" "$scratch/source/$file"
    done <"$dir/upstream-files.txt"
    chmod -R u+w "$scratch/source"
    check_pristine "$scratch/source"
    while read -r name _; do
        patch -f -s -p1 -d "$scratch/source" <"$dir/patches/$name" || fail "$name did not apply"
    done <"$scratch/patches"
    mv "$scratch/source" "$dest"
    echo "scip-go pin: reproduced $patched_version in $dest"
    exit 0
fi

[ "$(sha256 "$dir/LICENSE-BSD")" = "$(jq -er .fingerprint_licence_sha256 "$pin")" ] ||
    fail "the Go Authors fingerprint licence differs from the pin"
[ "$(cat "$tree/internal/index/version.txt")" = "$patched_version" ] ||
    fail "the indexer version should be $patched_version"

cp -R "$tree" "$scratch/source"
LC_ALL=C sort -r "$scratch/patches" >"$scratch/reverse"
while read -r name _; do
    patch -R -f -s -p1 -d "$scratch/source" <"$dir/patches/$name" || fail "$name did not reverse"
done <"$scratch/reverse"
check_pristine "$scratch/source"

cd adapters/go
GOWORK=off GOPROXY=off GOTOOLCHAIN=local go list -mod=readonly -m -json all >"$scratch/build"
GOWORK=off GOTOOLCHAIN=local go mod edit -json "$tree/go.mod" >"$scratch/manifest"
jq -se --arg module "$module" --arg version "$version" --arg tree "$tree" --slurpfile manifest "$scratch/manifest" '
    any(.[]; .Path == $module and .Version == $version and .Replace.Dir == $tree) and
    (map({key: .Path, value: .Version}) | from_entries as $versions |
        all($manifest[0].Require[]; $versions[.Path] == .Version))
' "$scratch/build" >/dev/null || fail "the adapter build list differs from the embedded pin"
echo "scip-go pin: $patched_version, source, patches, licence and build list checked"
