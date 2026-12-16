#!/usr/bin/env bash
# Import existing skills into the canonical .agents/skills/ folder.
#
# Sources, in order:
#   1. $1 if given: a folder containing <skill>/SKILL.md subfolders,
#      or a ".claude" folder (uses its skills/ subfolder)
#   2. ~/.claude/skills on this machine (operator's own, trusted first)
#   3. ./.claude/skills in this repo (repo-supplied: used only with a warning,
#      since a cloned repo's skills are untrusted content - review before use)
#
# Safety (audit T9): only SKILL.md plus allowlisted asset types are copied;
# symlinks anywhere in a skill tree refuse that skill; hidden files are
# skipped; skills without name+description frontmatter are skipped;
# --force replaces the destination wholesale (no stale-file merge).
#
# Examples:
#   bash scripts/import-claude-skills.sh                       # from Claude config
#   bash scripts/import-claude-skills.sh ~/team-old-repo/.claude
#   bash scripts/import-claude-skills.sh ~/shared-skills --force
#
# afterwards: python3 scripts/sync-adapters.py && bash scripts/check-template.sh
set -euo pipefail
cd "$(dirname "$0")/.."

SRC=""
FORCE=0
for arg in "$@"; do
  case "$arg" in
    --force) FORCE=1 ;;
    *) SRC="$arg" ;;
  esac
done

resolve_src() {
  local cand="$1"
  if [ -d "$cand/skills" ] && [ -d "$cand/agents" ]; then echo "$cand/skills"; return; fi
  if [ -d "$cand/.claude/skills" ]; then echo "$cand/.claude/skills"; return; fi
  echo "$cand"
}

SRC_FROM_REPO=0
if [ -n "$SRC" ]; then
  SRC="$(resolve_src "$SRC")"
elif [ -d "$HOME/.claude/skills" ]; then
  SRC="$HOME/.claude/skills"
elif [ -d ".claude/skills" ]; then
  SRC=".claude/skills"
  SRC_FROM_REPO=1
else
  echo "No skills source found. Pass one, e.g.:" >&2
  echo "  bash scripts/import-claude-skills.sh ~/path/to/.claude" >&2
  echo "  bash scripts/import-claude-skills.sh ~/path/to/skills-root" >&2
  exit 1
fi

[ -d "$SRC" ] || { echo "Source not found: $SRC" >&2; exit 1; }
echo "Importing skills from: $SRC"
if [ "$SRC_FROM_REPO" = "1" ]; then
  echo "WARNING: source is this repo's .claude/skills (untrusted until reviewed)." >&2
  echo "Run 'git diff' / review imported skills before relying on their instructions." >&2
fi

imported=0; skipped=0
for skill in "$SRC"/*/; do
  [ -f "$skill/SKILL.md" ] || continue
  name="$(basename "$skill")"
  dest=".agents/skills/$name"
  # Refuse trees containing symlinks (copying them could write outside the repo).
  if find "$skill" -type l | grep -q .; then
    echo "SKIP $name (contains symlinks - refusing untrusted tree)"
    skipped=$((skipped+1)); continue
  fi
  # Require name+description frontmatter.
  if ! grep -q '^name:' "$skill/SKILL.md" || ! grep -q '^description:' "$skill/SKILL.md"; then
    echo "SKIP $name (SKILL.md missing name/description frontmatter)"
    skipped=$((skipped+1)); continue
  fi
  if [ -e "$dest" ] && [ "$FORCE" != "1" ]; then
    echo "SKIP $name (already exists; use --force to replace wholesale)"
    skipped=$((skipped+1)); continue
  fi
  case "$dest" in
    .agents/skills/*) ;;
    *) echo "SKIP $name (unsafe destination: $dest)"; skipped=$((skipped+1)); continue ;;
  esac
  if [ "$FORCE" = "1" ] && [ -e "$dest" ]; then
    rm -rf "$dest"
  fi
  mkdir -p "$dest"
  # Copy SKILL.md + allowlisted asset types only; skip hidden files/dirs.
  while IFS= read -r -d '' file; do
    rel="${file#$skill}"
    case "$rel" in
      .*) continue ;;
      */.*) continue ;;
    esac
    case "$file" in
      *.md|*.txt|*.json|*.yaml|*.yml|*.toml|*.sh|*.py|*.js|*.ts|*.tsx|*.css|*.html|*.png|*.jpg|*.jpeg|*.svg|*.gif|*.ico|*.csv|*.pdf)
        mkdir -p "$dest/$(dirname "$rel")"
        cp "$file" "$dest/$rel"
        ;;
      *)
        echo "skip non-allowlisted file: $rel"
        ;;
    esac
  done < <(find "$skill" -type f -print0)
  echo "IMPORTED $name"
  imported=$((imported+1))
done

echo "Imported: $imported, skipped: $skipped"
if [ "$imported" -gt 0 ]; then
  echo "Next: python3 scripts/sync-adapters.py && bash scripts/check-template.sh"
  echo "Review imported SKILL.md files before trusting their instructions."
fi
