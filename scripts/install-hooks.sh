#!/usr/bin/env sh
set -eu
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
cp "$ROOT/scripts/pre-push.hook" "$ROOT/.git/hooks/pre-push"
chmod +x "$ROOT/.git/hooks/pre-push" "$ROOT/scripts/sync-core.sh"
echo "Installed pre-push hook into .git/hooks/pre-push"
