#!/bin/sh
set -eu
mode=${GOSANJA_FAKE_MODE:-good}
name=fake
version_json='"1"'
languages='["rust"]'
layers=''
contract_version=0.9
build_file=''
build_entry=''
encoding=utf-8
markers=''
requires=''
selects=''
context=''
record=${GOSANJA_FAKE_RECORD:-}
record_argv=''
index_file=''
syntax_file=''
calls_file=''
merged=''
notes=${GOSANJA_FAKE_NOTES:-}
while [ "$#" -ge 2 ]; do
    case "$1" in
        --mode) mode=$2 ;;
        --name) name=$2 ;;
        --version-json) version_json=$2 ;;
        --languages) languages=$2 ;;
        --layers) layers=$2 ;;
        --encoding) encoding=$2 ;;
        --markers) markers=',"markers":'"$2" ;;
        --requires) requires=',"requires":'"$2" ;;
        --selects) selects=',"selects":'"$2" ;;
        --context) context=',"context":'"$2" ;;
        --record) record=$2 ;;
        --record-argv) record_argv=$2 ;;
        --index-file) index_file=$2 ;;
        --syntax-file) syntax_file=$2 ;;
        --calls-file) calls_file=$2 ;;
        --merged) merged=$2 ;;
        --notes) notes=$2 ;;
        --contract) contract_version=$2 ;;
        --build-file) build_file=$2 ;;
        --build-entry) build_entry=$2 ;;
        *) break ;;
    esac
    shift 2
done
# A 0.4 adapter knew no build layer: it offers none, and still writes the build files below.
if [ -z "$layers" ]; then
    if [ "$contract_version" = 0.4 ]; then
        layers='["base","syntax","calls"]'
    else
        layers='["base","syntax","calls","build"]'
    fi
fi
if [ -n "$record" ]; then
    if [ "$mode" = changed-describe ] && [ "$1" = describe ] && [ -s "$record" ]; then
        mode=incompatible
    fi
    printf '%s\n' "$1" >> "$record"
fi
if [ -n "$record_argv" ]; then printf '%s\n' "$@" >> "$record_argv"; fi
case "$1" in
describe)
    contract=$contract_version
    extra=''
    case "$mode" in
        incompatible) contract=1.0 ;;
        old-contract) contract=0.2 ;;
        describe-failed) exit 1 ;;
        invalid-manifest) echo '{}'; exit 0 ;;
        not-offered|skip-not-offered)
            layers='["base","calls","build"]'
            if [ "$contract_version" = 0.4 ]; then layers='["base","calls"]'; fi
            ;;
        extra) extra=',"extra":true' ;;
    esac
    printf '{"contract":"%s","name":"%s","version":%s,"languages":%s,"position_encoding":"%s","layers":%s%s%s%s%s}\n' "$contract" "$name" "$version_json" "$languages" "$encoding" "$layers" "$markers" "$requires" "$selects" "$extra"
    if [ "$mode" = extra-stdout ]; then echo extra; fi
    ;;
index)
    [ "$2" = --root ] && [ "$4" = --out ] || exit 1
    out=$5
    if [ "$mode" = show-cache ]; then printf "%s\n" "$out" >&2; fi
    if [ "$mode" = show-cache-env ]; then printf "GOSANJA_CACHE_DIR=%s\n" "${GOSANJA_CACHE_DIR-<unset>}" >&2; fi
    case "$mode" in
        incompatible|old-contract) echo "incompatible manifest reached index" >&2; exit 88 ;;
        nonzero) exit 1 ;;
        no-result) exit 0 ;;
        not-json) echo '{' > "$out/result.json"; exit 0 ;;
        invalid-result) echo '{"contract":"'"$contract_version"'","layers":{"base":{"status":"invalid"}}}' > "$out/result.json"; exit 0 ;;
    esac
    builds='[{"id":"dev","features":["fast"]},{"id":"release","features":["full"]}]'
    base='"base":{"status":"ok"},'
    syntax='"syntax":{"status":"ok"},'
    extra=''
    calls='"calls":{"status":"ok"}'
    unreadable='{"file":"src/views.rs","code":"unreadable"}'
    parse_error='{"file":"src/views.rs","code":"parse-error"}'
    case "$mode" in
        malformed-calls) calls='"calls":false' ;;
        failing-calls) builds='[{"id":"dev"}]'; calls='"calls":{"status":"failed","diagnostics":[{"code":"probe-calls-error","message":"the calls probe reported a failure"},{"code":"probe-calls-later"}]}' ;;
        no-calls-status) builds='[{"id":"dev"}]'; syntax=${syntax%,}; calls='' ;;
        duplicate-builds|merged-not-global-duplicate-builds) builds='[{"id":"dev"},{"id":"dev"}]' ;;
        duplicate-builds-failed-base)
            builds='[{"id":"dev"},{"id":"dev"}]'
            base='"base":{"status":"failed","diagnostics":[{"code":"lockfile-missing","message":"missing project lockfile"}]},'
            ;;
        path-build) builds='[{"id":"dev","target":"/tmp/build"}]' ;;
        skipped|skipped-reverse)
            base='"base":{"status":"ok","skipped":['"$unreadable"']},'
            entries="$unreadable,$unreadable,$parse_error"
            if [ "$mode" = skipped-reverse ]; then entries="$parse_error,$unreadable,$unreadable"; fi
            syntax='"syntax":{"status":"ok","skipped":['"$entries"']},'
            calls='"calls":{"status":"ok","skipped":[{"file":"absent.rs","code":"unreadable"}]}'
            ;;
        unobserved)
            base='"base":{"status":"ok","skipped":[{"file":"sub/src/lib.rs","code":"unobserved-source"},{"file":"tools/gen.rs","code":"unobserved-source"}]},'
            ;;
        skip-invalid) syntax='"syntax":{"status":"failed","skipped":[{"file":"../escape","code":"bad"}]},' ;;
        skip-failed) syntax='"syntax":{"status":"failed","skipped":['"$unreadable"']},' ;;
        skip-not-offered|skip-duplicate|skip-extent) syntax='"syntax":{"status":"ok","skipped":['"$unreadable"']},' ;;
        failed-base-message) base='"base":{"status":"failed","diagnostics":[{"code":"lockfile-missing","message":"missing project lockfile"},{"code":"other-code"}]},' ;;
        failed-base-code) base='"base":{"status":"failed","diagnostics":[{"code":"lockfile-missing"},{"code":"other-code"}]},' ;;
        absent-base) base='' ;;
        failed-base) base='"base":{"status":"failed"},' ;;
        no-status|not-offered) syntax='' ;;
        reported-*) syntax='"syntax":{"status":"failed","diagnostics":[{"code":"parser-failed","message":"'"$mode"' in /tmp/run-'"$$"'"}]},' ;;
        extra) extra=',"extra":true' ;;
        syntax-merged-false) syntax='"syntax":{"status":"ok","merged":false},' ;;
        token-skipped) syntax='"syntax":{"status":"ok","skipped":[{"file":"skip.rs","code":"test-skip"}]},' ;;
        token-malformed-result|old-token-result) syntax='"syntax":{"status":23},' ;;
    esac
    case "$mode" in
        merged-not-global|merged-not-global-duplicate-builds) merged='["local 1"]' ;;
        merged-bare-unicode) merged='["s m p 1 café#"]' ;;
        merged-needless-escape) merged='["s m p 1 `pkg`/"]' ;;
        merged-local-scheme) merged='["locality m p 1 pkg/"]' ;;
        merged-unsorted) merged='["s m p 1 b/","s m p 1 a/"]' ;;
        merged-repeated) merged='["s m p 1 a/","s m p 1 a/"]' ;;
        merged-failed-base) merged='["local 1"]' ;;
    esac
    if [ -n "$merged" ]; then
        status=ok
        if [ "$mode" = merged-failed-base ]; then status=failed; fi
        base='"base":{"status":"'"$status"'","merged":'"$merged"'},'
    fi
    contract=$contract_version
    if [ "$mode" = wrong-result-contract ]; then contract=0.2; calls='"calls":false'; fi
    if [ "$mode" = old-result ]; then contract=0.3; fi
    if [ "$mode" = old-build-result ]; then contract=0.4; fi
    if [ "$mode" = old-token-result ]; then contract=0.5; fi
    # Not a ${build_entry:-...} default: a brace escaped inside one keeps its backslash in
    # bash, which is /bin/sh on macOS, and loses it in dash.
    build='"build":'"$build_entry"
    [ -n "$build_entry" ] || build='"build":{"status":"ok"}'
    case "$mode" in
        build-failed) build='"build":{"status":"failed","diagnostics":[{"code":"probe-build-error","message":"the build probe failed"}]}' ;;
        build-no-status) build='' ;;
        build-malformed) build='"build":{"status":"ok","skipped":[{"file":"../escape","code":"bad"}]}' ;;
    esac
    # Every entry that is `ok` notes something; the value only varies the messages.
    if [ -n "$notes" ]; then
        note() { printf '%s' "$1" | sed 's/"status":"ok"/"status":"ok","diagnostics":'"$2"'/'; }
        base=$(note "$base" '[{"code":"note-a","message":"first '"$notes"'"},{"code":"note-b"},{"code":"note-a","message":"again '"$notes"'"}]')
        syntax=$(note "$syntax" '[{"code":"syntax-note","message":"syntax '"$notes"'"}]')
        calls=$(note "$calls" '[{"code":"calls-note","message":"calls '"$notes"'"}]')
        build=$(note "$build" '[{"code":"build-note","message":"build '"$notes"'"}]')
    fi
    entries="$base$syntax$calls"
    if [ -n "$build" ]; then
        case "$entries" in
            *,|'') entries="$entries$build" ;;
            *) entries="$entries,$build" ;;
        esac
    fi
    entries=${entries%,}
    printf '{"contract":"%s","layers":{%s}%s,"builds":%s%s}\n' "$contract" "$entries" "$context" "$builds" "$extra" > "$out/result.json"
    if [ "$mode" != no-index ]; then cp "${index_file:-$(dirname "$0")/../rust-basic/index.scip}" "$out/index.scip"; fi
    if [ "$mode" = broken-scip ]; then printf "\377" > "$out/index.scip"; fi
    if [ "$mode" != no-file ]; then
        printf '{"anchor":{"file":"src/views.rs","line":2,"col":7},"visibility":"pub"%s}\n' "$extra" > "$out/syntax.jsonl"
    fi
    if [ "$mode" = bad-row ]; then printf '{"anchor":{"file":"x","line":0}}\n' >> "$out/syntax.jsonl"; fi
    case "$mode" in
        skip-duplicate) printf '{"anchor":{"file":"src/views.rs","line":2,"col":7}}\n' >> "$out/syntax.jsonl" ;;
        skip-extent) printf '{"anchor":{"file":"src/views.rs","line":2,"col":7},"body":[2,0,8,1],"outline":[{"k":"opaque","range":[0,0,0,2]}]}\n' > "$out/syntax.jsonl" ;;
        nameless-call) printf '{"anchor":{"file":"src/views.rs","line":2,"col":7},"outline":[{"k":"call","range":[4,8,4,15]}]}\n' > "$out/syntax.jsonl" ;;
        no-lf) printf '{"anchor":{"file":"x","line":0,"col":0}}' > "$out/syntax.jsonl" ;;
        crlf) printf '{"anchor":{"file":"x","line":0,"col":0}}\r\n' > "$out/syntax.jsonl" ;;
    esac
    if [ -n "$syntax_file" ]; then cp "$syntax_file" "$out/syntax.jsonl"; fi
    if [ "$mode" = empty-syntax ]; then : > "$out/syntax.jsonl"; fi
    : > "$out/calls.jsonl"
    if [ -n "$calls_file" ]; then cp "$calls_file" "$out/calls.jsonl"; fi
    if [ "$mode" != build-no-file ]; then
        : > "$out/build.jsonl"
        if [ -n "$build_file" ]; then cp "$build_file" "$out/build.jsonl"; fi
    fi
    ;;
*) exit 1 ;;
esac
