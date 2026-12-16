---
description: Verify acceptance criteria with real tests and write the QA report (qa subagent)
agent: qa
subagent: true
---

QA this task: $ARGUMENTS

Read AGENTS.md, the plan and the handoff. Run the repo's real test commands
for every acceptance criterion, check edge/error paths the tests may miss,
and append your severity-ordered report to docs/handoffs/<task>.md,
ending with a QA: PASS or QA: FAIL verdict.
