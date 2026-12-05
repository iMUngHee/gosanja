#!/bin/sh
set -eu

node_version_ok() {
    awk -v version="$1" 'BEGIN {
        if (version !~ /^(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)$/)
            exit 1
        split(version, n, ".")
        exit !(n[1] >= 24 || (n[1] == 22 && (n[2] > 23 || (n[2] == 23 && n[3] >= 4))))
    }'
}

for version in 22.23.4 22.24.0 24.0.0 25.0.0 26.12.0; do
    node_version_ok "$version" || { echo "check-node: version check refuses $version" >&2; exit 1; }
done
for version in 21.99.99 22.23.3 23.0.0 23.999.999 v22.23.4 22.23. 24.0.0-rc.1 24.0.0.1 024.0.0 ''; do
    if node_version_ok "$version"; then
        echo "check-node: version check accepts '$version'" >&2
        exit 1
    fi
done

if ! version=$(node --version 2>/dev/null) || ! node_version_ok "${version#v}"; then
    echo "check-node: use Node 22.23.4 through 22.x, or Node 24 or later (found ${version:-none})" >&2
    exit 1
fi
printf 'node version: %s\n' "$version"
