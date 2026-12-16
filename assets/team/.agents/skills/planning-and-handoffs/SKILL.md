---
name: planning-and-handoffs
description: Writes implementation plans with testable acceptance criteria and maintains cross-tool handoff files in docs/plans and docs/handoffs. Use when starting a task, planning a feature/fix, handing work between agents or tools (OpenCode, Claude, Codex, Antigravity, DSH), or resuming a task in a different tool. Don't use for writing the code itself (use dev) or for running tests (use qa-testing).
---

# Planning and handoffs

Chat history is not shared between tools. Files are. Every task leaves
two files behind that any tool/agent can pick up cold.

## Plan file: `docs/plans/<task>.md`

Create it before any code change:

```md
# <task>
## Goal
<why, 2-3 lines>
## Acceptance criteria
- [ ] <testable statement - how it will be proven>
## Files
- Touch: <paths>  |  Do NOT touch: <paths>
## Steps
1. <ordered, small>
## Prove it (exact commands from this repo)
- `<test/lint command>`
## Risks
- Security / compatibility / data: <risk + who checks it>
## Open questions
- <for a human; never leave silent guesses>
```

## Handoff file: `docs/handoffs/<task>.md`

Update it at every stage change (copy `docs/handoffs/HANDOFF_TEMPLATE.md`):

- What changed (files), tests run with **real results**, known gaps
- QA report section, security report section (severity-ordered, file:line)
- Verdicts: `QA: PASS/FAIL`, `SECURITY: PASS/FAIL`, `REVIEW: APPROVE/REQUEST CHANGES`
- Next step + exact command for the next agent/tool

## When resuming in a new tool

Read plan -> handoff -> `git status`/`git diff` -> continue from the
handoff's "next step". If the handoff is stale, say so and update it first.
