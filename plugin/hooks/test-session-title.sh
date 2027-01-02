#!/bin/bash
# Test runner for session-title.sh (#1589): a session nobody has named takes
# its repo's name and the end of its session id at its first prompt, so two
# sessions started with the same words are still told apart, in two repos or
# in one, and a name the person gave is kept.
#
# Run from anywhere:
#   bash plugin/hooks/test-session-title.sh

set -u

# shellcheck source=tests/testutil.sh
source "$(dirname "${BASH_SOURCE[0]}")/tests/testutil.sh"

# The stub names a repo by its cwd; an operator's LEGION_REPO would win over it.
unset LEGION_REPO

make_plugin_root session-title.sh

HOOK="$CLAUDE_PLUGIN_ROOT/hooks/session-title.sh"

# Two ids made in the same moment: a UUIDv7 starts with the time, so only
# their ends differ.
ID_A="01a2d468-bcdd-76b1-905f-2d6d1b4374cf"
ID_B="01a2d468-bcdd-76b1-905f-2d6d1b4390c2"

# prompt CWD SESSION_ID [SESSION_TITLE] -- what the hook prints for one prompt.
prompt() {
  jq -n --arg cwd "$1" --arg id "$2" --arg title "${3:-}" \
    '{session_id: $id, cwd: $cwd, hook_event_name: "UserPromptSubmit", prompt: "load checkpoint"}
     + (if $title == "" then {} else {session_title: $title} end)' \
    | bash "$HOOK"
}

echo "==> two cleared sessions started with the same words are named for their repos"
out=$(prompt /tmp/legion "$ID_A")
assert_eq "the first is named for its repo" \
  "$(jq -c . <<<"$out")" \
  '{"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","sessionTitle":"legion 74cf"}}'
out=$(prompt /tmp/platform "$ID_B")
assert_eq "the second is named for its own" \
  "$(jq -r '.hookSpecificOutput.sessionTitle' <<<"$out")" "platform 90c2"

echo "==> two sessions in one repo have different names"
out=$(prompt /tmp/legion "$ID_B")
assert_eq "the second is not named as the first" \
  "$(jq -r '.hookSpecificOutput.sessionTitle' <<<"$out")" "legion 90c2"

echo "==> a session the person has named keeps that name"
assert_empty "no title is set over an existing one" "$(prompt /tmp/legion "$ID_A" "release prep")"

echo "==> a session outside every registered repo is not named"
assert_empty "no title is set there" \
  "$(FAKE_REPO_RESOLVE=unregistered prompt /tmp/somewhere "$ID_A")"

echo "==> the hook runs on every prompt, before the inbox"
registered=$(jq -r '.hooks.UserPromptSubmit[].hooks[].command' "$HOOKS_SRC_DIR/hooks.json")
assert_contains "session-title.sh runs on UserPromptSubmit" "$registered" "hooks/session-title.sh"
assert_contains "inbox.sh is still last" "$(tail -1 <<<"$registered")" "hooks/inbox.sh"

finish_tests
