# Custom endpoints — native OpenAI-compatible & Anthropic config

Yes: every tool in the standard has a **native** way to point at your own
gateway/proxy — no fork, no code change. The key always comes from an env
var / the tool's own credential store, never from a committed file.

Copy `.env.example` → `.env.local` (git-ignored) on each machine and fill it
in. OpenCode interactive sessions read your shell env; the orchestrator
(`scripts/orchestrate.py`) loads `.env.local` automatically for every child
CLI run (`--env-file PATH` to change, `--no-env-file` to disable, values
never printed).

## Via the Agent Orchestra app (same store, every surface)

The Rust app (`orchestra endpoint set <cli> --base-url … --api-key-env …`)
stores the same non-secret endpoint config in `<project>/.orchestra/endpoints.json`
and applies it per CLI at run time — from the CLI, the dashboard's
“Custom endpoints” card, or the VS Code extension's *Configure Endpoint*
command (identical store):

- **OpenCode:** app sets `OPENCODE_TEAM_BASE_URL` in the child env — the
  examples below use `${OPENCODE_TEAM_BASE_URL}` as `baseURL` for exactly this.
- **Claude Code:** app passes `ANTHROPIC_BASE_URL` + the token from your
  named env var (shell / `.env.local`) to `claude` children.
- **Codex CLI:** app generates `.orchestra/codex-home/config.toml`
  (`model_providers`, `wire_api="responses"`) and sets `CODEX_HOME` for
  `codex` children — no edits to `~/.codex/config.toml` needed, and your
  `~/.codex/auth.json` is never copied into the project.
- **Trust gate:** project-shipped `.orchestra/endpoints.json` /
  `agents.json` are untrusted executable config — the app only applies
  them with `--trust-project-config` (CLI) or the dashboard trust
  checkbox. Detection never executes project-configured binaries.
- **`agy`:** no custom-endpoint setting exists; the app stores it as a note only.

## OpenCode (native provider packages) ✅ verified

In `opencode.jsonc` under `providers` (full copy-paste file:
`providers.example.jsonc` — merge its `providers` block into your config):

| Need | Config |
|---|---|
| OpenAI-compatible gateway (Chat Completions) | `"package": "@opencode/ai/providers/openai-compatible"`, `env: ["TEAM_API_KEY"]`, `settings.baseURL: "https://gateway.example.com/v1"`, `models: { "<id>": { "modelID": "<gateway-model-id>" } }` → use as `team-gateway/<id>` |
| OpenAI-compatible **Responses** gateway | package `"@opencode/ai/providers/openai-compatible/responses"` instead |
| Anthropic endpoint (proxy in front of Anthropic) | Override built-in: `providers.anthropic.settings.baseURL = "https://…/anthropic"` (keeps catalog models + your `/connect` sign-in); or custom `"@opencode/ai/providers/anthropic-compatible"` with `env` + `baseURL` + `models` |
| Just repoint built-in OpenAI | `providers.openai.settings.baseURL = "…"` |
| Local servers | Built-in discovery: Ollama (`:11434/v1`), LM Studio (`:1234/v1`), vLLM (`:8000/v1`) — set `settings.baseURL` to move them |

Each `models` map key is the id you select in OpenCode (`provider/<key>`);
`modelID` is what is actually sent to your gateway — set it to the gateway's
real model/deployment id. Verify with `opencode models` (your custom
provider/models should appear), then `/models` in a session.

## Claude Code (Anthropic-compatible gateway) ✅ verified

Env vars (shell, orchestrator `.env.local`, or `env` block merged into your
**user-level** `~/.claude/settings.json` — example:
`.claude/settings.example.json`. Never put a real token in a project
`.claude/settings.json`; project files are committed and shared.)

```bash
export ANTHROPIC_BASE_URL="https://llm-proxy.example.com/anthropic"  # exact root your gateway documents (often no /v1)
export ANTHROPIC_AUTH_TOKEN="…"   # sent as Authorization: Bearer
# …or ANTHROPIC_API_KEY="…"       # sent as x-api-key; pick the one your gateway reads. Set one, not both.
```

Setting only `ANTHROPIC_BASE_URL` does not replace a saved `claude login` —
the credential variable is also required. Restart Claude Code after changes.

## Codex CLI (OpenAI-compatible, Responses only) ✅ verified

User-level `~/.codex/config.toml` (project `.codex/config.toml` **ignores**
`model_provider`/`model_providers` — see `.codex/config.example.toml`):

```toml
model = "your-model-id-on-the-gateway"
model_provider = "team-gateway"

[model_providers.team-gateway]
name = "Team Gateway"
base_url = "https://gateway.example.com/v1"
env_key = "TEAM_API_KEY"
wire_api = "responses"
```

⚠️ `wire_api = "responses"` is the **only** supported value now: your gateway
must expose the Responses API (`<base_url>/responses`). A Chat-Completions-only
endpoint works in OpenCode (`openai-compatible`) and DSH
(`openai-completions`) but **not** in Codex. Reserved ids `openai`, `ollama`,
`lmstudio` cannot be redefined; to proxy the built-in OpenAI provider instead,
use top-level `openai_base_url`.

## DSH — DeepSeek Harness (multi-protocol) ✅ verified

Settings → Models → **Add model provider → Custom model API**: provider ID,
base URL, API protocol, credential (or env var), ≥1 model. Protocols:
`openai-completions`, `openai-responses`, `anthropic-messages`,
`google-gemini` (`google-generative-ai`). Same thing declaratively in
`$DSH_HOME/profiles/<profile>/cordis.patch.yml` (`llm-pi-ai` provider with
`apiKeyEnv`, `api`, `baseURL`, `models`) — keys stay in `~/.dsh`, out of git.
This is the most flexible of the group: one DSH profile can front an
Anthropic endpoint and an OpenAI endpoint as two providers.

## Antigravity CLI (`agy`) / T3 Code

- `agy`: models are Google tiers (`inherit`/`flash`/`pro` in agent
  frontmatter) — there is **no native custom-endpoint setting** in its docs.
  Use `agy` for Google models; use the OpenCode/Codex/DSH runners of
  `scripts/orchestrate.py` when the task must run on your gateway.
- T3 Code: no endpoint config of its own — it drives the CLIs above, so it
  inherits whichever endpoint each CLI is configured with.

## Checklist / troubleshooting

1. `cp .env.example .env.local`, fill keys locally (never commit `.env.local`).
2. Merge the endpoint block for your tool (above), restart the tool.
3. Confirm the model appears: OpenCode `opencode models`; Claude `/model`;
   Codex model picker; DSH Settings → Models.
4. `401` → credential in the wrong variable/header (`ANTHROPIC_AUTH_TOKEN` =
   Bearer vs `ANTHROPIC_API_KEY` = `x-api-key`; Codex `env_key` must name the
   var, not hold the value).
5. `404` on paths → base URL convention differs per tool (Claude: gateway root
   as documented, often no `/v1`; Codex/OpenCode-gateway: usually ends `/v1`,
   tool appends `/responses` or `/chat/completions`). Copy your gateway's URL
   exactly; don't add/remove `/v1` by eye.
6. OpenCode error "`${NAME}` placeholder remains in `baseURL`" → an env var
   your `baseURL` template references is unset on the OpenCode server process.
7. Rotate any key that ever landed in a committed file; treat it as leaked.
