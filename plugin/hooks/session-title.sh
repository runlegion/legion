#!/bin/bash
# Legion UserPromptSubmit hook: name the session for its repo and the
# last four characters of its session id, as in `legion 74cf` (#1589).
#
# Claude Code names an unnamed session after its first prompt, so two
# sessions started with the same words share a name, and watch's courier can
# reach neither: it is given the pid too, but the list of agents it sees shows
# no pids, so only the name can pick a session. The id keeps two sessions in
# one repo apart; its end, because a UUIDv7 starts with the time.
# SessionStart's sessionTitle does not apply after /clear; a prompt follows
# every start.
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
# names no repo.
if [ -z "$SESSION_ID" ] || [ -z "$REPO" ] || [ "$REPO" = "unregistered" ]; then
  exit 0
fi

emit_title "$REPO ${SESSION_ID: -4}" 2>>"$LEGION_HOOK_LOG" || true
exit 0
