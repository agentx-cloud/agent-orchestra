#!/usr/bin/env bash
# Wrapper: bash scripts/orchestrate.sh "Add rate limiting to login" [--dry-run]
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 scripts/orchestrate.py "$@"
