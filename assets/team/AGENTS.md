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

## Routing: where an input goes

| The user asks for... | Start with |
|---|---|
| a feature/fix/task end-to-end, or "orchestrate this" | `lead`/`orchestrator` + `in-session-orchestration` |
| a plan or design only | `planner` |
| implementation of an approved plan | `dev` |
| tests/verification/regression check | `qa` |
| a security audit | `security` |
| a diff review before PR | `reviewer` |
| CI, containers, infra, release | `devops` |
| README/docs/changelog | `docs` |

If a multi-step task arrives **without** a named role, default to the
lead/orchestrator and run the full workflow. Do not wait for a slash
command. Single-role requests go straight to that role.

## Orchestrator: all agents inside one agent (default)

The default orchestration mode is **in-session**: one parent agent (the
lead or `orchestrator`) delegates every role to its own subagent in the
current CLI session, then enforces the QA/SECURITY/REVIEW gates from the
handoff. Load the `in-session-orchestration` skill for the full protocol.
Tool mapping:

| Tool | How the parent delegates |
|---|---|
| OpenCode (CLI/Desktop/VS Code) | `subagent` tool → `.opencode/agents/<role>.md` |
| Claude Code | `Agent` tool / `@<role>` → `.claude/agents/<role>.md` |
| Codex CLI | native subagents → `.codex/agents/<role>.toml` |
| Antigravity (`agy`) | `invoke_subagent` → `.agents/agents/<role>.md` |
| DSH | profile subagents if available; otherwise stop and name the missing role |

Codex specifically: current Codex releases discover project custom agents
from `.codex/agents/*.toml` and skills from `.agents/skills/`, and will
delegate when `AGENTS.md` or a skill asks for it. So a normal task input in
Codex should start the in-session pipeline, not a separate script. If a
required role is not available, stop and report which one — never silently
role-play it yourself.

Headless/CI (optional, not the default): `python3 scripts/orchestrate.py
"<task>"` runs the same pipeline via external headless OpenCode CLI
processes, enforces the gates with a dev fix-loop, loads `.env.local`, and
**never** pushes/deploys/merges. See `docs/orchestrator.md`. If the Rust
`orchestra` control plane is installed, `orchestra run "<task>"` drives the
same roles with the same gates (`orchestra init` scaffolds this whole
template into a project). Custom OpenAI-compatible / Anthropic endpoints
are native per-tool config — see `docs/providers-endpoints.md`.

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
