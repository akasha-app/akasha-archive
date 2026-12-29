#!/bin/bash
# Stop hook of the Claude Code plugin: when a turn ends with a finished document
# that was not saved to Akasha Archive, ask the agent once per session to save
# it or decide not to.
#
# A document is a long final answer with sections, or a long Markdown file
# written outside any repository. A turn that changed a repository, pushed, or
# links a pull request ends in a progress report instead, so it stays quiet.
#
# The reminder is a convenience: whatever goes wrong, let the session stop.

set -uo pipefail
exec 2>/dev/null

# In columns, of which a Japanese character takes two: it says about as much
# as two Latin letters, and one limit has to serve both.
ANSWER_WIDTH=2500
ANSWER_HEADINGS=3
FILE_WIDTH=5000

case "${CLAUDE_PLUGIN_OPTION_REMIND_TO_SAVE:-true}" in
    false | 0 | no | off) exit 0 ;;
esac

# A GUI-launched Claude Code does not have Homebrew on PATH.
if [[ "${OSTYPE:-}" == darwin* ]]; then
    default_prefix=/opt/homebrew
else
    default_prefix=/home/linuxbrew/.linuxbrew
fi
PATH="$PATH:${HOMEBREW_PREFIX:-$default_prefix}/bin"

command -v jq >/dev/null && command -v perl >/dev/null &&
    command -v akasha-archive >/dev/null || exit 0

WIDTH='def width: length + ([explode[] | select(. >= 4352)] | length);'

# Codex runs the hooks of a plugin too, and only it names the turn. It keeps
# its transcripts in another form, in which no save would be seen.
#
# "report" says whether the final answer itself reads as a document.
fields=$(jq -r --argjson width "$ANSWER_WIDTH" --argjson headings "$ANSWER_HEADINGS" "$WIDTH"'
    select(.stop_hook_active != true and .agent_id == null and .turn_id == null)
    | (.last_assistant_message // "") as $answer
    | ($answer | gsub("```.*?(```|\\z)"; ""; "m")) as $prose
    | [ .session_id, .transcript_path, .cwd,
        (($answer | width) >= $width
         and ([$prose | scan("(?:^|\\n)#{1,4} ")] | length) >= $headings
         and ($answer | test("/pull/[0-9]") | not)) ]
    | map(tostring) | join("\n")') || exit 0
{
    IFS= read -r session
    IFS= read -r transcript
    IFS= read -r cwd
    IFS= read -r report
} <<<"$fields"

[[ "$session" =~ ^[A-Za-z0-9_-]+$ && -r "$transcript" && -n "${CLAUDE_PLUGIN_DATA:-}" ]] || exit 0
reminded="$CLAUDE_PLUGIN_DATA/reminded/$session"
[[ ! -e "$reminded" ]] || exit 0

# Transcripts reach tens of megabytes, too much for jq at every stop. Keep only
# the tool calls since the last prompt, and the results that may report a
# failure. Notifications and compaction summaries are recorded as prompts but
# continue the work before them. Quotes inside a text are escaped, so these
# patterns match only real fields.
calls=$(perl -ne '
    if (index($_, "\"type\":\"assistant\"") >= 0) {
        push @calls, $_ if index($_, "\"type\":\"tool_use\"") >= 0;
    } elsif (index($_, "\"type\":\"user\"") >= 0 && index($_, "\"role\":\"user\"") >= 0) {
        if (index($_, "\"type\":\"tool_result\"") >= 0) {
            push @calls, $_ if /"is_error":true|\\"error\\":/;
            next;
        }
        @calls = () unless /"isMeta":true|"isCompactSummary":true|"(?:content|text)":"\s*<task-notification>/;
    }
    END { print @calls }
' "$transcript" | jq -rs --argjson width "$FILE_WIDTH" --arg cwd "$cwd" "$WIDTH"'
    def resolved: reduce split("/")[] as $part ([];
        if $part == "" or $part == "." then . elif $part == ".." then .[:-1] else . + [$part] end)
        | "/" + join("/");
    [.[].message.content | arrays[]] as $items
    | [$items[] | select(.type == "tool_result")
        | (.content | if type == "array" then map(.text? // "") | join("\n") else tostring end) as $text
        | select((.is_error == true or ($text | test("\"error\"\\s*:\\s*\\{")))
                 and ($text | test("\"reference\"") | not))
        | .tool_use_id] as $failed
    | $items[] | select(.type == "tool_use") | .id as $id | .name as $tool | .input
    | if $tool == "Bash" then
        (.command // "")
        | if test("(^|[|;&(\n])\\s*((if|then|do|else|time|command|!|timeout\\s+\\S+|[A-Za-z_]\\w*=\\S*)\\s+)*(\\S*/)?akasha-archive\\s+(save|import|revise|split|merge)\\b")
             and ($failed | index($id) | not) then "saved"
          elif test("\\bjj\\s+(\\S+\\s+)?(describe|new|split|squash|commit|git\\s+push)\\b|\\bgit\\s+push\\b|\\bgh\\s+(pr|release)\\s+(create|merge|edit)\\b") then "changed"
          else empty end
      elif $tool == "Write" or $tool == "Edit" or $tool == "NotebookEdit" then
        (.file_path // .notebook_path // "") as $path
        | (if $path | startswith("/") then $path else $cwd + "/" + $path end | resolved) as $path
        | ($path | split("/") | last // "") as $name
        | (if $tool == "Write" and ((.content // "") | width) >= $width
              and ($name | test("\\.md$"))
              and ($name | test("(^|[-_.])(hand-?(over|off)|brief|prompt|pr|prs|body|notes?|release|commit|msg|message|slack|comment|issue|changelog|readme)([-_.0-9]|$)"; "i") | not)
           then "document" else "file" end) + " " + ($path | gsub("\n"; ""))
      else empty end') || exit 0

in_repository() {
    local dir="$1"
    while [[ "$dir" == */* ]]; do
        dir="${dir%/*}"
        [[ ! -e "$dir/.git" && ! -e "$dir/.jj" ]] || return 0
    done
    return 1
}

document=false
while read -r kind path; do
    case "$kind" in
        saved | changed) exit 0 ;;
        document | file)
            ! in_repository "$path" || exit 0
            [[ "$kind" == file ]] || document=true
            ;;
    esac
done <<<"$calls"
[[ "$report" == true || "$document" == true ]] || exit 0

# Without the record the reminder would come back at every stop.
mkdir -p "${reminded%/*}" && mkdir "$reminded" || exit 0

jq -nc '{hookSpecificOutput: {hookEventName: "Stop", additionalContext:
    ("This turn seems to have produced a finished document that is not in Akasha Archive. "
     + "If it is an investigation report, design study, proposal, plan, daily report or work log "
     + "worth finding again, save it now with the akasha-archive skill and say where. "
     + "If it is still being discussed, save it once it settles. Otherwise leave it. "
     + "Do not repeat the document. This reminder comes once per session.")}}'
exit 0
