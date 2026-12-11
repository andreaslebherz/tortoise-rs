/*!
 * @brief spell_warrior.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{ModEdit, ModHook, cast, custom};
use crate::aura::SpellMod;
use crate::defines::aura::SPELL_AURA_ADD_FLAT_MODIFIER;
use crate::defines::class_flag::CF_WARRIOR_SLAM;
use crate::defines::spellmod::SPELLMOD_CASTING_TIME;
use crate::defines::aura::SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK;
use crate::defines::internal::SPELL_INTERNAL_DIRECT_DAMAGE;
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};

const DEATH_WISH: u32 = 12328;
const RECKLESSNESS: u32 = 1719;
const ENRAGE: [u32; 5] = [12880, 14201, 14202, 14203, 14204];
const BLOOD_DRINKER_HEAL: u32 = 51619;
const SWEEPING_STRIKES_TRIGGER: u32 = 12723;
const SWEEPING_STRIKES_EXTRA_ATTACK: u32 = 26654;
const WHIRLWIND: u32 = 1680;
const EXECUTE_TRIGGER: u32 = 20647;
const RETALIATION_TRIGGER: u32 = 22858;
const ATTACK_DISTANCE: f32 = 5.0;

/** @brief `spell_warrior_flurry::OnProc`: the cast speed part must not consume a charge. */
pub(super) fn flurry(eff: usize, aura: &ProcAura) -> Option<ProcResult> {
    (eff == 1 && aura.aura_type == SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK)
        .then_some(ProcResult::CantTrigger)
}

/** @brief `spell_warrior_blood_drinker::OnProc`. */
pub(super) fn blood_drinker(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let enraged = [DEATH_WISH, RECKLESSNESS]
        .iter()
        .chain(&ENRAGE)
        .any(|&s| ctx.world.has_aura(ProcUnit::Owner, s));
    if !enraged {
        return ProcResult::Failed;
    }
    let heal =
        ((ctx.owner_max_health as i32).wrapping_mul(aura.amount.wrapping_add(1)) / 10000).max(1);
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        BLOOD_DRINKER_HEAL,
        heal,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_warrior_sweeping_strikes::OnProc`; `spell_adrift_strikes` is a verbatim copy in C++. */
pub(super) fn sweeping_strikes(
    ctx: &ProcContext,
    h: &ProcHolder,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    let proc_id = ctx.proc_spell.map(|p| p.id);
    if matches!(
        proc_id,
        Some(SWEEPING_STRIKES_EXTRA_ATTACK | SWEEPING_STRIKES_TRIGGER)
    ) {
        return ProcResult::Failed;
    }
    if ctx
        .proc_spell
        .is_some_and(|p| p.internal & SPELL_INTERNAL_DIRECT_DAMAGE == 0)
    {
        return ProcResult::Failed;
    }
    if ctx.amount == 0 {
        return ProcResult::Failed;
    }
    let radius = if proc_id == Some(WHIRLWIND) {
        8.0
    } else {
        ATTACK_DISTANCE
    };
    let w = ctx.world;
    let Some(target) = w.random_enemy_near_owner(radius, rng) else {
        return ProcResult::Ok;
    };
    // uint32 arithmetic as in C++ (damage and the armor reductions are unsigned).
    let scaled = || {
        let initial = (ctx.amount.wrapping_mul(100) / w.armor_reduced_100(None)) as i32;
        ((initial as u32).wrapping_mul(w.armor_reduced_100(Some(target))) / 100) as i32
    };
    let mut basepoints = 0;
    let mut spell = SWEEPING_STRIKES_TRIGGER;
    if proc_id == Some(EXECUTE_TRIGGER)
        && w.victim_health_pct() <= 20.0
        && w.health_pct(target) > 20.0
    {
        spell = SWEEPING_STRIKES_EXTRA_ATTACK;
    } else {
        basepoints = scaled();
    }
    let target = ProcUnit::Unit(target);
    out.push(if basepoints != 0 {
        custom(ProcUnit::Owner, target, spell, basepoints, h)
    } else {
        cast(target, spell, h)
    });
    ProcResult::Ok
}

/** @brief `spell_warrior_retaliation::OnProc`. */
pub(super) fn retaliation(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.world.owner_faces_victim() || !ctx.world.owner_can_react() {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, RETALIATION_TRIGGER, h));
    ProcResult::Ok
}

/** @brief `spell_warrior_flurry::OnAfterApply`: Flurry hastes swings only, so the general cast speed change is
 * undone, and Slam gets the haste as a flat cast-time mod instead. The state holds the reduction of the mod the
 * C++ keeps in `m_slamCastTimeMod` (0 = none). */
pub fn flurry_after_apply(h: &ModHook, out: &mut Vec<ModEdit>) {
    if h.eff != 1 || h.aura_type != SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK || !h.owner_is_player {
        return;
    }
    out.push(ModEdit::CastTimePercent(h.amount, !h.apply));
    let slam_mod = |reduction: i32| SpellMod {
        op: SPELLMOD_CASTING_TIME,
        kind: SPELL_AURA_ADD_FLAT_MODIFIER,
        value: -reduction,
        mask: 1u64 << CF_WARRIOR_SLAM,
        spell: h.spell.id,
        charges: 0,
        serial: 0,
    };
    if h.apply {
        if h.script_state != 0 {
            return;
        }
        let Some(slam) = h.slam_cast_time else { return };
        if slam <= 0 {
            return;
        }
        let hasted = slam.wrapping_mul(100) / (100i32.wrapping_add(h.amount));
        let reduction = slam.wrapping_sub(hasted);
        if reduction <= 0 {
            return;
        }
        out.push(ModEdit::ScriptMod(slam_mod(reduction), true));
        out.push(ModEdit::State(reduction as u64));
    } else if h.script_state != 0 {
        out.push(ModEdit::ScriptMod(slam_mod(h.script_state as i32), false));
        out.push(ModEdit::State(0));
    }
}

