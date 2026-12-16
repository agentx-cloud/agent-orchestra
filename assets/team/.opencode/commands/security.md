---
description: Security-audit the diff (secrets, deps, injection, authZ) and write the report (security subagent)
agent: security
subagent: true
---

Security-review this task: $ARGUMENTS

Read AGENTS.md, the plan and the handoff. Review the git diff for secrets,
vulnerable dependencies, injection, broken authN/authZ and unsafe config;
run scanners only if installed and report real output. Append a
severity-ordered report to docs/handoffs/<task>.md ending with
SECURITY: PASS or SECURITY: FAIL. Never print actual secret values.
