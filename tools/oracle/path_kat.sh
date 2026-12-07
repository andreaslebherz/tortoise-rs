#!/bin/sh
# @brief Builds path_kat from the reference PathFinder.cpp (verbatim) with stub server headers and Detour,
# then answers path queries (L1 path parity).
# Usage: tools/oracle/path_kat.sh <core> <mmaps-dir> < queries > answers
set -e
CORE=$1; MMAPS=$2
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$(mktemp -d)
mkdir -p "$OUT/stub/Platform"
echo '#include "path_kat_stubs.h"' > "$OUT/stub/Platform/Define.h"
for h in MoveMap.h GridMap.h Creature.h Log.h Map.h Transport.h Path.h MoveSplineInitArgs.h; do
  echo '#include "path_kat_stubs.h"' > "$OUT/stub/$h"
done
cp "$HERE/path_kat_stubs.h" "$OUT/stub/"
# Copies next to the stubs, so the reference files' sibling includes resolve to the stubs.
cp "$CORE/src/game/Maps/PathFinder.cpp" "$CORE/src/game/Maps/PathFinder.h" "$CORE/src/game/Maps/MoveMapSharedDefines.h" "$OUT/stub/"
ln -s "$CORE/dep/recastnavigation" "$OUT/recastnavigation"
D=$CORE/dep/recastnavigation/Detour
G3D_LIB=$(dirname "$CORE")/build/dep/src/g3dlite/libg3dlite.a
g++ -std=c++17 -O1 -ffp-contract=off -w -I"$OUT/stub" -I"$CORE/src/shared" -I"$CORE/dep/include" \
    -I"$CORE/dep/include/g3dlite" -I"$CORE/dep/recastnavigation" -I"$D/Include" \
    "$HERE/path_kat.cpp" "$OUT/stub/PathFinder.cpp" "$D"/Source/*.cpp "$G3D_LIB" -o "$OUT/path_kat"
"$OUT/path_kat" "$MMAPS"
rm -rf "$OUT"
