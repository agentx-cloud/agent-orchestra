#!/usr/bin/env bash
# Verify the team template: required files, adapter sync, JSON/JSONC sanity,
# frontmatter sanity, and a no-secrets scan. Run before committing template changes.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "FAIL: $*" >&2; exit 1; }

REQUIRED=(
  AGENTS.md CLAUDE.md GEMINI.md opencode.jsonc
  docs/process/workflow.md docs/handoffs/HANDOFF_TEMPLATE.md docs/plans/.gitkeep
  docs/models.md docs/integrations.md
  .opencode/agents/lead.md .opencode/agents/planner.md .opencode/agents/dev.md
  .opencode/agents/qa.md .opencode/agents/security.md .opencode/agents/reviewer.md
  .opencode/agents/devops.md .opencode/agents/docs.md .opencode/agents/orchestrator.md
  .opencode/commands/plan.md .opencode/commands/dev.md .opencode/commands/qa.md
  .opencode/commands/security.md .opencode/commands/review.md .opencode/commands/ship.md
  .agents/skills/planning-and-handoffs/SKILL.md
  .agents/skills/qa-testing/SKILL.md
  .agents/skills/secure-coding/SKILL.md
  .agents/skills/code-review/SKILL.md
  .agents/skills/in-session-orchestration/SKILL.md
  scripts/sync-adapters.py scripts/check-template.sh scripts/import-claude-skills.sh
  scripts/orchestrate.py scripts/orchestrate.sh
  docs/orchestrator.md docs/providers-endpoints.md
  .opencode/commands/orchestrate.md
  providers.example.jsonc .env.example
  .codex/config.example.toml .claude/settings.example.json
)
for f in "${REQUIRED[@]}"; do
  [ -f "$f" ] || fail "missing $f"
done
echo "OK: required files present"

python3 scripts/sync-adapters.py --check

for f in .mcp.json .mcp.example.json .agents/mcp_config.example.json .vscode/extensions.json providers.example.jsonc .claude/settings.example.json; do
  python3 -m json.tool "$f" >/dev/null || fail "invalid JSON: $f"
done
echo "OK: JSON files valid"

python3 - <<'PY' || fail "opencode.jsonc invalid or schema missing"
import json, pathlib
text = pathlib.Path("opencode.jsonc").read_text()
out, i, in_str, esc = [], 0, False, False
while i < len(text):
    c = text[i]
    if in_str:
        out.append(c)
        if esc: esc = False
        elif c == "\\": esc = True
        elif c == '"': in_str = False
        i += 1
    elif c == '"':
        in_str = True; out.append(c); i += 1
    elif c == "/" and i + 1 < len(text) and text[i+1] == "/":
        while i < len(text) and text[i] != "\n": i += 1
    else:
        out.append(c); i += 1
cfg = json.loads("".join(out))
assert cfg["$schema"] == "https://opencode.ai/config.json", "missing $schema"
assert cfg["default_agent"] == "lead", "default_agent must be lead"
print("OK: opencode.jsonc valid JSONC with schema + default_agent")
PY

python3 - <<'PY' || fail "frontmatter sanity failed"
from pathlib import Path
for p in sorted(Path(".opencode/agents").glob("*.md")):
    t = p.read_text()
    assert t.startswith("---\n") and "description:" in t and "mode:" in t, p
for p in sorted(Path(".agents/skills").glob("*/SKILL.md")):
    t = p.read_text()
    assert t.startswith("---\n") and "\nname:" in t and "\ndescription:" in t, p
print("OK: agent/skill frontmatter sane")
PY

# No real-looking secrets anywhere in the template (names of vars are fine).
if grep -RInE --exclude-dir=.git -e 'sk-ant-[A-Za-z0-9_-]{16,}' -e 'sk-(proj-)?[A-Za-z0-9_-]{20,}' -e 'AKIA[0-9A-Z]{16}' -e '(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}' -e 'github_pat_[A-Za-z0-9_]{20,}' -e 'xox[baprs]-[A-Za-z0-9-]{10,}' -e '-----BEGIN [A-Z ]*PRIVATE KEY-----' . ; then
  fail "possible secret found above - remove it before committing"
fi
# Filled-in assignments of the very key names this template uses must not pass:
# VAR=<8+ chars> outside .env.example and excluding obvious placeholders.
if grep -RInE --exclude-dir=.git --exclude=.env.example -e '(TEAM_API_KEY|OPENAI_API_KEY|ANTHROPIC_API_KEY|ANTHROPIC_AUTH_TOKEN|ANTHROPIC_BASE_URL|GEMINI_API_KEY|GOOGLE_API_KEY|AWS_SECRET_ACCESS_KEY)=[A-Za-z0-9_./+=:-]{8,}' . | grep -vE 'example|placeholder|your[-_]|changeme|REDACTED|xxxx' ; then
  fail "possible filled-in API key assignment found above - remove it before committing"
fi
echo "OK: no secret-shaped strings found"

python3 -c "import tomllib; tomllib.load(open('.codex/config.example.toml','rb'))" \
  || fail "invalid TOML: .codex/config.example.toml"
echo "OK: Codex config example parses"

python3 scripts/orchestrate.py "template dry run check" --dry-run >/dev/null \
  || fail "orchestrator dry-run failed"
echo "OK: orchestrator dry-run works"

echo "ALL CHECKS PASSED"
