# Integrations: T3 Code, Antigravity CLI, DSH

All three are **optional layers** over the same repo standard
(`AGENTS.md` + `.agents/skills/` + generated agent adapters).
If any of them is down or changes policy, the team keeps working in
OpenCode / Claude / Codex directly. None of them needs a fork or a new app.

## T3 Code (control plane, optional)

[T3 Code](https://github.com/pingdotgg/t3code) (MIT) drives agents already
installed **and signed in** on a machine — Claude Code, Codex, OpenCode,
Antigravity, and any ACP agent — from one desktop/web/phone UI, with
worktrees, diff review, and PR actions. It does not sell tokens; you use
your own subscriptions.

- Install: desktop app from t3.codes, or the `t3` CLI
  (`curl -fsSL https://t3.codes/install.sh | sh`, Windows PowerShell
  variant on the site, or one-off `npx t3@latest`).
- Team use: run it on the lead/CI machine; teammates approve on phone.
  Same thread can hand a task Claude -> Codex -> OpenCode via branch+handoff.
- Caution: fast-moving project. Pilot with one machine; core template must
  never depend on T3-specific features.

## Antigravity CLI (`agy`)

Google's agent CLI (successor surface to Gemini CLI). Verified against
[antigravity.google/docs](https://antigravity.google/docs/subagents/):

- **Rules:** reads `AGENTS.md` (and `GEMINI.md`) from the workspace/repo root.
  This template's `GEMINI.md` stub points `agy` at `AGENTS.md`.
- **Skills:** workspace `.agents/skills/<name>/SKILL.md` — exactly the
  canonical folder used by OpenCode/Codex/DSH. No conversion needed.
  Personal skills can also live in `~/.gemini/config/skills/`,
  `~/.gemini/antigravity-cli/skills/`, `~/.gemini/skills/`.
- **Custom agents:** workspace `.agents/agents/<name>.md` with YAML
  frontmatter (`name`, `description` required; `tools`, `mainAgent`,
  `subagent`, `model: inherit|flash|pro`, `commandExecutionPolicy`,
  `skills`). This template generates them into `.agents/agents/` via
  `scripts/sync-adapters.py`. Use only documented tool names
  (`read_file`, `edit_file`, `write_file`, `run_command`, `send_message`) —
  the docs warn a misspelled tool name can hang a subagent.
- **Discovery:** `/agents` panel lists agents/skills; `/agy-customizations`
  shows what loaded. Changes are re-read each turn.
- **MCP:** global `~/.gemini/config/mcp_config.json`, or workspace
  `.agents/mcp_config.json`; manageable via `agy mcp` / `/mcp`.
  Template example: `.agents/mcp_config.example.json` (rename to activate).
- **Orchestration built in:** `/swarm` (parallel workers + verifier),
  `/boost`, `/teamwork` — optional extras; the planner/dev/qa/security loop
  here is the team standard regardless of tool.

Install/sign-in: follow <https://antigravity.google/docs/install> on the
pilot machine, then run `/agy-customizations` inside a repo checkout of this
template and confirm the 5 skills + 9 agents appear.

## DSH — DeepSeek Harness (optional)

[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) (`dsh`),
MIT, currently **developer preview with breaking changes expected**.

- Run: `npx @deepseek-ai/dsh web` (Node.js required; Web UI on
  127.0.0.1:3080). Or `npm install -g @deepseek-ai/dsh@latest` then `dsh web`.
- **Skills:** reads project `.agents/skills` (priority 200) and
  `~/.agents/skills` (500), plus project `.dsh/skills` (100). The canonical
  `.agents/skills/` folder works as-is — a skill written for Claude Code
  runs in DSH by copying the same folder.
- **Rules:** its agent-instructions plugin walks up loading `AGENTS.md`
  project files, so the shared rulebook applies without conversion.
- **Models:** Settings → Models adds DeepSeek or third-party providers
  (Anthropic/OpenAI/etc.); keys are stored write-only under `~/.dsh`
  (`$DSH_HOME`), referenced from profile config — never in the repo.
- **MCP / ACP:** MCP servers are plugins in the DSH profile; `dsh` can also
  serve editors over ACP (`--profile acp` — confirm with `dsh --help` on
  your version). Treat DSH MCP wiring as per-machine profile setup, not
  repo files, until its config stabilizes.
- Team use: cheapest way to trial DeepSeek models for `explore`/`docs`/`qa`
  volume work. Do not make it the only home of any skill or rule.

## VS Code / Desktop (everyday surfaces)

- **VS Code:** install the recommended extension (`sst-dev.opencode`, see
  `.vscode/extensions.json`) — it launches OpenCode against this folder, so
  the same `.opencode/agents/`, commands, and skills apply. Test on one team
  machine first; if the extension lags the CLI, use the integrated terminal.
- **OpenCode Desktop:** same config and sessions as the CLI; use whichever
  surface the person prefers. Claude Code and Antigravity also ship editor
  integrations; all read the shared files above.
