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
