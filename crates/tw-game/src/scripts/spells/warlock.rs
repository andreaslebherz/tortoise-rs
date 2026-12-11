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
