/*!
 * @brief spell_special.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use crate::defines::proc_ex::PROC_EX_CAST_END;
use crate::defines::proc_flag::PROC_FLAG_DEAL_HARMFUL_SPELL;
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcResult, ProcUnit};

/** @brief `spell_freezing_cold_passive::OnCheckProc`: 10 % on landed harmful spells. */
pub(super) fn freezing_cold_passive_check(q: &ProcQuery, rng: &mut MtRand) -> TriggerCheck {
    if q.proc_spell.is_none()
        || q.proc_extra & PROC_EX_CAST_END != 0
        || q.proc_flag & PROC_FLAG_DEAL_HARMFUL_SPELL == 0
    {
        return TriggerCheck::Failed;
    }
    if 10 > rng.urand(0, 99) {
        TriggerCheck::Ok
    } else {
        TriggerCheck::RollFailed
    }
}

/** @brief `spell_vampirism::OnProc`: heals the owner for a share of the damage, at least 1. */
pub(super) fn vampirism(
    ctx: &ProcContext,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if ctx.amount <= 1 || !ctx.owner_alive {
        return ProcResult::Failed;
    }
    let heal = ((aura.amount as u32).wrapping_mul(ctx.amount) / 100).max(1) as i32;
    out.push(ProcAction::ModifyHealth { amount: heal });
    ProcResult::Ok
}

/** @brief `spell_shadowmeld::OnAfterApply`: players get the stealth part as a second aura. */
pub(super) fn shadowmeld_after_apply(hk: &super::AuraHook, world: &dyn super::ProcWorld, out: &mut Vec<ProcAction>) {
    if !world.owner_is_player() {
        return;
    }
    out.push(if hk.apply {
        super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, 21009, true)
    } else {
        super::hook_remove(ProcUnit::Owner, 21009)
    });
}

/** @brief `spell_dust_of_disappearance::OnAfterApply`: reappearing casts the follow-up. */
pub(super) fn dust_of_disappearance_after_apply(hk: &super::AuraHook, out: &mut Vec<ProcAction>) {
    use crate::aura::remove_mode::{AURA_REMOVE_BY_CANCEL, AURA_REMOVE_BY_EXPIRE};
    if !hk.apply && matches!(hk.remove_mode, AURA_REMOVE_BY_EXPIRE | AURA_REMOVE_BY_CANCEL) {
        out.push(super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, 52504, true));
    }
}

/** @brief Removal by cancel that C++ schedules 1 ms later (the intents run after the hook anyway). */
fn cancel_later(spell: u32) -> ProcAction {
    ProcAction::RemoveAuras { unit: ProcUnit::Owner, spell, caster: None, mode: crate::aura::remove_mode::AURA_REMOVE_BY_CANCEL }
}

/** @brief `spell_wisdom_of_the_makaru::OnAfterApply`: at 10 stacks the trigger spell fires and the stacks go. */
pub(super) fn wisdom_of_the_makaru_after_apply(hk: &super::AuraHook, out: &mut Vec<ProcAction>) {
    if !hk.apply || hk.stack < 10 {
        return;
    }
    let trigger = hk.spell.effect_trigger_spell[hk.eff];
    if trigger != 0 {
        out.push(super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, trigger, false));
    }
    out.push(cancel_later(hk.spell.id));
}

/** @brief `spell_frostfire::OnAfterApply`: at 10 stacks the caster detonates it on the target. */
pub(super) fn frostfire_after_apply(hk: &super::AuraHook, world: &dyn super::ProcWorld, out: &mut Vec<ProcAction>) {
    if !hk.apply || hk.stack < 10 {
        return;
    }
    let caster = ProcUnit::Unit(hk.caster);
    if world.unit_exists(caster) {
        out.push(super::hook_cast(hk, caster, ProcUnit::Owner, 51278, false));
        out.push(super::hook_cast(hk, caster, ProcUnit::Owner, 51279, false));
    }
    out.push(cancel_later(hk.spell.id));
}

/** @brief `spell_spell_momentum_passive::OnPeriodicDummy`: the effect's trigger spell is up while moving and
 * removed while standing. */
pub(super) fn spell_momentum_passive_dummy(hk: &super::AuraHook, world: &dyn super::ProcWorld, out: &mut Vec<ProcAction>) {
    let trigger = hk.spell.effect_trigger_spell[hk.eff];
    if trigger == 0 {
        return;
    }
    if world.owner_moving() {
        out.push(super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, trigger, false));
    } else {
        out.push(super::hook_remove(ProcUnit::Owner, trigger));
    }
}

