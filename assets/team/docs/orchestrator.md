# Orchestrator — in-session default, headless opt-in

There are two orchestration modes; do not mix them in one task.

- **In-session (default):** one parent agent (lead/orchestrator) delegates
  every role to a nested subagent in the same CLI session. Load the
  `in-session-orchestration` skill. This works in OpenCode, Claude Code,
  Codex, and Antigravity. In Codex, project role agents are discovered from
  `.codex/agents/*.toml` and skills from `.agents/skills/`, so normal task
  input starts the pipeline without a wrapper command.
- **Headless (this doc, optional):** `scripts/orchestrate.py` starts
  external CLI processes for unattended/CI runs. Use it only when the user
  explicitly asks for unattended execution.

The rest of this page documents the headless mode.

`scripts/orchestrate.py` is a real program (not just a prompt) that drives
the pipeline **directly in the OpenCode CLI** with headless runs:

```
opencode run --agent planner  "..."   # plan    -> docs/plans/<slug>.md
opencode run --agent dev      "..."   # build   -> branch diff + tests
opencode run --agent qa       "..."   # gate    -> QA: PASS/FAIL in handoff
opencode run --agent security "..."   # gate    -> SECURITY: PASS/FAIL
opencode run --agent reviewer "..."   # gate    -> REVIEW: APPROVE/REQUEST CHANGES
opencode run --agent lead     "..."   # summary -> PR-ready report
```

Each step is a visible OpenCode session (title `orch:<slug>:<step>` in
Desktop/TUI/web — watch it work in the app). Continuity between steps is the
plan + handoff files, so the same handoff also works if a human later resumes
the task in Claude/Codex/`agy`/DSH or in T3 Code.

## Usage

```bash
# preview everything, execute nothing:
python3 scripts/orchestrate.py "Add rate limiting to login" --dry-run

# full run (stops at gates; never pushes/deploys/merges):
python3 scripts/orchestrate.py "Add rate limiting to login"

# resume after a failure (skips plan/dev):
python3 scripts/orchestrate.py "Add rate limiting to login" --from-step qa

# pin a model for every step / more fix attempts / longer steps:
python3 scripts/orchestrate.py "Fix token expiry" --model anthropic/claude-sonnet-5-5#high --fix-rounds 2 --timeout 2700
```

Wrapper: `bash scripts/orchestrate.sh "…" --dry-run`.

## Gates and fix loop

- **Plan gate:** planner must produce `docs/plans/<slug>.md`, else stop before dev.
- **QA / Security / Review gates:** verdicts are parsed from the handoff
  section appended by that checker step (`QA: PASS`, `SECURITY: PASS`,
  `REVIEW: APPROVE`); template placeholders such as `QA: PASS | FAIL` never
  count. OpenCode checkers write their path-scoped section directly. If a
  read-only CLI sandbox cannot write files (Claude/Codex/Antigravity),
  `orchestrate.py` captures the checker's own output tail + verdict and
  appends it to the handoff — the role stays read-only and the gate still
  has evidence. Any fail → back to `dev` with the exact findings → re-run
  all three checks. Default `--fix-rounds 1`.
- **Exit codes:** `0` all gates passed · `2` gate failed after fix rounds ·
  `1` a step crashed/timed out. CI can key off these.
- **Human gate at the end:** the script prints the push/PR commands for a
  human. It contains **no** push/deploy/merge code path. Per-agent
  permissions still apply (`git push` = ask, read-only agents cannot edit).

## Options that matter

| Flag | Effect |
|---|---|
| `--dry-run` | Print exact commands + preflight notes; executes/writes **nothing** |
| `--from-step plan\|dev\|qa\|security\|review\|summary` | Resume mid-pipeline |
| `--fix-rounds N` | Dev fix loops after a failed gate (default 1) |
| `--model provider/model#variant` | Same model all steps (set `--model` per role later in agent frontmatter) |
| `--timeout SEC` | Per-step timeout, default 1800 |
| `--auto` | OpenCode `--auto`: auto-approve non-denied permissions. **Default OFF.** Only in a sandbox/branch you control — without it, headless runs may pause/deny on `ask` permissions, which is the safe failure mode |
| `--env-file PATH` / `--no-env-file` | Load git-ignored `.env.local` (default) into child CLI processes — custom-endpoint keys like `TEAM_API_KEY`, `ANTHROPIC_BASE_URL` (see `.env.example`, `docs/providers-endpoints.md`). Shell env wins; values never printed |
| `--runner opencode\|claude\|codex\|agy\|dsh` | CLI driven directly (see below) |

Logs: `.orchestrator/<slug>.log` (git-ignored). Preflight warns on wrong
branch / dirty tree / missing template files / missing binary.

## Other runners (experimental)

`--runner` can drive other installed CLIs directly from the same script:

| Runner | Command shape | Status |
|---|---|---|
| `opencode` | `opencode run --agent <role> --title … [--model …] <prompt>` | ✅ Core path, verified against `opencode run --help` (v2.5.1) |
| `claude` | `claude -p "<act as .claude/agents/<role>> <prompt>"` | ⚠️ Experimental — prompt-based; verify `claude --help` on your version |
| `codex` | `codex exec "<act as .codex/agents/<role>> <prompt>"` | ⚠️ Experimental — verify `codex exec --help` |
| `agy` | `agy -p "<act as .agents/agents/<role>> <prompt>"` | ⚠️ Experimental — verify `agy --help` (Antigravity CLI) |
| `dsh` | — | ❌ No verified headless prompt command in current DSH docs (developer preview); script exits with guidance instead of guessing |

Check a runner before trusting it: `<cli> --help`, run
`python3 scripts/orchestrate.py "<tiny task>" --runner <x> --dry-run`, then a
throwaway task on a branch. Adjust `build_command()` in the script if your
CLI version differs — the gates/handoff logic stays the same.

## Inside the app (without leaving OpenCode)

- Slash command **`/orchestrate <task>`** (lead agent) runs the same order
  in-session via subagents — see `.opencode/commands/orchestrate.md`.
- **T3 Code** can launch/monitor these same OpenCode sessions remotely
  (it drives the installed `opencode` CLI) — orchestration still lives in
  OpenCode; T3 is just the remote screen + phone approvals.
- **Antigravity** has its own `/swarm`, `/boost`, `/teamwork` orchestrators;
  they compose with (not replace) this standard: same `AGENTS.md`, skills,
  and handoff files either way.
