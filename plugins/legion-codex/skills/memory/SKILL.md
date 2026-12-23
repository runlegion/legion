---
name: memory
description: Recall Legion decisions, consult other projects, surface highlights, or save an explicitly requested reflection or checkpoint for the active agent.
---

For project research use the named project or resolve it with `legion repo resolve --cwd "$PWD"`. Start with `legion recall --repo PROJECT --context "topic" --tier card --limit 10`. Read relevant records with `legion recall --repo PROJECT --id ID`. For personal decisions or checkpoints use the agent verified at startup, even in a different project. Cite the record ID and preserve the original wording of a requested decision.

Use `--latest` for recent activity, `legion consult --context "topic"` for cross-project research and `legion surface --repo PROJECT` for highlights. Report failures separately from empty results.

Save only on request. If startup has not verified the agent, run the start skill first. Use `legion reflect --repo AGENT --domain DOMAIN` with literal text on stdin. For a checkpoint use the checkpoint domain and include the goal, verified state, unresolved questions and next step. Keep observations separate from proposals. Read back the returned ID under the same agent and verify the text before reporting success. Do not boost, signal or change identity as a side effect.

For compaction, use the agent verified at startup even when working in another repository. Start the checkpoint with `[CHECKPOINT]` and include Active, Goal, Last, Next, Open and Learned. Preserve the assigned specification revision, operator constraints, evidence, and which decisions still need approval. Never save a transcript fragment as a checkpoint.
