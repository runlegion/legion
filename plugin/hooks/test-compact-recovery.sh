#!/bin/bash
set -eo pipefail
source "$(dirname "$0")/tests/testutil.sh"
make_plugin_root precompact.sh post-compact.sh
export LEGION_BIN="$WORK/plugin/bin/legion" LEGION_REPO=fixture PATH="$WORK/plugin/bin:$PATH" WORK
cat > "$LEGION_BIN" <<'STUB'
#!/bin/bash
case "$*" in
  reflect*) touch "$WORK/writes"; exit 1 ;;
  *'--id 1234'*) printf '%3000sEND-OF-CHECKPOINT' x ;;
  *'--domain checkpoint'*)
    for i in {1..9}; do echo "- [COMPACT CHECKPOINT] fragment (id: 9999, score: 0.00)"; done
    if [[ "$*" == *'--limit 16'* ]]; then echo '- [CHECKPOINT] goal (id: 1234, score: 0.00)'; fi ;;
esac
STUB
echo '{"type":"user","message":{"content":"keep the spec"}}' > "$WORK/transcript"
event=$(jq -nc --arg cwd "$WORK" '{cwd:$cwd, transcript_path:($cwd+"/transcript")}')
pre() { bash "$CLAUDE_PLUGIN_ROOT/hooks/precompact.sh" <<< "$event"; }
pre | jq -e '.decision=="block"' >/dev/null
[[ ! -e "$WORK/writes" ]]
ctx=$(bash "$CLAUDE_PLUGIN_ROOT/hooks/post-compact.sh" <<< "$event" | jq -r .hookSpecificOutput.additionalContext)
[[ "$ctx" == *END-OF-CHECKPOINT* && "$ctx" != *fragment* ]]
echo 'Compact recovery passed'
