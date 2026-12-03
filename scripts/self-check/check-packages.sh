#!/bin/sh
set -eu

status=0
"$1" structure check "$2" --config "$3" --format json >"$4" || status=$?
case $status in
    0|1|4) ;;
    *) echo "self-check: structure check failed (exit $status)" >&2; exit 1 ;;
esac

jq -r --argjson status "$status" '
    def direction:
        "\(.from) -> \(.to) (\(if .scope == "production" then "src" else .scope end))";
    def location: "\(.file):\(.line)";
    def hold_location:
        if .record then "snapshot \(.record | location)"
        else {file: .path, line} | location end;
    def diagnostic: "\(.)\n" | stderr | empty;
    def direction_key: [.from, .to, .scope];

    [.rules[].workspace | select(. != null)] as $packages |
    if ($packages | length) == 0 then error("self-check: no workspace-package dependency rule") else . end |
    ($packages[] |
        [.internal[] | select(.forbidden) | direction_key] as $confirmed |
        (.internal[] | "\(direction): \(.count)"),
        (if (.["unresolved-external"] | length) > 0 then
            "Unresolved external targets in declared packages:",
            (.["unresolved-external"][] | "\(direction): \(.count)")
         else empty end),
        (.internal[] | select(.forbidden) |
            "self-check: violation \(.site | location)  \(direction)" | diagnostic),
        (.["unresolved-external"][] | select(.forbidden) | direction_key as $key |
            select(any($confirmed[]; . == $key) | not) |
            "self-check: forbidden unresolved reference \(.site | location)  \(direction)" | diagnostic),
        (.holds[] |
            "self-check: held \(hold_location)  \(.reason)\(if .gap then " (\(.gap))" else "" end)\(if .record and .path then " \(.path)" else "" end)" | diagnostic),
        (.["undeclared-packages"][] |
            "self-check: undeclared package \(.site | location)  \(.manager):\(.name)" | diagnostic)),
    (if $status != 0 or any($packages[]; (.["undeclared-packages"] | length) > 0 or
         (.holds | length) > 0 or any(.["unresolved-external"][]; .forbidden))
     then "" | halt_error(1) else empty end)
' "$4"
