/*!
 * @brief spell_rogue.cpp proc hooks. Shadow of Death keeps the combo points and damage cap it read at apply
 * (`OnAfterApply`, not ported), so its proc fails as C++ does with no combo points.
 */

use tw_common::rng::MtRand;

use super::{ProcWorld, cast, custom};
use crate::defines::proc_ex::{PROC_EX_DODGE, PROC_EX_RESIST};
use crate::defines::proc_flag::{
    PROC_FLAG_TAKE_HARMFUL_SPELL, PROC_FLAG_TAKE_MELEE_ABILITY, PROC_FLAG_TAKE_MELEE_SWING,
};
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;

const BLADE_FLURRY_TRIGGER: u32 = 22482;
const CLEAN_ESCAPE_TRIGGER: u32 = 23583;
const HONOR_AMONG_THIEVES_TRIGGER: u32 = 52513;

/** @brief `spell_rogue_blade_flurry::OnProc`: the hit's unmitigated damage strikes a second enemy. */
pub(super) fn blade_flurry(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if eff != 1 {
        return ProcResult::CantTrigger;
    }
    if !ctx.victim_exists
        || !ctx.victim_alive
        || ctx.proc_spell.is_some_and(|p| p.id == BLADE_FLURRY_TRIGGER)
    {
        return ProcResult::Failed;
    }
    let Some(target) = ctx.world.random_enemy_near_owner(5.0, rng) else {
        return ProcResult::Failed;
    };
    let basepoints = (ctx.amount.wrapping_mul(100) / ctx.world.armor_reduced_100(None)) as i32;
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Unit(target),
        BLADE_FLURRY_TRIGGER,
        basepoints,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_rogue_clean_escape::OnProc`. */
pub(super) fn clean_escape(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive || ctx.proc_spell.is_none_or(|p| p.effect[0] == 0) {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, CLEAN_ESCAPE_TRIGGER, h));
    ProcResult::Ok
}

/** @brief `spell_rogue_honor_among_thieves::OnProc`: the rogue who cast the aura gains combo points, with the
 * proc event's cooldown on that rogue. */
pub(super) fn honor_among_thieves(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    cooldown: u32,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    let rogue = ProcUnit::Unit(h.caster);
    if !ctx.world.unit_alive(rogue) {
        return ProcResult::Failed;
    }
    if cooldown != 0
        && ctx
            .world
            .unit_has_cooldown(rogue, HONOR_AMONG_THIEVES_TRIGGER)
    {
        return ProcResult::Failed;
    }
    out.push(custom(
        rogue,
        rogue,
        HONOR_AMONG_THIEVES_TRIGGER,
        aura.amount,
        h,
    ));
    if cooldown != 0 {
        out.push(ProcAction::UnitCooldown {
            unit: rogue,
            spell: HONOR_AMONG_THIEVES_TRIGGER,
            seconds: cooldown,
        });
    }
    ProcResult::Ok
}

/** @brief `spell_rogue_improved_ambush::OnProc`. */
pub(super) fn improved_ambush(
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        h.spell.effect_trigger_spell[eff],
        aura.amount,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_rogue_setup::OnCheckProc`: a player dodging or resisting an attack, at the aura's chance.
 * `PLAYER_CHEAT_ALWAYS_PROC` has no counterpart. */
pub(super) fn setup_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
    rng: &mut MtRand,
) -> TriggerCheck {
    if !world.owner_is_player() || world.victim_guid() == 0 || !world.victim_alive() || !q.is_victim
    {
        return TriggerCheck::Failed;
    }
    if q.proc_flag
        & (PROC_FLAG_TAKE_MELEE_SWING | PROC_FLAG_TAKE_MELEE_ABILITY | PROC_FLAG_TAKE_HARMFUL_SPELL)
        == 0
    {
        return TriggerCheck::Failed;
    }
    if q.proc_extra & (PROC_EX_DODGE | PROC_EX_RESIST) == 0 {
        return TriggerCheck::Failed;
    }
    let chance = world.owner_chance_mod(aura_spell, aura_spell.proc_chance as f32);
    if f64::from(chance) > rng.rand_chance() {
        TriggerCheck::Ok
    } else {
        TriggerCheck::RollFailed
    }
}

/** @brief `spell_rogue_setup::OnProc`. */
pub(super) fn setup(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, h.spell.effect_trigger_spell[eff], h));
    ProcResult::Ok
}

/** @brief `spell_rogue_shadow_of_death::OnProc` with `m_comboPoints` 0 (see the module note). */
pub(super) fn shadow_of_death() -> ProcResult {
    ProcResult::Failed
}

/** @brief `spell_rogue_exploit_vulnerability::OnAuraValueCalculate`: 18 % / 30 % / 30 % of the caster's attack power. */
pub(super) fn exploit_vulnerability_value(ctx: &super::AuraValueCtx, eff: usize, value: i32) -> i32 {
    let Some(c) = &ctx.caster else { return value };
    let attack_power = c.attack_power;
    match eff {
        0 => super::float_to_int32(attack_power * 0.18),
        1 | 2 => super::float_to_int32(attack_power * 0.30),
        _ => value,
    }
}

/** @brief `spell_rogue_rupture_aura::OnAuraValueCalculate`: the bleed gains AP (with the versus bonus) x combo points (up
 * to 3) / 100. */
pub(super) fn rupture_value(s: &SpellEntry, ctx: &super::AuraValueCtx, eff: usize, value: i32) -> i32 {
    let Some(c) = &ctx.caster else { return value };
    if s.effect_apply_aura_name[eff] != crate::defines::aura::SPELL_AURA_PERIODIC_DAMAGE || !c.is_player {
        return value;
    }
    let combo = c.combo_points.min(3) as u8;
    // GetMeleeAttackPowerAgainst: float plus the int aura total.
    let attack_power = c.attack_power + c.ap_versus_target as f32;
    value.wrapping_add(super::float_to_int32(attack_power * f32::from(combo) / 100.0))
}

/** @brief `spell_rogue_cloaked_in_shadows::OnAuraValueCalculate`: the shield absorbs talent % of the caster's max health. */
pub(super) fn cloaked_in_shadows_value(ctx: &super::AuraValueCtx, eff: usize, value: i32) -> i32 {
    let Some(c) = &ctx.caster else { return value };
    if eff != 0 {
        return value;
    }
    let talent = |id: u32| c.auras.iter().find(|a| a.0 == id && a.1 == 0).map(|a| a.2);
    let Some(amount) = talent(52709).or_else(|| talent(52707)) else { return value };
    // uint32 max health times int32 amount: the product and the division are unsigned.
    (c.max_health.wrapping_mul(amount as u32) / 100) as i32
}
