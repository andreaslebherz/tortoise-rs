/*!
 * @brief Spell hit, crit and damage formulas (spell pipeline slice S4), ported from `WorldObject` /
 * `Unit`: `IsSpellCrit`, `SpellHitResult` with `MagicSpellHitResult` / `MagicSpellHitChance`,
 * `GetCastTimeForBonus`, `SpellBonusWithCoeffs`, `SpellDamageBonusDone`, `SpellDamageBonusTaken`,
 * `SpellCriticalDamageBonus` and the magic branch of `CalculateSpellDamage(SpellNonMeleeDamage*)`.
 *
 * Not yet: reflect, pets and totems, aura scripts, class script overrides (Shatter, shock and trap talents),
 * melee-class spell hit results (they hit), absorbs.
 */

use crate::defines::attr_ex2::SPELL_ATTR_EX2_CANT_CRIT;
use crate::defines::attr_ex3::{SPELL_ATTR_EX3_ALWAYS_HIT, SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS};
use crate::defines::aura::*;
use crate::defines::effect::*;
use crate::defines::spellmod::*;
use crate::melee::{self, Combatant};
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore};
use tw_common::rng::MtRand;

pub const SPELL_DAMAGE_CLASS_NONE: u32 = 0;
pub const SPELL_DAMAGE_CLASS_MAGIC: u32 = 1;
pub const SPELL_DAMAGE_CLASS_MELEE: u32 = 2;
pub const SPELL_DAMAGE_CLASS_RANGED: u32 = 3;

pub const SPELL_MISS_NONE: u8 = 0;
pub const SPELL_MISS_MISS: u8 = 1;
pub const SPELL_MISS_RESIST: u8 = 2;
pub const SPELL_MISS_DODGE: u8 = 3;
pub const SPELL_MISS_PARRY: u8 = 4;
pub const SPELL_MISS_BLOCK: u8 = 5;
pub const SPELL_MISS_EVADE: u8 = 6;
pub const SPELL_MISS_IMMUNE: u8 = 7;

/** @brief `SPELL_HIT_TYPE_CRIT` in the damage log. */
pub const SPELL_HIT_TYPE_CRIT: u32 = 0x02;

const SPELL_CUSTOM_FIXED_DAMAGE: u32 = crate::defines::custom::SPELL_CUSTOM_FIXED_DAMAGE;
use crate::defines::attr_ex4::SPELL_ATTR_EX4_IGNORE_RESISTANCES;

/** @brief Player-only inputs of a unit (its `GetSpellModOwner` side): spell mods (`ApplySpellMod`) and class. Given for the caster in the done part and for the victim in the taken part, as C++ asks `this`. */
pub struct CasterExtra<'a> {
    pub class: u8,
    /** @brief `ApplySpellMod(op, value)` of this player on the spell. */
    pub spell_mod: &'a dyn Fn(u32, &mut f32),
}

/** @brief `GetCastTime(nullptr)` and `GetDuration()` of the spell, for the bonus coefficient. */
#[derive(Clone, Copy, Debug, Default)]
pub struct SpellTiming {
    pub cast: u32,
    pub duration: i32,
}

/** @brief A float to int32 conversion as x86 does it (`cvttss2si`): out of range gives `i32::MIN`. */
fn x86_i32(f: f32) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&f) { f as i32 } else { i32::MIN }
}

/** @brief A float to uint32 conversion as GCC emits it on x86-64 (64-bit truncation, then the low 32 bits). */
fn x86_u32(f: f32) -> u32 {
    if (-9.223_372e18..9.223_372e18).contains(&f) { (f as i64) as u32 } else { 0 }
}

/** @brief `SpellEntry::GetSpellSchoolMask`. */
pub fn school_mask(s: &SpellEntry) -> u32 {
    1 << s.school
}

/** @brief `Spells::IsEffectThatCanCrit` over the spell (`CanCrit`). */
pub fn can_crit(s: &SpellEntry) -> bool {
    s.effect.iter().any(|&e| {
        matches!(
            e,
            SPELL_EFFECT_SCHOOL_DAMAGE
                | SPELL_EFFECT_POWER_BURN
                | SPELL_EFFECT_HEALTH_LEECH
                | SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
                | SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
                | SPELL_EFFECT_WEAPON_DAMAGE
                | SPELL_EFFECT_NORMALIZED_WEAPON_DMG
                | SPELL_EFFECT_HEAL
                | SPELL_EFFECT_HEAL_MAX_HEALTH
        )
    })
}

/** @brief `Player::GetSpellCritFromIntellect`. */
pub fn spell_crit_from_intellect(class: u8, level: u32, intellect: f32) -> f32 {
    let (base, r0, r1) = match class {
        2 | 8 => (3.70, 14.77, 0.65),
        5 => (2.97, 10.03, 0.82),
        7 => (3.54, 11.51, 0.80),
        9 => (3.18, 11.30, 0.82),
        11 => (3.33, 12.41, 0.79),
        _ => (0.0, 0.0, 10.0),
    };
    base + intellect / (r0 + r1 * level as f32)
}

/** @brief `Player::UpdateSpellCritChance` for one school (players). */
pub fn player_spell_crit(a: &Combatant, class: u8, school: u32) -> f32 {
    if school == 0 {
        return 0.0;
    }
    spell_crit_from_intellect(class, a.level, a.intellect)
        + a.total(SPELL_AURA_MOD_SPELL_CRIT_CHANCE) as f32
        + a.total_by_misc(SPELL_AURA_MOD_SPELL_CRIT_CHANCE_SCHOOL, 1 << school) as f32
}

/** @brief `Unit::IsSpellCrit` (players and creatures; creatures without player owner never crit). */
pub fn is_spell_crit(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, positive: bool, rng: &mut MtRand) -> bool {
    if !a.is_player && !a.is_pet && !a.is_totem {
        return false;
    }
    if s.attributes_ex2 & SPELL_ATTR_EX2_CANT_CRIT != 0 {
        return false;
    }
    let mask = school_mask(s);
    let mut crit = match s.dmg_class {
        SPELL_DAMAGE_CLASS_MAGIC => {
            let mut c = if mask & 1 != 0 {
                0.0
            } else if let Some(x) = x {
                player_spell_crit(a, x.class, s.school)
            } else {
                a.total_by_misc(SPELL_AURA_MOD_SPELL_CRIT_CHANCE_SCHOOL, mask) as f32
            };
            if !positive {
                c += v.total_by_misc(SPELL_AURA_MOD_ATTACKER_SPELL_CRIT_CHANCE, mask) as f32;
            }
            c
        }
        SPELL_DAMAGE_CLASS_MELEE | SPELL_DAMAGE_CLASS_RANGED => {
            if v.is_player && !v.standing {
                return true;
            }
            let att = if s.dmg_class == SPELL_DAMAGE_CLASS_RANGED { melee::RANGED_ATTACK } else { melee::BASE_ATTACK };
            melee::crit_chance(a, v, att) + a.total_by_misc(SPELL_AURA_MOD_SPELL_CRIT_CHANCE_SCHOOL, mask) as f32
        }
        _ => return false,
    };
    if let Some(x) = x {
        (x.spell_mod)(SPELLMOD_CRITICAL_CHANCE, &mut crit);
    }
    let crit = crit.max(0.0);
    f64::from(crit) > rng.rand_chance()
}

/** @brief `MagicSpellHitChance` in hundredths of a percent (100..9900). */
pub fn magic_hit_chance(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, area: bool) -> i32 {
    if s.attributes_ex3 & SPELL_ATTR_EX3_ALWAYS_HIT != 0 {
        return 10000;
    }
    let mask = school_mask(s);
    let lchance = if v.is_player { 7 } else { 11 };
    let lft = |c: &Combatant| if c.level_for_target != 0 { c.level_for_target } else { c.level };
    let leveldif = lft(v) as i32 - lft(a) as i32;
    let mut hit = if leveldif < 3 { (96 - leveldif) as f32 } else { (94 - (leveldif - 2) * lchance) as f32 };
    // Turtle: the level-based miss chance of players is capped at two in three.
    if a.is_player && hit < 33.0 {
        hit = 33.0;
    }
    if let Some(x) = x {
        (x.spell_mod)(SPELLMOD_RESIST_MISS_CHANCE, &mut hit);
    }
    hit += v.total_by_misc(SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE, mask) as f32;
    if area {
        hit -= v.total(SPELL_AURA_MOD_AOE_AVOIDANCE) as f32;
    }
    if s.mechanic != 0 {
        hit -= v.mods_by_misc_value(SPELL_AURA_MOD_MECHANIC_RESISTANCE, s.mechanic as i32) as f32;
    }
    hit -= v.mods_by_misc_value(SPELL_AURA_MOD_DEBUFF_RESISTANCE, s.dispel as i32) as f32;
    // m_modSpellHitChance.
    hit += a.total(SPELL_AURA_MOD_SPELL_HIT_CHANCE) as f32;
    if s.is_binary {
        hit *= 1.0 - melee::spell_resist_chance(a, v, mask, false);
    }
    ((hit * 100.0) as i32).clamp(100, 9900)
}

/** @brief `SpellHitResult` for a harmful spell on a living victim: evade, immunity, then the magic or
 * melee table. */
pub fn spell_hit_result(
    a: &Combatant,
    x: Option<&CasterExtra>,
    v: &Combatant,
    s: &SpellEntry,
    area: bool,
    from_behind: bool,
    rng: &mut MtRand,
) -> u8 {
    if v.evading {
        return SPELL_MISS_EVADE;
    }
    if v.immune_school_mask & school_mask(s) != 0 {
        return SPELL_MISS_IMMUNE;
    }
    match s.dmg_class {
        SPELL_DAMAGE_CLASS_MAGIC => magic_spell_hit_result(a, x, v, s, area, rng),
        SPELL_DAMAGE_CLASS_MELEE | SPELL_DAMAGE_CLASS_RANGED => melee_spell_hit_result(a, x, v, s, from_behind, rng),
        _ => SPELL_MISS_NONE,
    }
}

/** @brief `MagicSpellHitResult`: dead victims and spells that ignore resistances are not rolled. */
pub fn magic_spell_hit_result(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, area: bool, rng: &mut MtRand) -> u8 {
    if v.dead || s.attributes_ex4 & SPELL_ATTR_EX4_IGNORE_RESISTANCES != 0 {
        return SPELL_MISS_NONE;
    }
    let miss = 10000 - magic_hit_chance(a, x, v, s, area);
    if rng.irand(0, 10000) < miss { SPELL_MISS_RESIST } else { SPELL_MISS_NONE }
}

/** @brief `MeleeSpellMissChance`. */
fn melee_spell_miss_chance(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, att: usize, skill_diff: i32) -> f32 {
    if !v.standing {
        return 0.0;
    }
    let mut miss = if v.is_player { 5.0 - skill_diff as f32 * 0.04 } else { 5.0 - skill_diff as f32 * 0.2 };
    if !v.is_player && v.level < 10 {
        miss *= v.level as f32 / 10.0;
    }
    let mut hit = 0.0f32;
    if let Some(x) = x {
        (x.spell_mod)(SPELLMOD_RESIST_MISS_CHANCE, &mut hit);
    }
    hit += a.mod_hit_chance(att);
    hit += v.total(if att == melee::RANGED_ATTACK {
        SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE
    } else {
        SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE
    }) as f32;
    (miss - hit).clamp(0.0, 60.0)
}

/** @brief `MeleeSpellHitResult`: one roll over miss, mechanic resist, dodge, parry; block for fully
 * blockable spells. */
pub fn melee_spell_hit_result(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, from_behind: bool, rng: &mut MtRand) -> u8 {
    use crate::defines::attr::SPELL_ATTR_IMPOSSIBLE_DODGE_PARRY_BLOCK;
    use crate::defines::attr_ex3::SPELL_ATTR_EX3_COMPLETELY_BLOCKED;
    let att = if s.dmg_class == SPELL_DAMAGE_CLASS_RANGED { melee::RANGED_ATTACK } else { melee::BASE_ATTACK };
    if s.fits_family(crate::defines::family::SPELLFAMILY_WARRIOR, 1u64 << crate::defines::class_flag::CF_WARRIOR_EXECUTE) && s.id != 20647 {
        return SPELL_MISS_NONE;
    }
    let lft = |c: &Combatant| if c.level_for_target != 0 { c.level_for_target } else { c.level };
    let weapon_skill = if s.range_index == 2 || s.equipped_item_class == 2 { a.weapon_skill[att] as i32 } else { (lft(a) * 5) as i32 };
    let v_max = (lft(v) * 5) as i32;
    let skill_diff = weapon_skill - v_max;
    let full_diff = weapon_skill - v.defense_skill as i32;
    let capped = (lft(a) as i32 * 5).min(weapon_skill) - v_max;
    let roll = rng.urand(0, 9999);
    let miss = (melee_spell_miss_chance(a, x, v, att, full_diff) * 100.0) as u32;
    let mut tmp = if s.attributes_ex3 & SPELL_ATTR_EX3_ALWAYS_HIT != 0 { 0 } else { miss };
    if roll < tmp {
        return SPELL_MISS_MISS;
    }
    if s.mechanic != 0 {
        tmp = (tmp as i32 + v.mods_by_misc_value(SPELL_AURA_MOD_MECHANIC_RESISTANCE, s.mechanic as i32) * 100) as u32;
    }
    if roll < tmp {
        return SPELL_MISS_RESIST;
    }
    if s.attributes & SPELL_ATTR_IMPOSSIBLE_DODGE_PARRY_BLOCK != 0 || att == melee::RANGED_ATTACK {
        return SPELL_MISS_NONE;
    }
    let mut can_dodge = true;
    let mut can_parry = true;
    let mut can_block = s.attributes_ex3 & SPELL_ATTR_EX3_COMPLETELY_BLOCKED != 0;
    if from_behind {
        if a.is_player && v.is_player {
            can_dodge = false;
        }
        can_parry = false;
        can_block = false;
    }
    if v.is_player {
        can_parry &= v.can_parry;
        can_block &= v.can_block;
    } else {
        can_parry &= !v.no_parry;
        can_block &= !v.no_block;
    }
    if can_dodge {
        let modifier = if v.is_player { skill_diff * 4 } else { skill_diff * 10 };
        let mut chance = ((melee::dodge_chance(v) * 100.0) as i32 - modifier).max(0);
        if !v.is_player && v.level < 10 {
            chance = (chance as f32 * (v.level as f32 / 10.0)) as i32;
        }
        tmp += chance as u32;
        if roll < tmp {
            return SPELL_MISS_DODGE;
        }
    }
    if can_parry {
        let modifier = if v.is_player {
            skill_diff * 4
        } else if capped < -10 {
            60 * capped
        } else {
            20 * capped
        };
        let mut chance = ((melee::parry_chance(v) * 100.0) as i32 - modifier).max(0);
        if !v.is_player && v.level < 10 {
            chance = (chance as f32 * (v.level as f32 / 10.0)) as i32;
        }
        tmp += chance as u32;
        if roll < tmp {
            return SPELL_MISS_PARRY;
        }
    }
    if can_block {
        // RollSpellBlockChanceOutcome.
        let diff = a.weapon_skill[att] as i32 - v_max;
        let mut chance = melee::block_chance(v) - if v.is_player { diff as f32 * 0.04 } else { diff as f32 * 0.1 };
        if !v.is_player {
            chance = chance.min(5.0);
            if v.level < 10 {
                chance *= v.level as f32 / 10.0;
            }
        }
        if f64::from(chance) > rng.rand_chance() {
            return SPELL_MISS_BLOCK;
        }
    }
    SPELL_MISS_NONE
}

/** @brief `SpellEntry::IsChanneledSpell`. */
pub fn is_channeled(s: &SpellEntry) -> bool {
    s.attributes_ex & (crate::defines::attr_ex::SPELL_ATTR_EX_CHANNELED_1 | crate::defines::attr_ex::SPELL_ATTR_EX_CHANNELED_2) != 0
}

/** @brief `SpellEntry::GetCastTimeForBonus`. A channel uses its duration as an unsigned value, so an endless
 * channel (-1) clamps to 7000 as in C++. */
pub fn cast_time_for_bonus(s: &SpellEntry, timing: SpellTiming, dot: bool) -> u32 {
    let channeled = is_channeled(s);
    let mut t = if channeled { timing.duration as u32 } else { timing.cast }.clamp(1500, 7000);
    if dot && !channeled {
        t = 3500;
    }
    let area = (0..MAX_EFFECT_INDEX).any(|i| {
        crate::spell::is_area_effect_target(s.effect_implicit_target_a[i]) || crate::spell::is_area_effect_target(s.effect_implicit_target_b[i])
    });
    let (mut over_time, mut effects, mut direct) = (0i32, 0u8, false);
    for i in 0..MAX_EFFECT_INDEX {
        match s.effect[i] {
            SPELL_EFFECT_SCHOOL_DAMAGE
            | SPELL_EFFECT_POWER_DRAIN
            | SPELL_EFFECT_HEALTH_LEECH
            | SPELL_EFFECT_ENVIRONMENTAL_DAMAGE
            | SPELL_EFFECT_POWER_BURN
            | SPELL_EFFECT_HEAL => direct = true,
            SPELL_EFFECT_APPLY_AURA => match s.effect_apply_aura_name[i] {
                SPELL_AURA_PERIODIC_DAMAGE | SPELL_AURA_PERIODIC_HEAL | SPELL_AURA_PERIODIC_LEECH => {
                    if timing.duration != 0 {
                        over_time = timing.duration;
                    }
                }
                SPELL_AURA_DUMMY | SPELL_AURA_MOD_DECREASE_SPEED => effects += 1,
                SPELL_AURA_MOD_CONFUSE | SPELL_AURA_MOD_STUN | SPELL_AURA_MOD_ROOT => effects += 2,
                _ => {}
            },
            _ => {}
        }
    }
    if over_time > 0 && t > 0 && direct {
        let original = timing.cast.clamp(1500, 7000);
        let pt = (over_time as f32 / 15000.0) / ((over_time as f32 / 15000.0) + (original as f32 / 3500.0));
        t = if dot {
            (t as f32 * pt) as u32
        } else if pt < 1.0 {
            (t as f32 * (1.0 - pt)) as u32
        } else {
            0
        };
    }
    if area {
        t /= 2;
    }
    if (0..MAX_EFFECT_INDEX).any(|j| {
        s.effect[j] == SPELL_EFFECT_HEALTH_LEECH
            || (s.effect[j] == SPELL_EFFECT_APPLY_AURA && s.effect_apply_aura_name[j] == SPELL_AURA_PERIODIC_LEECH)
    }) {
        t /= 2;
    }
    for _ in 0..effects {
        t = (t as f32 * 0.95) as u32;
    }
    t
}

/** @brief `SpellEntry::GetAuraMaxTicks`: duration (capped at 30 s) over the amplitude of the first periodic
 * damage, heal or leech effect; 1 without a duration, 6 without such an effect. */
pub fn aura_max_ticks(s: &SpellEntry, duration: i32) -> u16 {
    if duration == 0 {
        return 1;
    }
    let duration = duration.min(30000);
    for j in 0..MAX_EFFECT_INDEX {
        if s.effect[j] == SPELL_EFFECT_APPLY_AURA
            && matches!(s.effect_apply_aura_name[j], SPELL_AURA_PERIODIC_DAMAGE | SPELL_AURA_PERIODIC_HEAL | SPELL_AURA_PERIODIC_LEECH)
        {
            // int32 / uint32 divides unsigned in C++, then narrows to uint16; no amplitude: 6 ticks.
            return (duration as u32).checked_div(s.effect_amplitude[j]).map_or(6, |t| t as u16);
        }
    }
    6
}

/** @brief `SpellEntry::CalculateDefaultCoefficient`. */
pub fn default_coefficient(s: &SpellEntry, timing: SpellTiming, dot: bool) -> f32 {
    let mut dot_factor = 1.0f32;
    if dot {
        if !is_channeled(s) {
            dot_factor = timing.duration as f32 / 15000.0;
        }
        let ticks = aura_max_ticks(s, timing.duration);
        if ticks != 0 {
            dot_factor /= f32::from(ticks);
        }
    }
    cast_time_for_bonus(s, timing, dot) as f32 / 3500.0 * dot_factor
}

/** @brief `WorldObject::CalculateLevelPenalty`. */
fn level_penalty(s: &SpellEntry) -> f32 {
    if s.spell_level == 0 || s.spell_level > 20 { 1.0 } else { 1.0 - (20.0 - s.spell_level as f32) * 0.0375 }
}

/** @brief `SpellBonusWithCoeffs` without attack power coefficients. `mod_owner` is the player whose
 * SPELLMOD_SPELL_BONUS_DAMAGE applies: the caster in the done part, the victim in the taken part (C++ asks
 * `this`). `CalculateCustomCoefficient`: Seal of Command has fixed coefficients; the chain spell multiplier needs
 * more than one target and is not reached by single-target casts. */
#[allow(clippy::too_many_arguments)]
fn bonus_with_coeffs(
    s: &SpellEntry,
    eff: usize,
    total: i32,
    benefit: i32,
    mod_owner: Option<&CasterExtra>,
    timing: SpellTiming,
    dot: bool,
    done_part: bool,
) -> i32 {
    if benefit == 0 {
        return total;
    }
    let table = s.effect_bonus_coefficient[eff];
    let mut coeff = if table >= 0.0 { table } else { default_coefficient(s, timing, dot) };
    let penalty = if table >= 0.0 { 1.0 } else { level_penalty(s) };
    if s.spell_family_name == crate::defines::family::SPELLFAMILY_PALADIN && s.id == 20424 {
        coeff = if done_part { 0.20 } else { 0.29 };
    }
    if let Some(x) = mod_owner {
        coeff *= 100.0;
        (x.spell_mod)(SPELLMOD_SPELL_BONUS_DAMAGE, &mut coeff);
        coeff /= 100.0;
    }
    total + (benefit as f32 * coeff * penalty) as i32
}

/** @brief `SpellDamageBonusDone` (SPELL_DIRECT_DAMAGE, or DOT) of a unit caster, `stack` 1. `rank_mod`: creature
 * spell damage mod by rank (`_GetSpellDamageMod`), 1 for players. Not yet: totems (owner bonus), pets, the
 * paladin seal weapon-requirement test (auras with an item class count only when the class is -1), class script
 * override 5068 (Untamed Trapper, needs attack power). */
#[allow(clippy::too_many_arguments)]
pub fn bonus_done(
    a: &Combatant,
    x: Option<&CasterExtra>,
    v: &Combatant,
    s: &SpellEntry,
    store: &SpellStore,
    timing: SpellTiming,
    eff: usize,
    damage: u32,
    rank_mod: f32,
    dot: bool,
) -> u32 {
    use crate::defines::class_flag::{CF_MAGE_IGNITE, CF_PALADIN_SEALS};
    use crate::defines::family::{SPELLFAMILY_MAGE, SPELLFAMILY_PALADIN};
    if s.custom & SPELL_CUSTOM_FIXED_DAMAGE != 0 || s.attributes_ex3 & SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS != 0 {
        return damage;
    }
    // Ignite already includes the modifiers.
    if s.fits_family(SPELLFAMILY_MAGE, 1u64 << CF_MAGE_IGNITE) {
        return damage;
    }
    let mask = school_mask(s);
    let aura_spell = |id: u32| store.get(id).map_or((-1, 0), |o| (o.equipped_item_class, o.equipped_item_inventory_type_mask));
    let wand = s.equipped_item_class == 2 && s.equipped_item_sub_class_mask & (1 << 19) != 0;
    let seal = s.spell_family_name == SPELLFAMILY_PALADIN && s.spell_family_flags & (1u64 << CF_PALADIN_SEALS) != 0;
    let mut mod_ = rank_mod;
    for m in a.mods_of(SPELL_AURA_MOD_DAMAGE_PERCENT_DONE) {
        let (class, inv) = aura_spell(m.spell);
        // Generic auras (no wands), or seals with weapon-school auras.
        if (m.misc as u32 & mask != 0 && class == -1 && inv == 0 && !wand) || (m.misc as u32 & a.melee_school_mask != 0 && seal && class == -1) {
            mod_ *= (m.amount as f32 + 100.0) / 100.0;
        }
    }
    let type_mask = v.creature_type_mask();
    mod_ *= a.multiplier_by_misc(SPELL_AURA_MOD_DAMAGE_DONE_VERSUS, type_mask);
    let mut total = a.total_by_misc(SPELL_AURA_MOD_DAMAGE_DONE_CREATURE, type_mask);
    // Class script overrides of the caster (no owner: pets and totems are not ported).
    for m in a.mods_of(SPELL_AURA_OVERRIDE_CLASS_SCRIPTS).filter(|m| m.affects(s)) {
        match m.misc {
            // Planning Ahead, unless its dummy is up.
            5066 if !a.aura_mods.iter().any(|d| d.spell == 51578) => mod_ += m.amount as f32 / 100.0,
            // Trap Mastery, Improved Moonfire.
            5067 | 4555 => mod_ += m.amount as f32 / 100.0,
            // Increased Shock / Lightning Damage.
            4418 | 4554 => total += m.amount,
            // 5068 Untamed Trapper adds attack power, which the combatant does not carry yet.
            _ => {}
        }
    }
    let mut benefit = base_damage_done(a, store, mask);
    benefit += a.total_by_misc(SPELL_AURA_MOD_FLAT_SPELL_DAMAGE_VERSUS, type_mask);
    let total = bonus_with_coeffs(s, eff, total, benefit, x, timing, dot, true);
    let mut tmp = (damage as i32).wrapping_add(total) as f32 * mod_;
    if let Some(x) = x {
        (x.spell_mod)(if dot { SPELLMOD_DOT } else { SPELLMOD_DAMAGE }, &mut tmp);
    }
    if tmp > 0.0 { x86_u32(tmp) } else { 0 }
}

/** @brief `SpellBaseDamageBonusDone` (no pets): generic damage-done auras, intellect and (players) spirit. */
pub fn base_damage_done(a: &Combatant, store: &SpellStore, mask: u32) -> i32 {
    let generic = |id: u32| store.get(id).is_none_or(|o| o.equipped_item_class == -1 && o.equipped_item_inventory_type_mask == 0);
    let mut benefit: i32 =
        a.mods_of(SPELL_AURA_MOD_DAMAGE_DONE).filter(|m| m.misc as u32 & mask != 0 && generic(m.spell)).map(|m| m.amount).sum();
    for m in a.mods_of(SPELL_AURA_MOD_SPELL_DAMAGE_OF_INTELLECT_PERCENT) {
        if m.misc as u32 & mask != 0 {
            benefit += (a.intellect * m.amount as f32 / 100.0) as i32;
        }
    }
    if a.is_player {
        for m in a.mods_of(SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT) {
            if m.misc as u32 & mask != 0 {
                benefit += (a.spirit * m.amount as f32 / 100.0) as i32;
            }
        }
    }
    benefit
}

/** @brief `SpellBaseHealingBonusDone` (no pets): healing-done auras, armor and (players) spirit. */
pub fn base_healing_done(a: &Combatant, mask: u32) -> i32 {
    let mut benefit = a.total_by_misc(SPELL_AURA_MOD_HEALING_DONE, mask);
    for m in a.mods_of(SPELL_AURA_MOD_SPELL_HEALING_OF_ARMOR_PERCENT) {
        if m.misc as u32 & mask != 0 {
            benefit += (a.armor as f32 * m.amount as f32 / 100.0) as i32;
        }
    }
    if a.is_player {
        for m in a.mods_of(SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT) {
            benefit += (a.spirit * m.amount as f32 / 100.0) as i32;
        }
    }
    benefit
}

/** @brief The caster's bonus on a school absorb aura (`Aura::HandleSchoolAbsorb`): Power Word: Shield gets 10% of
 * +healing, Fire/Frost Ward and Shadow Ward 10% of +spell damage, times the level penalty. */
pub fn absorb_bonus(s: &SpellEntry, a: &Combatant, store: &SpellStore) -> i32 {
    use crate::defines::class_flag::{CF_MAGE_FIRE_WARD, CF_MAGE_FROST_WARD, CF_PRIEST_POWER_WORD_SHIELD};
    use crate::defines::family::{SPELLFAMILY_MAGE, SPELLFAMILY_PRIEST, SPELLFAMILY_WARLOCK};
    let mask = school_mask(s);
    let benefit = match s.spell_family_name {
        SPELLFAMILY_PRIEST if s.spell_family_flags & (1u64 << CF_PRIEST_POWER_WORD_SHIELD) != 0 => base_healing_done(a, mask) as f32 * 0.1,
        SPELLFAMILY_MAGE if s.spell_family_flags & ((1u64 << CF_MAGE_FIRE_WARD) | (1u64 << CF_MAGE_FROST_WARD)) != 0 => {
            base_damage_done(a, store, mask) as f32 * 0.1
        }
        SPELLFAMILY_WARLOCK if s.spell_icon_id == 207 && s.category == 56 => base_damage_done(a, store, mask) as f32 * 0.1,
        _ => 0.0,
    };
    (benefit * level_penalty(s)) as i32
}

/** @brief `SpellDamageBonusTaken` (SPELL_DIRECT_DAMAGE, or DOT), `stack` 1. `xv`: the victim when it is a
 * player (its spell mods scale the flat part). */
#[allow(clippy::too_many_arguments)]
pub fn bonus_taken(xv: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, timing: SpellTiming, eff: usize, damage: u32, area: bool, dot: bool) -> u32 {
    use crate::defines::attr_ex4::SPELL_ATTR_EX4_IGNORE_DAMAGE_TAKEN_MODIFIERS;
    if s.attributes_ex4 & SPELL_ATTR_EX4_IGNORE_DAMAGE_TAKEN_MODIFIERS != 0 {
        return damage;
    }
    let mask = school_mask(s);
    let mut mod_ = v.multiplier_by_misc(SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, mask);
    if area {
        mod_ *= v.multiplier(SPELL_AURA_MOD_AOE_DAMAGE_PERCENT_TAKEN);
    }
    if dot {
        mod_ *= v.multiplier(SPELL_AURA_MOD_PERIODIC_DAMAGE_PERCENT_TAKEN);
    }
    let flat = v.total_by_misc(SPELL_AURA_MOD_DAMAGE_TAKEN, mask);
    let mut flat = bonus_with_coeffs(s, eff, 0, flat, xv, timing, dot, false) as f32;
    if flat < 0.0 && -flat > (damage / 2) as f32 {
        flat = -((damage / 2) as f32);
    }
    let tmp = (damage as f32 + flat) * mod_;
    let d = if tmp > 0.0 { x86_i32(tmp.round()) } else { 0 };
    d.max(0) as u32
}

/** @brief `SpellCriticalDamageBonus`. */
pub fn crit_bonus(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, damage: u32) -> u32 {
    let mut bonus = match s.dmg_class {
        SPELL_DAMAGE_CLASS_MELEE | SPELL_DAMAGE_CLASS_RANGED => damage as i32,
        _ => (damage / 2) as i32,
    };
    if let Some(x) = x {
        let mut b = bonus as f32;
        (x.spell_mod)(SPELLMOD_CRIT_DAMAGE_BONUS, &mut b);
        bonus = b as i32;
    }
    let m = a.multiplier_by_misc(SPELL_AURA_MOD_CRIT_PERCENT_VERSUS, v.creature_type_mask())
        * v.multiplier(SPELL_AURA_MOD_CRIT_DAMAGE_BONUS_TAKEN);
    x86_u32(damage.wrapping_add(bonus as u32) as f32 * m)
}

/** @brief `CalculateSpellDamage(SpellNonMeleeDamage*)`: done, taken (melee or spell bonuses by damage class),
 * crit; then armor for physical schools. Returns (damage, hit info). */
#[allow(clippy::too_many_arguments)]
pub fn calculate(
    a: &Combatant,
    x: Option<&CasterExtra>,
    v: &Combatant,
    xv: Option<&CasterExtra>,
    s: &SpellEntry,
    store: &SpellStore,
    timing: SpellTiming,
    eff: usize,
    damage: i32,
    crit: bool,
    rank_mod: f32,
    area: bool,
) -> (u32, u32) {
    if damage < 0 {
        return (0, 0);
    }
    let melee_class = matches!(s.dmg_class, SPELL_DAMAGE_CLASS_MELEE | SPELL_DAMAGE_CLASS_RANGED);
    let mut d = if melee_class {
        let att = if s.dmg_class == SPELL_DAMAGE_CLASS_RANGED { melee::RANGED_ATTACK } else { melee::BASE_ATTACK };
        let d = melee::bonus_done(a, v, damage as u32, att);
        melee::bonus_taken(v, a, d, att)
    } else {
        let d = bonus_done(a, x, v, s, store, timing, eff, damage as u32, rank_mod, false);
        bonus_taken(xv, v, s, timing, eff, d, area, false)
    };
    let mut hit_info = 0;
    if crit && s.attributes_ex3 & SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS == 0 {
        hit_info |= SPELL_HIT_TYPE_CRIT;
        d = crit_bonus(a, x, v, s, d);
    }
    if d > 0 && school_mask(s) & 1 != 0 {
        d = melee::armor_reduced(a, v, d);
    }
    (d, hit_info)
}

/** @brief `SpellHealingBonusDone` (HEAL), `stack` 1, with the caster's class script overrides. Not yet: totems,
 * pets. */
pub fn heal_done(a: &Combatant, x: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, timing: SpellTiming, eff: usize, heal: i32) -> u32 {
    use crate::defines::attr::SPELL_ATTR_PASSIVE;
    if (s.dmg_class == SPELL_DAMAGE_CLASS_NONE && s.attributes & SPELL_ATTR_PASSIVE != 0)
        || s.custom & SPELL_CUSTOM_FIXED_DAMAGE != 0
        || s.attributes_ex3 & SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS != 0
    {
        return heal.max(0) as u32;
    }
    let mask = school_mask(s);
    let mut mod_ = a.multiplier(SPELL_AURA_MOD_HEALING_DONE_PERCENT);
    let mut total = 0i32;
    for m in a.mods_of(SPELL_AURA_OVERRIDE_CLASS_SCRIPTS).filter(|m| m.affects(s)) {
        match m.misc {
            // Increased Rejuvenation Healing: over 4 ticks.
            4415 => total += m.amount / 4,
            // Increased Lesser Healing Wave and its totems.
            3736 => total += m.amount,
            // Spiritual Healing, Healing Light.
            5069 => mod_ *= (100.0 + m.amount as f32) / 100.0,
            // Empowered Recovery: the target has a Renew.
            5065 => {
                use crate::defines::class_flag::CF_PRIEST_RENEW;
                use crate::defines::family::SPELLFAMILY_PRIEST;
                if v.mods_of(SPELL_AURA_PERIODIC_HEAL).any(|r| r.family == SPELLFAMILY_PRIEST && r.family_flags & (1u64 << CF_PRIEST_RENEW) != 0) {
                    mod_ *= (100.0 + m.amount as f32) / 100.0;
                }
            }
            _ => {}
        }
    }
    let benefit = base_healing_done(a, mask);
    let total = bonus_with_coeffs(s, eff, total, benefit, x, timing, false, true);
    let mut h = heal.wrapping_add(total) as f32 * mod_;
    if let Some(x) = x {
        (x.spell_mod)(SPELLMOD_DAMAGE, &mut h);
    }
    if h < 0.0 { 0 } else { x86_u32(h) }
}

/** @brief `SpellHealingBonusTaken` (HEAL), `stack` 1. `xv`: the healed unit when it is a player. Not yet: aura
 * script hooks, Blessing of Light. */
pub fn heal_taken(xv: Option<&CasterExtra>, v: &Combatant, s: &SpellEntry, timing: SpellTiming, eff: usize, heal: u32) -> u32 {
    let heal = heal as i32;
    let mut m = 1.0f32;
    let pct = v.mods_of(SPELL_AURA_MOD_HEALING_PCT).map(|a| a.amount);
    let (lo, hi) = pct.fold((0, 0), |(lo, hi), a| (lo.min(a), hi.max(a)));
    if lo != 0 {
        m *= (100.0 + lo as f32) / 100.0;
    }
    if hi != 0 {
        m *= (100.0 + hi as f32) / 100.0;
    }
    if s.dmg_class == SPELL_DAMAGE_CLASS_NONE {
        return ((heal as f32 * m) as i32).max(0) as u32;
    }
    let flat = v.total_by_misc(SPELL_AURA_MOD_HEALING, school_mask(s));
    let mut flat = bonus_with_coeffs(s, eff, 0, flat, xv, timing, false, false) as f32;
    if flat < 0.0 && -flat > (heal / 2) as f32 {
        flat = -((heal / 2) as f32);
    }
    let h = (heal as f32 + flat) * m;
    if h < 0.0 { 0 } else { x86_u32(h.round()) }
}

/** @brief `SpellCriticalHealingBonus`: +50% (melee and ranged classes +100%). */
pub fn heal_crit_bonus(s: &SpellEntry, heal: u32) -> u32 {
    match s.dmg_class {
        SPELL_DAMAGE_CLASS_MELEE | SPELL_DAMAGE_CLASS_RANGED => heal * 2,
        _ => heal + heal / 2,
    }
}

/** @brief SMSG_SPELLHEALLOG body. */
pub fn heal_log(target: u64, caster: u64, spell: u32, amount: u32, crit: bool) -> Vec<u8> {
    let mut b = Vec::with_capacity(24);
    pack_guid(&mut b, target);
    pack_guid(&mut b, caster);
    b.extend_from_slice(&spell.to_le_bytes());
    b.extend_from_slice(&amount.to_le_bytes());
    b.push(u8::from(crit));
    b
}

/** @brief SMSG_PERIODICAURALOG body for periodic damage. */
#[allow(clippy::too_many_arguments)]
pub fn periodic_damage_log(target: u64, caster: u64, spell: u32, aura: u32, damage: u32, school: u32, absorb: u32, resist: i32) -> Vec<u8> {
    let mut b = Vec::with_capacity(40);
    pack_guid(&mut b, target);
    pack_guid(&mut b, caster);
    for v in [spell, 1, aura, damage, school, absorb] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&resist.to_le_bytes());
    b
}

/** @brief SMSG_SPELLNONMELEEDAMAGELOG body. `damage` is what the victim lost. */
#[allow(clippy::too_many_arguments)]
pub fn damage_log(target: u64, caster: u64, spell: u32, damage: u32, school: u8, absorb: u32, resist: i32, hit_info: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(40);
    pack_guid(&mut b, target);
    pack_guid(&mut b, caster);
    b.extend_from_slice(&spell.to_le_bytes());
    b.extend_from_slice(&damage.to_le_bytes());
    b.push(school);
    b.extend_from_slice(&absorb.to_le_bytes());
    b.extend_from_slice(&resist.to_le_bytes());
    b.push(0); // periodic log
    b.push(0);
    b.extend_from_slice(&0u32.to_le_bytes()); // blocked
    b.extend_from_slice(&hit_info.to_le_bytes());
    b.push(0);
    b
}

/** @brief Packed GUID: mask byte, then the non-zero bytes. */
pub fn pack_guid(out: &mut Vec<u8>, guid: u64) {
    let at = out.len();
    out.push(0);
    for i in 0..8 {
        let byte = (guid >> (8 * i)) as u8;
        if byte != 0 {
            out[at] |= 1 << i;
            out.push(byte);
        }
    }
}
