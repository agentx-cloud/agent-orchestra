---
name: code-review
description: Reviews a git diff against its plan for correctness, regressions, test quality, and maintainability, reporting severity-ordered findings with file and line references. Use before opening/merging a PR, or when asked to review changes. Don't use for running the test suite (use qa-testing), security auditing (use secure-coding), or style-only linting.
---

# Code review

Review the change that exists, against the plan that was approved.

## Procedure

1. Read `AGENTS.md`, `docs/plans/<task>.md`, `docs/handoffs/<task>.md`
   (note existing QA/security verdicts - build on them, don't duplicate).
2. Read the full diff (`git diff` vs base), then read touched files in context -
   diffs hide broken invariants that surrounding code reveals.
3. Check, in this order:
   - **Plan fit:** every criterion implemented; nothing out of scope snuck in
   - **Correctness:** logic, edge cases, error propagation, partial failures,
     concurrency/races, resource cleanup, null/empty handling
   - **Regressions:** callers and behaviors adjacent to the change
   - **Tests:** assert the criteria (not just execute code); failure paths covered;
     no tests deleted/weakened to go green
   - **Maintainability:** reuse of existing patterns, naming, dead code,
     comments that explain *why*
4. Verify claims: if the handoff says "tested X", the evidence must be there.

## Report format

Severity-ordered (blocking first), each finding: `file:line`, problem,
impact, suggested fix direction. End with one verdict:

`REVIEW: APPROVE` — no blocking findings
`REVIEW: REQUEST CHANGES` — blocking findings listed above

Style points the linter/formatter owns are out of scope unless they hide a bug.
