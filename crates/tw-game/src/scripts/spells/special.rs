/*!
 * @brief spell_special.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use crate::defines::proc_ex::PROC_EX_CAST_END;
use crate::defines::proc_flag::PROC_FLAG_DEAL_HARMFUL_SPELL;
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcResult};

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
