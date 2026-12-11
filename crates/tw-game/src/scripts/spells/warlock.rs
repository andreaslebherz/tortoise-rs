/*!
 * @brief spell_warlock.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{ProcWorld, cast, custom};
use crate::defines::proc_ex::{PROC_EX_CAST_END, PROC_EX_CRITICAL_HIT, PROC_EX_NORMAL_HIT};
use crate::defines::proc_flag::{
    PROC_FLAG_DEAL_HARMFUL_ABILITY, PROC_FLAG_DEAL_HARMFUL_PERIODIC, PROC_FLAG_DEAL_HARMFUL_SPELL,
    PROC_FLAG_DEAL_MELEE_ABILITY, PROC_FLAG_DEAL_MELEE_SWING, PROC_FLAG_DEAL_RANGED_ABILITY,
    PROC_FLAG_DEAL_RANGED_ATTACK,
};
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;
use crate::spell_maps::SpellMaps;

const SPELLFAMILY_WARLOCK: u32 = 5;
const CF_SHADOW_BOLT: u64 = 1 << 0;
const CF_RAIN_OF_FIRE: u64 = 1 << 5;
const CF_HELLFIRE: u64 = 1 << 6;
const CF_CONFLAGRATE: u64 = 1 << 9;
const CF_DRAIN_SOUL: u64 = 1 << 14;
const FELSTONE_HEAL: u32 = 52657;
const PYROCLASM_R1: u32 = 18096;
const PYROCLASM_STUN: u32 = 18093;
/** @brief Shadow Vulnerability rank to its extra chance on crits. */
const SHADOW_VULNERABILITY_CRIT: [(u32, f32); 5] = [
    (17793, 5.0),
    (17796, 10.0),
    (17801, 15.0),
    (17802, 20.0),
    (17803, 25.0),
];

/** @brief `spell_warlock_cheat_death::OnProc`: only the hit that takes the owner below 20 % health counts. */
pub(super) fn cheat_death(ctx: &ProcContext) -> Option<ProcResult> {
    let health20 = ctx.owner_max_health as i32 / 5;
    let health = ctx.world.owner_health() as i32;
    if health.wrapping_sub(ctx.amount as i32) >= health20 || health < health20 {
        return Some(ProcResult::Failed);
    }
    None
}

/** @brief `spell_warlock_consequences::OnCheckProc`: not on the owner's own hits on itself. */
pub(super) fn consequences_check(world: &dyn ProcWorld) -> Option<TriggerCheck> {
    (world.victim_guid() == world.owner_guid()).then_some(TriggerCheck::Failed)
}

/** @brief `spell_warlock_felstone::OnProc`: dealt damage heals the owner and its demon. */
pub(super) fn felstone(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.owner_alive || ctx.amount == 0 {
        return ProcResult::Failed;
    }
    let dealt = PROC_FLAG_DEAL_MELEE_SWING
        | PROC_FLAG_DEAL_MELEE_ABILITY
        | PROC_FLAG_DEAL_RANGED_ATTACK
        | PROC_FLAG_DEAL_RANGED_ABILITY
        | PROC_FLAG_DEAL_HARMFUL_ABILITY
        | PROC_FLAG_DEAL_HARMFUL_SPELL
        | PROC_FLAG_DEAL_HARMFUL_PERIODIC;
    if ctx.proc_flag & dealt == 0 {
        return ProcResult::CantTrigger;
    }
    if aura.amount <= 0 {
        return ProcResult::Failed;
    }
    let heal = (ctx.amount as i32)
        .wrapping_mul(aura.amount)
        .wrapping_div(100)
        .max(1);
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        FELSTONE_HEAL,
        heal,
        h,
    ));
    if let Some(demon) = ctx.world.owner_demon() {
        out.push(custom(
            ProcUnit::Owner,
            ProcUnit::Unit(demon),
            FELSTONE_HEAL,
            heal,
            h,
        ));
    }
    ProcResult::Ok
}

/** @brief `spell_warlock_pyroclasm::OnCheckProc`: 13 % (rank 1) or 26 % on Conflagrate and Searing Pain, split
 * over the ticks of Hellfire (15) and Rain of Fire (4). */
pub(super) fn pyroclasm_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
    rng: &mut MtRand,
) -> TriggerCheck {
    let Some(p) = q.proc_spell else {
        return TriggerCheck::Failed;
    };
    if world.victim_guid() == 0
        || !world.victim_alive()
        || world.victim_guid() == world.owner_guid()
    {
        return TriggerCheck::Failed;
    }
    let tick = if (p.spell_icon_id == 184 && p.spell_visual == 2253)
        || p.spell_family_flags & CF_CONFLAGRATE != 0
    {
        1.0
    } else if p.spell_family_flags & CF_HELLFIRE != 0 {
        15.0
    } else if p.spell_family_flags & CF_RAIN_OF_FIRE != 0 {
        4.0
    } else {
        return TriggerCheck::Failed;
    };
    let chance: f32 = if aura_spell.id == PYROCLASM_R1 {
        13.0 / tick
    } else {
        26.0 / tick
    };
    if f64::from(chance) > rng.rand_chance() {
        TriggerCheck::Ok
    } else {
        TriggerCheck::RollFailed
    }
}

/** @brief `spell_warlock_pyroclasm::OnProc`: stuns the victim. */
pub(super) fn pyroclasm(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, PYROCLASM_STUN, h));
    ProcResult::Ok
}

/** @brief `spell_warlock_shadow_vulnerability::OnCheckProc`: landed Shadow Bolts and Drain Soul ticks, more
 * likely on crits. */
pub(super) fn shadow_vulnerability_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
    rng: &mut MtRand,
) -> TriggerCheck {
    let victim = world.victim_guid();
    if q.is_victim || victim == 0 || !world.victim_alive() || victim == world.owner_guid() {
        return TriggerCheck::Failed;
    }
    if q.proc_extra & PROC_EX_CAST_END != 0 {
        return TriggerCheck::Failed;
    }
    // IsShadowVulnerabilityProcSpell
    let fits = q.proc_spell.is_some_and(|p| {
        p.spell_family_name == SPELLFAMILY_WARLOCK
            && ((q.proc_flag & PROC_FLAG_DEAL_HARMFUL_SPELL != 0
                && p.spell_family_flags & CF_SHADOW_BOLT != 0)
                || (q.proc_flag & PROC_FLAG_DEAL_HARMFUL_PERIODIC != 0
                    && p.spell_family_flags & CF_DRAIN_SOUL != 0))
    });
    if q.proc_extra & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) == 0 || !fits {
        return TriggerCheck::Failed;
    }
    let mut chance = aura_spell.proc_chance as f32;
    if q.proc_extra & PROC_EX_CRITICAL_HIT != 0 {
        chance += SHADOW_VULNERABILITY_CRIT
            .iter()
            .find(|r| r.0 == aura_spell.id)
            .map_or(0.0, |r| r.1);
    }
    if f64::from(chance) > rng.rand_chance() {
        TriggerCheck::Ok
    } else {
        TriggerCheck::RollFailed
    }
}

/** @brief `spell_warlock_unleashed_potential::OnCheckProc`: needs a demon under the owner's (a player's) control. */
pub(super) fn unleashed_potential_check(world: &dyn ProcWorld) -> Option<TriggerCheck> {
    (!world.owner_is_player() || world.owner_demon().is_none()).then_some(TriggerCheck::Failed)
}

/** @brief `IsSoulSiphonDamageSpell`: Drain Soul, Death Coil and Dark Harvest, any rank. */
fn is_soul_siphon_damage_spell(spell: &SpellEntry, maps: &SpellMaps) -> bool {
    matches!(maps.first_in_chain(spell.id), 1120 | 6789 | 52550)
}

/** @brief `IsSoulSiphonAfflictionEffect`. */
fn is_soul_siphon_affliction_effect(family: u32, flags: u64, spell: u32, maps: &SpellMaps) -> bool {
    use crate::defines::class_flag::*;
    use crate::defines::family::SPELLFAMILY_WARLOCK;
    let bit = |f: u32| 1u64 << f;
    if family != SPELLFAMILY_WARLOCK {
        return false;
    }
    if flags & (bit(CF_WARLOCK_DRAIN_LIFE) | bit(CF_WARLOCK_DRAIN_MANA) | bit(CF_WARLOCK_DRAIN_SOUL)) != 0 {
        return false;
    }
    let afflictions = bit(CF_WARLOCK_CORRUPTION)
        | bit(CF_WARLOCK_CURSE_OF_AGONY)
        | bit(CF_WARLOCK_CURSE_OF_WEAKNESS)
        | bit(CF_WARLOCK_CURSE_OF_EXHAUSTION)
        | bit(CF_WARLOCK_SIPHON_LIFE)
        | bit(CF_WARLOCK_CURSE_OF_DOOM)
        | bit(CF_WARLOCK_DARK_HARVEST);
    if flags & afflictions != 0 {
        return true;
    }
    matches!(maps.first_in_chain(spell), 704 | 1010 | 1490 | 1714 | 17862)
}

/** @brief `GetSoulSiphonPercentPerEffect`: 2/4/6 % per affliction by talent rank (aura or learned spell). */
fn soul_siphon_percent_per_effect(world: &dyn ProcWorld, caster: ProcUnit) -> u32 {
    let has = |s: u32| world.has_aura(caster, s) || world.unit_has_spell(caster, s);
    if has(52560) {
        6
    } else if has(52559) {
        4
    } else if has(52558) {
        2
    } else {
        0
    }
}

/** @brief `ApplySoulSiphonDamageBonus` on the owner (the target): + percent per affliction of the caster's, at
 * most 4. C++ counts holders; the view lists auras, so a holder is one (spell, caster) pair. */
fn apply_soul_siphon_damage_bonus(spell: &SpellEntry, caster: u64, world: &dyn ProcWorld, maps: &SpellMaps, damage: &mut f32) {
    if !is_soul_siphon_damage_spell(spell, maps) || *damage <= 0.0 {
        return;
    }
    let percent = soul_siphon_percent_per_effect(world, ProcUnit::Unit(caster));
    if percent == 0 {
        return;
    }
    let mut seen: Vec<u32> = Vec::new();
    let mut count = 0u32;
    for a in world.unit_auras(ProcUnit::Owner) {
        if a.caster != caster || seen.contains(&a.spell) {
            continue;
        }
        seen.push(a.spell);
        if !is_soul_siphon_affliction_effect(a.family, a.family_flags, a.spell, maps) {
            continue;
        }
        count += 1;
        if count >= 4 {
            break;
        }
    }
    if count == 0 {
        return;
    }
    *damage *= (100.0 + (percent * count) as f32) / 100.0;
}

/** @brief `spell_warlock_drain_soul::OnPeriodicDamageCalculateAmount`. */
pub(super) fn drain_soul_damage_amount(hk: &super::AuraHook, world: &dyn ProcWorld, maps: &SpellMaps, amount: &mut f32) {
    if !is_soul_siphon_damage_spell(hk.spell, maps) {
        return;
    }
    if world.unit_exists(ProcUnit::Unit(hk.caster)) {
        apply_soul_siphon_damage_bonus(hk.spell, hk.caster, world, maps, amount);
    }
}

/** @brief `spell_warlock_curse_of_doom::OnPeriodicDamageAfterDeal`: a target the tick killed summons a Doomguard
 * one time in ten. */
pub(super) fn curse_of_doom_after_deal(hk: &super::AuraHook, world: &dyn ProcWorld, rng: &mut MtRand, out: &mut Vec<ProcAction>) {
    let caster = ProcUnit::Unit(hk.caster);
    if !world.unit_exists(caster) || world.unit_alive(ProcUnit::Owner) || rng.urand(0, 9) != 0 {
        return;
    }
    out.push(super::hook_cast(hk, caster, caster, 18662, false));
}


/** @brief `spell_warlock_rapid_deterioration::OnAuraValueCalculate`: -(6 + haste %) cast speed, half for rank 1. */
pub(super) fn rapid_deterioration_value(s: &SpellEntry, ctx: &super::AuraValueCtx, eff: usize, value: i32) -> i32 {
    if eff > 1 || !matches!(s.id, 52555 | 52556) {
        return value;
    }
    let cast_speed_mod = ctx.caster.as_ref().map_or(ctx.target_cast_speed_mod, |c| c.cast_speed_mod);
    // GetSpellHastePercent.
    let haste = if cast_speed_mod <= 0.0 {
        0.0
    } else {
        let inc = 100.0f32 / cast_speed_mod - 100.0;
        if inc > 0.0 { inc } else { 0.0 }
    };
    let mut increase = 6.0f32 + haste;
    if s.id == 52555 {
        increase *= 0.5;
    }
    super::float_to_int32(increase.ceil()).wrapping_neg()
}

/** @brief `spell_warlock_unleashed_potential_effect::OnAuraValueCalculate`: stack x fire (effect 0) or shadow (1)
 * spell power x the effect's percent. */
pub(super) fn unleashed_potential_effect_value(s: &SpellEntry, ctx: &super::AuraValueCtx, eff: usize, stack: u32, value: i32) -> i32 {
    if eff > 1 {
        return value;
    }
    let Some(power) = ctx.owner_spell_power else { return value };
    let school_power = power[eff];
    let percent = s.effect_base_points[eff].wrapping_add(s.effect_base_dice[eff] as i32);
    // uint32 stack times int32 power times int32 percent is unsigned, then float.
    let product = stack.wrapping_mul(school_power as u32).wrapping_mul(percent as u32);
    super::float_to_int32(product as f32 / 100.0)
}
