# Handoff: <task>

Plan: `docs/plans/<task>.md` · Branch: `<branch>` · Base: `<main/base-branch>`

## Status
- Stage: planning | dev | qa | security | review | done
- Next step: <exact next action + command for the next agent/tool>

## Dev summary
- Changed: <files + one-line why>
- Tests run: <exact commands + real results, e.g. "npm test — 42 passed">
- Known gaps/risks: <...>
- QA: PASS | FAIL (+ blocking items)

## QA report
| Criterion | Evidence (command/test) | Result |
|---|---|---|
|  |  |  |
Tests run: <commands + counts>
Bugs (severity-ordered, file:line, repro): <...>
Not covered: <...>
QA: PASS | FAIL

## Security report
Scanners run: <e.g. gitleaks/semgrep/npm audit — or "not installed">
Findings (severity-ordered, file:line, impact, fix direction; no secret values): <...>
Not checked: <...>
SECURITY: PASS | FAIL

## Review
Findings (severity-ordered, file:line): <...>
REVIEW: APPROVE | REQUEST CHANGES

## Open risks / human decisions needed
- <...>
