#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname "$0")/.." && pwd -P)
state=${XDG_STATE_HOME:-$HOME/.local/state}/legion/codex
if [[ $1 == bind ]]; then
  session=${CODEX_THREAD_ID:-}
  if [[ ! $session =~ ^[a-zA-Z0-9_-]+$ ]]; then
    [[ -n ${LEGION_RECOVERING:-} ]] || echo 'Compaction recovery is off: Codex gave no thread ID.'
    exit 0
  fi
  umask 077
  mkdir -p "$state"
  tmp=$(mktemp "$state/bind.XXXXXXXX")
  jq -n --arg agent "$2" --arg home "$3" '{agent:$agent,home:$home}' > "$tmp"
  mv "$tmp" "$state/$session.json"
  exit 0
fi
session=$(jq -r '.session_id // empty')
[[ $session =~ ^[a-zA-Z0-9_-]+$ && -f "$state/$session.json" ]] || exit 0
agent=$(jq -er .agent "$state/$session.json")
home=$(jq -er .home "$state/$session.json")
stop() {
  jq -n --arg msg "$1" '{"continue":false,stopReason:$msg,systemMessage:$msg}'
  exit 0
}
if [[ $1 == before ]]; then
  stop "Save a Legion checkpoint for $agent with the memory skill before clearing this session. Resume with the Legion start skill."
fi
[[ $1 == after ]] || exit 2
boot=$(cd -- "$home" && CODEX_THREAD_ID='' LEGION_RECOVERING=1 bash "$root/skills/start/scripts/start" "$agent" "$home") ||
  stop "Could not verify Legion identity or recover state. Restart Legion for $agent before editing."
jq -n --arg ctx "$boot" '{hookSpecificOutput:{hookEventName:"SessionStart",additionalContext:$ctx}}'
