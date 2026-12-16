# Team workflow

Loaded into every OpenCode session (see `instructions` in `opencode.jsonc`)
and summarized in `AGENTS.md` for the other tools.

## The loop

| Step | Agent | Input | Output (file) | Can edit code? |
|---|---|---|---|---|
| 1. Plan | `planner` | task | `docs/plans/<task>.md` | No (plans/handoffs only) |
| 2. Build | `dev` | plan | branch diff + tests | Yes |
| 3. Verify | `qa` | plan + diff | QA report in `docs/handoffs/<task>.md` | No |
| 4. Audit | `security` | diff + QA report | security report in handoff | No |
| 5. Review | `reviewer` | diff + reports | verdict in handoff | No |
| 6. Approve | `lead` (human) | all reports | PR | push = ask |
| 7. Ship | `devops` | approved PR | release/deploy | infra only, deploy = ask |

Fix loop: any FAIL / REQUEST CHANGES goes back to `dev` with the exact
findings, then only the failed step re-runs (plus a final reviewer pass).

## Who receives the request

A multi-step task with no named role starts in `lead`/`orchestrator` and runs
as **agents inside one agent**: the parent delegates planner -> dev -> qa ->
security -> reviewer to nested subagents in the same session, using the
`in-session-orchestration` skill. A single-role request goes directly to that
role. This applies in OpenCode, Claude Code, Codex, and Antigravity; Codex
discovers the role agents from `.codex/agents/*.toml` and the skills from
`.agents/skills/`, so normal input is enough — no separate wrapper command.

Headless/CI mode is different: `scripts/orchestrate.py` or `orchestra run`
starts external CLI processes. Use it only when the user explicitly asks for
unattended/CI execution; do not mix it with in-session delegation.

## Branch / worktree rule

One task = one branch (or worktree). Never commit feature work to `main`.
OpenCode, T3 Code, and Antigravity can all create worktrees per agent/task —
use them for parallel dev/qa/security runs on the same task only when the
planner says the pieces are independent; sequential steps share one branch.

## Definition of done

- [ ] Every acceptance criterion has evidence (test output in the handoff)
- [ ] QA verdict `PASS`, security verdict `PASS`, review `APPROVE`
- [ ] No secrets, no `.env`, lockfile diffs reviewed
- [ ] Docs updated if behavior/setup changed (`docs` agent)
- [ ] Human approved push/PR merge

## Switching tools mid-task

Claude -> Codex, OpenCode -> `agy`, anything -> DSH: the new tool reads
`docs/plans/<task>.md` + `docs/handoffs/<task>.md` + `git diff` and continues.
See the `planning-and-handoffs` skill. Never rely on chat history crossing tools.
