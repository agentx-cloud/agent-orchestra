---
name: in-session-orchestration
description: Runs the whole planner -> dev -> QA -> security -> reviewer pipeline inside one primary agent by delegating every role to its own subagent in the same CLI session, enforcing PASS/FAIL gates and handoff evidence. Use when asked to orchestrate a task, act as lead/orchestrator, or run all team roles nested inside one agent. Don't use for headless/CI runs (use scripts/orchestrate.py or the orchestra app) or when only one role's work is requested.
---

# In-session orchestration (agents inside one agent)

One parent agent (lead/orchestrator), all team roles as isolated subagents
in the same session. The parent never role-plays the whole team in one
context and never shells out to separate CLI sessions for this workflow:
it delegates each step to the matching role subagent, waits for the result,
reads the handoff evidence, and decides the next step.

Chat replies are not evidence. The plan and handoff files are.

## Use / don't use

- **Use** when the user asks to run the full team, "orchestrate this task",
  `/orchestrate`, or wants the standard workflow end-to-end inside the
  current CLI/Desktop/IDE session.
- **Don't use** for a single role request (do that role directly), or for
  unattended CI/headless runs (use `scripts/orchestrate.py` or
  `orchestra run`, which drive external CLI processes).
- Never mix modes mid-task: either the parent delegates to subagents in
  this session, or a headless script runs externally. Do not do both.

## Native spawn per tool (never a wrapper command)

The parent spawns every role with the **current tool's own subagent
mechanism**, on the same repository/worktree. Do not shell out to
`opencode run`, `codex exec`, `claude -p`, `agy -p`, or
`scripts/orchestrate.py` for in-session work - those are headless/CI
adapters only.

| Tool | Spawn the role with | Role definition |
|---|---|---|
| OpenCode (CLI/Desktop/VS Code) | the `subagent`/task delegation tool, agent = role; wait for its result | `.opencode/agents/<role>.md` |
| Claude Code | `Agent` tool (older docs: `Task`) with the role as subagent type, or `@<role>` | `.claude/agents/<role>.md` |
| Codex CLI | native subagent spawn: ask Codex to spawn the named custom agent; inspect with `/subagents` | `.codex/agents/<role>.toml` |
| Antigravity (`agy`) | `invoke_subagent` with the role agent name | `.agents/agents/<role>.md` |
| DSH | profile subagent/preset if available; otherwise stop | DSH profile |

Before spawning, confirm the role definition file exists. If the current
tool cannot spawn that role, stop and report the missing role - do not
simulate it by writing its report in the parent context.

### Delegation envelope (include every time)

```text
Spawn <role> on this repo/worktree: <abs path>
Branch: <branch>
Task: <task>            Slug: <task-slug>
Plan: docs/plans/<task-slug>.md
Handoff: docs/handoffs/<task-slug>.md
Read AGENTS.md first, then your role definition + relevant skill.
Scope: <role scope from its agent file>
Do: <the exact step, including fix findings on a re-run>
Write: <report section> + verdict <exact verdict line> in the handoff.
Constraints: no push/deploy/merge; stay in role; real command output only.
Return: concise summary + the verdict line.
```

## Preflight

1. Read `AGENTS.md`, `docs/process/workflow.md`, and load the
   `planning-and-handoffs` skill.
2. Confirm or derive the task slug `<task-slug>`; use
   `docs/plans/<task-slug>.md` and `docs/handoffs/<task-slug>.md`.
3. Check you are not on `main`/`master`; if the repo is on a primary branch,
   have `dev` create a task branch (e.g. `feat/<task-slug>`) before edits.
4. Confirm the required roles are available as subagents in this CLI
   (OpenCode `subagent` tool, Claude `Agent` tool / `@<agent>`, Codex
   subagents, Antigravity `invoke_subagent`; same adapters in
   `.claude/agents/`, `.codex/agents/`, `.agents/agents/`). If a required
   role is unavailable, stop and name the missing role — never silently do
   that role's work yourself.
5. Set the fix-round budget (default 1, max 2) and tell the user.

## Delegation protocol

Run roles **sequentially**; only parallelize independent read-only checks
when the parent will merge their reports itself (never let two agents write
the same branch or handoff at once).

Every delegation prompt must include:

- task + slug, plan path, handoff path
- the role's exact scope and constraints from its agent file
- "Read `AGENTS.md` first" + the relevant skill to load
- the exact deliverable required in the handoff (report section + verdict)
- for dev fix rounds: only the exact blocking findings, not the whole chat

Order and gates:

1. **`planner`** → `docs/plans/<task-slug>.md`.
   Gate: file exists with testable acceptance criteria, file list, exact
   test commands, risks. No plan → send back once → stop if still missing.
2. **`dev`** → branch diff + tests + dev summary in the handoff.
   Gate: branch is not `main`, tests were actually run with real output in
   the handoff. Never accept "tests should pass".
3. **`qa`** → QA report + verdict `QA: PASS` or `QA: FAIL` in the handoff.
4. **`security`** → report + verdict `SECURITY: PASS` or `SECURITY: FAIL`
   in the handoff (no secret values printed).
5. **`reviewer`** → plan-vs-diff review + verdict `REVIEW: APPROVE` or
   `REVIEW: REQUEST CHANGES` in the handoff.
6. **Lead summary** → parent appends only the PR-ready summary section
   (criteria met/unmet, tests, verdicts, risks, exact human push/PR
   commands). Never rewrite or fill in another agent's report or verdict.

## Gate rules

- Judge only the report/verdict produced by the current step (newly appended
  handoff text or the subagent's returned report). Ignore stale or earlier
  verdicts and template placeholders such as `QA: PASS | FAIL`.
- A verdict must be written in the handoff file. If the role's CLI sandbox
  is read-only (Claude/Codex/Antigravity adapters) and it cannot write the
  handoff, have it return the complete report section ending with the
  verdict line, then the parent appends it to
  `docs/handoffs/<task-slug>.md` under the role's heading with
  `(captured from <role> output; read-only sandbox)` attribution.
- On any FAIL / REQUEST CHANGES: send the exact findings to `dev` for a fix
  round, then re-run the failed check(s). Final pass always re-runs
  `reviewer`. Stop after the fix-round budget and hand off to a human.
- Do not accept chat-only claims, skipped tests, or "looks correct" as a
  passing gate.

## Parent boundaries

- The parent edits only planning/handoff/summary files — no feature code
  unless the user explicitly switches you to dev.
- Never push, deploy, or merge; the human does that after the summary.
- Keep subagent prompts small: paths + exact findings, not the transcript.
- If a subagent crashes or loops: retry once with narrower instructions,
  then stop and report what is blocked and which files are current.

## Handoff sections

Each role appends only its own section to `docs/handoffs/<task-slug>.md`:
`## Dev summary`, `## QA report`, `## Security report`, `## Review`,
`## Summary`. Keep status/next step updated. Verdicts are exactly one of:

- `QA:` + `PASS` / `FAIL`
- `SECURITY:` + `PASS` / `FAIL`
- `REVIEW:` + `APPROVE` / `REQUEST CHANGES`

## Finish

Report to the user: what changed, acceptance criteria met/unmet, actual test
results, QA/security/review verdicts, remaining risks, and the exact commands
a human should run to push/open the PR. Stop before push/merge.
