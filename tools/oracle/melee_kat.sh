#!/bin/sh
# @brief Builds melee_kat from the reference melee formulas (copied verbatim out of Unit.cpp and Object.cpp)
# with stub server classes, then answers swing cases (L1 melee parity).
# Usage: tools/oracle/melee_kat.sh <core> < cases > answers
set -e
CORE=$1
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$(mktemp -d)
# MersenneTwister.h wants Platform/Define.h; the stubs already define its integer types.
mkdir -p "$OUT/stub/Platform" && : > "$OUT/stub/Platform/Define.h"
X="python3 -I $HERE/extract_functions.py"
{
  echo '#include "melee_kat_stubs.h"'
  $X "$CORE/src/game/Objects/Unit.cpp" \
    'void Unit::CalculateMeleeDamage(' \
    'MeleeHitOutcome Unit::RollMeleeOutcomeAgainst(Unit const* pVictim, WeaponAttackType attType) const' \
    'MeleeHitOutcome Unit::RollMeleeOutcomeAgainst(Unit const* pVictim, WeaponAttackType attType, int32' \
    'uint32 Unit::CalculateDamage(' 'float Unit::MeleeMissChanceCalc(' 'float Unit::GetUnitDodgeChance(' \
    'float Unit::GetUnitParryChance(' 'float Unit::GetUnitBlockChance(' 'float Unit::GetUnitCriticalChance(' \
    'uint32 Unit::MeleeDamageBonusTaken(' 'int32 Unit::GetTotalAuraModifier(' 'float Unit::GetTotalAuraMultiplier(' \
    'int32 Unit::GetTotalAuraModifierByMiscMask(' 'float Unit::GetTotalAuraMultiplierByMiscMask(' \
    'struct ResistanceValues' 'static ResistanceValues resistValues[]' \
    'float Unit::RollMagicResistanceMultiplierOutcomeAgainst('
  $X "$CORE/src/game/Objects/Object.cpp" \
    'uint32 WorldObject::MeleeDamageBonusDone(' 'uint32 WorldObject::CalcArmorReducedDamage(' \
    'float WorldObject::GetAPMultiplier(' 'uint32 WorldObject::GetWeaponSkillValue(' \
    'uint32 WorldObject::GetDefenseSkillValue(' 'uint32 WorldObject::GetLevelForTarget(' \
    'float WorldObject::GetSpellResistChance('
} | sed 's/^int32 Unit::GetTotalAura/int32 WorldObject::GetTotalAura/; s/^float Unit::GetTotalAura/float WorldObject::GetTotalAura/; s/^float Unit::RollMagic/float WorldObject::RollMagic/;' | awk '/^\/\/ .*(struct ResistanceValues|resistValues)/{f=1} {print} f && /^}$/{print ";"; f=0}' > "$OUT/melee_ref.cpp"
g++ -std=c++17 -O1 -ffp-contract=off -w -I"$HERE" -I"$OUT/stub" -I"$CORE/dep/include" \
    "$HERE/melee_kat.cpp" "$OUT/melee_ref.cpp" -o "$OUT/melee_kat"
"$OUT/melee_kat"
rm -rf "$OUT"
