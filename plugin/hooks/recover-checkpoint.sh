#!/bin/bash
# Restores the agent's last deliberate checkpoint after compaction and after
# /clear (#1560). Compaction is never blocked, so the checkpoint may be much
# older than the summary: the text says how old it is.
#
# Its own hook, not part of post-compact.sh: Claude Code caps each hook's
# additionalContext at 10,000 characters and shows only a 2,000-character
# preview of anything longer. The boot banner alone can pass the cap, and it
# buried the checkpoint. Cold start keeps its own read in lib/boot-sections.sh.

# shellcheck source=lib/prelude.sh
source "${CLAUDE_PLUGIN_ROOT:-}/hooks/lib/prelude.sh" 2>/dev/null || exit 0
# shellcheck source=lib/emit.sh
source "${CLAUDE_PLUGIN_ROOT:-}/hooks/lib/emit.sh" 2>/dev/null || exit 0

LOG="$LEGION_HOOK_LOG"
MAX=8000

legion_hook_parse || exit 0
# `unregistered` holds writes from every unregistered folder, so a checkpoint
# there may belong to another project.
if [ -z "$CWD" ] || [ -z "$REPO" ] || [ "$REPO" = unregistered ]; then
  exit 0
fi

# Newest checkpoint that is not an old [COMPACT CHECKPOINT] transcript
# fragment, in full, falling back to domain=snooze. Same logic as the Codex
# plugin's hooks/checkpoint.sh. Sets ID and CHECKPOINT; returns 1 on failure.
ID=""
CHECKPOINT=""
fetch_checkpoint() {
  local out limit=8 count
  while :; do
    out=$("$LEGION" recall --repo "$REPO" --domain checkpoint --tier card --limit "$limit" 2>>"$LOG") || return 1
    ID=$(printf '%s\n' "$out" | awk '/^- / && !/^- \[COMPACT CHECKPOINT\]/ && /\(id: [0-9a-f-]+, score:/ {
      sub(/^.*\(id: /,""); sub(/,.*/,""); print; exit
    }')
    if [ -n "$ID" ]; then
      CHECKPOINT=$("$LEGION" recall --repo "$REPO" --id "$ID" 2>>"$LOG") || return 1
      return 0
    fi
    count=$(printf '%s\n' "$out" | grep -c '^- ' || true)
    if [ "$count" -lt "$limit" ]; then
      break
    fi
    limit=$((limit * 2))
  done
  CHECKPOINT=$("$LEGION" recall --repo "$REPO" --domain snooze --limit 1 2>>"$LOG") || return 1
}

if ! fetch_checkpoint; then
  CHECKPOINT="[Legion] The checkpoint could not be read. Run: legion recall --repo $REPO --domain checkpoint --limit 5"
elif [ -z "$CHECKPOINT" ]; then
  CHECKPOINT="[Legion] No checkpoint found."
elif [ "${#CHECKPOINT}" -gt "$MAX" ]; then
  REST="--domain snooze --limit 1"
  if [ -n "$ID" ]; then
    REST="--id $ID"
  fi
  CHECKPOINT="${CHECKPOINT:0:$MAX}
[Legion] CUT HERE. Read the rest before working: legion recall --repo $REPO $REST"
fi

# The id is a UUIDv7, so its first 48 bits are the time it was saved, in ms.
AGE=""
if [[ "$ID" =~ ^[0-9a-f]{8}-[0-9a-f]{4}-7 ]]; then
  HEX="${ID:0:8}${ID:9:4}"
  MINUTES=$((($(date +%s) - 16#$HEX / 1000) / 60))
  # Another machine's clock can be ahead of this one: then say nothing.
  if [ "$MINUTES" -ge 0 ]; then
    AGE="Saved $((MINUTES / 60)) h $((MINUTES % 60)) min ago. "
  fi
fi

emit_context "SessionStart" "[Legion] LAST CHECKPOINT -- read this first
${AGE}Take anything that happened after it was saved from the compaction summary, if there is one. Ignore any other checkpoint that starts with [COMPACT CHECKPOINT].

$CHECKPOINT

--- ACTION REQUIRED ---
1. Recover the assigned task, constraints, decisions and next action from the checkpoint and the summary. Where they differ, follow the later one.
2. Trust git over the checkpoint and the summary for what is committed or merged; do not redo merged work. Git does not decide what the specification requires, so verify the assignment and specification revision.
3. If neither gives the assignment, or they conflict with it, ask before editing.
4. Resume within the original authority. Builders must leave specifications and acceptance criteria unchanged, run Legion recall and sym, and escalate conflicts to the caller."
