#!/bin/sh
# @brief Builds the project documentation (mdBook) into target/docs from README.md, docs/*.md and
# devlog/*.md, which stay where they are. The sidebar lists the devlog by date, so a new entry needs no
# edit here. `tools/docs/build.sh` builds; `tools/docs/build.sh serve` also serves it on localhost:3000
# and rebuilds on change.
set -e
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
SRC=$ROOT/target/docs-src
MDBOOK=${MDBOOK:-$HOME/.cargo/bin/mdbook}
rm -rf "$SRC"
mkdir -p "$SRC/devlog" "$SRC/design"
cp "$ROOT/docs/book/book.toml" "$SRC/"
cp "$ROOT/README.md" "$SRC/overview.md"
cp "$ROOT"/devlog/*.md "$SRC/devlog/"
for f in "$ROOT"/docs/*.md; do cp "$f" "$SRC/design/"; done
# Page title: the first heading, without a leading date (the sidebar adds it).
title() { head -1 "$1" | sed 's/^# *//; s/^[0-9]\{4\}-[0-9]\{2\}-[0-9]\{2\} *//'; }
# Devlog order: date, a kickoff first, then when the entry was first committed (uncommitted entries last),
# then the name.
added() {
  case "$1" in *kickoff*) echo 0; return ;; esac
  t=$(git -C "$ROOT" log --diff-filter=A --format=%ct -- "devlog/$1" | tail -1)
  echo "${t:-9999999999}"
}
{
  echo "# Summary"
  echo
  echo "[Overview](overview.md)"
  echo
  echo "# Design"
  echo
  for f in "$SRC"/design/*.md; do echo "- [$(title "$f")](design/$(basename "$f"))"; done
  echo
  echo "# Devlog"
  echo
  for b in $(for f in "$SRC"/devlog/*.md; do b=$(basename "$f"); echo "$(echo "$b" | cut -c1-10) $(added "$b") $b"; done | sort | cut -d' ' -f3); do
    echo "- [$(echo "$b" | cut -c1-10): $(title "$SRC/devlog/$b")](devlog/$b)"
  done
} > "$SRC/SUMMARY.md"
if [ "$1" = "serve" ]; then
  # Rebuilds only the assembled copy; run the script again after editing the originals.
  exec "$MDBOOK" serve "$SRC" -n 127.0.0.1 -p 3000
fi
"$MDBOOK" build "$SRC"
echo "docs: $ROOT/target/docs/index.html"
