#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

die() {
    echo "check-guidance: $*" >&2
    exit 1
}

verify_link() {
    [ -L "$1" ] && [ "$(readlink "$1")" = "$2" ] ||
        die "$1 must link to $2"
    cmp -s "$1" "$3" || die "$1 and $3 differ"
}

rules='rust go typescript viewer-web wasm'
grep -Fq '`.ai/rules/<rule>.md` source before changing' .ai/PROJECT.md ||
    die ".ai/PROJECT.md must direct Codex to the source rules"
verify_link AGENTS.md .ai/PROJECT.md .ai/PROJECT.md
grep -Fxq '@AGENTS.md' CLAUDE.md || die "CLAUDE.md must import AGENTS.md"
verify_link .claude/rules/research.md ../../.ai/rules/research.md .ai/rules/research.md
for name in $rules; do
    source=".ai/rules/$name.md"
    verify_link ".claude/rules/$name.md" "../../$source" "$source"
    source_paths=$(awk '
        NR == 1 && $0 == "---" { next }
        NR == 2 && $0 == "paths:" { paths = 1; next }
        paths && /^  - "[^"]+"$/ { print substr($0, 6, length($0) - 6); next }
        { exit }
    ' "$source")
    index_paths=$(awk -F'|' -v name="$name" '
        $2 == " " name " " {
            gsub(/`/, "", $3)
            count = split($3, paths, " ")
            for (i = 1; i <= count; i++) print paths[i]
        }
    ' .ai/PROJECT.md)
    [ -n "$source_paths" ] && [ "$source_paths" = "$index_paths" ] ||
        die "$source scopes must match its row in .ai/PROJECT.md"
    grep -Fq "](../$source)" docs/CONVENTIONS.md || die "Conventions must link to $source"
done
for path in .ai/rules/*.md .claude/rules/*.md; do
    name=${path##*/}
    case " $rules " in
        *" ${name%.md} "*) ;;
        *) case "$path" in .ai/rules/research.md | .claude/rules/research.md) ;;
                *) die "unexpected scoped rule $path" ;;
           esac ;;
    esac
done

[ -x .githooks/pre-push ] || die ".githooks/pre-push must be executable"
hook_index=$(git ls-files --stage -- .githooks/pre-push)
case "$hook_index" in
    '' | '100755 '*) ;;
    *) die "record .githooks/pre-push with executable mode in Git" ;;
esac

# Readers of the repository cannot open a working plan. This finds the common wordings on one line. A
# bare number such as D3 passes, since the name of a program can look like it.
found=0
git grep -nIiwE '\.agents/[a-z]+|(the|our|this) (working |approved )?plan|plan (d|(steps?|decisions?|criteri(on|a)) d?)[0-9]+|decisions? d[0-9]+' \
    -- ':!scripts/check-guidance.sh' ':!adapters/rust/analyser/vendor' >&2 || found=$?
case "$found" in
    0) die "state the reason itself instead of citing a working plan" ;;
    1) ;;
    *) die "cannot search the tracked files" ;;
esac

stages=$(sed -n 's/^[[:space:]]*stage \([a-z][a-z-]*\)$/\1/p' scripts/check.sh viewer/check.sh)
awk -v stages="$stages" '
    BEGIN {
        n = split(stages, names, /[[:space:]]+/)
        for (i = 1; i <= n; i++) known[names[i]] = 1
    }
    function reject(reason) {
        print FILENAME ":" FNR ": " reason > "/dev/stderr"
        failed = 1
    }
    FNR == 1 {
        active = FILENAME != "docs/CONVENTIONS.md"
    }
    /^## / && FILENAME == "docs/CONVENTIONS.md" {
        active = $0 == "## Repository-wide rules"
    }
    active && /^- / {
        if (match($0, /\[check: [a-z][a-z-]*\]$/)) {
            stage = substr($0, RSTART + 8, RLENGTH - 9)
            if (!(stage in known)) reject("unknown gate stage " stage)
        } else if ($0 !~ /\[unchecked: [^][]+\]$/) {
            reject("add a gate-stage tag or an unchecked reason")
        }
        checked[FILENAME]++
    }
    END {
        for (i = 1; i < ARGC; i++) {
            if (!(ARGV[i] in checked)) {
                print ARGV[i] ": rule list is empty or missing" > "/dev/stderr"
                failed = 1
            }
        }
        exit failed
    }
' docs/CONVENTIONS.md .ai/rules/rust.md .ai/rules/go.md .ai/rules/typescript.md .ai/rules/viewer-web.md .ai/rules/wasm.md
printf '%s\n' 'Guidance rules, stage tags and loader links passed'
