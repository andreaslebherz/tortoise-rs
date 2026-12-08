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

use crate::defines::target_flag::*;

/** @brief `SpellCastTargets` as the client sends and the server echoes them. */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastTargets {
    pub mask: u32,
    pub unit: u64,
    pub object: u64,
    pub item: u64,
    pub corpse: u64,
    pub src: Option<[f32; 3]>,
    pub dest: Option<[f32; 3]>,
    pub string: Option<String>,
}

/** @brief A little-endian cursor over a packet body. */
struct Cursor<'a>(&'a [u8]);

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn f32(&mut self) -> Option<f32> {
        self.take(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn packed(&mut self) -> Option<u64> {
        let mask = self.u8()?;
        let mut g = 0u64;
        for i in 0..8 {
            if mask & (1 << i) != 0 {
                g |= u64::from(self.u8()?) << (8 * i);
            }
        }
        Some(g)
    }
    fn xyz(&mut self) -> Option<[f32; 3]> {
        Some([self.f32()?, self.f32()?, self.f32()?])
    }
}

impl CastTargets {
    /**
     * @brief `SpellCastTargets::read` from the bytes after the spell id; returns the targets and the bytes
     * used. A self mask (0) means the caster: the caller fills the unit and destination.
     */
    pub fn read(body: &[u8]) -> Option<(Self, usize)> {
        let mut c = Cursor(body);
        let mask = u32::from(u16::from_le_bytes(c.take(2)?.try_into().ok()?));
        let mut t = Self { mask, ..Self::default() };
        if mask == TARGET_FLAG_SELF {
            return Some((t, body.len() - c.0.len()));
        }
        if mask & (TARGET_FLAG_UNIT | TARGET_FLAG_UNK2) != 0 {
            t.unit = c.packed()?;
        }
        if mask & (TARGET_FLAG_OBJECT | TARGET_FLAG_OBJECT_UNK) != 0 {
            t.object = c.packed()?;
        }
        if mask & (TARGET_FLAG_ITEM | TARGET_FLAG_TRADE_ITEM) != 0 {
            t.item = c.packed()?;
        }
        if mask & TARGET_FLAG_SOURCE_LOCATION != 0 {
            t.src = Some(c.xyz()?);
        }
        if mask & TARGET_FLAG_DEST_LOCATION != 0 {
            t.dest = Some(c.xyz()?);
        }
        if mask & TARGET_FLAG_STRING != 0 {
            let end = c.0.iter().position(|&b| b == 0)?;
            t.string = Some(String::from_utf8_lossy(&c.0[..end]).into_owned());
            c.take(end + 1)?;
        }
        if mask & (TARGET_FLAG_CORPSE | TARGET_FLAG_PVP_CORPSE) != 0 {
            t.corpse = c.packed()?;
        }
        Some((t, body.len() - c.0.len()))
    }

    /** @brief `SpellCastTargets::write` (a unit target the server could not find goes out as guid 0). */
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&(self.mask as u16).to_le_bytes());
        let m = self.mask;
        if m & (TARGET_FLAG_UNIT | TARGET_FLAG_PVP_CORPSE | TARGET_FLAG_OBJECT | TARGET_FLAG_CORPSE | TARGET_FLAG_UNK2) != 0 {
            let g = if m & TARGET_FLAG_UNIT != 0 {
                self.unit
            } else if m & (TARGET_FLAG_OBJECT | TARGET_FLAG_OBJECT_UNK) != 0 {
                self.object
            } else if m & (TARGET_FLAG_CORPSE | TARGET_FLAG_PVP_CORPSE) != 0 {
                self.corpse
            } else {
                0
            };
            crate::melee::write_packed_guid(out, g);
        }
        if m & (TARGET_FLAG_ITEM | TARGET_FLAG_TRADE_ITEM) != 0 {
            crate::melee::write_packed_guid(out, self.item);
        }
        for p in [(TARGET_FLAG_SOURCE_LOCATION, self.src), (TARGET_FLAG_DEST_LOCATION, self.dest)] {
            if m & p.0 != 0 {
                for v in p.1.unwrap_or_default() {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        if m & TARGET_FLAG_STRING != 0 {
            out.extend_from_slice(self.string.as_deref().unwrap_or("").as_bytes());
            out.push(0);
        }
    }
}

/** @brief SMSG_SPELL_START payload (no ammo). */
pub fn spell_start(caster: u64, spell: u32, cast_flags: u32, timer: u32, targets: &CastTargets) -> Vec<u8> {
    let mut b = Vec::with_capacity(32);
    crate::melee::write_packed_guid(&mut b, caster);
    crate::melee::write_packed_guid(&mut b, caster);
    b.extend_from_slice(&spell.to_le_bytes());
    b.extend_from_slice(&(cast_flags as u16).to_le_bytes());
    b.extend_from_slice(&timer.to_le_bytes());
    targets.write(&mut b);
    b
}

/** @brief SMSG_SPELL_GO payload: hit guids, then (guid, miss reason) pairs, then the targets (no ammo). */
pub fn spell_go(caster: u64, spell: u32, cast_flags: u32, hits: &[u64], misses: &[(u64, u8)], targets: &CastTargets) -> Vec<u8> {
    let mut b = Vec::with_capacity(48);
    crate::melee::write_packed_guid(&mut b, caster);
    crate::melee::write_packed_guid(&mut b, caster);
    b.extend_from_slice(&spell.to_le_bytes());
    b.extend_from_slice(&(cast_flags as u16).to_le_bytes());
    b.push(hits.len() as u8);
    for g in hits {
        b.extend_from_slice(&g.to_le_bytes());
    }
    b.push(misses.len() as u8);
    for (g, reason) in misses {
        b.extend_from_slice(&g.to_le_bytes());
        b.push(*reason);
    }
    targets.write(&mut b);
    b
}

/** @brief SMSG_CAST_RESULT payload: ok (status 0) or failed (status 2 and the reason). */
pub fn cast_result(spell: u32, result: u32) -> Vec<u8> {
    let mut b = spell.to_le_bytes().to_vec();
    if result == crate::defines::cast_result::SPELL_CAST_OK {
        b.push(0);
    } else {
        b.push(2);
        b.push(result as u8);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief A unit target round-trips through read and write. */
    fn unit_target_round_trip() {
        let t = CastTargets { mask: TARGET_FLAG_UNIT, unit: 0xF130_00F2_BC27_72F7, ..Default::default() };
        let mut b = Vec::new();
        t.write(&mut b);
        let (r, n) = CastTargets::read(&b).expect("read");
        assert_eq!((r, n), (t, b.len()));
    }
}
