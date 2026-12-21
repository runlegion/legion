#!/bin/bash
# The current agent owns the Legion checkpoint. PreCompact can block
# and prompt the operator, but cannot execute a plugin slash command.
cat <<'JSON'
{"decision":"block","reason":"Run /legion:checkpoint in this session to save the decisions, constraints and next action in Legion. Then use /clear to resume from Legion memory."}
JSON
