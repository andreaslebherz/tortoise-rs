/*!
 * @brief spells_turtle.cpp aura hooks.
 */

use super::{AuraHook, ProcWorld, hook_cast};
use crate::aura::remove_mode::AURA_REMOVE_BY_EXPIRE;
use crate::proc_handler::{ProcAction, ProcUnit};

/** @brief Taming quest channel to its credit spell. */
const TAMING_CREDIT: [(u32, u32); 18] = [
    (44000, 44001),
    (44002, 44003),
    (44004, 44005),
    (44006, 44007),
    (44008, 44009),
    (44010, 44011),
    (44012, 44013),
    (44014, 44015),
    (44016, 44017),
    (44018, 44019),
    (44020, 44021),
    (44022, 44023),
    (46700, 46701),
    (46702, 46703),
    (46704, 46705),
    (46090, 46091),
    (46092, 46093),
    (46094, 46095),
];

/** @brief `spell_turtle_taming_quest_credit::OnBeforeApply`: a taming channel that runs out credits the quest. */
pub(super) fn taming_quest_credit_before_apply(
    hk: &AuraHook,
    world: &dyn ProcWorld,
    out: &mut Vec<ProcAction>,
) {
    if hk.apply || hk.remove_mode != AURA_REMOVE_BY_EXPIRE || !world.unit_alive(ProcUnit::Owner) {
        return;
    }
    let caster = ProcUnit::Unit(hk.caster);
    if !world.unit_exists(caster) || !world.unit_alive(caster) {
        return;
    }
    if let Some(&(_, credit)) = TAMING_CREDIT.iter().find(|c| c.0 == hk.spell.id) {
        out.push(hook_cast(hk, caster, ProcUnit::Owner, credit, true));
    }
}
