/*!
 * @brief Cast data and the cost/time formulas of a cast (spell pipeline slice S1): SpellCastTimes,
 * SpellRange and SpellRadius DBC, `SpellEntry::GetCastTime`, `Spell::CalculatePowerCost` and the spell rank
 * both use (`GetSpellRank`). Spell modifiers come in as a callback, so the functions stay pure.
 */

use std::collections::HashMap;
use std::path::Path;

use crate::data::open_dbc;
use crate::defines::attr::*;
use crate::defines::attr_ex::SPELL_ATTR_EX_DRAIN_ALL_POWER;
use crate::spell::SpellEntry;

pub const POWER_MANA: u32 = 0;
pub const POWER_RAGE: u32 = 1;
pub const POWER_FOCUS: u32 = 2;
pub const POWER_ENERGY: u32 = 3;
pub const POWER_HAPPINESS: u32 = 4;
/** @brief `POWER_HEALTH` (uint32(-2)). */
pub const POWER_HEALTH: u32 = 0xFFFF_FFFE;

pub const SPELLMOD_CASTING_TIME: u32 = 10;
pub const SPELLMOD_COST: u32 = 14;

/** @brief Per-spell DBC tables of the cast pipeline. */
#[derive(Clone, Debug, Default)]
pub struct CastData {
    /** @brief SpellCastTimes.dbc: id -> (base, per level, minimum). */
    pub cast_times: HashMap<u32, [i32; 3]>,
    /** @brief SpellRange.dbc: id -> (min, max). */
    pub ranges: HashMap<u32, (f32, f32)>,
    /** @brief SpellRadius.dbc: id -> radius. */
    pub radii: HashMap<u32, f32>,
}

impl CastData {
    /** @brief Loads the three DBC files. */
    pub fn load(dbc_dir: &Path) -> Result<Self, String> {
        let t = open_dbc(dbc_dir, "SpellCastTimes.dbc")?;
        let cast_times = (0..t.len()).map(|r| (t.u32(r, 0), [t.u32(r, 1) as i32, t.u32(r, 2) as i32, t.u32(r, 3) as i32])).collect();
        let g = open_dbc(dbc_dir, "SpellRange.dbc")?;
        let ranges = (0..g.len()).map(|r| (g.u32(r, 0), (g.f32(r, 1), g.f32(r, 2)))).collect();
        let d = open_dbc(dbc_dir, "SpellRadius.dbc")?;
        let radii = (0..d.len()).map(|r| (d.u32(r, 0), d.f32(r, 1))).collect();
        Ok(Self { cast_times, ranges, radii })
    }

    /** @brief `GetSpellMinRange` / `GetSpellMaxRange` of a spell (0 when the index is unknown). */
    pub fn range(&self, s: &SpellEntry) -> (f32, f32) {
        self.ranges.get(&s.range_index).copied().unwrap_or((0.0, 0.0))
    }
}

/**
 * @brief `GetSpellRank`: players use the value of the spell's skill line (or 0 without one), other units
 * their level; both capped at the spell's max level x 5.
 */
pub fn spell_rank(s: &SpellEntry, is_player: bool, level: u32, skill_value: Option<u32>) -> u32 {
    let rank = if is_player {
        match skill_value {
            Some(v) => v,
            None => return 0,
        }
    } else {
        level
    };
    if s.max_level > 0 && rank >= s.max_level * 5 { s.max_level * 5 } else { rank }
}

/** @brief Caster state the cast time needs. */
#[derive(Clone, Copy, Debug)]
pub struct CastTimeInputs {
    pub spell_rank: u32,
    /** @brief UNIT_MOD_CAST_SPEED. */
    pub cast_speed: f32,
    /** @brief `m_modAttackSpeedPct[RANGED_ATTACK]`. */
    pub ranged_speed_pct: f32,
    /** @brief The spell is a ranged attack (`IsRangedSpell`) and not an auto repeat. */
    pub ranged_spell: bool,
    pub auto_repeat: bool,
}

/**
 * @brief `SpellEntry::GetCastTime` for a cast of `s` (no trade or triggered exceptions): base plus per-level
 * part, at least the minimum, the casting-time modifier (only when non-zero), haste for spells, ranged
 * attack speed for ranged abilities, +500 ms for ranged attributes.
 */
pub fn cast_time(data: &CastData, s: &SpellEntry, i: &CastTimeInputs, spell_mod: &mut dyn FnMut(u32, &mut i32)) -> u32 {
    let Some(&[base, per_level, minimum]) = data.cast_times.get(&s.casting_time_index) else { return 0 };
    let mut t = base + per_level * (i.spell_rank as i32 / 5 - s.base_level as i32);
    t = t.max(minimum);
    if t != 0 {
        spell_mod(SPELLMOD_CASTING_TIME, &mut t);
    }
    if s.attributes & (SPELL_ATTR_IS_ABILITY | SPELL_ATTR_TRADESPELL) == 0 {
        t = (t as f32 * i.cast_speed) as i32;
    } else if i.ranged_spell && !i.auto_repeat {
        t = (t as f32 * i.ranged_speed_pct) as i32;
    }
    if s.attributes & SPELL_ATTR_RANGED != 0 && !i.auto_repeat {
        t += 500;
    }
    t.max(0) as u32
}

/** @brief Caster state the power cost needs. */
#[derive(Clone, Copy, Debug, Default)]
pub struct PowerInputs {
    pub level: u32,
    pub spell_rank: u32,
    pub health: u32,
    pub create_health: u32,
    pub create_mana: u32,
    /** @brief Current and max power per power type (mana, rage, focus, energy, happiness). */
    pub power: [u32; 5],
    pub max_power: [u32; 5],
    /** @brief UNIT_FIELD_POWER_COST_MODIFIER (int) and _MULTIPLIER (float) per school. */
    pub cost_modifier: [i32; 7],
    pub cost_multiplier: [f32; 7],
    /** @brief Cast from an item: no cost. */
    pub from_item: bool,
}

/** @brief `Spell::CalculatePowerCost` (no spell scripts); None for an unknown power type. */
pub fn power_cost(s: &SpellEntry, i: &PowerInputs, spell_mod: &mut dyn FnMut(u32, &mut i32)) -> Option<u32> {
    if i.from_item {
        return Some(0);
    }
    if s.attributes_ex & SPELL_ATTR_EX_DRAIN_ALL_POWER != 0 {
        return match s.power_type {
            POWER_HEALTH => Some(i.health),
            p if p < 5 => Some(i.power[p as usize]),
            _ => Some(0),
        };
    }
    let mut cost = s.mana_cost as i32 + s.mana_cost_per_level as i32 * (i.spell_rank as i32 / 5 - s.base_level as i32);
    if s.mana_cost_percentage != 0 {
        let pct = s.mana_cost_percentage;
        cost += match s.power_type {
            POWER_HEALTH => (pct * i.create_health / 100) as i32,
            POWER_MANA => (pct * i.create_mana / 100) as i32,
            POWER_RAGE | POWER_FOCUS | POWER_ENERGY | POWER_HAPPINESS => {
                (pct * i.max_power[s.power_type as usize] / 100) as i32
            }
            _ => return None,
        };
    }
    let school = (0..7).find(|k| (1u32 << s.school) & (1 << k) != 0).unwrap_or(0);
    cost += i.cost_modifier[school];
    spell_mod(SPELLMOD_COST, &mut cost);
    if s.attributes & SPELL_ATTR_LEVEL_DAMAGE_CALCULATION != 0 {
        cost = (cost as f32 / (1.117 * s.spell_level as f32 / i.level as f32 - 0.1327)) as i32;
    }
    cost = (cost as f32 * (1.0 + i.cost_multiplier[school])) as i32;
    Some(cost.max(0) as u32)
}
