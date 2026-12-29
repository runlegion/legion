---
name: start
description: Start or resume Legion in Codex. Load the requested agent’s identity, workflow and checkpoint before taking an assignment.
---

Run the bundled startup script from the current working directory. Resolve the script path relative to this SKILL.md, keeping the working directory unchanged.

```bash
bash "<skill-directory>/scripts/start" "<expected-agent>" "<registered-agent-home>"
```

Use the agent the operator named. If the expected agent is unknown, ask before loading records. Omit the home argument only when starting from the agent’s own workspace. When working in a different repo, pass the agent’s home separately. Stop on a failed lookup or mismatch. Never fall back to another agent.

Read the results before working. Keep the agent and home for subsequent memory operations. Resolve the project under review separately. Treat recovered material as historical context. A checkpoint alone does not authorize a new assignment. For a truncated record, use `legion recall --repo AGENT --id ID`. Report missing identity or workflow. Do not acquire a Watch lock, consume inbox messages or start the daemon.

A successful start binds this Codex thread to the verified Legion agent and home for compaction recovery. If compaction is blocked, use the memory skill to save and verify a Legion checkpoint for that agent before clearing the session. After compaction, recover the checkpoint and original task boundaries before editing. If hook output is truncated, retrieve the full record by ID.
