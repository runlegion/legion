#!/bin/bash
# The current agent owns the Legion checkpoint. PreCompact can block
# and prompt the operator, but cannot execute a plugin slash command.

# shellcheck source=lib/prelude.sh
source "${CLAUDE_PLUGIN_ROOT:-}/hooks/lib/prelude.sh" 2>/dev/null || exit 0

cat <<'JSON'
{"decision":"block","reason":"Run /legion:checkpoint in this session to save the decisions, constraints and next action in Legion. Then use /clear to resume from Legion memory."}
JSON
