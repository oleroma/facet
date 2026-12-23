#!/usr/bin/env bash
# Installs the npm packages when package-lock.json changed since the last install, and does nothing
# otherwise, so builds don't reinstall every time. The hooks in .agents/hooks/ run it first.
set -euo pipefail
cd "$(dirname "$0")/.."
stamp=node_modules/.facet-lock
if ! cmp -s package-lock.json "$stamp"; then
  npm ci --no-audit --no-fund
  cp package-lock.json "$stamp"
fi
