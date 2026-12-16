---
description: Run the full planner->dev->qa->security->review pipeline natively in this CLI (orchestrator agent)
agent: orchestrator
---

Orchestrate this task end-to-end, natively in this CLI: $ARGUMENTS

You are the orchestrator agent. Load the `in-session-orchestration` skill
and follow it: all roles run as subagents inside this session (no external
CLI processes). Delegate with this CLI's own subagent mechanism, in order:
planner (plan in docs/plans/) -> dev (implement + tests)
-> qa (QA verdict) -> security (SECURITY verdict) -> reviewer (REVIEW
verdict). Enforce the gates in AGENTS.md: on any FAIL / REQUEST CHANGES,
send the exact findings back to dev and re-run the failed check. Keep
docs/handoffs/<task>.md updated at every stage, and finish with the
PR-ready summary. Never push, deploy, or merge yourself.

(Only if the user explicitly asks for unattended/CI mode outside the CLI,
the optional runner scripts/orchestrate.py runs the same pipeline headless.)
