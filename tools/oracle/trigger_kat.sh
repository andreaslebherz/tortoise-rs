#!/bin/sh
# @brief Builds trigger_kat from the reference proc handlers (HandleTriggers and RemovedSpellData from Unit.cpp,
# the AuraProcHandler table and its handlers from UnitAuraProcHandler.cpp, Aura::CanProcFrom from SpellAuras.cpp,
# copied verbatim) with stub classes, then answers trigger cases (L1 proc handler parity).
# Usage: tools/oracle/trigger_kat.sh <core> < cases > answers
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
P=$G/UnitAuraProcHandler.cpp
{
  echo '#include "trigger_kat_stubs.h"'
  sed -n '/^pAuraProcHandler AuraProcHandler\[TOTAL_AURAS\] =/,/^};/p' "$P"
  for h in NULLProc DummyAuraProc ModDamageAuraProc InvisibilityAuraProc ModResistanceAuraProc RemoveByDamageChanceProc \
           ProcTriggerSpellAuraProc ProcTriggerDamageAuraProc ModCastingSpeedNotStackAuraProc ModPowerCostSchoolAuraProc \
           ReflectSpellsSchoolAuraProc MechanicImmuneResistanceAuraProc AddTargetTriggerAuraProc \
           OverrideClassScriptAuraProc HasteAuraProc ModBlockDamagePercentAuraProc ModRageFromDamageDealtAuraProc; do
    $X "$P" "SpellAuraProcResult Unit::Handle$h("
  done
  sed -n '/^class RemovedSpellData/,/^typedef std::list<RemovedSpellData> RemoveSpellList;/p' "$G/Objects/Unit.cpp"
  $X "$G/Objects/Unit.cpp" 'void Unit::HandleTriggers('
  $X "$G/Spells/SpellAuras.cpp" 'bool Aura::CanProcFrom('
} > "$OUT/trigger_ref.cpp"
g++ -std=c++17 -O1 -ffp-contract=off -w -I"$HERE" -I"$OUT/stub" -I"$G" -I"$CORE/dep/include" \
    "$HERE/trigger_kat.cpp" "$OUT/trigger_ref.cpp" -o "$OUT/trigger_kat"
"$OUT/trigger_kat"
rm -rf "$OUT"
