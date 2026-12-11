/*!
 * @brief Spell data and rules the aura system needs: durations (SpellDuration.dbc), spell mod affect masks
 * (`spell_affect`), spell groups and their stack rules (`spell_group`, `spell_group_stack_rules`), elixir
 * masks (`spell_elixir`), `GetSpellSpecific` and the rank comparisons used by aura stacking.
 */

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;

use crate::data::open_dbc;
use crate::defines::attr::*;
use crate::defines::attr_ex::*;
use crate::defines::attr_ex2::*;
use crate::defines::aura::*;
use crate::defines::class_flag::*;
use crate::defines::effect::*;
use crate::defines::family::*;
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore};
use crate::spell_maps::SpellMaps;

const AURA_INTERRUPT_FLAG_NOT_SEATED: u32 = 0x0004_0000;
const SPELL_INTERRUPT_FLAG_AUTOATTACK: u32 = 0x08;
const DISPEL_CURSE: u32 = 2;
const DISPEL_POISON: u32 = 4;
const SPELL_PREVENTION_TYPE_SILENCE: u32 = 1;
const ELIXIR_FLASK_MASK: u8 = 0x03;
const ELIXIR_WELL_FED: u8 = 0x10;

/** @brief `SpellSpecific`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellSpecific {
    Normal,
    Seal,
    Blessing,
    Aura,
    Sting,
    Curse,
    Aspect,
    Tracker,
    WarlockArmor,
    MageArmor,
    ElementalShield,
    MagePolymorph,
    PositiveShout,
    Judgement,
    BattleElixir,
    GuardianElixir,
    FlaskElixir,
    WellFed,
    Food,
    Drink,
    FoodAndDrink,
    NegativeHaste,
    Snare,
}

/** @brief `SpellGroupStackRule`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackRule {
    Default,
    Exclusive,
    PowerfulChain,
}

/** @brief The tables. */
#[derive(Default)]
pub struct SpellRules {
    /** @brief SpellDuration.dbc: id -> (base, per level, max). */
    pub durations: HashMap<u32, [i32; 3]>,
    /** @brief `spell_affect`: (spell << 8) + effect -> family mask. */
    pub affects: HashMap<u32, u64>,
    /** @brief `mSpellGroupSpell`: group -> members in (group, group_spell_id, spell_id) order; negative =
     * nested group. */
    pub group_spells: BTreeMap<u32, Vec<i32>>,
    /** @brief `mSpellSpellGroup`: spell -> groups (ascending). */
    pub spell_groups: BTreeMap<u32, Vec<u32>>,
    pub group_stack: BTreeMap<u32, StackRule>,
    pub elixirs: HashMap<u32, u8>,
    /** @brief SpellCastTimes.dbc: id -> (base, per level, minimum). */
    pub cast_times: HashMap<u32, [i32; 3]>,
}

impl SpellRules {
    /** @brief `SpellEntry::GetCastTime(nullptr)`: no caster (rank 0) and no spell, so no mods or haste. */
    pub fn cast_time_without_caster(&self, s: &SpellEntry) -> i32 {
        let Some(&[base, per_level, minimum]) = self.cast_times.get(&s.casting_time_index) else { return 0 };
        let mut t = (base + per_level * (0 - s.base_level as i32)).max(minimum);
        if s.attributes & SPELL_ATTR_RANGED != 0 {
            t += 500;
        }
        t.max(0)
    }

    /** @brief Loads every table in C++ order. */
    pub fn load(dbc_dir: &Path, world: &Pool, spells: &SpellStore, maps: &SpellMaps) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let mut r = SpellRules::default();
        let ct = open_dbc(dbc_dir, "SpellCastTimes.dbc")?;
        r.cast_times = (0..ct.len()).map(|i| (ct.u32(i, 0), [ct.u32(i, 1) as i32, ct.u32(i, 2) as i32, ct.u32(i, 3) as i32])).collect();
        let dur = open_dbc(dbc_dir, "SpellDuration.dbc")?;
        for i in 0..dur.len() {
            r.durations
                .insert(dur.u32(i, 0), [dur.u32(i, 1) as i32, dur.u32(i, 2) as i32, dur.u32(i, 3) as i32]);
        }
        let rows: Vec<(u32, u8, u64)> =
            c.query("SELECT entry, effectId, SpellFamilyMask FROM spell_affect").map_err(e)?;
        for (entry, eff, mask) in rows {
            let Some(s) = spells.get(entry) else { continue };
            let k = eff as usize;
            if k >= MAX_EFFECT_INDEX
                || s.effect[k] != SPELL_EFFECT_APPLY_AURA
                || !matches!(
                    s.effect_apply_aura_name[k],
                    SPELL_AURA_ADD_FLAT_MODIFIER
                        | SPELL_AURA_ADD_PCT_MODIFIER
                        | SPELL_AURA_ADD_TARGET_TRIGGER
                        | SPELL_AURA_OVERRIDE_CLASS_SCRIPTS
                )
            {
                continue;
            }
            if s.effect_item_type[k] != 0 && u64::from(s.effect_item_type[k]) == mask {
                continue;
            }
            r.affects.entry((entry << 8) + u32::from(eff)).or_insert(mask);
        }
        // LoadSpellGroups
        let rows: Vec<(u32, i32)> = c
            .query("SELECT group_id, spell_id FROM spell_group ORDER BY group_id, group_spell_id, spell_id")
            .map_err(e)?;
        let groups: BTreeSet<u32> = rows.iter().map(|&(g, _)| g).collect();
        for (g, s) in rows {
            let keep = if s < 0 { groups.contains(&s.unsigned_abs()) } else { spells.get(s as u32).is_some() };
            if keep {
                r.group_spells.entry(g).or_default().push(s);
            }
        }
        for &g in &groups {
            let mut set = BTreeSet::new();
            r.collect_group(g, &mut set, 0);
            for s in set {
                r.spell_groups.entry(s).or_default().push(g);
            }
        }
        let rows: Vec<(u32, u32)> =
            c.query("SELECT group_id, stack_rule FROM spell_group_stack_rules").map_err(e)?;
        for (g, rule) in rows {
            let rule = match rule as u8 {
                0 => StackRule::Default,
                1 => StackRule::Exclusive,
                3 => StackRule::PowerfulChain,
                _ => continue,
            };
            if r.group_spells.contains_key(&g) {
                r.group_stack.insert(g, rule);
            }
        }
        let rows: Vec<(u32, u8)> = c.query("SELECT entry, mask FROM spell_elixir").map_err(e)?;
        for (entry, mask) in rows {
            if spells.get(entry).is_some() {
                r.elixirs.insert(entry, mask);
            }
        }
        let _ = maps;
        Ok(r)
    }

    /** @brief `GetSetOfSpellsInSpellGroup`: members, nested groups expanded. */
    fn collect_group(&self, g: u32, out: &mut BTreeSet<u32>, depth: u32) {
        if depth > 10 {
            return;
        }
        for &s in self.group_spells.get(&g).into_iter().flatten() {
            if s < 0 {
                self.collect_group(s.unsigned_abs(), out, depth + 1);
            } else {
                out.insert(s as u32);
            }
        }
    }

    /** @brief `SpellEntry::GetDuration`. */
    pub fn duration(&self, s: &SpellEntry) -> i32 {
        match self.durations.get(&s.duration_index) {
            None => 0,
            Some(d) => {
                if d[0] == -1 {
                    -1
                } else {
                    d[0].abs()
                }
            }
        }
    }

    /** @brief `SpellEntry::GetMaxDuration`. */
    pub fn max_duration(&self, s: &SpellEntry) -> i32 {
        match self.durations.get(&s.duration_index) {
            None => 0,
            Some(d) => {
                if d[2] == -1 {
                    -1
                } else {
                    d[2].abs()
                }
            }
        }
    }

    /** @brief `GetSpellAffectMask`. */
    pub fn affect_mask(&self, s: &SpellEntry, eff: usize) -> u64 {
        self.affects
            .get(&((s.id << 8) + eff as u32))
            .copied()
            .unwrap_or(u64::from(s.effect_item_type[eff]))
    }

    /** @brief `GetSpellElixirSpecific`. */
    fn elixir_specific(&self, id: u32) -> SpellSpecific {
        let mask = self.elixirs.get(&id).copied().unwrap_or(0);
        if mask & ELIXIR_FLASK_MASK == ELIXIR_FLASK_MASK {
            SpellSpecific::FlaskElixir
        } else if mask & ELIXIR_WELL_FED != 0 {
            SpellSpecific::WellFed
        } else {
            SpellSpecific::Normal
        }
    }

    /** @brief `Spells::GetSpellSpecific`. */
    pub fn spell_specific(&self, s: &SpellEntry) -> SpellSpecific {
        use SpellSpecific as S;
        let cf = |f: u32| 1u64 << f;
        match s.spell_family_name {
            SPELLFAMILY_GENERIC => {
                if s.id == 13161 {
                    return S::Aspect;
                }
                if s.aura_interrupt_flags & AURA_INTERRUPT_FLAG_NOT_SEATED != 0 {
                    let (mut food, mut drink) = (false, false);
                    for &a in &s.effect_apply_aura_name {
                        match a {
                            SPELL_AURA_MOD_REGEN | SPELL_AURA_OBS_MOD_HEALTH => food = true,
                            SPELL_AURA_MOD_POWER_REGEN | SPELL_AURA_OBS_MOD_MANA => drink = true,
                            _ => {}
                        }
                    }
                    if food && drink {
                        return S::FoodAndDrink;
                    } else if food {
                        return S::Food;
                    } else if drink {
                        return S::Drink;
                    }
                } else if s.attributes_ex2 & SPELL_ATTR_EX2_FOOD_BUFF != 0 {
                    return S::WellFed;
                }
            }
            SPELLFAMILY_MAGE => {
                if s.spell_family_flags & 0x1200_0000 != 0 {
                    return S::MageArmor;
                }
                if s.effect_apply_aura_name[0] == SPELL_AURA_MOD_CONFUSE
                    && s.prevention_type == SPELL_PREVENTION_TYPE_SILENCE
                {
                    return S::MagePolymorph;
                }
            }
            SPELLFAMILY_WARRIOR => {
                if s.spell_family_flags & 0x0080_0001_0000 != 0 {
                    return S::PositiveShout;
                }
            }
            SPELLFAMILY_WARLOCK => {
                if s.dispel == DISPEL_CURSE {
                    return S::Curse;
                }
            }
            SPELLFAMILY_PRIEST => {
                if s.attributes & SPELL_ATTR_CASTABLE_WHILE_SITTING != 0
                    && s.interrupt_flags & SPELL_INTERRUPT_FLAG_AUTOATTACK != 0
                    && (s.spell_icon_id == 52 || s.spell_icon_id == 79)
                {
                    return S::WellFed;
                }
            }
            SPELLFAMILY_HUNTER => {
                if s.dispel == DISPEL_POISON {
                    return S::Sting;
                }
                if s.active_icon_id == 122 && !matches!(s.id, 75 | 19506 | 20905 | 20906) {
                    return S::Aspect;
                }
            }
            SPELLFAMILY_PALADIN => {
                if s.fits_family(
                    SPELLFAMILY_PALADIN,
                    cf(CF_PALADIN_SEAL_OF_THE_CRUSADER) | cf(CF_PALADIN_SEAL_OF_COMMAND) | cf(CF_PALADIN_SEALS),
                ) {
                    return S::Seal;
                }
                if s.spell_family_flags & 0x0000_0000_1000_0100 != 0 {
                    return S::Blessing;
                }
                let judgement = cf(CF_PALADIN_JUDGEMENT_OF_RIGHTEOUSNESS)
                    | cf(CF_PALADIN_JUDGEMENT_OF_WISDOM_LIGHT)
                    | cf(CF_PALADIN_JUDGEMENT_OF_JUSTICE)
                    | cf(CF_PALADIN_JUDGEMENT_OF_THE_CRUSADER);
                if s.fits_family(SPELLFAMILY_PALADIN, judgement) && s.base_level != 0 {
                    return S::Judgement;
                }
                if s.spell_icon_id == 561 && s.spell_visual == 5652 {
                    return S::Judgement;
                }
                if s.effect.contains(&SPELL_EFFECT_APPLY_AREA_AURA_PARTY) {
                    return S::Aura;
                }
            }
            SPELLFAMILY_SHAMAN => {
                if s.spell_family_flags & cf(CF_SHAMAN_LIGHTNING_SHIELD) != 0 || s.id == 23552 {
                    return S::ElementalShield;
                }
            }
            SPELLFAMILY_POTION => return self.elixir_specific(s.id),
            _ => {}
        }
        if s.spell_visual == 130 && s.spell_icon_id == 89 {
            return S::WarlockArmor;
        }
        if (s.has_aura(SPELL_AURA_TRACK_CREATURES)
            || s.has_aura(SPELL_AURA_TRACK_RESOURCES)
            || s.has_aura(SPELL_AURA_TRACK_STEALTHED))
            && (s.attributes_ex & SPELL_ATTR_EX_NOT_RESET_AUTO_ACTIONS != 0
                || s.attributes & SPELL_ATTR_CASTABLE_WHILE_MOUNTED != 0)
        {
            return S::Tracker;
        }
        let elixir = self.elixir_specific(s.id);
        if elixir != S::Normal {
            return elixir;
        }
        if has_single_aura(s, SPELL_AURA_MOD_MELEE_HASTE)
            && (0..MAX_EFFECT_INDEX)
                .any(|i| s.effect_apply_aura_name[i] == SPELL_AURA_MOD_MELEE_HASTE && s.effect_base_points[i] < 0)
        {
            return S::NegativeHaste;
        }
        if has_single_aura(s, SPELL_AURA_MOD_DECREASE_SPEED) && s.attributes_ex & SPELL_ATTR_EX_UNK18 == 0 {
            return S::Snare;
        }
        S::Normal
    }

    /** @brief `CheckSpellGroupStackRules` (first ranks; the rule of the first common group that has one). */
    pub fn group_stack_rule(&self, maps: &SpellMaps, a: u32, b: u32) -> (StackRule, u32) {
        let (a, b) = (maps.first_in_chain(a), maps.first_in_chain(b));
        if a == b {
            return (StackRule::Default, 0);
        }
        let gb = self.spell_groups.get(&b);
        let common: BTreeSet<u32> = self
            .spell_groups
            .get(&a)
            .into_iter()
            .flatten()
            .copied()
            .filter(|g| gb.is_some_and(|l| l.contains(g)))
            .collect();
        for g in common {
            if let Some(&rule) = self.group_stack.get(&g)
                && rule != StackRule::Default
            {
                return (rule, g);
            }
        }
        (StackRule::Default, 0)
    }

    /** @brief `IsMorePowerfulSpell`: later in the group list is more powerful. */
    pub fn is_more_powerful(&self, powerful: u32, other: u32, group: u32) -> bool {
        for &s in self.group_spells.get(&group).into_iter().flatten() {
            if s == powerful as i32 {
                return false;
            }
            if s == other as i32 {
                return true;
            }
        }
        true
    }
}

/** @brief `SpellEntry::HasSingleAura`. */
fn has_single_aura(s: &SpellEntry, aura: u32) -> bool {
    let mut has = false;
    for i in 0..MAX_EFFECT_INDEX {
        if s.effect_apply_aura_name[i] == aura {
            has = true;
        } else if s.effect[i] == SPELL_EFFECT_APPLY_AURA {
            return false;
        }
    }
    has
}

/** @brief `Spells::CompareAuraRanks`. */
pub fn compare_aura_ranks(a: &SpellEntry, b: &SpellEntry) -> i32 {
    if a.id == b.id {
        return 0;
    }
    for i in 0..MAX_EFFECT_INDEX {
        if a.effect[i] != 0 && b.effect[i] != 0 && a.effect[i] == b.effect[i] {
            let diff = a.effect_base_points[i].wrapping_sub(b.effect_base_points[i]);
            return if a.simple_value(i) < 0 && b.simple_value(i) < 0 { -diff } else { diff };
        }
    }
    0
}

/** @brief `SpellMgr::IsRankSpellDueToSpell`. */
pub fn is_rank_spell_due_to_spell(maps: &SpellMaps, a: &SpellEntry, b: &SpellEntry) -> bool {
    if a.id == b.id {
        return false;
    }
    if a.spell_family_name == b.spell_family_name
        && a.spell_family_flags == b.spell_family_flags
        && a.spell_icon_id == b.spell_icon_id
        && a.spell_visual == b.spell_visual
        && a.spell_family_name != SPELLFAMILY_GENERIC
        && a.effect[0] == b.effect[0]
        && a.effect_apply_aura_name[0] == b.effect_apply_aura_name[0]
        && a.spell_icon_id > 1
        && (a.effect_apply_aura_name[0] != SPELL_AURA_ADD_FLAT_MODIFIER
            || a.effect_misc_value[0] == b.effect_misc_value[0])
    {
        if a.effect_apply_aura_name[0] == SPELL_AURA_ADD_FLAT_MODIFIER
            && a.effect_item_type[0] != 0
            && b.effect_item_type[0] != 0
            && a.effect_item_type[0] & b.effect_item_type[0] == 0
        {
            return maps.first_in_chain(a.id) == maps.first_in_chain(b.id);
        }
        return true;
    }
    maps.first_in_chain(a.id) == maps.first_in_chain(b.id)
}

/** @brief `IsSingleFromSpellSpecificPerTargetPerCaster`. */
pub fn single_per_target_per_caster(a: SpellSpecific, b: SpellSpecific) -> bool {
    use SpellSpecific as S;
    matches!(a, S::Blessing | S::Aura | S::Sting | S::Curse | S::Aspect | S::PositiveShout | S::Judgement) && a == b
}

/** @brief `IsSingleFromSpellSpecificSpellRanksPerTarget`. */
pub fn single_ranks_per_target(a: SpellSpecific, b: SpellSpecific) -> bool {
    use SpellSpecific as S;
    matches!(a, S::Blessing | S::Aura | S::Curse | S::Aspect | S::Judgement) && a == b
}

/** @brief `IsSingleFromSpellSpecificPerTarget`. */
pub fn single_per_target(a: SpellSpecific, b: SpellSpecific) -> bool {
    use SpellSpecific as S;
    match a {
        S::Seal
        | S::Tracker
        | S::WarlockArmor
        | S::MageArmor
        | S::ElementalShield
        | S::MagePolymorph
        | S::WellFed
        | S::NegativeHaste
        | S::Snare => a == b,
        S::BattleElixir => matches!(b, S::BattleElixir | S::FlaskElixir),
        S::GuardianElixir => matches!(b, S::GuardianElixir | S::FlaskElixir),
        S::FlaskElixir => matches!(b, S::BattleElixir | S::GuardianElixir | S::FlaskElixir),
        S::Food => matches!(b, S::Food | S::FoodAndDrink),
        S::Drink => matches!(b, S::Drink | S::FoodAndDrink),
        S::FoodAndDrink => matches!(b, S::Food | S::Drink | S::FoodAndDrink),
        _ => false,
    }
}
