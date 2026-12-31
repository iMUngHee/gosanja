#!/bin/sh
set -eu

# Arguments: engine, snapshot, config, JSON report, expected paths (JSON), grouping.
engine=$1 snapshot=$2 config=$3 report=$4 expected=$5 grouping=$6
status=0
if [ "$grouping" = workspace-package ]; then
    sh "$(dirname "$0")/check-packages.sh" "$engine" "$snapshot" "$config" "$report" || status=$?
    [ -s "$report" ] || exit 1
else
    "$engine" structure check "$snapshot" --config "$config" --format json >"$report" || status=$?
    case $status in
        0|1|4) ;;
        *) echo "self-check: structure check failed (exit $status)" >&2; exit 1 ;;
    esac
fi

jq -r --argjson status "$status" --arg grouping "$grouping" \
    --slurpfile inventory "$expected" --slurpfile files "$snapshot/files.jsonl" \
    --slurpfile gaps "$snapshot/gaps.jsonl" '
    def matches($path; $patterns):
        any($patterns[];
            . as $pattern |
            $pattern == "." or $path == $pattern
            or (($pattern | endswith("/")) and ($path | startswith($pattern))));
    def location:
        if .path then .path elif .record then "\(.record.file):\(.record.line)"
        else (.groups | join(", ")) end;
    def diagnostic: "\(.)\n" | stderr | empty;

    [$files[].path] as $paths |
    [$gaps[] | select(.gap == "failed-layer")] as $failed_layers |
    [.rules[] | select(has("allowed") and ((.workspace != null) == ($grouping == "workspace-package")))] as $rules |
    if $rules == [] then error("self-check: expected an allowed-dependencies rule") else . end |
    if $inventory[0] == [] then error("self-check: empty production source inventory") else . end |
    ($failed_layers[] | "self-check: failed layer \(. | tojson)" | diagnostic),
    (.rules[].violations[] | select(.kind == "cycle") |
        "self-check: cycle of \(.members | length): \(.members | join(", "))" | diagnostic),
    (.rules[] | select(.kind == "no-cycles" and .status == "indeterminate") |
        ("self-check: \(.name) held, \(.coverage.held.count) directions could close a cycle" | diagnostic),
        (.coverage.notes[] | select(.reason != "observation-note" and .reason != "no-direct-definition") |
            "self-check: \(.reason) \(location)" | diagnostic)),
    ($rules[] |
        .coverage as $coverage |
        ($inventory[0] - ($paths | map(select(matches(.; $coverage.include)
            and (matches(.; $coverage.exclude) | not))))) as $missing |
        [$coverage.notes[] |
            select(.reason == "unassigned-file" or .reason == "overlapping-groups"
                or .reason == "empty-group")] as $unowned |
        ($missing[] | "self-check: production source absent from the snapshot or outside policy scope: \(.)" | diagnostic),
        ($unowned[] | "self-check: \(.reason) \(location)" | diagnostic),
        (if $grouping == "module" then
            (.violations[] |
                "self-check: violation \(.sites[0].file):\(.sites[0].line)  \(.from) -> \(.to) (\(.scope))" |
                diagnostic),
            (if $coverage.held.count > 0 then
                "self-check: held \($coverage.held.count) directions" | diagnostic,
                ($coverage.notes[] | select(.record != null) |
                    "self-check: \(.reason) \(location)" | diagnostic)
             else empty end)
         else empty end),
        (if $status != 0 or $missing != [] or $unowned != [] or $failed_layers != []
            or $coverage.held.count > 0 or .violations != [] then "" | halt_error(1)
         else "policy passed: \($coverage.files) files, \($coverage.groups) groups, \($coverage["observed-pairs"]) observed directions"
         end))
' "$report"
