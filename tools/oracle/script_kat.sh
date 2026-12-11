#!/bin/sh
# @brief Builds script_kat from the reference scripts/spells proc hooks (OnProc and OnCheckProc of the ported
# AuraScripts, with their spell enums and helpers, copied verbatim) with stub classes, then answers script cases
# (L1 proc script parity). Usage: tools/oracle/script_kat.sh <core> < cases > answers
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
S=$CORE/src/scripts/spells
# The factory keys stand for spell_template.script_name, which holds the registered name, not the struct name.
REG=$(grep -rhoE 'Register[A-Za-z]*Script\("[a-z0-9_]+"' "$CORE/src/scripts" | sed 's/.*("//; s/"$//' | sort -u)
for k in $(grep -oE '^ *\{"spell_[a-z0-9_]+",' "$HERE/script_kat.cpp" | tr -d ' {",'); do
  echo "$REG" | grep -qx "$k" || { echo "script_kat: factory key $k is not a registered script name" >&2; exit 1; }
done
{
  echo '#include "script_kat_stubs.h"'
  # The C++ keeps per-holder state private; the harness seeds and reads it.
  echo '#define private public'
  sed -n '/^enum WarriorSpells/,/^};/p' "$S/spell_warrior.cpp"
  python3 -I "$HERE/extract_hooks.py" "$S/spell_warrior.cpp" spell_warrior_flurry:apply spell_warrior_blood_drinker \
      spell_warrior_sweeping_strikes spell_warrior_retaliation spell_adrift_strikes
  sed -n '/^enum PriestSpells/,/^};/p' "$S/spell_priest.cpp"
  python3 -I "$HERE/extract_functions.py" "$S/spell_priest.cpp" 'int32 CalculatePercentValue('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_priest.cpp" spell_priest_inspiration spell_priest_book_of_prayer \
      spell_priest_vampiric_embrace spell_priest_shadowguard spell_priest_blessed_recovery spell_priest_elunes_grace \
      spell_priest_power_word_shield_aura:apply
  sed -n '/^enum MageSpells/,/^};/p; /^enum MageMisc/,/^};/p; /^enum MageSpellVisuals/,/^};/p' "$S/spell_mage.cpp"
  grep -E '^static (uint32 const MAGE_FLASH_FREEZE_IMMUNE_MASK|std::map<ObjectGuid, std::map|std::mutex s_ignite)' "$S/spell_mage.cpp"
  sed -n '/^struct ResonanceCascadeProcData/,/^};/p' "$S/spell_mage.cpp"
  python3 -I "$HERE/extract_hooks.py" "$S/spell_mage.cpp" spell_mage_magic_absorption spell_mage_master_of_elements \
      spell_mage_ignite spell_mage_combustion spell_mage_resonance_cascade spell_mage_arcane_instability \
      spell_mage_improved_blizzard spell_mage_icicles_root spell_mage_flash_freeze
  sed -n '/^enum RogueSpells/,/^};/p' "$S/spell_rogue.cpp"
  python3 -I "$HERE/extract_hooks.py" "$S/spell_rogue.cpp" spell_rogue_blade_flurry spell_rogue_clean_escape \
      spell_rogue_honor_among_thieves spell_rogue_improved_ambush spell_rogue_setup
  sed -n '/^enum DruidSpells/,/^};/p' "$S/spell_druid.cpp"
  for f in 'bool TargetHasDruidPeriodicAuraFromCaster(' 'bool TargetHasDruidPeriodicHeal('; do
    echo 'template <ClassFlag... Args>'
    python3 -I "$HERE/extract_functions.py" "$S/spell_druid.cpp" "$f"
  done
  python3 -I "$HERE/extract_functions.py" "$S/spell_druid.cpp" 'bool IsDruidFerociousBite(' 'void RefreshDruidCarnageBleed('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_druid.cpp" spell_druid_aessinas_bloom spell_druid_balance_of_all_things \
      spell_druid_carnage spell_druid_cenarion_blessing spell_druid_eclipse spell_druid_primal_fury \
      spell_druid_thorns_explosion
  sed -n '/^enum HunterSpells/,/^};/p' "$S/spell_hunter.cpp"
  python3 -I "$HERE/extract_functions.py" "$S/spell_hunter.cpp" 'bool HasAspectOfTheWolf(' 'bool IsAimedShot('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_hunter.cpp" spell_hunter_coordinated_assault \
      spell_hunter_experimental_ammunition spell_hunter_improved_mend_pet spell_hunter_improved_primal_aspects \
      spell_hunter_lock_and_load spell_hunter_piercing_shots spell_hunter_swift_aspects
  sed -n '/^enum PaladinSpells/,/^};/p' "$S/spell_paladin.cpp"
  python3 -I "$HERE/extract_functions.py" "$S/spell_paladin.cpp" 'void ResetHolyShockCooldowns(' \
      'int32 CalculateSealOfRighteousnessSpellPowerBonus('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_paladin.cpp" spell_paladin_blessed_strikes spell_paladin_conviction_seals \
      spell_paladin_daybreak_proc spell_paladin_eye_for_an_eye spell_paladin_illumination \
      spell_paladin_improved_lay_on_hands spell_paladin_judgement_of_light_wisdom spell_paladin_repent \
      spell_paladin_repentance_passive spell_paladin_righteous_defense spell_paladin_sanctified_command \
      spell_paladin_seal_of_righteousness spell_paladin_shield_specialization
  sed -n '/^enum ShamanSpells/,/^};/p' "$S/spell_shaman.cpp"
  python3 -I "$HERE/extract_functions.py" "$S/spell_shaman.cpp" 'bool IsElementalWeaponsSpell(' 'bool IsRockbiterEnchantment(' \
      'bool IsCallOfEarthSpell(' 'bool IsLightningStrikeNatureDamageSpell(' 'bool IsWaterShieldSpell(' 'bool IsUndertowSpell(' \
      'bool IsTidalSurgeSpell(' 'bool IsEarthShieldSpell(' 'bool HasEarthShield(' 'bool HasRockbiterEnchantmentForSwing(' \
      'bool HasRockbiterEnchantment(' 'bool HasEarthenBulwark(' 'bool HasShieldEquipped(' 'bool IsDamageDealtProc(' \
      'uint32 CalculatePct(' 'uint32 GetEarthenBulwarkBuildPct(' 'uint32 GetEarthenBulwarkBuildAmount(' \
      'uint32 GetEarthenBulwarkCap(' 'void CastElementalWeaponsTrigger(' 'uint32 GetLightningShieldDamageSpell(' \
      'SpellAuraHolder* GetActiveEarthShieldHolder(' 'SpellAuraHolder* GetActiveWaterShieldHolder(' \
      'uint32 GetWaterShieldMaxCharges(' 'uint32 GetEarthShieldMaxCharges(' 'bool IsOffensiveNatureDirectSpell(' \
      'uint32 GetWaterShieldCharges(' 'bool IsImprovedWaterShieldSpell(' \
      'void TriggerElementalShell(' 'bool IsEarthenBulwarkSpell(' 'int32 GetEarthenBulwarkAbsorbPct('
  python3 -I "$HERE/extract_functions.py" "$S/spell_shaman.cpp" 'uint32 GetElementalWeaponsFrostbrandSpell(' \
      'void RemoveElementalWeaponsFrostbrandAuras('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_shaman.cpp" spell_shaman_call_of_earth spell_shaman_earth_shield \
      spell_shaman_elemental_focus spell_shaman_elemental_weapons:apply spell_shaman_lightning_shield \
      spell_shaman_lightning_speed spell_shaman_stormstrike spell_shaman_tidal_surge spell_shaman_undertow \
      spell_shaman_water_shield spell_shaman_improved_water_shield:regen spell_shaman_ghost_wolf_speed:apply \
      spell_shaman_calming_river:periodic
  sed -n '/^enum WarlockSpells/,/^};/p' "$S/spell_warlock.cpp"
  python3 -I "$HERE/extract_functions.py" "$S/spell_warlock.cpp" 'bool IsControlledDemon(' 'bool HasControlledDemon(' \
      'bool IsShadowVulnerabilityProcSpell(' 'float GetShadowVulnerabilityCritBonus('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_warlock.cpp" spell_warlock_cheat_death spell_warlock_consequences \
      spell_warlock_felstone spell_warlock_pyroclasm spell_warlock_shadow_vulnerability spell_warlock_unleashed_potential
  sed -n '/^enum ItemSpells/,/^};/p' "$S/spell_item.cpp"
  python3 -I "$HERE/extract_functions.py" "$S/spell_item.cpp" 'uint32 GetClassBuffForTarget('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_item.cpp" spell_item_bonus_healing spell_item_corrupted_healing spell_item_impending_doom spell_item_whispers_of_aln:apply \
      spell_item_dreamwalker_healing_touch spell_item_dreamwalker_regrowth spell_item_dreamwalker_rejuvenation \
      spell_item_greater_heal_t3 spell_item_healing_touch_refund spell_item_holy_power spell_item_lesser_healing_wave_relic \
      spell_item_mana_surge spell_item_oracle_healing_bonus spell_item_persistent_shield \
      spell_item_ten_storms_lightning_shield spell_item_totemic_power spell_item_trifang_shredders \
      spell_item_unrelenting_strikes spell_item_vial_of_potent_venoms spell_item_wild_regeneration \
      spell_loop_of_infused_renewal
  python3 -I "$HERE/extract_hooks.py" "$S/spell_special.cpp" spell_freezing_cold_passive spell_vampirism
  python3 -I "$HERE/extract_hooks.py" "$S/spell_druid.cpp" spell_druid_efflorescence:apply spell_druid_moonclaw:apply \
      spell_druid_frenzied_regeneration:trigger
  python3 -I "$HERE/extract_hooks.py" "$S/spell_shaman.cpp" spell_shaman_mana_tide:trigger
  python3 -I "$HERE/extract_hooks.py" "$S/spell_special.cpp" spell_spell_momentum_passive:periodic
  python3 -I "$HERE/extract_functions.py" "$S/spell_item.cpp" 'bool HasLightningShield('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_item.cpp" spell_item_earthshatterer_t3_aura:trigger
  python3 -I "$HERE/extract_hooks.py" "$S/spell_hunter.cpp" spell_hunter_eyes_of_the_beast:apply
  python3 -I "$HERE/extract_hooks.py" "$S/spell_item.cpp" spell_item_endless_bond_target:apply spell_discombobulate:apply
  python3 -I "$HERE/extract_functions.py" "$S/spell_mage.cpp" 'bool IsArcaneMeditationSpell(' 'void UpdateArcaneMeditationManaRegen('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_mage.cpp" spell_mage_icicles_aura:apply spell_mage_arcane_rupture_buff:apply \
      spell_mage_magic_attunement:apply spell_mage_arcane_meditation:apply+periodic spell_mage_amplify_dampen_magic_aura:periodic \
      spell_mage_arcane_power:periodic
  python3 -I "$HERE/extract_functions.py" "$S/spell_warlock.cpp" 'bool IsSoulSiphonDamageSpell(' 'bool IsSoulSiphonAfflictionEffect(' \
      'uint32 GetSoulSiphonPercentPerEffect(' 'uint32 CountSoulSiphonAfflictionEffects(' 'void ApplySoulSiphonDamageBonus('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_warlock.cpp" spell_warlock_drain_soul:pdamage spell_warlock_curse_of_doom:pdamage
  python3 -I "$HERE/extract_hooks.py" "$S/spell_paladin.cpp" spell_paladin_improved_devotion_aura:apply+periodic
  python3 -I "$HERE/extract_hooks.py" "$S/spell_special.cpp" spell_shadowmeld:apply spell_dust_of_disappearance:apply \
      spell_wisdom_of_the_makaru:apply spell_frostfire:apply
  python3 -I "$HERE/extract_hooks.py" "$S/spells_turtle.cpp" spell_turtle_taming_quest_credit:apply
  python3 -I "$HERE/extract_functions.py" "$S/spell_rogue.cpp" 'float GetMeleeAttackPowerAgainst('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_rogue.cpp" spell_rogue_exploit_vulnerability:value spell_rogue_rupture_aura:value \
      spell_rogue_cloaked_in_shadows:value
  python3 -I "$HERE/extract_hooks.py" "$S/spell_warlock.cpp" spell_warlock_rapid_deterioration:value \
      spell_warlock_unleashed_potential_effect:value
  python3 -I "$HERE/extract_hooks.py" "$S/spell_druid.cpp" spell_druid_tree_of_life_aura:value
  python3 -I "$HERE/extract_hooks.py" "$S/spell_paladin.cpp" spell_paladin_vengeance:value
  python3 -I "$HERE/extract_functions.py" "$S/spell_shaman.cpp" 'int32 GetEnhancingTotemsStoneskinPct('
  python3 -I "$HERE/extract_hooks.py" "$S/spell_shaman.cpp" spell_shaman_stoneskin:value spell_shaman_earthen_bulwark:absorb
  python3 -I "$HERE/extract_hooks.py" "$S/spell_item.cpp" spell_item_gnomish_death_ray_periodic:value
  echo '#undef private'
} > "$OUT/script_ref.inc"
g++ -std=c++17 -O1 -ffp-contract=off -w -I"$HERE" -I"$OUT" -I"$OUT/stub" -I"$CORE/src/game" -I"$CORE/dep/include" \
    "$HERE/script_kat.cpp" -o "$OUT/script_kat"
"$OUT/script_kat"
rm -rf "$OUT"
