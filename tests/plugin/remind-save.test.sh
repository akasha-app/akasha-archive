#!/bin/bash
# Test for hooks/remind-save.sh: each case is a transcript and a final answer
# as Claude Code would hand them over, and whether a reminder should follow.
#
#   bash tests/plugin/remind-save.test.sh

set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
hook="${HOOK:-$here/../../hooks/remind-save.sh}"
# Bare `mktemp -d` ignores TMPDIR on macOS, and the sandbox refuses its default.
root=$(mktemp -d "${TMPDIR:-/tmp}/remind-save.XXXXXX") || exit 1
[[ -n "$root" && -d "$root" ]] || exit 1
trap 'rm -rf "$root"' EXIT
bin="$root/bin"
repo="$root/repo"
notes="$root/notes"
transcript="$root/transcript.jsonl"
mkdir -p "$bin" "$repo/.git" "$repo/docs" "$notes"
ln -s "$(command -v jq)" "$bin/jq"
printf '#!/bin/bash\n' >"$bin/akasha-archive"
chmod +x "$bin/akasha-archive"
fail=0
count=0

tea() { perl -e 'print "茶葉は缶に入れる。" x ($ARGV[0] / 9 + 1)' "$1"; }
filler() { perl -e 'print "Tea leaves keep best in a tin. " x ($ARGV[0] / 31 + 1)' "$1"; }
report="# Tea storage study

$(filler 1000)

## Findings

$(filler 1000)

## Proposal

$(filler 1000)"
ordinary="# Tea

$(filler 600)

## Green

$(filler 600)

## Black

$(filler 600)"
japanese="# 茶葉の保管

$(tea 450)

## わかったこと

$(tea 450)

## 提案

$(tea 450)"
short=$'# Tea\n\n## Green\n\nYes.\n\n## Black\n\nNo.'
flat=$(filler 3000)
fenced=$'Run this:\n\n```sh\n# one\n# two\n# three\n'"$flat"$'\n```'
status="$report

See https://github.com/tea/tin/pull/7."
document=$(filler 5500)

prompt() { jq -nc --arg t "$1" '{type: "user", message: {role: "user", content: $t}}'; }
notice() { prompt "<task-notification> <task-id>x</task-id>"; }
summary() { jq -nc '{type: "user", isCompactSummary: true, message: {role: "user", content: "This session is being continued"}}'; }
result() { jq -nc '{type: "user", message: {role: "user", content: [{type: "tool_result", content: "ok"}]}}'; }
# What a tool answered; "failed" marks it the way a nonzero exit does.
answer() { jq -nc --arg t "$1" --argjson e "$([[ "${2:-}" == failed ]] && echo true || echo false)" '{type: "user", message: {role: "user", content: [{type: "tool_result", tool_use_id: "call", is_error: $e, content: $t}]}}'; }
use() { jq -nc --arg n "$1" --argjson i "$2" '{type: "assistant", message: {role: "assistant", content: [{type: "tool_use", id: "call", name: $n, input: $i}]}}'; }
bash_use() { use Bash "$(jq -nc --arg c "$1" '{command: $c}')"; }
write_use() { use Write "$(jq -nc --arg p "$1" --arg c "$2" '{file_path: $p, content: $c}')"; }
edit_use() { use Edit "$(jq -nc --arg p "$1" '{file_path: $p, old_string: "a", new_string: "b"}')"; }

# Runs the hook on stdin's transcript; extra fields override the input's.
run() {
    local session="$1" answer="$2" extra="${3:-"{}"}"
    jq -nc --arg s "$session" --arg t "$transcript" --arg a "$answer" --arg cwd "$repo" --argjson x "$extra" \
        '{session_id: $s, transcript_path: $t, cwd: $cwd, hook_event_name: "Stop",
          stop_hook_active: false, last_assistant_message: $a} + $x' >"$root/input.json"
    env -i HOME="$root/home" CLAUDE_PLUGIN_DATA="${data-$root/data}" ${option:+"CLAUDE_PLUGIN_OPTION_REMIND_TO_SAVE=$option"} HOMEBREW_PREFIX="$root/none" \
        PATH="${path:-$bin:/usr/bin:/bin}" /bin/bash "$hook" <"$root/input.json" 2>&1
}

check() {
    local name="$1" want="$2" answer="$3" extra="${4:-"{}"}" session out status got=quiet
    count=$((count + 1))
    session="${id:-session-$count}"
    cat >"$transcript"
    out=$(run "$session" "$answer" "$extra")
    status=$?
    if [[ -n "$out" ]]; then
        got=$(jq -r 'if .hookSpecificOutput.hookEventName == "Stop"
            and (.hookSpecificOutput.additionalContext | contains("Akasha Archive"))
            then "remind" else "malformed" end' <<<"$out" 2>/dev/null) || got="malformed: $out"
    fi
    if [[ $status != 0 || "$got" != "$want" ]]; then
        printf 'FAIL %s: status=%s want=%s got=%s\n' "$name" "$status" "$want" "$got"
        fail=1
    fi
}

check "report in the answer" remind "$report" < <(prompt "Study tea storage"; bash_use "rg tin ."; result)
check "report in Japanese" remind "$japanese" < <(prompt "茶葉の保管を調べて")
check "answer of ordinary length with sections" quiet "$ordinary" < <(prompt "Which tea?")
option=true check "reminder kept on" remind "$report" < <(prompt "Study")
option=false check "reminder turned off" quiet "$report" < <(prompt "Study")
check "Codex" quiet "$report" '{"turn_id": "t1"}' < <(prompt "Study")
check "short answer" quiet "$short" < <(prompt "Which tea?")
check "long answer without sections" quiet "$flat" < <(prompt "Tell me about tea")
check "headings only inside a code block" quiet "$fenced" < <(prompt "Give me a script")
check "progress report on a pull request" quiet "$status" < <(prompt "How is it going?")

check "archive saved" quiet "$report" < <(prompt "Study"; bash_use "akasha-archive save <\$S/request.json"; result)
check "folder imported" quiet "$report" < <(prompt "Study"; bash_use "akasha-archive import <r.json"; result)
check "archive revised" quiet "$report" < <(prompt "Study"; bash_use "cat r.json | akasha-archive revise"; result)
check "archive split" quiet "$report" < <(prompt "Study"; bash_use "akasha-archive split <r.json"; result)
check "archive merged" quiet "$report" < <(prompt "Study"; bash_use "akasha-archive merge <r.json"; result)
check "archive saved inside a longer command" quiet "$report" \
    < <(prompt "Study"; bash_use $'S=/tmp/x\nif cat r.json | AKASHA_DIR=/a timeout 9 /opt/bin/akasha-archive save; then echo ok; fi'; result)
check "archive saved before the command failed" quiet "$report" \
    < <(prompt "Study"; bash_use "akasha-archive save <r.json; false"; answer '{"reference":"a1"}' failed)
check "save that failed" remind "$report" \
    < <(prompt "Study"; bash_use "akasha-archive save <r.json"; answer "Exit code 1" failed)
check "save that was refused" remind "$report" \
    < <(prompt "Study"; bash_use "akasha-archive save <r.json || true"; answer '{"error":{"code":"malformed_request","message":"no key"}}')
check "save only mentioned" remind "$report" < <(prompt "Study"; bash_use "rg 'akasha-archive save' README.md"; result)
check "archive only searched" remind "$report" < <(prompt "Study"; bash_use "akasha-archive search <q.json"; result)
check "saved for an earlier prompt" remind "$report" \
    < <(prompt "Study"; bash_use "akasha-archive save <r.json"; result; prompt "Study another"; result)

check "repository edited" quiet "$report" < <(prompt "Fix it"; edit_use "$repo/docs/a.md"; result)
check "repository file in a removed directory" quiet "$report" < <(prompt "Fix it"; edit_use "$repo/gone/deep/a.rs"; result)
check "edited before a notification" quiet "$report" < <(prompt "Fix it"; edit_use "$repo/a.rs"; result; notice)
check "edited before a compaction" quiet "$report" < <(prompt "Fix it"; edit_use "$repo/a.rs"; result; summary)
check "edited for an earlier prompt" remind "$report" < <(prompt "Fix it"; edit_use "$repo/a.rs"; result; prompt "Now study tea")
check "change described" quiet "$report" < <(prompt "Fix it"; bash_use "jj describe -m 'tea'"; result)
check "pushed" quiet "$report" < <(prompt "Ship it"; bash_use "jj git push -b tea"; result)
check "pull request created" quiet "$report" < <(prompt "Ship it"; bash_use "gh as -q gh pr create --draft"; result)

check "document in a file" remind "Written." < <(prompt "Study"; write_use "$notes/tea-study.md" "$document"; result)
check "document announced after a notification" remind "Done." \
    < <(prompt "Study"; write_use "$notes/tea-study.md" "$document"; result; notice)
check "document beside a repository" remind "Written." \
    < <(prompt "Study"; write_use "$repo/../notes/tea-study.md" "$document"; result)
check "document in a repository by a roundabout path" quiet "Written." \
    < <(prompt "Study"; write_use "$notes/../repo/./docs/tea.md" "$document"; result)
check "document in a repository by a relative path" quiet "Written." \
    < <(prompt "Study"; write_use "docs/tea.md" "$document"; result)
check "short file" quiet "Written." < <(prompt "Study"; write_use "$notes/tea-study.md" "Two tins."; result)
check "file that is not Markdown" quiet "Written." < <(prompt "Study"; write_use "$notes/tea.json" "$document"; result)
check "file inside a repository" quiet "Written." < <(prompt "Study"; write_use "$repo/docs/tea.md" "$document"; result)
for name in pr.md pr-body2.md release-notes.md notes-0.1.2.md commit-message.md handover.md; do
    check "$name" quiet "Written." < <(prompt "Ship it"; write_use "$notes/$name" "$document"; result)
done

check "already continued by a hook" quiet "$report" '{"stop_hook_active": true}' < <(prompt "Study")
check "subagent" quiet "$report" '{"agent_id": "a1"}' < <(prompt "Study")
check "answer missing" quiet "" '{"last_assistant_message": null}' < <(prompt "Study")
check "session id that is a path" quiet "$report" '{"session_id": "../../x"}' < <(prompt "Study")
check "transcript missing" quiet "$report" '{"transcript_path": "/nonexistent"}' < <(prompt "Study")
check "transcript broken" quiet "$report" < <(prompt "Study"; echo '{"type":"assistant","x":{"type":"tool_use"')

id=twice check "first document of a session" remind "$report" < <(prompt "Study")
id=twice check "second document of a session" quiet "$report" < <(prompt "Study another")

touch "$root/occupied"
data="$root/occupied" check "record cannot be kept" quiet "$report" < <(prompt "Study")

mkdir "$root/no-archive" "$root/no-jq"
ln -s "$bin/jq" "$root/no-archive/jq"
data="" check "nowhere to keep the record" quiet "$report" < <(prompt "Study")
path="$root/no-archive:/usr/bin:/bin" check "akasha-archive not installed" quiet "$report" < <(prompt "Study")
for tool in cat perl mkdir dirname; do ln -s "$(command -v "$tool")" "$root/no-jq/$tool"; done
ln -s "$bin/akasha-archive" "$root/no-jq/akasha-archive"
path="$root/no-jq" check "jq not installed" quiet "$report" < <(prompt "Study")

for input in "" "not json" "[]"; do
    printf '%s' "$input" >"$root/input.json"
    out=$(env -i HOME="$root/home" PATH="$bin:/usr/bin:/bin" /bin/bash "$hook" <"$root/input.json" 2>&1)
    status=$?
    if [[ $status != 0 || -n "$out" ]]; then
        printf 'FAIL input [%s]: status=%s got=[%s]\n' "$input" "$status" "$out"
        fail=1
    fi
done

if [[ "$fail" == 0 ]]; then
    echo "ok"
fi
exit "$fail"
