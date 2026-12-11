/*!
 * @brief Spell proc events (spell pipeline slice S8a): the `spell_proc_event` table as `SpellMgr::LoadSpellProcEvents`
 * keeps it (higher ranks inherit the first rank's row unless they have their own), and
 * `SpellMgr::IsSpellProcEventCanTriggeredBy`.
 */

use std::collections::{BTreeSet, HashMap};

use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;

use crate::defines::proc_ex::*;
use crate::defines::proc_flag::*;
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore};
use crate::spell_maps::SpellMaps;

/** @brief `SpellProcEventEntry`. */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProcEvent {
    pub school_mask: u32,
    pub family: u32,
    pub family_mask: [u64; MAX_EFFECT_INDEX],
    pub proc_flags: u32,
    pub proc_ex: u32,
    pub ppm_rate: f32,
    pub custom_chance: f32,
    /** @brief Seconds. */
    pub cooldown: u32,
}

/** @brief `mSpellProcEventMap`. */
#[derive(Default)]
pub struct ProcEvents {
    pub map: HashMap<u32, ProcEvent>,
}

impl ProcEvents {
    /** @brief `LoadSpellProcEvents` with `SpellRankHelper`: rows of missing spells are dropped, a row for a
     * higher rank is kept only with a PPM rate, then every first rank fills its higher ranks that have no row. */
    pub fn load(world: &Pool, spells: &SpellStore, maps: &SpellMaps) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        type Row = (u32, u32, u32, u64, u64, u64, u32, u32, f32, f32, u32);
        let rows: Vec<Row> = c
            .query(
                "SELECT entry, SchoolMask, SpellFamilyName, SpellFamilyMask0, SpellFamilyMask1, SpellFamilyMask2, \
                 procFlags, procEx, ppmRate, CustomChance, Cooldown FROM spell_proc_event",
            )
            .map_err(e)?;
        let mut r = ProcEvents::default();
        let mut first_ranks = BTreeSet::new();
        for (entry, school, family, m0, m1, m2, flags, ex, ppm, chance, cooldown) in rows {
            if spells.get(entry).is_none() {
                continue;
            }
            let event = ProcEvent {
                school_mask: school,
                family,
                family_mask: [m0, m1, m2],
                proc_flags: flags,
                proc_ex: ex,
                ppm_rate: ppm,
                custom_chance: chance,
                cooldown,
            };
            let first = maps.first_in_chain(entry);
            if first != 0 {
                first_ranks.insert(first);
                if first != entry && ppm == 0.0 {
                    continue;
                }
            }
            r.map.insert(entry, event);
        }
        for first in first_ranks {
            if let Some(&event) = r.map.get(&first) {
                r.fill_higher_ranks(maps, first, event);
            }
        }
        Ok(r)
    }

    /** @brief `doForHighRanks` with `DoSpellProcEvent`: ranks without their own row get the first rank's. */
    fn fill_higher_ranks(&mut self, maps: &SpellMaps, spell: u32, event: ProcEvent) {
        let Some(next) = maps.chains_next.get(&spell) else { return };
        for &n in next {
            self.map.entry(n).or_insert(event);
            self.fill_higher_ranks(maps, n, event);
        }
    }

    /** @brief `GetSpellProcEvent`. */
    pub fn get(&self, spell: u32) -> Option<&ProcEvent> {
        self.map.get(&spell)
    }
}

/** @brief `SpellEntry::IsSpellAppliesPeriodicAura` (cached internal flag). */
fn applies_periodic_aura(s: &SpellEntry) -> bool {
    s.internal & crate::defines::internal::SPELL_INTERNAL_APPLIES_PERIODIC_AURA != 0
}

/** @brief `SpellMgr::IsSpellProcEventCanTriggeredBy`: does an event with `proc_flags` / `proc_extra` (and the
 * spell that caused it, none for white swings) meet the aura's trigger flags and its table row? */
pub fn can_trigger_by(event: Option<&ProcEvent>, event_proc_flag: u32, proc_spell: Option<&SpellEntry>, proc_flags: u32, proc_extra: u32) -> bool {
    let event_ex = event.map_or(PROC_EX_NONE, |e| e.proc_ex);
    if proc_flags & event_proc_flag == 0 {
        return false;
    }
    if proc_extra & PROC_EX_CAST_END != event_ex & PROC_EX_CAST_END {
        return false;
    }
    if event_proc_flag & proc_flags & (PROC_FLAG_HEARTBEAT | PROC_FLAG_KILL | PROC_FLAG_ON_TRAP_ACTIVATION) != 0 {
        return true;
    }
    if let Some(e) = event {
        match proc_spell {
            None => {
                if e.school_mask != 0 && e.school_mask & 1 == 0 {
                    return false;
                }
            }
            Some(s) => {
                if e.school_mask != 0 && e.school_mask & (1 << s.school) == 0 {
                    return false;
                }
                if e.family != 0 && e.family != s.spell_family_name {
                    return false;
                }
            }
        }
    }
    let periodic = PROC_FLAG_DEAL_HARMFUL_PERIODIC | PROC_FLAG_TAKE_HARMFUL_PERIODIC;
    if event_ex == PROC_EX_NONE {
        if event_proc_flag & periodic != 0 && proc_extra & PROC_EX_PERIODIC_POSITIVE != 0 {
            return false;
        }
        proc_extra & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) != 0
    } else {
        if event_ex & PROC_EX_EX_TRIGGER_ALWAYS != 0 {
            return true;
        }
        if event_ex & PROC_EX_NO_PERIODIC != 0 && (proc_flags & periodic != 0 || proc_spell.is_some_and(applies_periodic_aura)) {
            return false;
        }
        event_ex & proc_extra != 0
    }
}

/** @brief `SpellProcEventTriggerCheck`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerCheck {
    Ok,
    Failed,
    RollFailed,
}

/** @brief The unit side of `IsTriggeredAtSpellProcEvent`: what the aura owner knows about itself. */
pub struct ProcOwner<'a> {
    pub is_player: bool,
    /** @brief `m_extraAttacks` (Flurry does not proc on extra attacks). */
    pub extra_attacks: bool,
    /** @brief `GetAttackTime(attType)` in ms (PPM). */
    pub attack_time: u32,
    /** @brief Item (class, subclass, broken) in the slot of the attack type, or the off hand for shields. */
    pub weapon: Option<(i32, u32, bool)>,
    pub can_use_weapon: bool,
    pub shield: Option<(i32, u32, bool)>,
    pub outdoors: bool,
    /** @brief `IsHonorOrXPTarget(victim)` (kill procs of players). */
    pub honor_or_xp_target: bool,
    /** @brief `ApplySpellMod(aura spell, SPELLMOD_CHANCE_OF_SUCCESS)` of the owner (players). */
    pub chance_mod: Option<&'a dyn Fn(&mut f32)>,
}

/** @brief The proc in question: the aura holder's spell, whether its caster is its target, and the event. */
pub struct ProcQuery<'a> {
    pub aura_spell: &'a SpellEntry,
    pub aura_on_caster: bool,
    pub proc_spell: Option<&'a SpellEntry>,
    pub proc_flag: u32,
    pub proc_extra: u32,
    pub is_victim: bool,
    pub triggered_by_aura_or_item: bool,
    /** @brief `WeaponAttackType` of the event (0 base, 1 off hand, 2 ranged). */
    pub att: usize,
}

/** @brief `IsTriggeredAtSpellProcEvent` with the aura script's `OnCheckProc` (after the Flurry and Blind
 * checks, as in C++); also returns the script's new state for the holder. */
pub fn is_triggered_scripted(
    events: &ProcEvents,
    o: &ProcOwner,
    q: &ProcQuery,
    state: u64,
    maps: &SpellMaps,
    world: &dyn crate::scripts::spells::ProcWorld,
    rng: &mut tw_common::rng::MtRand,
) -> (TriggerCheck, Option<u64>) {
    let s = q.aura_spell;
    let flurry_extra = s.spell_icon_id == 108 && s.spell_visual == 2759 && o.extra_attacks;
    let blind = q.proc_spell.is_some_and(|p| p.id == 2094) && !matches!(s.id, 52535..=52537);
    if !flurry_extra
        && !blind
        && let Some(r) = crate::scripts::spells::on_check_proc(s, q, state, maps, world, rng)
    {
        return r;
    }
    (is_triggered(events, o, q, rng), None)
}

/** @brief `Unit::IsTriggeredAtSpellProcEvent` without aura scripts and the item procs Wrath of Cenarius (25906)
 * and Frosty Zap (24392); the roll uses `rand_chance` like `roll_chance_f`. */
pub fn is_triggered(events: &ProcEvents, o: &ProcOwner, q: &ProcQuery, rng: &mut tw_common::rng::MtRand) -> TriggerCheck {
    use crate::defines::attr_ex3::*;
    use crate::defines::aura::SPELL_AURA_ADD_TARGET_TRIGGER;
    let s = q.aura_spell;
    // Flurry can't proc on additional windfury attacks.
    if s.spell_icon_id == 108 && s.spell_visual == 2759 && o.extra_attacks {
        return TriggerCheck::Failed;
    }
    // Blind procs Irritating Agent only.
    if q.proc_spell.is_some_and(|p| p.id == 2094) && !matches!(s.id, 52535..=52537) {
        return TriggerCheck::Failed;
    }
    if q.proc_spell.is_some() && q.proc_extra & PROC_EX_CAST_END == 0 && s.effect_apply_aura_name[0] == SPELL_AURA_ADD_TARGET_TRIGGER {
        return TriggerCheck::Failed;
    }
    let event = events.get(s.id);
    // Fear Ward procs on any fear.
    if let Some(p) = q.proc_spell
        && s.id == 6346
        && q.is_victim
    {
        return if p.mechanic == crate::defines::mechanic::MECHANIC_FEAR { TriggerCheck::Ok } else { TriggerCheck::Failed };
    }
    let flags = match event {
        Some(e) if e.proc_flags != 0 => e.proc_flags,
        _ => s.proc_flags,
    };
    if flags == 0 || !can_trigger_by(event, flags, q.proc_spell, q.proc_flag, q.proc_extra) {
        return TriggerCheck::Failed;
    }
    if flags & q.proc_flag & PROC_FLAG_KILL != 0 && o.is_player && !o.honor_or_xp_target {
        return TriggerCheck::Failed;
    }
    if q.proc_spell.is_some_and(|p| p.id == s.id) && flags & PROC_FLAG_TAKE_HARMFUL_PERIODIC == 0 {
        return TriggerCheck::Failed;
    }
    if !q.is_victim && o.is_player {
        let fits = |item: Option<(i32, u32, bool)>, class: i32| {
            item.is_some_and(|(c, sub, broken)| !broken && c == class && (1u32 << sub) as i32 & s.equipped_item_sub_class_mask != 0)
        };
        if s.equipped_item_class == 2 && s.attributes_ex3 & SPELL_ATTR_EX3_NO_PROC_EQUIP_REQUIREMENT == 0 {
            if !o.can_use_weapon || !fits(o.weapon, 2) {
                return TriggerCheck::Failed;
            }
        } else if s.equipped_item_class == 4 && !fits(o.shield, 4) {
            return TriggerCheck::Failed;
        }
    }
    if q.triggered_by_aura_or_item
        && q.proc_spell.is_some_and(|p| p.attributes_ex3 & SPELL_ATTR_EX3_NOT_A_PROC == 0)
        && s.attributes_ex3 & SPELL_ATTR_EX3_CAN_PROC_FROM_PROCS == 0
    {
        return TriggerCheck::Failed;
    }
    if s.attributes_ex3 & SPELL_ATTR_EX3_ONLY_PROC_OUTDOORS != 0 && !o.outdoors {
        return TriggerCheck::Failed;
    }
    if s.attributes_ex3 & SPELL_ATTR_EX3_ONLY_PROC_ON_CASTER != 0 && !q.aura_on_caster {
        return TriggerCheck::Failed;
    }
    let mut chance = s.proc_chance as f32;
    if let Some(e) = event {
        if e.custom_chance != 0.0 {
            chance = e.custom_chance;
        }
        // GetPPMProcChance.
        if !q.is_victim && e.ppm_rate != 0.0 {
            chance = if e.ppm_rate <= 0.0 { 0.0 } else { o.attack_time as f32 * e.ppm_rate / 600.0 };
        }
    }
    if let Some(m) = o.chance_mod {
        m(&mut chance);
    }
    if f64::from(chance) > rng.rand_chance() { TriggerCheck::Ok } else { TriggerCheck::RollFailed }
}

/** @brief How a spell was cast, for `m_canTrigger`. */
#[derive(Clone, Copy, Debug, Default)]
pub struct SpellCastKind {
    pub by_item: bool,
    pub triggered: bool,
    pub triggered_by_aura: bool,
    pub by_game_object: bool,
}

/** @brief `Spell::PrepareDataForTriggerSystem`, the `m_canTrigger` part. */
pub fn spell_can_trigger(s: &SpellEntry, store: &SpellStore, k: SpellCastKind) -> bool {
    use crate::defines::attr_ex3::*;
    use crate::defines::family::*;
    let can = if s.attributes_ex3 & SPELL_ATTR_EX3_SUPPRESS_CASTER_PROCS != 0 && s.attributes_ex3 & SPELL_ATTR_EX3_SUPPRESS_TARGET_PROCS != 0 {
        false
    } else if k.by_item {
        // Negative item effects proc (Vengeance, Force Reactive Disk; Flash Bomb removes Fear Ward).
        !s.is_positive_spell(store)
    } else if k.by_game_object {
        false
    } else {
        !k.triggered || !k.triggered_by_aura || s.attributes_ex3 & SPELL_ATTR_EX3_NOT_A_PROC != 0
    };
    if can {
        return true;
    }
    let ff = s.spell_family_flags;
    let bit = |b: u32| ff & (1u64 << b) != 0;
    match s.spell_family_name {
        // Arcane Missiles and Blizzard ticks.
        SPELLFAMILY_MAGE => ff & 0x0000_0000_0020_0080 != 0,
        // Rain of Fire, Hellfire.
        SPELLFAMILY_WARLOCK => bit(5) || bit(6),
        // Immolation, Explosive and Frost Trap effects.
        SPELLFAMILY_HUNTER => bit(2) || bit(4),
        // Seal of Command, Seal of Righteousness, Holy Shock, Eye for an Eye.
        SPELLFAMILY_PALADIN => s.id == 20424 || (ff == 0 && s.spell_icon_id == 25) || bit(21) || s.id == 25997,
        // Touch of Weakness, Devouring Plague.
        SPELLFAMILY_PRIEST => bit(19) || bit(25),
        // Retaliation.
        SPELLFAMILY_WARRIOR => bit(31),
        _ => false,
    }
}

/** @brief `Spell::PrepareDataForTriggerSystem`, the `m_procAttacker` / `m_procVictim` part, without spell
 * scripts; `att` is the attack type, `irritating_agent` whether the caster has 52535..52537 (Blind). */
pub fn spell_proc_masks(s: &SpellEntry, store: &SpellStore, att: usize, next_melee_swing: bool, irritating_agent: bool) -> (u32, u32) {
    use crate::defines::attr_ex2::SPELL_ATTR_EX2_AUTOREPEAT_FLAG;
    use crate::defines::attr_ex3::SPELL_ATTR_EX3_TREAT_AS_PERIODIC;
    use crate::defines::family::*;
    use crate::spell_damage::{SPELL_DAMAGE_CLASS_MAGIC, SPELL_DAMAGE_CLASS_MELEE, SPELL_DAMAGE_CLASS_RANGED};
    let autorepeat = s.attributes_ex2 & SPELL_ATTR_EX2_AUTOREPEAT_FLAG != 0;
    let (mut attacker, victim) = match s.dmg_class {
        SPELL_DAMAGE_CLASS_MELEE => {
            let mut a = PROC_FLAG_DEAL_MELEE_ABILITY;
            let mut v = PROC_FLAG_TAKE_MELEE_ABILITY;
            a |= match att {
                0 => PROC_FLAG_MAIN_HAND_WEAPON_SWING,
                1 => PROC_FLAG_OFF_HAND_WEAPON_SWING,
                _ => 0,
            };
            if next_melee_swing {
                a |= PROC_FLAG_DEAL_MELEE_SWING;
                v |= PROC_FLAG_TAKE_MELEE_SWING;
            }
            (a, v)
        }
        SPELL_DAMAGE_CLASS_RANGED if autorepeat => (PROC_FLAG_DEAL_RANGED_ATTACK, PROC_FLAG_TAKE_RANGED_ATTACK),
        // Blind procs Irritating Agent only.
        SPELL_DAMAGE_CLASS_RANGED if s.id == 2094 => (if irritating_agent { PROC_FLAG_DEAL_HARMFUL_ABILITY } else { PROC_FLAG_NONE }, PROC_FLAG_NONE),
        // Expose Weakness procs nothing.
        SPELL_DAMAGE_CLASS_RANGED if s.id == 23577 => (PROC_FLAG_NONE, PROC_FLAG_NONE),
        SPELL_DAMAGE_CLASS_RANGED => (PROC_FLAG_DEAL_RANGED_ABILITY, PROC_FLAG_TAKE_RANGED_ABILITY),
        _ => {
            if s.is_positive_spell(store) {
                if s.is_heal_spell() {
                    (PROC_FLAG_DEAL_HELPFUL_SPELL, PROC_FLAG_TAKE_HELPFUL_SPELL)
                } else {
                    (PROC_FLAG_DEAL_HELPFUL_ABILITY, PROC_FLAG_TAKE_HELPFUL_ABILITY)
                }
            } else if autorepeat {
                (PROC_FLAG_DEAL_RANGED_ATTACK, PROC_FLAG_TAKE_RANGED_ATTACK)
            } else if s.attributes_ex3 & SPELL_ATTR_EX3_TREAT_AS_PERIODIC != 0 {
                (PROC_FLAG_DEAL_HARMFUL_PERIODIC, PROC_FLAG_TAKE_HARMFUL_PERIODIC)
            } else if s.dmg_class == SPELL_DAMAGE_CLASS_MAGIC {
                (PROC_FLAG_DEAL_HARMFUL_SPELL, PROC_FLAG_TAKE_HARMFUL_SPELL)
            } else {
                (PROC_FLAG_DEAL_HARMFUL_ABILITY, PROC_FLAG_TAKE_HARMFUL_ABILITY)
            }
        }
    };
    // Explosive and Immolation Trap: Entrapment.
    if s.spell_family_name == SPELLFAMILY_HUNTER && s.spell_family_flags & 0x4 != 0 {
        attacker |= PROC_FLAG_ON_TRAP_ACTIVATION;
    }
    (attacker, victim)
}

/** @brief The damage parts `CreateProcExtendMask` reads. */
#[derive(Clone, Copy, Debug, Default)]
pub struct SpellDamageEx {
    pub blocked: u32,
    pub absorb: u32,
    pub resist: u32,
    pub damage: u32,
    pub crit: bool,
}

/** @brief `CreateProcExtendMask`: `miss` is the `SpellMissInfo`; `damage` is set for a hit with a damage struct. */
pub fn spell_proc_ex(miss: u8, damage: Option<SpellDamageEx>) -> u32 {
    let mut ex = match miss {
        1 => PROC_EX_MISS,
        2 => PROC_EX_RESIST,
        3 => PROC_EX_DODGE,
        4 => PROC_EX_PARRY,
        5 => PROC_EX_BLOCK,
        6 => PROC_EX_EVADE,
        7 | 8 => PROC_EX_IMMUNE,
        9 => PROC_EX_DEFLECT,
        10 => PROC_EX_ABSORB,
        11 => PROC_EX_REFLECT,
        _ => PROC_EX_NONE,
    };
    if (miss == 0 || miss == 11)
        && let Some(d) = damage
    {
        if d.blocked != 0 {
            ex |= PROC_EX_BLOCK;
        }
        if d.absorb != 0 {
            ex |= PROC_EX_ABSORB;
        }
        if d.resist > 0 && d.damage > 0 {
            ex |= PROC_EX_PARTIAL_RESIST;
        }
        ex |= if d.crit { PROC_EX_CRITICAL_HIT } else { PROC_EX_NORMAL_HIT };
    }
    ex
}
