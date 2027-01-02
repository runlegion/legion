#!/bin/bash
# Legion UserPromptSubmit hook: name the session for its repo (#1589).
#
# Claude Code names an unnamed session after its first prompt, so two
# sessions started with the same words share a name, and watch's courier,
# which is given only the name, can reach neither. SessionStart's
# sessionTitle does not apply after /clear; a prompt follows every start.
#
# `session_title` is in the payload only when the session has a name someone
# set: the person, or this hook on an earlier prompt. That name is kept.
#
# Always exits 0 so a degraded legion never blocks a user prompt.

# shellcheck source=lib/prelude.sh
source "${CLAUDE_PLUGIN_ROOT:-}/hooks/lib/prelude.sh" 2>/dev/null || exit 0
# shellcheck source=lib/emit.sh
source "${CLAUDE_PLUGIN_ROOT:-}/hooks/lib/emit.sh" 2>/dev/null || exit 0

legion_hook_parse || exit 0

[ -z "$(legion_hook_field '.session_title')" ] || exit 0

# `unregistered` (#1479) is every directory outside a registered repo, so it
# would be a name many sessions share.
if [ -z "$REPO" ] || [ "$REPO" = "unregistered" ]; then
  exit 0
fi

emit_title "$REPO" 2>>"$LEGION_HOOK_LOG" || true
exit 0
