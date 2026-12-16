# Team Agent Standard — AGENTS.md

This file is the single rulebook for **every** AI tool on this team:
OpenCode, Claude Code, Codex, Antigravity CLI (`agy`), and DSH (DeepSeek Harness).
If a tool-specific file (`CLAUDE.md`, `GEMINI.md`, `.opencode/agents/*`) disagrees
with this file, **this file wins** for project rules. Tool files only add
tool-specific mechanics (permissions, model, tool names).

## Workflow (always)

```
planner -> dev -> qa -> security -> reviewer -> lead approves PR -> devops (ship)
```

1. **Plan first.** No code changes before a plan exists in `docs/plans/<task>.md`
   (acceptance criteria, files likely touched, tests to run, risks).
2. **Work in a branch/worktree.** One task = one branch. Never work on `main`.
3. **Dev implements** against the plan. Small, reviewable diffs. No unrelated refactors.
4. **QA verifies** with real test commands (see skill `qa-testing`). A test report
   goes to `docs/handoffs/<task>.md`. "Looks correct" is not QA.
5. **Security reviews** (see skill `secure-coding`): secrets, dependencies,
   authn/authz, input validation, injection. Findings in severity order.
6. **Reviewer** checks the diff against the plan (see skill `code-review`).
7. **Lead approves** and opens/merges the PR. Push, deploy, and `--force` always
   need a human: `ask`, never automatic.

## Handoffs between tools/agents

Chat history is **not** shared between tools (Claude ≠ Codex ≠ OpenCode ≠ agy ≠ dsh).
The shared memory is files in git:

- `docs/plans/<task>.md` — what + why + acceptance criteria (planner writes)
- `docs/handoffs/<task>.md` — what changed, tests run + results, security findings,
  open risks, next step (dev/qa/security update; next tool/agent reads this first)
- The git diff itself.

Every agent must read the plan + handoff for the current task before acting,
and update the handoff before finishing. Use `docs/handoffs/HANDOFF_TEMPLATE.md`.

## Orchestrator (direct in CLI)

`python3 scripts/orchestrate.py "<task>"` runs plan → dev → qa → security →
reviewer → summary directly via headless OpenCode CLI
(`opencode run --agent <role>`), enforces the QA/SECURITY/REVIEW verdict
gates with a dev fix-loop, loads endpoint keys from the git-ignored
`.env.local`, and **never** pushes/deploys/merges. See
`docs/orchestrator.md`. If the Rust `orchestra` control plane is installed,
`orchestra run "<task>"` drives the same role agents with the same gates
(`orchestra init` scaffolds this whole template into a project). Custom
OpenAI-compatible / Anthropic endpoints are native per-tool config — see
`docs/providers-endpoints.md`.

## Hard rules

- **No secrets in the repo.** No API keys, tokens, `.env` files, or credentials
  in code, config, comments, commits, or handoffs. Use env vars / tool login
  (`opencode auth login`, `claude auth login`, `codex login`, `agy mcp`/settings,
  DSH Settings → Models). Reading `.env*` is denied by default.
- **No destructive shell** without human approval: `rm -rf /`, force-push,
  `git reset --hard` on shared branches, dropping databases, `kubectl delete`, etc.
- **Verify, don't claim.** Run the tests/linters/scanners that exist in the repo
  and report actual output. If a check cannot run, say so explicitly.
- **Match existing code style** and reuse existing patterns over new inventions.
- Findings (QA/security/review) are listed **severity order, with file:line**.
- Keep skills short and focused under `.agents/skills/<name>/SKILL.md` — that is
  the canonical skills folder read by OpenCode, Codex, Antigravity, Claude
  (via `.claude/skills` stubs), and DSH. Edit skills **there only**, then run
  `python3 scripts/sync-adapters.py`.

## Tool map

| Tool | Reads rules from | Agents from | Skills from |
|---|---|---|---|
| OpenCode (CLI/Desktop/VS Code) | `AGENTS.md` | `.opencode/agents/*.md` | `.agents/skills/` (+ `.opencode/skills/`) |
| Claude Code | `CLAUDE.md` → `@AGENTS.md` | `.claude/agents/*.md` (generated) | `.claude/skills/` stubs → `.agents/skills/` |
| Codex CLI | `AGENTS.md` | `.codex/agents/*.toml` (generated) | `.agents/skills/` |
| Antigravity CLI (`agy`) | `AGENTS.md` (+ `GEMINI.md` stub) | `.agents/agents/*.md` (generated) | `.agents/skills/` |
| DSH (DeepSeek Harness) | `AGENTS.md` | presets/subagents in DSH profile | `.agents/skills/` |
| T3 Code | — (control plane only, drives the CLIs above) | — | — |
