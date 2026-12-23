#!/bin/bash
# #1560: precompact.sh saves nothing, and recover-checkpoint.sh restores the
# newest deliberate checkpoint in full, inside Claude Code's 10,000-char cap.
set -eo pipefail
# shellcheck source=tests/testutil.sh
source "$(dirname "$0")/tests/testutil.sh"
make_plugin_root precompact.sh recover-checkpoint.sh
export LEGION_BIN="$WORK/plugin/bin/legion" LEGION_REPO=fixture PATH="$WORK/plugin/bin:$PATH" WORK SIZE=3000
cat > "$LEGION_BIN" <<'STUB'
#!/bin/bash
case "$*" in
  reflect*) touch "$WORK/writes"; exit 1 ;;
  *'--id 1234'*) printf "%${SIZE}sEND-OF-CHECKPOINT" x ;;
  *'--domain checkpoint'*)
    [[ -z "${BROKEN:-}" ]] || exit 1
    [[ -z "${EMPTY:-}" ]] || exit 0
    n=8; [[ "$*" == *'--limit 16'* ]] && n=9
    for ((i = 0; i < n; i++)); do echo "- [COMPACT CHECKPOINT] fragment (id: 9999, score: 0.00)"; done
    if [[ "$n" == 9 ]]; then echo '- [CHECKPOINT] goal (id: 1234, score: 0.00)'; fi ;;
  *'--domain snooze'*) echo 'LEGACY-SNOOZE' ;;
esac
STUB
chmod +x "$LEGION_BIN"
event=$(jq -nc --arg cwd "$WORK" '{cwd:$cwd, source:"clear"}')
recover() { bash "$CLAUDE_PLUGIN_ROOT/hooks/recover-checkpoint.sh" <<< "$event" | jq -r .hookSpecificOutput.additionalContext; }

bash "$CLAUDE_PLUGIN_ROOT/hooks/precompact.sh" <<< "$event" | jq -e '.decision=="block"' >/dev/null
[[ ! -e "$WORK/writes" ]]

ctx=$(recover)
[[ "$ctx" == *END-OF-CHECKPOINT* && "$ctx" != *fragment* ]]
[[ "$ctx" == *'Trust git over the checkpoint'* && "$ctx" == *'leave specifications'* ]]

ctx=$(SIZE=20000 recover)
[[ "${#ctx}" -lt 10000 && "$ctx" == *'recall --repo fixture --id 1234'* && "$ctx" == *'ACTION REQUIRED'* ]]
[[ "$(BROKEN=1 recover)" == *'could not be read'* ]]
[[ "$(EMPTY=1 recover)" == *LEGACY-SNOOZE* ]]

# /clear is the path precompact.sh sends the operator down, so it must recover too.
jq -e '.hooks.SessionStart[] | select(.hooks[].command | endswith("recover-checkpoint.sh")) | .matcher == "compact|clear"' \
  "$(dirname "$0")/hooks.json" >/dev/null
echo 'Compact recovery passed'
