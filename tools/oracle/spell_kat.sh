#!/bin/sh
# @brief Builds spell_kat from the reference spell formulas (copied verbatim out of Object.cpp, Unit.cpp,
# SpellEntry.cpp, Player.cpp and StatSystem.cpp) with stub server classes, then answers spell cases (L1 spell parity).
# Usage: tools/oracle/spell_kat.sh <core> < cases > answers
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
  echo '#include "spell_kat_stubs.h"'
  $X "$G/Objects/Object.cpp" \
    'SpellMissInfo WorldObject::MagicSpellHitResult(' 'int32 WorldObject::MagicSpellHitChance(' \
    'uint32 WorldObject::SpellCriticalDamageBonus(' 'uint32 WorldObject::SpellHealingBonusDone(' \
    'int32 WorldObject::SpellBaseHealingBonusDone(' 'uint32 WorldObject::SpellDamageBonusDone(' \
    'int32 WorldObject::SpellBaseDamageBonusDone(' 'int32 WorldObject::SpellBonusWithCoeffs(' \
    'float WorldObject::CalculateLevelPenalty(' 'float WorldObject::GetSpellResistChance(' \
    'uint32 WorldObject::GetLevelForTarget('
  $X "$G/Objects/Unit.cpp" \
    'bool Unit::IsSpellCrit(' 'uint32 Unit::SpellDamageBonusTaken(' 'int32 Unit::SpellBaseDamageBonusTaken(' \
    'uint32 Unit::SpellHealingBonusTaken(' 'int32 Unit::SpellBaseHealingBonusTaken(' \
    'int32 Unit::GetTotalAuraModifier(' 'float Unit::GetTotalAuraMultiplier(' \
    'int32 Unit::GetTotalAuraModifierByMiscMask(' 'float Unit::GetTotalAuraMultiplierByMiscMask(' \
    'int32 Unit::GetTotalAuraModifierByMiscValue(' 'int32 Unit::GetMaxPositiveAuraModifier(' \
    'int32 Unit::GetMaxNegativeAuraModifier('
  $X "$G/Spells/SpellEntry.cpp" \
    'uint32 SpellEntry::GetCastTimeForBonus(' 'float SpellEntry::CalculateDefaultCoefficient(' \
    'float SpellEntry::CalculateCustomCoefficient(' 'uint16 SpellEntry::GetAuraMaxTicks('
  $X "$G/Objects/Player.cpp" 'float Player::GetSpellCritFromIntellect('
  $X "$G/StatSystem.cpp" 'void Player::UpdateSpellCritChance('
} | sed 's/^\(int32\|float\) Unit::\(GetTotalAura\|GetMax\)/\1 WorldObject::\2/; s/^float Player::GetSpellCritFromIntellect/float WorldObject::GetSpellCritFromIntellect/; s/^void Player::UpdateSpellCritChance/void WorldObject::UpdateSpellCritChance/' > "$OUT/spell_ref.cpp"
g++ -std=c++17 -O1 -ffp-contract=off -w -I"$HERE" -I"$OUT/stub" -I"$G" -I"$CORE/dep/include" \
    "$HERE/spell_kat.cpp" "$OUT/spell_ref.cpp" -o "$OUT/spell_kat"
"$OUT/spell_kat"
rm -rf "$OUT"
