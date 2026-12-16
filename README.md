# Agent Orchestra

Your own **agent control plane** (Rust). It does not run models itself —
it launches and controls the external agent CLIs your team already pays
for (**OpenCode, Claude Code, Codex, Antigravity `agy`, DSH**), routes a
task through **planner → dev → QA → security → reviewer**, enforces
PASS/FAIL gates with a dev fix-loop, and stops for a human before anything
is pushed or merged. Think “T3-Code-style control plane, built for one
team's standard workflow” — original code, no fork, no trademarks borrowed.

Surfaces (all in this repo):

| Surface | What it is | Status |
|---|---|---|
| **CLI** (`orchestra`) | The core: doctor / init / run / list / show / approve / serve | ✅ Built + tested here (Rust, std-only) |
| **Dashboard** (web UI) | `orchestra serve` → http://127.0.0.1:8765 — CLIs, runs, step logs, human approve | ✅ Built + tested here |
| **Desktop** | Tauri 2 shell (`desktop/`) that spawns the core server and loads the dashboard | ⚠️ Scaffold — needs Tauri deps to compile (see `desktop/README.md`) |
| **VS Code extension** | Commands: Open Dashboard / Run Task / Doctor (`vscode-extension/`) | ⚠️ Implemented, unpackaged (F5/`vsce` on your machine) |

## Screenshots

CLI — doctor detection, endpoint setup, a passed gated run, and a gate failure (captured with the `fake` demo runner; real CLIs produce the same output shape):

![Agent Orchestra CLI: doctor output, endpoint set for Codex, gated pipeline runs with QA/security/review verdicts](docs/screenshots/cli.png)

Dashboard — the same web UI the Desktop shell loads (detected CLIs, new-run form with trust checkbox, per-CLI custom endpoints, run history with gate states):

![Agent Orchestra dashboard showing detected agent CLIs, new run form, Codex endpoint configuration, and runs list with passed and needs_human states](docs/screenshots/dashboard.png)

Captured from the real binary and dashboard in a demo project (`--fake` runner, no model calls); local paths anonymized to `~/my-project`.

## Quickstart

```bash
# prerequisites: Rust (rustup) + a C linker (gcc/cc). No crates to download
# for the core binary — it depends only on the Rust standard library.
cargo build --release
cp target/release/orchestra ~/.local/bin/     # or keep ./target/release/orchestra

orchestra doctor                              # which agent CLIs are installed?
cd /path/to/your/project
orchestra init                                # installs the full team scaffold (agents/commands/skills/adapters)
orchestra run "Add rate limiting to login" --dry-run   # preview exact commands
orchestra run "Add rate limiting to login"             # real pipeline (needs a real CLI signed in)
orchestra run "Add login rate limit" --fake            # demo: simulator, no model calls
orchestra serve                               # dashboard + API on 127.0.0.1:8765
```

`orchestra init` embeds and installs a complete snapshot of the
[`team-agent-template`](https://github.com/agentx-cloud/team-agent-template)
standard into the project (never overwriting existing files): 9 OpenCode role
agents (planner, dev, qa, security, reviewer, lead, orchestrator, devops,
docs), 7 commands, 5 shared skills, Claude/Codex/Antigravity adapters,
`AGENTS.md`, `opencode.jsonc`, shared workflow docs, `.gitignore` protections,
and the team scripts. Real runs therefore work immediately with OpenCode
(`opencode run --agent <role>`); Claude/Codex/`agy` adapters are installed too
(their headless flag shapes remain experimental — verify `<cli> --help`).

The scaffold also includes the **`in-session-orchestration`** skill: inside
OpenCode/Claude/Codex, a normal task input can run all roles as native
subagents inside one parent agent (no wrapper command). `orchestra run` is
the separate headless/CI control-plane mode driving external CLIs.
The chosen CLI must be **installed and signed in** on that machine
(`opencode auth login`, `claude auth login`, `codex login`, `agy` sign-in…).

### Real agent run (verified)

An end-to-end run with **real OpenCode agents** (no `--fake`) on a toy Python
repo after `orchestra init` completed all gates:

```text
[orch] === step planner (agent=planner, cli=opencode) ===
[orch] === step dev (agent=dev, cli=opencode) ===
[orch] === step qa (agent=qa, cli=opencode) ===
[orch] gate qa: PASS (verdict=PASS, exit=0)
[orch] === step security (agent=security, cli=opencode) ===
[orch] gate security: PASS (verdict=PASS, exit=0)
[orch] === step reviewer (agent=reviewer, cli=opencode) ===
[orch] gate reviewer: PASS (verdict=APPROVE, exit=0)
[orch] === step summary (agent=lead, cli=opencode) ===
[orch] done status=passed run=add-subtract-... handoff=docs/handoffs/add-subtract.md
```

Planner wrote the plan + acceptance criteria, dev implemented `subtract()` on a
feature branch with unit tests and committed it, QA ran the real `make test`
suite and appended `QA: PASS`, security audited the diff and appended
`SECURITY: PASS`, reviewer audited against the plan and appended
`REVIEW: APPROVE`, and the lead wrote the human PR summary. The app stopped
before push/PR for human approval.

Read-only CLI sandboxes: OpenCode checkers write their path-scoped handoff
section directly. When a checker CLI cannot write files (Claude tool list,
Codex `sandbox_mode="read-only"`, Antigravity tool allowlist), the control
plane captures the checker's own report tail + verdict from its output and
appends it to the handoff — keeping the roles read-only while gates still see
evidence. `cargo test`/the full sweep cover this fallback.

## CLI reference

```
orchestra doctor [--project DIR]
orchestra init [--project DIR]          # installs team scaffold (agents/skills/adapters/docs)
orchestra run "<task>" [--project DIR] [--assign ROLE=CLI]... [--fake]
    [--model provider/model#variant] [--from-step planner|dev|qa|security|reviewer|summary]
    [--fix-rounds N] [--timeout SEC] [--skip-summary] [--dry-run]
    [--env-file .env.local | --no-env-file] [--auto]
orchestra list [--project DIR]
orchestra show <run-id> [--project DIR]
orchestra approve <run-id> [--note TEXT] [--project DIR]
orchestra serve [--project DIR] [--host 127.0.0.1] [--port 8765]
orchestra endpoint list|set <cli> --base-url URL [--api-key-env VAR] [--model ID] [--kind KIND]|unset <cli> [--project DIR]
```

- Roles: `planner dev qa security reviewer summary` (summary runs the `lead` agent).
- CLIs: `opencode codex claude agy dsh fake`. Default assignment = first
  available headless CLI (opencode → codex → claude → agy), else `fake`.
  Mix per role: `--assign dev=codex --assign qa=opencode --assign security=claude`.
- Gates: plan file must exist; QA/security/review verdicts are parsed from
  `docs/handoffs/<slug>.md` (`QA: PASS`, `SECURITY: PASS`, `REVIEW: APPROVE`).
  Only verdicts appended by that checker step count (stale/planted PASS lines
  are ignored), and the checker must exit 0. Read-only sandboxes fall back to
  capturing the checker's own output report/verdict into the handoff.
  Failures loop back to dev (`--fix-rounds`, default 1), then re-check.
- Exit codes: `0` passed · `2` gates failed (`needs_human`) · `1` step failed.
- The app **never** pushes, deploys, or merges. `approve` only records a
  human decision on a finished run. Per-CLI permissions (e.g. OpenCode
  agents' deny/ask rules) still apply underneath.
- Endpoint keys: put them in the **project's** git-ignored `.env.local`
  (`TEAM_API_KEY`, `ANTHROPIC_BASE_URL`, … — see the template's
  `.env.example`); `run` loads it into child CLIs (shell env wins, values
  never printed). Configure each CLI's own native endpoint first
  (OpenCode `providers`, Claude `ANTHROPIC_*`, Codex `model_providers`, …).

## How it works

```
orchestra run "task"
  └─ engine (src/engine.rs)
       planner  ──adapter──► CLI headless run ──► docs/plans/<slug>.md
       dev      ──adapter──► CLI headless run ──► branch diff + tests
       qa        ──adapter──► CLI headless run ──► verdict in handoff ─┐
       security  ──adapter──► CLI headless run ──► verdict in handoff  ├─ fail? ─► dev (fix loop) ─► re-check
       reviewer  ──adapter──► CLI headless run ──► verdict in handoff ─┘
       summary   ──adapter──► CLI headless run ──► PR-ready summary (human pushes)
  state: <project>/.orchestra/runs/<id>/{meta.json, *.log}
```

Adapters (`src/adapters.rs`) — command shapes per CLI:

| CLI | Headless shape | Status |
|---|---|---|
| OpenCode | `opencode run --agent <role> --title … [--model …] <prompt>` | Verified vs `opencode run --help` |
| Codex | `codex exec "<act as .codex/agents/<role>> <prompt>"` | Experimental — verify `codex exec --help` |
| Claude Code | `claude -p "<act as .claude/agents/<role>> <prompt>"` | Experimental — verify `claude --help` |
| Antigravity | `agy -p "<act as .agents/agents/<role>> <prompt>"` | Experimental — verify `agy --help` |
| DSH | — (no verified headless command; developer preview) | Use its Web UI/ACP, or assign that role to another CLI |
| Cursor Agent | `cursor-agent --print "<prompt>"` | Experimental — verify `cursor-agent --help` |
| Copilot CLI | `copilot -p "<prompt>"` | Experimental — verify `copilot --help` |
| Gemini CLI | `gemini -p "<prompt>"` | Experimental — verify `gemini --help` |
| Pi | `pi -p "<prompt>"` | Experimental — verify `pi --help` |
| **Custom CLIs** | your command template from `.orchestra/agents.json` (see below) | Yours to define — shows in doctor/dashboard automatically |
| fake | in-process simulator | Demo/tests only — never for real code |

Steps run **sequentially** in v1 (safe, debuggable). Parallel QA+security,
SQLite state, and per-role assignment in the web UI are roadmap items.

## Dashboard API

`GET /api/health` · `GET /api/clis` · `GET /api/runs` ·
`POST /api/runs {task, fake?, model?}` (202 + run id; runs in a thread) ·
`GET /api/runs/<id>` · `GET /api/runs/<id>/logs/<file>` ·
`POST /api/runs/<id>/approve {note}`. Binds `127.0.0.1` by default. On a loopback bind the server validates
`Host` (loopback names only) and `Origin` on mutations, caps request
size/concurrency, and validates run IDs. Set `ORCHESTRA_API_TOKEN` to
require an `x-orchestra-token` header on API routes (the dashboard prompts
and stores it in localStorage) — required in order to bind any
non-loopback `--host`, which is otherwise refused.

## Custom endpoints in the app (OpenAI-compatible / Anthropic)

One native endpoint config **inside the app**, shared by the CLI, the
dashboard, and the VS Code extension command — stored non-secret in
`<project>/.orchestra/endpoints.json` (git-ignored). Keys are never stored
there: only the *name* of the env var holding the key (shell env or the
project's `.env.local`).

```bash
orchestra endpoint set codex    --base-url https://gateway.example.com/v1 --api-key-env TEAM_API_KEY --model gw/coder
orchestra endpoint set claude   --base-url https://proxy.example.com/anthropic   # key env defaults to ANTHROPIC_AUTH_TOKEN
orchestra endpoint set opencode --base-url https://gateway.example.com/v1 --kind openai-compatible
orchestra endpoint list
orchestra endpoint unset codex
# same store from the dashboard (Custom endpoints card) or VS Code:
#   "Agent Orchestra: Configure Endpoint (OpenAI-compatible / Anthropic)"
```

Trust model (security audit): a cloned project's `.orchestra/endpoints.json`
and `.orchestra/agents.json` are *untrusted executable config* — endpoints
are **not applied** and custom CLIs are **refused** unless you pass
`--trust-project-config` (CLI) or tick the dashboard trust checkbox, for
projects you trust. Detection (`doctor`/dashboard polling) never executes
project-configured binaries. `.env.local` keys are allowlist-filtered
(loader variables like `LD_PRELOAD`/`NODE_OPTIONS`/`PATH` are refused).

How each CLI receives it at run time (when trusted):

| CLI | Applied as |
|---|---|
| Claude Code | Child env: `ANTHROPIC_BASE_URL` + token from the named env var (`ANTHROPIC_AUTH_TOKEN`, or `ANTHROPIC_API_KEY` if that's the name) |
| Codex | Generated `<project>/.orchestra/codex-home/config.toml` (`model_providers.team-gateway`, `wire_api="responses"`, `env_key=…`) + `CODEX_HOME` for the child. Your `~/.codex/auth.json` is **never** copied into the project — custom-provider `env_key` auth needs no login |
| OpenCode | Child env `OPENCODE_TEAM_BASE_URL` (+ alias `TEAM_GATEWAY_BASE_URL`) — reference it as `${OPENCODE_TEAM_BASE_URL}` in your project `opencode.jsonc` provider `settings.baseURL` |
| DSH | Stored as documentation (configure custom APIs in DSH Settings; headless unsupported) |
| Antigravity (`agy`) | Stored as a team note only — `agy` has no custom-endpoint setting |
| Custom CLIs | Child env `TEAM_GATEWAY_BASE_URL` + the named key var |

## More agent CLIs (built-in + custom)

Built in: `opencode codex claude agy dsh cursor copilot gemini pi fake`.
Any other CLI can be plugged in **without recompiling** — copy
`agents.example.json` to `<project>/.orchestra/agents.json` and edit the
command template (`{prompt}`, `{agent}`, `{title}`, `{model}` placeholders;
a standalone `{model}` arg is dropped when no `--model` is given). Custom
CLIs appear in `doctor` and the dashboard, and work with `--assign`:

```bash
orchestra run "task" --assign dev=myagent --assign qa=codex
```

## Development

```bash
cargo test            # 22 unit tests: adapters, verdict parsing, gates, team scaffold, fake pipeline
cargo build --release
```

Layout: `src/main.rs` CLI · `src/adapters.rs` CLI registry/detection/commands/custom CLIs · `src/config.rs` endpoints + custom-agent files ·
`src/engine.rs` pipeline+gates+store · `src/team.rs` + `assets/team/` embedded team-agent-template snapshot (generated into the binary by `build.rs`) · `src/server.rs` HTTP API+static ·
`web/` dashboard (embedded into the binary) · `desktop/` Tauri shell ·
`vscode-extension/` VS Code commands.

## Honest limits (v1)

- Claude/Codex/`agy` headless flag shapes are best-effort from current docs
  and marked experimental — run `<cli> --help` on your versions and adjust
  `build_command()` in `src/adapters.rs` if needed (gates/prompts stay).
- DSH cannot be driven headless yet (see table); assign its roles elsewhere.
- Desktop shell and VS Code extension are scaffolds (see their READMEs):
  the core CLI + dashboard they wrap are built and tested.
- Run state is JSON files under `<project>/.orchestra/runs/` (git-ignored):
  fine for one team machine/workstation; multi-user server storage is future work.
- The `fake` runner proves the pipeline mechanics only — it writes
  simulated plans/verdicts and must never be trusted for real changes.
- Real OpenCode runs are verified end-to-end (see *Real agent run* above);
  Claude/Codex/Antigravity/other adapter command shapes remain experimental
  and were not live-run in this environment. Their read-only checker
  handoff fallback is unit/integration-tested with a stub CLI but not yet
  against those binaries.
