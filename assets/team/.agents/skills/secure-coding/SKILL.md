---
name: secure-coding
description: Secure-coding and security-audit checklist covering secrets, dependency vulnerabilities, injection, authN/authZ, file/network safety, and safe config. Use when writing or reviewing code touching auth, input handling, files, network, crypto, or dependencies, and for pre-merge security audits. Don't use for general functional QA (use qa-testing) or pure style review (use code-review).
---

# Secure coding

## Non-negotiables

- **Secrets:** never hard-code keys/tokens/passwords; never commit `.env*`;
  reference env vars by name; never log secret values; rotate anything leaked.
- **Input:** validate allow-list style at every boundary (HTTP, CLI, files,
  queues). Treat all external input as hostile.
- **Injection:** parameterized queries/prepared statements only; no string-built
  SQL/shell/paths/templates from user input; escape output by context (HTML/JS/SQL/shell).
- **AuthN/AuthZ:** check identity *and* permission on every protected action;
  per-object ownership checks (IDOR); deny by default; server-side checks only.
- **Files/paths:** canonicalize and confine to intended dirs; reject `..`,
  absolute paths, and symlink escapes; validate upload type/size; store
  uploads outside web root; extract archives safely (no path traversal).
- **Network/SSRF:** allow-list outbound destinations where feasible; validate
  redirect targets; no user-controlled URLs to internal metadata services.
- **Crypto:** use platform libraries (Argon2/bcrypt for passwords, AEAD for
  encryption); no home-grown crypto, no MD5/SHA1 for security, no `Math.random`
  for tokens.
- **Dependencies:** prefer maintained packages; run audit tooling
  (`npm audit`, `pip-audit`, `cargo audit`, `osv-scanner`), pin versions,
  review lockfile diffs for surprises.
- **Config:** secure defaults (TLS on, debug off, verbose errors off in prod);
  errors return safe messages to users, detail only to logs (sans secrets).

## Audit procedure (reviewer mode)

1. Diff-first: `git diff` vs base; trace newer entry points end-to-end.
2. Grep for red flags: `eval`, `exec(`, `pickle`, `dangerouslySetInnerHTML`,
   `verify=False`, `shell=True`, string-built SQL, hardcoded `password|secret|token|api_key`.
3. Run installed scanners (`gitleaks`, `semgrep`, dependency audit) and report
   real output only; "tool not installed" is a finding, not a pass.
4. Report severity-ordered with file:line, impact, concrete fix. Never print
   actual secret values.
5. State coverage limits: what was not checked and what a human should run.
