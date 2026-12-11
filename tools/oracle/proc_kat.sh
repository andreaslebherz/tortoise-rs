#!/bin/sh
# @brief Builds proc_kat from the reference proc checks (IsTriggeredAtSpellProcEvent from UnitAuraProcHandler.cpp,
# IsSpellProcEventCanTriggeredBy from SpellMgr.cpp, GetPPMProcChance from Unit.cpp, copied verbatim) with stub
# classes, then answers proc cases (L1 proc parity). Usage: tools/oracle/proc_kat.sh <core> < cases > answers
set -e
CORE=$1
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$(mktemp -d)
mkdir -p "$OUT/stub/Platform" && : > "$OUT/stub/Platform/Define.h"
cat > "$OUT/stub/Common.h" <<'H'
#pragma once
#include <cstdint>
typedef uint64_t uint64; typedef int64_t int64; typedef uint32_t uint32; typedef uint16_t uint16;
typedef uint8_t uint8; typedef int32_t int32; typedef int16_t int16; typedef int8_t int8;
#define UI64LIT(N) UINT64_C(N)
H
X="python3 -I $HERE/extract_functions.py"
G=$CORE/src/game
{
  echo '#include "proc_kat_stubs.h"'
  $X "$G/UnitAuraProcHandler.cpp" 'SpellProcEventTriggerCheck Unit::IsTriggeredAtSpellProcEvent('
  $X "$G/Spells/SpellMgr.cpp" 'bool SpellMgr::IsSpellProcEventCanTriggeredBy('
  $X "$G/Objects/Unit.cpp" 'float Unit::GetPPMProcChance('
} > "$OUT/proc_ref.cpp"
g++ -std=c++17 -O1 -ffp-contract=off -w -I"$HERE" -I"$OUT/stub" -I"$G" -I"$CORE/dep/include" \
    "$HERE/proc_kat.cpp" "$OUT/proc_ref.cpp" -o "$OUT/proc_kat"
"$OUT/proc_kat"
rm -rf "$OUT"
