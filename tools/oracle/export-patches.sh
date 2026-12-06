#!/bin/sh
# @brief Exports the oracle worktrees' changes (C++ deterministic mode) as patches into oracle/patches,
# including new files, without committing anything in the core or module repositories.
# Apply on a fresh checkout with: git apply <patch> (core at ae1bc60, TortoiseBots c6ffa88, voices 55fbbe9).
set -e
OUT=$(cd "$(dirname "$0")/../../oracle/patches" && pwd)
ORACLE=$HOME/tortoise-wow/oracle/core
export_tree() {
    # $1 worktree, $2 patch name
    cd "$1"
    git add -N . 2>/dev/null || true       # make new files visible to diff; nothing is committed
    git diff --binary > "$OUT/$2"
    echo "$2: $(grep -c '^diff --git' "$OUT/$2") files"
}
export_tree "$ORACLE" core.patch
export_tree "$ORACLE/modules/TortoiseBots" tortoisebots.patch
export_tree "$ORACLE/modules/mod-twow-azeroth-voices" voices.patch
