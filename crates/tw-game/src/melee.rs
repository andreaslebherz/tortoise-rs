/*!
 * @brief White melee swings as `Unit::CalculateMeleeDamage` computes them: weapon damage roll, armor reduction,
 * the attack table (`RollMeleeOutcomeAgainst`: miss, dodge, parry, glancing, block, crit, crushing) with its
 * chance inputs (`MeleeMissChanceCalc`, `GetUnitCriticalChance`, dodge/parry/block chances), and the
 * SMSG_ATTACKERSTATEUPDATE payload. Random draws happen in the C++ order: damage `urand` per weapon damage,
 * then one `urand(0, 9999)` table roll, then the glancing `frand`.
 *
 * Combatants are snapshots (fields plus a few aura totals), so the functions are pure and testable.
 * Damage-done/taken aura bonuses beyond what the damage fields already carry are not applied yet.
 */

use tw_common::rng::MtRand;

pub const BASE_ATTACK: usize = 0;
pub const OFF_ATTACK: usize = 1;
pub const RANGED_ATTACK: usize = 2;

pub const HITINFO_NORMALSWING: u32 = 0x0000_0000;
pub const HITINFO_AFFECTS_VICTIM: u32 = 0x0000_0002;
pub const HITINFO_LEFTSWING: u32 = 0x0000_0004;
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

/** @brief `MeleeHitOutcome`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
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
    /** @brief Weapon skill per attack type (`GetWeaponSkillValue`; creatures: level x 5). */
    pub weapon_skill: [u32; 3],
    /** @brief `GetDefenseSkillValue` (creatures: level x 5). */
    pub defense_skill: u32,
    pub standing: bool,
    pub evading: bool,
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
    /** @brief Aura totals the formulas read. */
    pub mod_melee_hit: f32,
    pub aura_crit_pct: i32,
    pub aura_dodge_pct: i32,
    pub aura_parry_pct: i32,
    pub aura_block_pct: i32,
    pub attacker_melee_hit_mod: i32,
    pub attacker_melee_crit_mod: i32,
    pub target_resistance_normal: i32,
    pub ignore_target_armor: i32,
    pub block_damage_pct: i32,
    /** @brief Creature flags_extra bits: no parry, no block, no crush, always crush. */
    pub no_parry: bool,
    pub no_block: bool,
    pub no_crush: bool,
    pub always_crush: bool,
    /** @brief Melee damage school mask (creatures can hit with elements). */
    pub melee_school_mask: u32,
}

impl Combatant {
    fn skill_max(&self) -> i32 {
        (self.level * 5) as i32
    }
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
    miss -= a.mod_melee_hit;
    miss -= v.attacker_melee_hit_mod as f32;
    miss.clamp(0.0, 60.0)
}

/** @brief `GetUnitCriticalChance`. */
pub fn crit_chance(a: &Combatant, v: &Combatant, att: usize) -> f32 {
    let mut crit = if a.is_player { a.crit_pct[att.min(2)] } else { 5.0 + a.aura_crit_pct as f32 };
    crit += v.attacker_melee_crit_mod as f32;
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
    (5.0 + v.aura_dodge_pct as f32).max(0.0)
}

/** @brief `GetUnitParryChance`. */
pub fn parry_chance(v: &Combatant) -> f32 {
    if v.cannot_defend {
        return 0.0;
    }
    let chance = if v.is_player {
        if v.can_parry { v.parry_pct } else { 0.0 }
    } else if v.is_totem {
        0.0
    } else {
        5.0 + v.aura_parry_pct as f32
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
    (5.0 + v.aura_block_pct as f32).max(0.0)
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
    armor += a.target_resistance_normal as f32;
    armor *= ((100.0 - a.ignore_target_armor as f32) / 100.0).max(0.0);
    if armor < 0.0 {
        armor = 0.0;
    }
    let mut t = 0.1 * armor / (8.5 * a.level as f32 + 40.0);
    t /= 1.0 + t;
    t = t.clamp(0.0, 0.75);
    let d = (damage as f32 - damage as f32 * t).round() as u32;
    d.max(1)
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
}

/** @brief `CalculateMeleeDamage` for a white swing with one weapon damage. */
pub fn calculate(a: &Combatant, v: &Combatant, att: usize, from_behind: bool, rng: &mut MtRand) -> SwingResult {
    let mut hit_info = (if att == OFF_ATTACK { HITINFO_LEFTSWING } else { HITINFO_NORMALSWING }) | HITINFO_AFFECTS_VICTIM;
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
    let school_mask = if a.is_player { 1 } else { a.melee_school_mask.max(1) };
    if school_mask == 1 {
        damage = armor_reduced(a, v, damage);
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
        Outcome::Evade => {
            return SwingResult {
                hit_info: hit_info | HITINFO_MISS | HITINFO_SWINGNOHITSOUND,
                outcome,
                damage: 0,
                school_mask,
                target_state: VICTIMSTATE_EVADES,
                blocked: 0,
            };
        }
        Outcome::Miss => {
            hit_info |= HITINFO_MISS;
            state = VICTIMSTATE_UNAFFECTED;
            damage = 0;
        }
        Outcome::Normal => {}
        Outcome::Crit => {
            hit_info |= HITINFO_CRITICALHIT;
            damage = (damage as f32 * (200.0f32 / 100.0)) as u32;
        }
        Outcome::Parry => {
            state = VICTIMSTATE_PARRY;
            damage = 0;
        }
        Outcome::Dodge => {
            state = VICTIMSTATE_DODGE;
            damage = 0;
        }
        Outcome::Block => {
            let reduction = (damage * v.block_damage_pct.unsigned_abs() / 100).min(damage);
            damage -= reduction;
            blocked = v.shield_block_value;
            if blocked >= damage {
                state = VICTIMSTATE_BLOCKS;
                blocked = damage;
            }
            damage -= blocked;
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
            damage = (reduce * damage as f32) as u32;
        }
        Outcome::Crushing => {
            hit_info |= HITINFO_CRUSHING;
            damage += damage / 2;
        }
    }
    if damage == 0 && hit_info & (HITINFO_MISS | HITINFO_ABSORB) != 0 {
        hit_info &= !HITINFO_AFFECTS_VICTIM;
    }
    SwingResult { hit_info, outcome, damage, school_mask, target_state: state, blocked }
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
    b.extend_from_slice(&0u32.to_le_bytes()); // absorb
    b.extend_from_slice(&0i32.to_le_bytes()); // resist
    b.extend_from_slice(&r.target_state.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes()); // spell id
    b.extend_from_slice(&r.blocked.to_le_bytes());
    b
}
