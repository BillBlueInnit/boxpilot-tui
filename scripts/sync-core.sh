#!/usr/bin/env sh
# Synchronizes crates/core with a sibling ../boxpilot checkout using 3-way
# git merge-file so boxpilot-tui's BSD & detached-host extensions stay intact.
set -eu

ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
UPSTREAM="${BOXPILOT_UPSTREAM:-$ROOT/../boxpilot}"
CORE_DIR="$ROOT/crates/core"
REV_FILE="$CORE_DIR/.upstream-rev"
TREE_FILE="$CORE_DIR/.upstream-tree"

if [ ! -d "$UPSTREAM/crates/core" ]; then
    echo "error: sibling boxpilot repository not found at $UPSTREAM" >&2
    exit 1
fi

NEW_REV="$(git -C "$UPSTREAM" rev-parse HEAD)"
NEW_TREE="$(git -C "$UPSTREAM" rev-parse HEAD:crates/core)"
OLD_REV="$(cat "$REV_FILE" 2>/dev/null || true)"
OLD_TREE="$(cat "$TREE_FILE" 2>/dev/null || true)"

if [ "$NEW_TREE" = "$OLD_TREE" ] && [ -z "$(git -C "$UPSTREAM" status --porcelain crates/core)" ]; then
    echo "crates/core is already in sync with $UPSTREAM ($NEW_REV)."
    exit 0
fi

TMP_BASE="$(mktemp -d)"
trap 'rm -rf "$TMP_BASE"' EXIT

if [ -n "$OLD_REV" ] && git -C "$UPSTREAM" cat-file -e "$OLD_REV^{commit}" 2>/dev/null; then
    git -C "$UPSTREAM" archive "$OLD_REV" crates/core | tar -x -C "$TMP_BASE"
fi

CONFLICTS=0
(
    cd "$UPSTREAM/crates/core"
    find . -type f | sed 's|^\./||' | while IFS= read -r rel; do
        src="$UPSTREAM/crates/core/$rel"
        dst="$CORE_DIR/$rel"
        base="$TMP_BASE/crates/core/$rel"
        mkdir -p "$(dirname "$dst")"
        if [ ! -f "$dst" ]; then
            cp "$src" "$dst"
        elif [ -f "$base" ]; then
            git merge-file "$dst" "$base" "$src" || {
                echo "conflict in crates/core/$rel — please resolve markers before committing." >&2
                exit 2
            }
        else
            cp "$src" "$dst"
        fi
    done
) || CONFLICTS=$?

printf '%s' "$NEW_REV" > "$REV_FILE"
printf '%s' "$NEW_TREE" > "$TREE_FILE"

if [ "$CONFLICTS" -ne 0 ]; then
    exit "$CONFLICTS"
fi
echo "Synced crates/core from $UPSTREAM ($NEW_REV)."
