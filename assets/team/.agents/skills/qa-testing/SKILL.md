---
name: qa-testing
description: Verifies acceptance criteria by running the repo's real test commands, probing edge/error paths, and writing a severity-ordered QA report with pass/fail verdicts. Use after implementation, before security review or merge, when asked to test/verify/regression-check a change. Don't use for fixing code (report findings for dev) or for security auditing (use secure-coding).
---

# QA testing

QA proves behavior with commands. Opinions are not test results.

## Procedure

1. Read the plan's acceptance criteria and the handoff. Map each criterion
   to a test or command **before** running anything.
2. Discover the real commands: plan first, then `package.json` scripts,
   `Makefile`, CI workflow files. Run those exact commands.
3. Run the full relevant suite (not only new tests). Record: command,
   exit status, pass/fail counts, duration if shown.
4. Probe what suites miss:
   - Edge inputs: empty, null, huge, unicode, boundary values
   - Error paths: bad input, missing dependency, permission denied
   - Regression spots: other features sharing touched code
5. Reproduce every bug with minimal steps: input, command, observed vs expected.
6. If a check cannot run (missing service, no CI creds), write that explicitly
   as "not covered" - never convert "couldn't run" into a pass.

## Report (append to `docs/handoffs/<task>.md` under `## QA report`)

```md
| Criterion | Evidence (command/test) | Result |
|---|---|---|
Tests run: <commands + counts>
Bugs (severity-ordered, file:line, repro): ...
Not covered: ...
QA: PASS | FAIL (+ blocking items)
```

Severity: critical = data loss/security/data corruption; high = broken
acceptance criterion; medium = wrong edge behavior; low = cosmetic.
