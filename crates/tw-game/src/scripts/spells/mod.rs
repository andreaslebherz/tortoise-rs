/*!
 * @brief scripts/spells: the `AuraScript` proc hooks, one module per spell_<class>.cpp. Scripts are bound by
 * `spell_template.script_name` and dispatched here by that name. L1-checked against the C++ bodies by
 * tests/proc_script_parity.rs.
 */

mod priest;
mod warrior;

use tw_common::rng::MtRand;

use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry};
use crate::spell_maps::SpellMaps;

/** @brief Unit queries the scripts make; the world answers them (mangosd-rs `WorldView`). */
pub trait ProcWorld {
    /** @brief `HasAura(spell)` of the owner, the victim or another unit. */
    fn has_aura(&self, unit: ProcUnit, spell: u32) -> bool;
    /** @brief The victim's GUID (0 without one). */
    fn victim_guid(&self) -> u64;
    /** @brief `Spell::CalculatePowerCost(spell, owner)`. */
    fn power_cost(&self, spell: &SpellEntry) -> u32;
    /** @brief `owner->GetStat(STAT_AGILITY)`. */
    fn owner_agility(&self) -> f32;
    /** @brief `owner->HasInArc(victim)`. */
    fn owner_faces_victim(&self) -> bool;
    /** @brief `!owner->HasUnitState(UNIT_STAT_CAN_NOT_REACT)`. */
    fn owner_can_react(&self) -> bool;
    /** @brief `victim->GetHealthPercent()`. */
    fn victim_health_pct(&self) -> f32;
    /** @brief `owner->SelectRandomUnfriendlyTarget(victim, radius, false, true, true)`. */
    fn random_enemy_near_owner(&self, radius: f32, rng: &mut MtRand) -> Option<u64>;
    /** @brief `GetHealthPercent()` of another unit. */
    fn health_pct(&self, guid: u64) -> f32;
    /** @brief `owner->CalcArmorReducedDamage(unit, 100)`; None is the victim. */
    fn armor_reduced_100(&self, guid: Option<u64>) -> u32;
}

/** @brief A world with no other units (callers without one). */
pub struct NoWorld;

impl ProcWorld for NoWorld {
    fn has_aura(&self, _: ProcUnit, _: u32) -> bool {
        false
    }
    fn victim_guid(&self) -> u64 {
        0
    }
    fn power_cost(&self, _: &SpellEntry) -> u32 {
        0
    }
    fn owner_agility(&self) -> f32 {
        0.0
    }
    fn owner_faces_victim(&self) -> bool {
        true
    }
    fn owner_can_react(&self) -> bool {
        true
    }
    fn victim_health_pct(&self) -> f32 {
        100.0
    }
    fn random_enemy_near_owner(&self, _: f32, _: &mut MtRand) -> Option<u64> {
        None
    }
    fn health_pct(&self, _: u64) -> f32 {
        100.0
    }
    fn armor_reduced_100(&self, _: Option<u64>) -> u32 {
        100
    }
}

/** @brief `OnProc` of the holder's script; None when it has none or it defers to the aura type handler. */
pub fn on_proc(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    Some(match h.spell.script_name.as_str() {
        "spell_warrior_flurry" => return warrior::flurry(eff, aura),
        "spell_warrior_blood_drinker" => warrior::blood_drinker(ctx, h, aura, out),
        "spell_warrior_sweeping_strikes" | "spell_adrift_strikes" => {
            warrior::sweeping_strikes(ctx, h, rng, out)
        }
        "spell_warrior_retaliation" => warrior::retaliation(ctx, h, out),
        "spell_priest_book_of_prayer" => priest::book_of_prayer(ctx, h, aura, out),
        "spell_priest_vampiric_embrace" => priest::vampiric_embrace(ctx, h, aura, out),
        "spell_priest_shadowguard" => priest::shadowguard(ctx, h, out),
        "spell_priest_blessed_recovery" => priest::blessed_recovery(ctx, h, aura, out),
        "spell_priest_elunes_grace" => priest::elunes_grace(ctx, h, eff, out),
        _ => return None,
    })
}

/** @brief `OnCheckProc` of the aura's script, with the holder's new script state. */
pub fn on_check_proc(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    state: u32,
    maps: &SpellMaps,
) -> Option<(TriggerCheck, Option<u32>)> {
    match aura_spell.script_name.as_str() {
        "spell_priest_inspiration" => Some((priest::inspiration_check(q), None)),
        "spell_priest_book_of_prayer" => Some(priest::book_of_prayer_check(q, state, maps)),
        _ => None,
    }
}

/** @brief `CastCustomSpell` with base point 0 set. */
fn custom(caster: ProcUnit, target: ProcUnit, spell: u32, bp0: i32, h: &ProcHolder) -> ProcAction {
    let mut bp = [0; MAX_EFFECT_INDEX];
    bp[0] = bp0;
    ProcAction::CastCustom {
        caster,
        target,
        spell,
        bp,
        by_spell: h.spell.id,
        cast_item: 0,
    }
}

/** @brief Triggered `CastSpell` by the owner. */
fn cast(target: ProcUnit, spell: u32, h: &ProcHolder) -> ProcAction {
    ProcAction::Cast {
        caster: ProcUnit::Owner,
        target,
        spell,
        by_spell: h.spell.id,
        cast_item: 0,
    }
}
