---
name: legion-review
description: |
  The review stage of the quality pipeline: pr-write -> review -> verify. Fans
  out independent review dimensions over an open PR (spec-vs-diff, correctness, quality and
  structure, security), adversarially verifies every HIGH/MED finding before reporting it, and records
  the result via `legion quality-gate record --skill legion-review` so downstream gates can
  require a clean review on HEAD. Run after `legion pr create`, before team sign-off and
  /legion:legion-verify.
version: 1.0.0
user-invocable: true
allowed-tools: Bash, Read, Task, Skill
---

# Legion Review

Review an open PR against its issue spec and for code quality, with findings that survived
an adversarial check. The product is a structured decision -- approved or changes_requested --
recorded as a HEAD-keyed quality gate, plus file:line findings the implementer can act on
without guessing.

## Inputs

- The PR number (argument, or infer from the current branch via `legion pr list`).
- The repo (from the working directory's watch.toml mapping).

## Procedure

1. **Load the contract.** `legion pr view --repo <repo> --number <n>` for the body and
   branch; `legion issue view --repo <repo> --number <n>` for the linked issue's acceptance
   criteria. No linked issue is itself a finding (the workflow requires one).

2. **Weigh the change before you spend on it.** Read the diff's file list and size first; the review is sized to what changed, not run in full every time.
   - **Prose only** (docs, changelog, comments, skill and agent text, README): review it yourself, in one pass, with no agents and no refuters. Check it against the issue, check that it does not contradict itself or the code, and that every command, path and link it names is real. Security applies only to a command the text tells someone to run.
   - **Small code** (under ~100 changed lines, or config): check the diff against the issue and for structural problems yourself, in one pass, then run the harness review at its small setting (`/code-review low`) for correctness, with no agent of your own. Its findings pass the same scope line as every dimension: a case, test or hardening the spec and the issue do not name is a spec gap, never a finding. You still decide and record the gate (steps 4 and 5); the harness review records nothing. Grade its findings yourself: a correctness bug inside the spec's scope is HIGH, a cleanup is LOW. They skip the refuters in step 3, because the small setting already reports only what it is confident of. Say so in the report.
   - **Everything else:** fan out, below, with only the dimensions the diff touches. `security` runs when the diff handles input, shell, secrets, files or the network; a diff that touches none of those skips it and says so.

   Tests, builds and lints are verify's and CI's work, not review's: never run the suite to review prose.

   **Fan out review dimensions.** Spawn parallel review agents via the Task tool using
   subagent_type `legion:legion-review` (plugin agents register namespaced; the bare
   `legion-review` form exists only if a repo also carries a local .claude/agents copy --
   check the available-agents list if the namespaced form does not resolve), one per
   dimension, each given the PR number, branch, issue criteria, and its single focus:
   - `spec`: acceptance-criteria-vs-diff, scope creep, claims the diff does not implement
   - `correctness`: error handling, silent failures, and edge cases the issue names or the
     change introduces
   - `quality`: repo CLAUDE.md invariants, idioms, structural problems in code the diff adds
     (duplicate logic, unnecessary abstraction, stringly-typed state), and whether the tests that exist check what they claim (not tests you would add)
   - `security`: injection, unchecked input, secrets, shell quoting -- in code the diff adds

   Every dimension prompt carries the same scope line, verbatim: "The authority is the spec's
   scenarios and the issue's acceptance criteria. Never ask for a case, test, field, abstraction
   or hardening they do not name: report it as a spec gap, one line, never as work for the
   implementer. A test in the diff that the issue does not name is a finding (LOW)." A dimension that returns invented work has over-claimed; drop it at
   verification.

   **Delegation discipline.** Spawn count is the cost of this stage, not the depth of any
   one agent, so keep it deliberate. Use one agent where one will do and fan out only when
   the dimensions are genuinely independent work on a diff large enough to need them. Do
   not spawn an agent for something you can finish in a handful of tool calls yourself,
   and never spawn one to check your own reading -- the refuter below checks the
   DIMENSIONS' findings, which is a different agent's work, and that is the only
   self-checking shape this skill sanctions. A subagent inherits the model of whoever
   spawns it unless its definition pins one, so a fan-out multiplies whatever model this
   skill is running on.

3. **Adversarial verification.** Prose-only reviews skip this step. For every HIGH and MED finding the dimensions return, spawn
   one refuter agent (subagent_type `legion:legion-review`) prompted to REFUTE the finding: read
   the cited code and argue it is wrong, mitigated elsewhere, or out of the PR's scope.
   Findings the refuter kills are dropped; findings that survive are reported. Record the
   refuted count -- a high kill rate means the dimension prompts are over-claiming.
   (Calibration data: the 2026-06 audit's refuters overturned 10 of 30 claimed findings.)

4. **Decide.** Any surviving HIGH -> `changes_requested`. Three or more surviving MED ->
   `changes_requested`. Otherwise `approved` (surviving MEDs named in the sign-off).

5. **Record the gate** (result `clean` only for approved):

   ```bash
   legion quality-gate record \
     --skill legion-review \
     --result <clean|issues> \
     --findings-count <N surviving> \
     --details-json '<JSON: decision, findings[], refuted_count, dimensions_run>'
   ```

   `findings[]`'s schema is pinned (#773) -- each entry MUST be
   `{"file": "<path>", "line": <int or null>, "severity": "HIGH"|"MED"|"LOW", "summary": "<one-line
   problem statement>"}`. This is what the finding-resolution ledger extracts and tracks toward
   resolved-or-dispositioned; an entry missing any of these keys is silently dropped from the
   ledger (the gate's own `--findings-count` stays the source of truth for the run, but that
   individual finding will never surface for disposition).

   The gate is keyed on HEAD, so a new commit after review invalidates it -- re-run after
   fixes.

   **`--result clean` is refused (#773) in TWO cases, and the `approved && non-blocking findings`
   case -- the one this issue exists to close -- is the first, not the second:**
   1. **This same call's `findings[]` is non-empty.** An `approved` decision that still names
      surviving LOW/MED findings in its sign-off must NOT be recorded with `--result clean` in
      the same breath as reporting them -- record `--result issues` first (identical
      `--details-json`, so the findings are persisted), then disposition or batch-ack each one,
      THEN re-run `--result clean` with `findings[]` empty (or omit `--details-json`'s
      `findings` key entirely). A clean call cannot carry its own findings, full stop -- there is
      no "but they're only LOW" exception at this step.
   2. A HIGH/MED finding from a PRIOR review run on this branch is still PENDING (neither a later
      commit touched its file nor was it explicitly dispositioned), or a prior LOW finding is
      still un-acked. Reconciliation against git log runs automatically at record time -- a fix
      already landed in an earlier commit clears itself before this check runs. **Resolution is
      file-level, not content-aware**: ANY later commit touching the flagged file clears it, even
      an unrelated edit -- on an active branch this can auto-resolve a finding nobody deliberately
      addressed. Disposition explicitly if that distinction matters for a given finding.

   For anything still open in either case: `legion quality-gate finding-disposition --id
   <finding-id> --reason "won't fix: ..."` for a single finding, or `legion quality-gate
   finding-ack --branch <branch> --skill legion-review --reason "..."` to batch-clear a sweep of
   LOW findings. `legion quality-gate finding-list --branch <branch> --skill legion-review` lists
   ids and current status. An `approved` decision with non-blocking findings that are neither
   fixed nor dispositioned is exactly the hand-wave this refusal exists to stop -- do not treat
   `approved` as license to skip the disposition/ack step just because the decision itself does
   not require a fix-and-re-review round.

6. **Report.** Emit the consolidated REVIEW REPORT (the agent definition's format): decision,
   per-dimension one-liners, surviving findings with file:line and fix suggestions, refuted
   count, sign-off.

## Findings discipline

Inherited from the legion-review agent definition and non-negotiable: every finding cites
file:line; claims the diff does not implement are HIGH; a finding is only what the agent
definition lists -- the issue unmet, a false PR claim, broken existing behavior, a hard-rule
violation, a structural problem in code the diff adds, a test the issue names that is missing or proves
nothing, a test that should not be there, or a demonstrated defect in a case the issue covers or the change introduces;
a constructed case outside the issue or its scenarios is a one-line spec gap, never a
finding, never a HIGH, and never a new issue; no style arguments beyond the repo's own CLAUDE.md and lint gates; no
code is written or fixed by this skill -- the fix loop belongs to the implementer.

## You review conformance, not design

The work has one authority for what it should be: the spec it traces to when it is design
work with a spec behind it, or the issue itself when it is a bug fix or anything that needed
no design. Review against that authority. You do not get to redesign it. Every finding is one
of exactly two things:

- the diff diverges from the authority -- it does less, more, or other than the spec or the
  issue requires; or
- the code has a real defect -- a bug, a silent failure, a security hole, a CLAUDE.md
  violation, a structural problem it adds (duplicate logic, unnecessary abstraction,
  stringly-typed state), or a test the authority requires that is missing or cannot fail. When the
  requirement carries scenarios, they are the definition of done: a scenario that fails or
  has no step code is HIGH, and "a missing test" means only that, never a test you would
  like to see.

"The design should be different" is not a finding. A better abstraction, an extra field, a
case the authority does not name, a structure you would have chosen -- none of these is a
defect, and none belongs in the report. Do not raise it, and never ask the implementer to
build it. Demanding the diff exceed the spec or the issue is drift wearing a review finding's
face: it ships requirements nobody specified, which is the failure this pipeline exists to
stop.

If you believe the authority itself is genuinely wrong -- the spec or the issue, not to your
taste but wrong -- that is the rare case, call it 1%. Say so in one line under Notes and keep
reviewing against the authority as written. It does not block the PR and it does not go into
this diff. A choice already recorded with a reason is not a request for a ruling.

## Relationship to the other gates

- `legion pr write-check` validates the implementer's own claim mapping; this skill validates
  the claims themselves against the diff, independently.
- `/legion:legion-verify` is the per-criterion evidence gate before Done; run it after this
  review is clean and fixes (if any) have landed.
