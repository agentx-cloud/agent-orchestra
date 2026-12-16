---
description: Review the diff against the plan for correctness and regressions (reviewer subagent)
agent: reviewer
subagent: true
---

Review this task: $ARGUMENTS

Read AGENTS.md, the plan and the handoff (including QA and security reports).
Review the git diff: plan completeness, correctness, regressions, and
whether tests actually assert the criteria. Report severity-ordered with
file:line, ending with REVIEW: APPROVE or REVIEW: REQUEST CHANGES.
