#!/bin/bash
# #1560: nothing refuses a compaction, and recover-checkpoint.sh restores the
# newest deliberate checkpoint in full, with its age, inside Claude Code's
# 10,000-char cap.
set -eo pipefail
# shellcheck source=tests/testutil.sh
source "$(dirname "$0")/tests/testutil.sh"
make_plugin_root recover-checkpoint.sh post-compact.sh
# A UUIDv7 saved 3 h 5 min ago, and half a minute so the clock may tick.
MS=$(printf '%012x' $((($(date +%s) - 11130) * 1000)))
SAVED="${MS:0:8}-${MS:8:4}-7000-8000-000000000000"
export LEGION_BIN="$WORK/plugin/bin/legion" LEGION_REPO=fixture SAVED PATH="$WORK/plugin/bin:$PATH" WORK SIZE=3000
cat > "$LEGION_BIN" <<'STUB'
#!/bin/bash
case "$*" in
  *"--id $SAVED"*)
    [[ -z "${BROKEN_ID:-}" ]] || exit 1
    body=$(printf "%${SIZE}sEND-OF-CHECKPOINT" x)
    [[ "$*" != *--preview* ]] || body=${body:0:2000}
    printf '%s' "$body" ;;
  *'--domain checkpoint'*)
    [[ -z "${BROKEN:-}" ]] || exit 1
    [[ -z "${EMPTY:-}" ]] || exit 0
    n=8; [[ "$*" == *'--limit 16'* ]] && n=9
    for ((i = 0; i < n; i++)); do echo "- [COMPACT CHECKPOINT] fragment (id: 9999, score: 0.00)"; done
    if [[ "$n" == 9 ]]; then echo "- [CHECKPOINT] goal (id: $SAVED, score: 0.00)"; fi ;;
  *'--domain snooze'*) echo 'LEGACY-SNOOZE' ;;
esac
STUB
chmod +x "$LEGION_BIN"
event=$(jq -nc --arg cwd "$WORK" '{cwd:$cwd, source:"clear"}')
recover() { bash "$CLAUDE_PLUGIN_ROOT/hooks/recover-checkpoint.sh" <<< "$event" | jq -r .hookSpecificOutput.additionalContext; }

# Explicit exits: macOS ships bash 3.2, where set -e ignores a failed [[ ]].
fail() { echo "FAIL: $1" >&2; exit 1; }
has() { [[ "$1" == *"$2"* ]] || fail "$3"; }

# An agent cannot type /clear, so a refused compaction strands it.
jq -e '.hooks | has("PreCompact") | not' "$(dirname "$0")/hooks.json" >/dev/null || fail 'a hook can refuse compaction'

ctx=$(recover)
has "$ctx" END-OF-CHECKPOINT 'the full checkpoint is missing'
[[ "$ctx" != *fragment* ]] || fail 'a fragment was restored'
has "$ctx" 'Saved 3 h 5 min ago' 'the age of the checkpoint is missing'
has "$ctx" 'after it was saved from the compaction summary' 'the summary is not given its part'
has "$ctx" 'Trust git over the checkpoint' 'the git rule is missing'
has "$ctx" 'leave specifications' 'the specification rule is missing'

ctx=$(SIZE=20000 recover)
[[ "${#ctx}" -lt 10000 ]] || fail 'the output passes the 10,000-character cap'
has "$ctx" 'recall --repo fixture --id '"$SAVED" 'a cut checkpoint does not say how to read the rest'
has "$ctx" 'ACTION REQUIRED' 'a cut checkpoint loses the next steps'
has "$(BROKEN=1 recover)" 'could not be read' 'a failed list is silent'
has "$(BROKEN_ID=1 recover)" 'could not be read' 'a failed fetch is silent'
has "$(EMPTY=1 recover)" LEGACY-SNOOZE 'the snooze fallback is missing'
[[ "$(EMPTY=1 recover)" != *'Saved '* ]] || fail 'an age is shown with no checkpoint id'
[[ -z "$(LEGION_REPO=unregistered recover)" ]] || fail 'an unregistered folder restored a checkpoint'

banner() { bash "$CLAUDE_PLUGIN_ROOT/hooks/post-compact.sh" <<< "$event" 2>/dev/null | jq -r .hookSpecificOutput.additionalContext; }
has "$(banner)" fragment 'the banner stub shows no checkpoint, so the next check proves nothing'
ctx=$(LEGION_REPO=unregistered banner)
has "$ctx" 'GIT STATE' 'an unregistered folder lost its git state'
[[ "$ctx" != *CHECKPOINT* ]] || fail 'the banner shows a checkpoint in an unregistered folder'

# A person may clear at any time, so /clear must recover too.
jq -e '.hooks.SessionStart[] | select(.hooks[].command | endswith("recover-checkpoint.sh")) | .matcher == "compact|clear"' \
  "$(dirname "$0")/hooks.json" >/dev/null || fail 'recovery does not run on compact and clear'
echo 'Compact recovery passed'
