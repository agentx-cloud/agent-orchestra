# Models — advice for this team

You selected Claude + OpenAI/Codex + OpenCode (Go/Zen/BYOK). The template
deliberately does **not** hard-code a model anywhere: `opencode.jsonc` has no
`model`, agent files have no `model` frontmatter, Codex adapters inherit the
parent model, Antigravity adapters use `model: inherit`. Each person signs in
once per tool and picks a model per session/tool. Pin per role only after
everyone's sign-in works (steps below).

> Never put API keys in this repo. Use each tool's login / settings, or env
> vars referenced as `{env:VAR}`. Keys live in the tool's own credential
> store on each machine (~/.config/opencode, ~/.claude, ~/.codex,
> ~/.gemini, ~/.dsh), never in git.

## Sign in once per tool

| Tool | Sign-in | Check what you can use |
|---|---|---|
| OpenCode | `opencode auth login` | `opencode models` |
| Claude Code | `claude auth login` (install the `claude` CLI first) | `/model` in session |
| Codex CLI | `codex login` | `codex --help`, `/model` |
| Antigravity CLI (`agy`) | follow `antigravity.google/docs/install` | `/agents`, settings model picker |
| DSH | Settings → Models in the Web UI (key stored under `~/.dsh`) | model picker |

Tip: verify on **one machine first** before telling the whole team.

## Recommended mapping (once sign-ins work)

Strong reasoning model (best your team pays for) for the roles where a wrong
answer is expensive; fast/cheap model where volume is high and output is
checked by a stronger role anyway.

| Role | Tier | Why |
|---|---|---|
| `lead`, `planner` | strongest reasoning | plans and verdicts drive everyone else |
| `security` | strongest reasoning | missed vulns are the costly failure |
| `dev` | strong coding model | main implementation quality |
| `reviewer` | strong, can differ from dev's | independent second opinion (ideally different provider than dev's) |
| `qa`, `docs`, `explore` | fast/cheap | qa runs real commands (model mostly reads output); docs/explore are high-volume |
| `devops` | strong reasoning | small diffs, big blast radius |

Cross-provider check worth copying: dev on one provider, reviewer/security on
another — different models catch each other's blind spots, and T3 Code makes
switching mid-thread cheap (see `docs/integrations.md`).

## How to pin a model per role in OpenCode (optional)

In `.opencode/agents/<role>.md` frontmatter add one line, using an exact id
from **your** `opencode models` output:

```yaml
model: anthropic/claude-sonnet-5-5#high   # example only - copy yours
```

Good examples shown in OpenCode's own docs: `anthropic/claude-sonnet-5-5#high`,
`openai/gpt-6.1-sol#high`. If a teammate lacks that provider, their session
falls back to the session model instead of breaking — test before committing
a pin. Commands can also pin a model (frontmatter `model:` in
`.opencode/commands/*.md`).

## If you have nothing yet (trial advice)

Start with **one** provider sign-in (OpenCode's own login is the least setup
if you already use OpenCode), run the full loop on a throwaway task, and only
then decide paid tiers. Free/trial models are fine for learning the workflow
and for `explore`/`docs`, but do not trust them as the only `security` or
`planner` voice on production code.
