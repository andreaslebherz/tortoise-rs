/*!
 * @brief White melee swings as `Unit::CalculateMeleeDamage` computes them: weapon damage roll, armor reduction,
 * the attack table (`RollMeleeOutcomeAgainst`: miss, dodge, parry, glancing, block, crit, crushing) with its
 * chance inputs (`MeleeMissChanceCalc`, `GetUnitCriticalChance`, dodge/parry/block chances), and the
 * SMSG_ATTACKERSTATEUPDATE payload. Random draws happen in the C++ order: damage `urand` per weapon damage,
 * then one `urand(0, 9999)` table roll, then the glancing `frand`.
 *
 * Combatants are snapshots (fields plus the aura modifiers the formulas read), so the functions are pure and
 * testable. White swings take the done/taken bonuses of `MeleeDamageBonusDone`/`MeleeDamageBonusTaken` (the
 * percent-done auras are already in the damage fields), then armor.
 */

use crate::defines::aura::*;
use tw_common::rng::MtRand;

pub const BASE_ATTACK: usize = 0;
pub const OFF_ATTACK: usize = 1;
pub const RANGED_ATTACK: usize = 2;

pub const HITINFO_NORMALSWING: u32 = 0x0000_0000;
pub const HITINFO_AFFECTS_VICTIM: u32 = 0x0000_0002;
pub const HITINFO_LEFTSWING: u32 = 0x0000_0004;
pub const HITINFO_UNK3: u32 = 0x0000_0008;
pub const HITINFO_MISS: u32 = 0x0000_0010;
pub const HITINFO_ABSORB: u32 = 0x0000_0020;
pub const HITINFO_RESIST: u32 = 0x0000_0040;
pub const HITINFO_CRITICALHIT: u32 = 0x0000_0080;
pub const HITINFO_GLANCING: u32 = 0x0000_4000;
pub const HITINFO_CRUSHING: u32 = 0x0000_8000;
pub const HITINFO_SWINGNOHITSOUND: u32 = 0x0008_0000;

pub const VICTIMSTATE_UNAFFECTED: u32 = 0;
pub const VICTIMSTATE_NORMAL: u32 = 1;
pub const VICTIMSTATE_DODGE: u32 = 2;
pub const VICTIMSTATE_PARRY: u32 = 3;
pub const VICTIMSTATE_BLOCKS: u32 = 5;
pub const VICTIMSTATE_EVADES: u32 = 6;
pub const VICTIMSTATE_IS_IMMUNE: u32 = 7;

const CREATURE_TYPE_TOTEM: u32 = 11;

/** @brief One applied aura modifier the melee formulas read (an entry of `GetAurasByType`). */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuraMod {
    pub spell: u32,
    pub aura_type: u32,
    pub misc: i32,
    pub amount: i32,
    /** @brief Family name and flags of the aura's spell (`GetSpellProto()`). */
    pub family: u32,
    pub family_flags: u64,
    /** @brief `GetSpellAffectMask(spell, effect)` (class script auras: which spells they change). */
    pub affect: u64,
}

impl AuraMod {
    /** @brief `Aura::isAffectedOnSpell` for auras without a spell mod: same family and an affected flag. */
    pub fn affects(&self, s: &crate::spell::SpellEntry) -> bool {
        s.spell_family_name == self.family && s.spell_family_flags & self.affect != 0
    }
}

/** @brief The aura types the melee formulas read. */
pub const MELEE_AURA_TYPES: [u32; 51] = [
    SPELL_AURA_MOD_PARRY_PERCENT,
    SPELL_AURA_MOD_DODGE_PERCENT,
    SPELL_AURA_MOD_BLOCK_PERCENT,
    SPELL_AURA_MOD_CRIT_PERCENT,
    SPELL_AURA_MOD_HIT_CHANCE,
    SPELL_AURA_MOD_TARGET_RESISTANCE,
    SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE,
    SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE,
    SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE,
    SPELL_AURA_MOD_ATTACKER_RANGED_CRIT_CHANCE,
    SPELL_AURA_MOD_IGNORE_TARGET_ARMOR,
    SPELL_AURA_MOD_BLOCK_DAMAGE_PERCENT,
    SPELL_AURA_MOD_DAMAGE_TAKEN,
    SPELL_AURA_MOD_DAMAGE_DONE_CREATURE,
    SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
    SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS,
    SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN,
    SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT,
    SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN,
    SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT,
    SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS,
    SPELL_AURA_MOD_RANGED_ATTACK_POWER_VERSUS,
    SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS,
    SPELL_AURA_MOD_DAMAGE_DONE_VERSUS,
    SPELL_AURA_MOD_CRIT_PERCENT_VERSUS,
    SPELL_AURA_MOD_CRIT_DAMAGE_BONUS_TAKEN,
    // Spell formulas (spell_damage).
    SPELL_AURA_MOD_DAMAGE_DONE,
    SPELL_AURA_MOD_DAMAGE_PERCENT_DONE,
    SPELL_AURA_MOD_SPELL_HIT_CHANCE,
    SPELL_AURA_MOD_SPELL_CRIT_CHANCE,
    SPELL_AURA_MOD_SPELL_CRIT_CHANCE_SCHOOL,
    SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE,
    SPELL_AURA_MOD_ATTACKER_SPELL_CRIT_CHANCE,
    SPELL_AURA_MOD_MECHANIC_RESISTANCE,
    SPELL_AURA_MOD_DEBUFF_RESISTANCE,
    SPELL_AURA_MOD_AOE_AVOIDANCE,
    SPELL_AURA_MOD_AOE_DAMAGE_PERCENT_TAKEN,
    SPELL_AURA_MOD_PERIODIC_DAMAGE_PERCENT_TAKEN,
    SPELL_AURA_MOD_HEALING,
    SPELL_AURA_MOD_HEALING_PCT,
    SPELL_AURA_MOD_HEALING_DONE,
    SPELL_AURA_MOD_HEALING_DONE_PERCENT,
    SPELL_AURA_MOD_CRIT_DAMAGE_BONUS_TAKEN,
    SPELL_AURA_MOD_FLAT_SPELL_DAMAGE_VERSUS,
    SPELL_AURA_MOD_SPELL_DAMAGE_OF_INTELLECT_PERCENT,
    SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT,
    SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT,
    SPELL_AURA_MOD_SPELL_HEALING_OF_ARMOR_PERCENT,
    // Class script overrides, and what they test (Planning Ahead dummy, Renew for Empowered Recovery).
    SPELL_AURA_OVERRIDE_CLASS_SCRIPTS,
    SPELL_AURA_DUMMY,
    SPELL_AURA_PERIODIC_HEAL,
];

/** @brief `MeleeHitOutcome`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /** @brief The victim is immune to the swing's school (C++ leaves `hitOutCome` at EVADE). */
    Immune,
    Evade,
    Miss,
    Dodge,
    Block,
    Parry,
    Glancing,
    Crit,
    Crushing,
    Normal,
}

/** @brief What the melee code needs to know about one side of a swing. */
#[derive(Clone, Debug, Default)]
pub struct Combatant {
    pub guid: u64,
    pub is_player: bool,
    pub is_pet: bool,
    pub is_totem: bool,
    pub level: u32,
    /** @brief `GetLevelForTarget` against the other side (world bosses: target level + diff); 0 = `level`. */
    pub level_for_target: u32,
    /** @brief Weapon skill per attack type (`GetWeaponSkillValue`; creatures: level x 5). */
    pub weapon_skill: [u32; 3],
    /** @brief `GetDefenseSkillValue` (creatures: level x 5). */
    pub defense_skill: u32,
    pub standing: bool,
    pub evading: bool,
    /** @brief Dead (spells are not resisted by the dead). */
    pub dead: bool,
    /** @brief `GetStat(STAT_INTELLECT)` and `GetStat(STAT_SPIRIT)` (spell power from stats). */
    pub intellect: f32,
    pub spirit: f32,
    /** @brief Casting or stunned: no dodge, parry or block. */
    pub cannot_defend: bool,
    /** @brief Player fields: crit, dodge, parry, block percentages. */
    pub crit_pct: [f32; 3],
    pub dodge_pct: f32,
    pub parry_pct: f32,
    pub block_pct: f32,
    /** @brief Player: can parry with a usable weapon; can block with an unbroken shield that blocks. */
    pub can_parry: bool,
    pub can_block: bool,
    pub shield_block_value: u32,
    pub has_offhand_weapon: bool,
    pub wand_user: bool,
    /** @brief Damage range per attack type (fields MIN/MAXDAMAGE etc.). */
    pub damage: [(f32, f32); 3],
    pub armor: i32,
    /** @brief Creature flags_extra bits: no parry, no block, no crush, always crush. */
    pub no_parry: bool,
    pub no_block: bool,
    pub no_crush: bool,
    pub always_crush: bool,
    /** @brief Melee damage school mask (creatures can hit with elements). */
    pub melee_school_mask: u32,
    /** @brief `GetCreatureType` (players: form or race). */
    pub creature_type: u32,
    /** @brief Attack time per attack type in ms (`GetAttackTime`). */
    pub attack_time: [u32; 3],
    /** @brief `GetModifierValue(UNIT_MOD_DAMAGE_*, TOTAL_PCT)` per attack type. */
    pub damage_total_pct: [f32; 3],
    /** @brief Resistances per school (`GetResistance`; school 0 is armor). */
    pub resistances: [i32; 7],
    /** @brief Schools this unit takes no damage from (template mask, damage and school immunities). */
    pub immune_school_mask: u32,
    /** @brief Applied modifiers of the [`MELEE_AURA_TYPES`]. */
    pub aura_mods: Vec<AuraMod>,
}

impl Combatant {
    /** @brief `GetSkillMaxForLevel(other side)`. */
    pub fn skill_max(&self) -> i32 {
        let level = if self.level_for_target != 0 { self.level_for_target } else { self.level };
        (level * 5) as i32
    }

    /** @brief `GetCreatureTypeMask`. */
    pub fn creature_type_mask(&self) -> u32 {
        if self.creature_type == 0 { 0 } else { 1 << (self.creature_type - 1) }
    }

    fn mods(&self, ty: u32) -> impl Iterator<Item = &AuraMod> {
        self.aura_mods.iter().filter(move |m| m.aura_type == ty)
    }

    /** @brief The applied modifiers of one aura type (`GetAurasByType`). */
    pub fn mods_of(&self, ty: u32) -> impl Iterator<Item = &AuraMod> {
        self.mods(ty)
    }

    /** @brief `GetTotalAuraModifierByMiscValue`. */
    pub fn mods_by_misc_value(&self, ty: u32, misc: i32) -> i32 {
        self.mods(ty).filter(|m| m.misc == misc).map(|m| m.amount).sum()
    }

    /** @brief `m_modMeleeHitChance` / `m_modRangedHitChance` (spell 22780 only adds to ranged). */
    pub fn mod_hit_chance(&self, att: usize) -> f32 {
        self.mods(SPELL_AURA_MOD_HIT_CHANCE)
            .filter(|m| att == RANGED_ATTACK || m.spell != 22780)
            .map(|m| m.amount as f32)
            .sum()
    }

    /** @brief `GetTotalAuraModifier`. */
    pub fn total(&self, ty: u32) -> i32 {
        // C++ leaves hidden trap detection (2836) out of every total.
        self.mods(ty).filter(|m| m.spell != 2836).map(|m| m.amount).sum()
    }

    /** @brief `GetTotalAuraModifierByMiscMask`. */
    pub fn total_by_misc(&self, ty: u32, mask: u32) -> i32 {
        if mask == 0 {
            return 0;
        }
        self.mods(ty).filter(|m| m.misc as u32 & mask != 0).map(|m| m.amount).sum()
    }

    /** @brief `GetTotalAuraMultiplier`. */
    pub fn multiplier(&self, ty: u32) -> f32 {
        self.mods(ty).fold(1.0, |acc, m| acc * ((100.0 + m.amount as f32) / 100.0))
    }

    /** @brief `GetTotalAuraMultiplierByMiscMask`. */
    pub fn multiplier_by_misc(&self, ty: u32, mask: u32) -> f32 {
        if mask == 0 {
            return 1.0;
        }
        self.mods(ty)
            .filter(|m| m.misc as u32 & mask != 0)
            .fold(1.0, |acc, m| acc * ((100.0 + m.amount as f32) / 100.0))
    }
}

/**
 * @brief `MeleeDamageBonusDone` for a white swing (no spell, first damage, one stack): flat damage versus the
 * victim's creature type and attack power bonuses scaled by attack time, times the weapon's total percent,
 * then the percent-versus-creature-type multiplier. Hunter pet happiness is not handled yet (no pets).
 */
pub fn bonus_done(a: &Combatant, v: &Combatant, damage: u32, att: usize) -> u32 {
    if damage == 0 {
        return damage;
    }
    let type_mask = v.creature_type_mask();
    let done_flat = a.total_by_misc(SPELL_AURA_MOD_DAMAGE_DONE_CREATURE, type_mask);
    let ap_bonus = if att == RANGED_ATTACK {
        v.total(SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS)
            + a.total_by_misc(SPELL_AURA_MOD_RANGED_ATTACK_POWER_VERSUS, type_mask)
    } else {
        v.total(SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS)
            + a.total_by_misc(SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS, type_mask)
    };
    let done_pct = a.multiplier_by_misc(SPELL_AURA_MOD_DAMAGE_DONE_VERSUS, type_mask);
    let mut done_total = 0.0f32;
    if ap_bonus != 0 || done_flat != 0 {
        let ap_multiplier = a.attack_time[att] as f32 / 1000.0;
        done_total += (ap_bonus as f32 / 14.0 * ap_multiplier) as i32 as f32;
        done_total += done_flat as f32;
        done_total *= a.damage_total_pct[att];
    }
    let tmp = (damage as i32 as f32 + done_total) * done_pct;
    if tmp > 0.0 { tmp as u32 } else { 0 }
}

/**
 * @brief `MeleeDamageBonusTaken` for a white swing: flat melee/ranged and school taken modifiers (magic melee
 * is not reduced below half), then the percent multipliers by school and by attack kind.
 */
pub fn bonus_taken(v: &Combatant, a: &Combatant, damage: u32, att: usize) -> u32 {
    if damage == 0 {
        return damage;
    }
    let school = a.melee_school_mask;
    let mut taken_flat = if att == RANGED_ATTACK {
        v.total(SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN)
    } else {
        v.total(SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN)
    };
    let school_mod = v.total_by_misc(SPELL_AURA_MOD_DAMAGE_TAKEN, school);
    if school & 1 != 0 || school_mod >= 0 || school_mod.unsigned_abs() <= damage / 2 {
        taken_flat += school_mod;
    } else {
        taken_flat += -((damage as i32) / 2);
    }
    let mut pct = v.multiplier_by_misc(SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, school);
    pct *= if att == RANGED_ATTACK {
        v.multiplier(SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT)
    } else {
        v.multiplier(SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT)
    };
    let tmp = (damage as i32 as f32 + taken_flat as f32) * pct;
    if tmp > 0.0 { tmp as u32 } else { 0 }
}

/** @brief `MeleeMissChanceCalc` (no spell in progress). */
pub fn miss_chance(a: &Combatant, v: &Combatant, att: usize) -> f32 {
    if !v.standing {
        return 0.0;
    }
    let mut miss = 5.0f32;
    if a.has_offhand_weapon && att != RANGED_ATTACK {
        miss += 19.0;
    }
    let skill_diff = a.weapon_skill[att] as i32 - v.defense_skill as i32;
    miss -= if v.is_player { skill_diff as f32 * 0.04 } else { skill_diff as f32 * 0.2 };
    let level_mult = if !v.is_player && v.level < 10 { v.level as f32 / 10.0 } else { 1.0 };
    miss *= level_mult;
    miss -= a.mod_hit_chance(att);
    miss -= v.total(if att == RANGED_ATTACK {
        SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE
    } else {
        SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE
    }) as f32;
    miss.clamp(0.0, 60.0)
}

/** @brief `GetUnitCriticalChance`. */
pub fn crit_chance(a: &Combatant, v: &Combatant, att: usize) -> f32 {
    let mut crit = if a.is_player { a.crit_pct[att.min(2)] } else { 5.0 + a.total(SPELL_AURA_MOD_CRIT_PERCENT) as f32 };
    crit += v.total(if att == RANGED_ATTACK {
        SPELL_AURA_MOD_ATTACKER_RANGED_CRIT_CHANCE
    } else {
        SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE
    }) as f32;
    let skill = a.weapon_skill[att] as i32;
    let skill_diff = skill - v.defense_skill as i32;
    let min_skill = a.skill_max().min(skill);
    let capped = min_skill - v.defense_skill as i32;
    crit += if v.is_player || skill_diff > 0 { skill_diff as f32 * 0.04 } else { capped as f32 * 0.2 };
    crit.max(0.0)
}

/** @brief `GetUnitDodgeChance`. */
pub fn dodge_chance(v: &Combatant) -> f32 {
    if v.cannot_defend {
        return 0.0;
    }
    if v.is_player {
        return v.dodge_pct;
    }
    if v.is_totem {
        return 0.0;
    }
    (5.0 + v.total(SPELL_AURA_MOD_DODGE_PERCENT) as f32).max(0.0)
}

/** @brief `GetUnitParryChance`. */
pub fn parry_chance(v: &Combatant) -> f32 {
    if v.cannot_defend {
        return 0.0;
    }
    let chance = if v.is_player {
        if v.can_parry { v.parry_pct } else { 0.0 }
    } else if v.creature_type == CREATURE_TYPE_TOTEM {
        // Parry asks the creature type; dodge and block ask `IsTotem`.
        0.0
    } else {
        5.0 + v.total(SPELL_AURA_MOD_PARRY_PERCENT) as f32
    };
    chance.max(0.0)
}

/** @brief `GetUnitBlockChance`. */
pub fn block_chance(v: &Combatant) -> f32 {
    if v.cannot_defend {
        return 0.0;
    }
    if v.is_player {
        return if v.can_block { v.block_pct } else { 0.0 };
    }
    if v.is_totem {
        return 0.0;
    }
    (5.0 + v.total(SPELL_AURA_MOD_BLOCK_PERCENT) as f32).max(0.0)
}

/** @brief `RollMeleeOutcomeAgainst` for a white swing with a given table roll (0..9999). */
pub fn roll_outcome(a: &Combatant, v: &Combatant, att: usize, from_behind: bool, roll: i32) -> Outcome {
    if !v.is_player && v.evading {
        return Outcome::Evade;
    }
    let crit = (crit_chance(a, v, att) * 100.0) as i32;
    let miss = (miss_chance(a, v, att) * 100.0) as i32;
    let mut dodge = (dodge_chance(v) * 100.0) as i32;
    let mut parry = (parry_chance(v) * 100.0) as i32;
    let mut block = (block_chance(v) * 100.0) as i32;

    let attacker_max = a.skill_max();
    let victim_max = v.skill_max();
    let mut weapon_skill = a.weapon_skill[att] as i32;
    let defense = v.defense_skill as i32;
    let skill_diff = weapon_skill - victim_max;
    let capped = attacker_max.min(weapon_skill) - victim_max;
    let block_bonus = if v.is_player { 4 * skill_diff } else { 10 * skill_diff };
    let dodge_bonus = if v.is_player { 4 * skill_diff } else { 10 * skill_diff };
    let parry_bonus = if v.is_player {
        4 * skill_diff
    } else if capped < -10 {
        60 * capped
    } else {
        20 * capped
    };
    let mut sum = 0i32;
    if miss > 0 && roll < {
        sum += miss;
        sum
    } {
        return Outcome::Miss;
    }
    if v.is_player && (crit > 0 || !a.is_player) && !v.standing {
        return Outcome::Crit;
    }
    if !v.is_player || !from_behind {
        dodge -= dodge_bonus;
        if !v.is_player && v.level < 10 {
            dodge = (dodge as f32 * (v.level as f32 / 10.0)) as i32;
        }
        if dodge > 0 && roll < {
            sum += dodge;
            sum
        } {
            return Outcome::Dodge;
        }
    }
    if !from_behind && parry > 0 && (v.is_player || !v.no_parry) {
        parry -= parry_bonus;
        if !v.is_player && v.level < 10 {
            parry = (parry as f32 * (v.level as f32 / 10.0)) as i32;
        }
        if parry > 0 && roll < {
            sum += parry;
            sum
        } {
            return Outcome::Parry;
        }
    }
    if att != RANGED_ATTACK && (a.is_player || a.is_pet) && !v.is_player && !v.is_pet && !v.is_totem {
        if weapon_skill > attacker_max {
            weapon_skill = attacker_max;
        }
        let tmp = ((10 + (defense - weapon_skill) * 2) * 100).clamp(0, 4000);
        if roll < {
            sum += tmp;
            sum
        } {
            return Outcome::Glancing;
        }
    }
    if !from_behind
        && block > 0
        && (v.is_player || !v.no_block)
        && !(!a.is_player && a.melee_school_mask != 1)
    {
        block -= block_bonus;
        if !v.is_player && block > 500 {
            block = 500;
        }
        if !v.is_player && v.level < 10 {
            block = (block as f32 * (v.level as f32 / 10.0)) as i32;
        }
        if block > 0 && roll < {
            sum += block;
            sum
        } {
            return Outcome::Block;
        }
    }
    if crit > 0 && roll < {
        sum += crit;
        sum
    } {
        return Outcome::Crit;
    }
    if !a.is_player && !a.is_pet && !a.no_crush {
        if a.always_crush {
            return Outcome::Crushing;
        }
        let mut tmp = defense.min(victim_max);
        tmp = attacker_max - tmp;
        if tmp >= 15 {
            tmp = tmp * 200 - 1500;
            if roll < {
                sum += tmp;
                sum
            } {
                return Outcome::Crushing;
            }
        }
    }
    Outcome::Normal
}

/** @brief `CalcArmorReducedDamage`. */
pub fn armor_reduced(a: &Combatant, v: &Combatant, damage: u32) -> u32 {
    let mut armor = v.armor as f32;
    armor += a.total_by_misc(SPELL_AURA_MOD_TARGET_RESISTANCE, 1) as f32;
    armor *= ((100.0 - a.total(SPELL_AURA_MOD_IGNORE_TARGET_ARMOR) as f32) / 100.0).max(0.0);
    if armor < 0.0 {
        armor = 0.0;
    }
    let mut t = 0.1 * armor / (8.5 * a.level as f32 + 40.0);
    t /= 1.0 + t;
    t = t.clamp(0.0, 0.75);
    let d = (damage as f32 - damage as f32 * t).round() as u32;
    d.max(1)
}

/** @brief `resistValues`: resist100, 75, 50, 25, 0 and the resist chance (percent) per 10 resistance. */
const RESIST_VALUES: [[u32; 6]; 31] = [
    [0, 0, 0, 0, 100, 0],
    [0, 0, 2, 6, 92, 3],
    [0, 1, 4, 12, 84, 5],
    [0, 1, 5, 18, 76, 8],
    [0, 1, 7, 23, 69, 10],
    [0, 2, 9, 28, 61, 13],
    [0, 2, 11, 33, 54, 15],
    [0, 2, 13, 37, 37, 18],
    [0, 3, 15, 41, 41, 20],
    [1, 3, 17, 46, 36, 23],
    [1, 4, 19, 47, 29, 25],
    [1, 5, 21, 48, 24, 28],
    [1, 6, 24, 49, 20, 30],
    [1, 8, 28, 47, 17, 33],
    [1, 9, 33, 43, 14, 35],
    [1, 11, 37, 39, 12, 38],
    [1, 13, 41, 35, 10, 40],
    [1, 16, 45, 30, 8, 43],
    [1, 18, 48, 26, 7, 45],
    [2, 20, 48, 24, 6, 48],
    [4, 23, 48, 21, 4, 50],
    [5, 25, 47, 19, 3, 53],
    [7, 28, 45, 17, 2, 55],
    [9, 31, 43, 16, 2, 58],
    [11, 34, 40, 14, 1, 60],
    [13, 37, 37, 12, 1, 62],
    [15, 41, 33, 10, 1, 65],
    [18, 44, 29, 8, 1, 68],
    [20, 48, 25, 7, 1, 70],
    [23, 51, 20, 5, 1, 73],
    [25, 55, 16, 3, 1, 75],
];

/**
 * @brief `GetSpellResistChance`: the victim's resistance of the first school (armor for
 * physical) plus the attacker's target-resistance auras, as a 0..0.75 chance; negative totals (when the base
 * is negative) become a vulnerability fraction. Holy is never resisted. `innate`: level-based resists of
 * creatures (damage resists yes, binary hit chance no).
 */
pub fn spell_resist_chance(a: &Combatant, v: &Combatant, school_mask: u32, innate: bool) -> f32 {
    let school = (0..7).find(|i| school_mask & (1 << i) != 0).unwrap_or(0);
    let base = v.resistances[school] as f32;
    let own = a.total_by_misc(SPELL_AURA_MOD_TARGET_RESISTANCE, school_mask) as f32;
    let mut r = base + own;
    if r < 0.0 && base >= 0.0 {
        r = 0.0;
    }
    if r < 0.0 {
        let skill = (a.skill_max() as u16).max(100) as f32;
        r = (r / skill) * 100.0;
        return r * 0.01;
    }
    if school_mask & 0x2 != 0 {
        return 0.0;
    }
    let level = a.level;
    if innate && !v.is_player {
        let lft = |c: &Combatant| if c.level_for_target != 0 { c.level_for_target } else { c.level };
        let diff = lft(v) as i32 - lft(a) as i32;
        r += ((8.0 * diff as f32) * level as f32 / 63.0) as i32 as f32;
    }
    r *= 0.15f32 / level as f32;
    r.clamp(0.0, 0.75)
}

/** @brief `RollMagicResistanceMultiplierOutcomeAgainst` for direct damage: 0, 0.25, 0.5 or 0.75 (one draw). */
pub fn roll_resist_multiplier(chance: f32, rng: &mut MtRand) -> f32 {
    if chance < 0.0 {
        return chance;
    }
    let chance = chance * 100.0;
    let i = (1..31).find(|&i| RESIST_VALUES[i][5] as f32 >= chance).expect("chance at most 75");
    let (prev, next) = (&RESIST_VALUES[i - 1], &RESIST_VALUES[i]);
    let coeff = (chance - prev[5] as f32) / (next[5] - prev[5]) as f32;
    let lerp = |k: usize| prev[k] as i32 as f32 + (next[k] as i32 - prev[k] as i32) as f32 * coeff;
    let (r100, r75, r50, r25) = (lerp(0), lerp(1), lerp(2), lerp(3));
    let ran = rng.urand(0, 99) as f32;
    if ran < r100 + r75 {
        0.75
    } else if ran < r100 + r75 + r50 {
        0.5
    } else if ran < r100 + r75 + r50 + r25 {
        0.25
    } else {
        0.0
    }
}

/** @brief The result of one swing (`CalcDamageInfo` as sent). */
#[derive(Clone, Debug, PartialEq)]
pub struct SwingResult {
    pub hit_info: u32,
    pub outcome: Outcome,
    pub damage: u32,
    pub school_mask: u32,
    pub target_state: u32,
    pub blocked: u32,
    /** @brief Resisted part (negative: vulnerability bonus). */
    pub resist: i32,
    /** @brief Soaked by the victim's absorb shields (filled in by the caller, which owns the victim's auras). */
    pub absorb: u32,
    /** @brief `cleanDamage`: damage the victim did not take (armor, avoidance, block, glancing); rage uses it. */
    pub clean_damage: u32,
}

/** @brief `CalculateMeleeDamage` for a white swing with one weapon damage. */
pub fn calculate(a: &Combatant, v: &Combatant, att: usize, from_behind: bool, rng: &mut MtRand) -> SwingResult {
    let mut hit_info = match att {
        OFF_ATTACK => HITINFO_LEFTSWING | HITINFO_AFFECTS_VICTIM,
        RANGED_ATTACK => HITINFO_UNK3,
        _ => HITINFO_NORMALSWING | HITINFO_AFFECTS_VICTIM,
    };
    let school_mask = if a.is_player { 1 } else { a.melee_school_mask.max(1) };
    if v.immune_school_mask & school_mask != 0 {
        // No damage roll and no table roll: the swing ends before both.
        return SwingResult {
            hit_info: hit_info & !HITINFO_AFFECTS_VICTIM,
            outcome: Outcome::Immune,
            damage: 0,
            school_mask,
            target_state: VICTIMSTATE_IS_IMMUNE,
            blocked: 0,
            resist: 0,
            absorb: 0,
            clean_damage: 0,
        };
    }
    // CalculateDamage
    let (mut lo, mut hi) = a.damage[att];
    lo = lo.max(0.0);
    hi = hi.max(0.0);
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if hi == 0.0 {
        hi = 5.0;
    }
    let mut damage = rng.urand(lo as u32, hi as u32);
    damage = bonus_done(a, v, damage, att);
    damage = bonus_taken(v, a, damage, att);
    let mut clean = 0u32;
    if school_mask == 1 {
        let before = damage;
        damage = armor_reduced(a, v, damage);
        clean = before.wrapping_sub(damage);
    }
    let roll = rng.urand(0, 9999) as i32;
    let mut outcome = roll_outcome(a, v, att, from_behind, roll);
    if att == RANGED_ATTACK {
        if outcome == Outcome::Parry {
            outcome = Outcome::Normal;
        }
        if outcome == Outcome::Dodge {
            outcome = Outcome::Miss;
        }
    }
    let mut state = VICTIMSTATE_NORMAL;
    let mut blocked = 0;
    match outcome {
        Outcome::Immune => unreachable!("the roll never gives immune"),
        Outcome::Evade => {
            return SwingResult {
                hit_info: hit_info | HITINFO_MISS | HITINFO_SWINGNOHITSOUND,
                outcome,
                damage: 0,
                school_mask,
                target_state: VICTIMSTATE_EVADES,
                blocked: 0,
                resist: 0,
                absorb: 0,
                clean_damage: 0,
            };
        }
        Outcome::Miss => {
            hit_info |= HITINFO_MISS;
            state = VICTIMSTATE_UNAFFECTED;
            damage = 0;
            clean = 0;
        }
        Outcome::Normal => {}
        Outcome::Crit => {
            hit_info |= HITINFO_CRITICALHIT;
            let mut m = a.total_by_misc(SPELL_AURA_MOD_CRIT_PERCENT_VERSUS, v.creature_type_mask());
            m = (m as f32 * v.multiplier(SPELL_AURA_MOD_CRIT_DAMAGE_BONUS_TAKEN)) as i32;
            damage = (damage as f32 * ((200.0 + m as f32) / 100.0)) as u32;
        }
        Outcome::Parry => {
            state = VICTIMSTATE_PARRY;
            clean = clean.wrapping_add(damage);
            damage = 0;
        }
        Outcome::Dodge => {
            state = VICTIMSTATE_DODGE;
            clean = clean.wrapping_add(damage);
            damage = 0;
        }
        Outcome::Block => {
            let reduction = (damage * v.total(SPELL_AURA_MOD_BLOCK_DAMAGE_PERCENT).unsigned_abs() / 100).min(damage);
            damage -= reduction;
            blocked = v.shield_block_value;
            if blocked >= damage {
                state = VICTIMSTATE_BLOCKS;
                blocked = damage;
            }
            damage -= blocked;
            clean = clean.wrapping_add(blocked);
        }
        Outcome::Glancing => {
            hit_info |= HITINFO_GLANCING;
            let skill = a.weapon_skill[att] as i32;
            let diff = v.defense_skill as i32 - skill;
            let extra = (skill - a.skill_max()).max(0);
            let mut low = 1.3 - 0.05 * diff as f32 - 0.03 * extra as f32;
            let mut high = 1.2 - 0.03 * diff as f32 - 0.01 * extra as f32;
            let (mut low_cap, high_cap) = (0.91f32, 0.99f32);
            if a.wand_user {
                low -= 0.7;
                high -= 0.3;
                low_cap = 0.6;
            }
            low = low.max(0.01).min(low_cap);
            high = high.max(0.2).min(high_cap);
            let reduce = rng.frand(low, high);
            clean = clean.wrapping_add(((1.0 - reduce) * damage as f32) as u32);
            damage = (reduce * damage as f32) as u32;
        }
        Outcome::Crushing => {
            hit_info |= HITINFO_CRUSHING;
            damage += damage / 2;
        }
    }
    // CalculateDamageAbsorbAndResist (absorb auras need runtime casts; none yet).
    let mut resist = 0i32;
    if damage as i32 > 0 {
        let can_resist = school_mask & 1 == 0;
        let chance = spell_resist_chance(a, v, school_mask, true);
        if can_resist || chance < 0.0 {
            let multiplier = roll_resist_multiplier(chance, rng);
            resist = (damage as i64 as f32 * multiplier) as i32;
        }
        if resist < 0 {
            damage += resist.unsigned_abs();
        }
        let malus = if resist > 0 { resist as u32 } else { 0 };
        damage = damage.saturating_sub(malus);
        if resist != 0 {
            hit_info |= HITINFO_RESIST;
        }
    } else {
        damage = 0;
    }
    if damage == 0 && hit_info & (HITINFO_MISS | HITINFO_ABSORB) != 0 {
        hit_info &= !HITINFO_AFFECTS_VICTIM;
    }
    SwingResult { hit_info, outcome, damage, school_mask, target_state: state, blocked, resist, absorb: 0, clean_damage: clean }
}

impl SwingResult {
    /** @brief Takes an absorbed amount off the damage (the absorb part of `CalculateDamageAbsorbAndResist`, which
     * C++ runs inside `CalculateMeleeDamage`): HITINFO_ABSORB, and a swing that did nothing no longer affects
     * the victim. */
    pub fn apply_absorb(&mut self, absorbed: u32) {
        if absorbed == 0 {
            return;
        }
        self.damage = self.damage.saturating_sub(absorbed);
        self.absorb = absorbed;
        self.hit_info |= HITINFO_ABSORB;
        if self.damage == 0 {
            self.hit_info &= !HITINFO_AFFECTS_VICTIM;
        }
    }
}

/** @brief Appends a packed GUID (mask byte, then the non-zero bytes). */
pub fn write_packed_guid(out: &mut Vec<u8>, guid: u64) {
    let pos = out.len();
    out.push(0);
    for i in 0..8 {
        let b = (guid >> (i * 8)) as u8;
        if b != 0 {
            out[pos] |= 1 << i;
            out.push(b);
        }
    }
}

/** @brief SMSG_ATTACKERSTATEUPDATE payload for a one-damage swing. */
pub fn attacker_state_update(attacker: u64, victim: u64, r: &SwingResult) -> Vec<u8> {
    let mut b = Vec::with_capacity(64);
    b.extend_from_slice(&r.hit_info.to_le_bytes());
    write_packed_guid(&mut b, attacker);
    write_packed_guid(&mut b, victim);
    b.extend_from_slice(&r.damage.to_le_bytes());
    b.push(1);
    let school = r.school_mask.trailing_zeros();
    b.extend_from_slice(&school.to_le_bytes());
    let coeff: f32 = if r.damage != 0 { 1.0 } else { 0.0 };
    b.extend_from_slice(&coeff.to_le_bytes());
    b.extend_from_slice(&r.damage.to_le_bytes());
    b.extend_from_slice(&r.absorb.to_le_bytes());
    b.extend_from_slice(&r.resist.to_le_bytes());
    b.extend_from_slice(&r.target_state.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes()); // spell id
    b.extend_from_slice(&r.blocked.to_le_bytes());
    b
}

/** @brief The applied modifiers of the [`MELEE_AURA_TYPES`] of a unit, in holder order. */
pub fn aura_mods(auras: &crate::aura::UnitAuras, data: &crate::aura::AuraData) -> Vec<AuraMod> {
    auras
        .holders
        .iter()
        .flat_map(|h| h.auras.iter().enumerate().filter_map(move |(i, a)| a.as_ref().map(|a| (h, i, a))))
        .filter(|(_, _, a)| MELEE_AURA_TYPES.contains(&a.aura_type))
        .map(|(h, i, a)| {
            let s = data.spells.get(h.spell);
            AuraMod {
                spell: h.spell,
                aura_type: a.aura_type,
                misc: a.misc,
                amount: a.amount,
                family: s.map_or(0, |s| s.spell_family_name),
                family_flags: s.map_or(0, |s| s.spell_family_flags),
                affect: s.map_or(0, |s| data.rules.affect_mask(s, i)),
            }
        })
        .collect()
}

/**
 * @brief Schools a white swing cannot damage (`IsImmuneToDamage` without a spell): every damage immunity, and
 * school immunities from positive spells (C++ compares the immunity spell's positivity with "no spell").
 */
pub fn immune_school_mask(auras: &crate::aura::UnitAuras) -> u32 {
    let mut mask = 0;
    for h in &auras.holders {
        for a in h.auras.iter().flatten() {
            if a.aura_type == SPELL_AURA_DAMAGE_IMMUNITY || (a.aura_type == SPELL_AURA_SCHOOL_IMMUNITY && h.is_positive()) {
                mask |= a.misc as u32;
            }
        }
    }
    mask
}
