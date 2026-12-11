/*!
 * @brief spell_priest.cpp proc hooks. Not ported: Enlighten (tutor link), Lightwell (gameobject lookup).
 */

use super::{cast, custom, float_to_int32};
use crate::defines::proc_ex::PROC_EX_CRITICAL_HIT;
use crate::defines::proc_flag::PROC_FLAG_DEAL_HELPFUL_SPELL;
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell_maps::SpellMaps;

const SPELLFAMILY_PRIEST: u32 = 6;
/** @brief CF_PRIEST_PRAYER_OF_HEALING, CF_PRIEST_HEAL, CF_PRIEST_FLASH_HEAL, CF_PRIEST_GREATER_HEAL. */
const INSPIRATION_HEALS: u64 = 0xF << 9;
const BOOK_OF_PRAYER_MANA: u32 = 52942;
const VAMPIRIC_EMBRACE_HEAL: u32 = 15290;
const VAMPIRIC_TOUCH_R1: u32 = 45557;
const VAMPIRIC_TOUCH_R2: u32 = 45558;
const VAMPIRIC_TOUCH_MANA: u32 = 45966;

/** @brief spell_priest.cpp `CalculatePercentValue`. */
fn percent_of(value: i32, pct: i32) -> i32 {
    if value <= 0 || pct <= 0 {
        return 0;
    }
    (value as u64 * pct as u32 as u64 / 100) as i32
}

/** @brief `spell_priest_inspiration::OnCheckProc`. */
pub(super) fn inspiration_check(q: &ProcQuery) -> TriggerCheck {
    let Some(p) = q.proc_spell else {
        return TriggerCheck::Failed;
    };
    let heal =
        p.spell_family_name == SPELLFAMILY_PRIEST && p.spell_family_flags & INSPIRATION_HEALS != 0;
    if heal
        && q.proc_extra & PROC_EX_CRITICAL_HIT != 0
        && q.proc_flag & PROC_FLAG_DEAL_HELPFUL_SPELL != 0
    {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    }
}

/** @brief `spell_priest_book_of_prayer::OnCheckProc`; the state is `m_previousHealingSpell`. */
pub(super) fn book_of_prayer_check(
    q: &ProcQuery,
    previous: u32,
    maps: &SpellMaps,
) -> (TriggerCheck, Option<u32>) {
    let Some(p) = q.proc_spell else {
        return (TriggerCheck::Failed, None);
    };
    if p.id == BOOK_OF_PRAYER_MANA || q.proc_flag & PROC_FLAG_DEAL_HELPFUL_SPELL == 0 {
        return (TriggerCheck::Failed, None);
    }
    let current = maps.first_in_chain(p.id);
    if current == previous {
        return (TriggerCheck::Failed, None);
    }
    (TriggerCheck::Ok, Some(current))
}

/** @brief `spell_priest_book_of_prayer::OnProc`. */
pub(super) fn book_of_prayer(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    let mana = percent_of(ctx.world.power_cost(p) as i32, aura.amount);
    if mana <= 0 {
        return ProcResult::Failed;
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        BOOK_OF_PRAYER_MANA,
        mana,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_priest_vampiric_embrace::OnProc`: the aura sits on the enemy; its caster is the proc victim. */
pub(super) fn vampiric_embrace(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive || h.caster != ctx.world.victim_guid() {
        return ProcResult::Failed;
    }
    let heal = (aura.amount as u32).wrapping_mul(ctx.amount) / 100;
    out.push(custom(
        ProcUnit::Victim,
        ProcUnit::Victim,
        VAMPIRIC_EMBRACE_HEAL,
        heal as i32,
        h,
    ));
    let r1 = ctx.spells.get(VAMPIRIC_TOUCH_R1);
    let r2 = ctx.spells.get(VAMPIRIC_TOUCH_R2);
    let die = r1.map_or(0, |s| s.effect_die_sides[1]);
    let mut improved = match r2 {
        Some(s) if ctx.world.has_aura(ProcUnit::Victim, VAMPIRIC_TOUCH_R2) => {
            s.effect_base_points[1].wrapping_add(die) as u32
        }
        _ => 0,
    };
    if improved == 0
        && let Some(s) = r1
        && ctx.world.has_aura(ProcUnit::Victim, VAMPIRIC_TOUCH_R1)
    {
        improved = s.effect_base_points[1].wrapping_add(die) as u32;
    }
    if improved != 0 && ctx.amount != 0 {
        let mana = improved.wrapping_mul(ctx.amount) / 100;
        if mana != 0 {
            out.push(custom(
                ProcUnit::Victim,
                ProcUnit::Victim,
                VAMPIRIC_TOUCH_MANA,
                mana as i32,
                h,
            ));
        }
    }
    ProcResult::Ok
}

/** @brief `spell_priest_shadowguard::OnProc`. */
pub(super) fn shadowguard(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    let spell = match h.spell.id {
        18137 => 28377,
        19308 => 28378,
        19309 => 28379,
        19310 => 28380,
        19311 => 28381,
        19312 => 28382,
        _ => return ProcResult::Failed,
    };
    out.push(cast(ProcUnit::Victim, spell, h));
    ProcResult::Ok
}

/** @brief `spell_priest_blessed_recovery::OnProc`. */
pub(super) fn blessed_recovery(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let spell = match h.spell.id {
        27811 => 27813,
        27815 => 27817,
        _ => 27818,
    };
    let heal = ctx.amount.wrapping_mul(aura.amount as u32) / 100 / 3;
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        spell,
        heal as i32,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_priest_elunes_grace::OnProc` (removed in 1.17.2, still bound). Cast without `by` aura in C++. */
pub(super) fn elunes_grace(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let mut a = custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        h.spell.effect_trigger_spell[eff],
        float_to_int32(ctx.world.owner_agility()),
        h,
    );
    if let ProcAction::CastCustom { by_spell, .. } = &mut a {
        *by_spell = 0;
    }
    out.push(a);
    ProcResult::Ok
}

/** @brief `spell_priest_power_word_shield_aura::OnAfterApply`: a broken shield with Resurgent Shield (45560)
 * gives the priest Resurgence (51477): holy power of the talent's percent of the starting absorb, the same as
 * healing, and a refund of its percent of the shield's mana cost. */
pub(super) fn power_word_shield_aura_after_apply(hk: &super::AuraHook, world: &dyn super::ProcWorld, out: &mut Vec<ProcAction>) {
    use crate::aura::remove_mode::AURA_REMOVE_BY_SHIELD_BREAK;
    use crate::defines::aura::SPELL_AURA_SCHOOL_ABSORB;
    if hk.apply || hk.remove_mode != AURA_REMOVE_BY_SHIELD_BREAK || hk.aura_type != SPELL_AURA_SCHOOL_ABSORB {
        return;
    }
    let caster = ProcUnit::Unit(hk.caster);
    if !world.unit_exists(caster) {
        return;
    }
    if !world.unit_auras(caster).iter().any(|a| a.spell == 45560 && a.eff == 0) {
        return;
    }
    let power = percent_of(hk.initial_absorb, world.spell_simple_value(45560, 0));
    let mana = percent_of(hk.spell.mana_cost as i32, world.spell_simple_value(45560, 1));
    out.push(ProcAction::CastCustom { caster, target: caster, spell: 51477, bp: [Some(power), Some(power), Some(mana)], by_spell: hk.spell.id, cast_item: 0 });
}

