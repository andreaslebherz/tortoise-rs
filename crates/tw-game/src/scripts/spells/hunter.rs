/*!
 * @brief spell_hunter.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{ProcWorld, cast, custom};
use crate::defines::aura::SPELL_AURA_DUMMY;
use crate::defines::proc_ex::{PROC_EX_CRITICAL_HIT, PROC_EX_NORMAL_HIT};
use crate::defines::proc_flag::{
    PROC_FLAG_DEAL_MELEE_ABILITY, PROC_FLAG_DEAL_MELEE_SWING, PROC_FLAG_DEAL_RANGED_ATTACK,
};
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};

const SPELLFAMILY_HUNTER: u32 = 9;
const CF_AIMED_SHOT: u64 = 1 << 17;
const RANGED_ATTACK: usize = 2;
/** @brief Raptor Strike, Arcane Shot and Steady Shot, all ranks. */
const COORDINATED_ASSAULT_SPELLS: [u32; 24] = [
    2973, 14260, 14261, 14262, 14263, 14264, 14265, 14266, 3044, 14281, 14282, 14283, 14284, 14285,
    14286, 14287, 3035, 3036, 3037, 3038, 3668, 45970, 45972, 45974,
];
const ASPECT_OF_THE_HAWK: [u32; 7] = [13165, 14318, 14319, 14320, 14321, 14322, 25296];
const ASPECT_OF_THE_WOLF: [u32; 7] = [45650, 51496, 51497, 51498, 51499, 51500, 51501];
const AIMED_SHOT: [u32; 7] = [19434, 20900, 20901, 20902, 20903, 20904, 27632];
const SWIFT_ASPECTS: [u32; 5] = [19552, 19553, 19554, 19555, 19556];
const QUICK_SHOTS: [u32; 5] = [51547, 51548, 51549, 51550, 51551];
const QUICK_STRIKES: [u32; 5] = [51542, 51543, 51544, 51545, 51546];
const EXPLOSIVE_AMMUNITION: u32 = 58109;
const POISONOUS_AMMUNITION: u32 = 58110;
const ENCHANTED_AMMUNITION: u32 = 58111;
const IMPROVED_MEND_PET_DISPEL: u32 = 24406;
const LOCK_AND_LOAD_AURA: u32 = 52921;
const PIERCING_SHOTS: u32 = 51514;

/** @brief `HasAspectOfTheWolf(owner)`. */
fn has_wolf(world: &dyn ProcWorld) -> bool {
    ASPECT_OF_THE_WOLF
        .iter()
        .any(|&s| world.has_aura(ProcUnit::Owner, s))
}

/** @brief The common opener of the hunter checks: dealt (not taken) against a living victim. */
fn dealt_to_living(q: &ProcQuery, world: &dyn ProcWorld) -> bool {
    !q.is_victim && world.victim_guid() != 0 && world.victim_alive()
}

/** @brief `spell_hunter_coordinated_assault::OnCheckProc`: Raptor Strike, Arcane Shot and Steady Shot only. */
pub(super) fn coordinated_assault_check(
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    if !dealt_to_living(q, world) {
        return Some(TriggerCheck::Failed);
    }
    let Some(p) = q
        .proc_spell
        .filter(|p| p.spell_family_name == SPELLFAMILY_HUNTER)
    else {
        return Some(TriggerCheck::Failed);
    };
    if COORDINATED_ASSAULT_SPELLS.contains(&p.id) {
        None
    } else {
        Some(TriggerCheck::Failed)
    }
}

/** @brief `spell_hunter_experimental_ammunition::OnCheckProc`: Aimed Shot hits and crits, decided here. */
pub(super) fn experimental_ammunition_check(q: &ProcQuery, world: &dyn ProcWorld) -> TriggerCheck {
    let aimed = q.proc_spell.is_some_and(|p| {
        p.spell_family_name == SPELLFAMILY_HUNTER && p.spell_family_flags & CF_AIMED_SHOT != 0
    });
    if dealt_to_living(q, world)
        && aimed
        && q.proc_extra & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) != 0
    {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    }
}

/** @brief `spell_hunter_experimental_ammunition::OnProc`: cycles explosive, poisonous, enchanted ammunition,
 * each worth a share of the hit; the holder remembers the next one (`m_nextState`, 0 = explosive). */
pub(super) fn experimental_ammunition(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive || ctx.amount == 0 {
        return ProcResult::Failed;
    }
    let w = ctx.world;
    let mut next = if h.script_state == 0 {
        EXPLOSIVE_AMMUNITION
    } else {
        h.script_state as u32
    };
    if w.has_aura(ProcUnit::Owner, EXPLOSIVE_AMMUNITION) {
        next = POISONOUS_AMMUNITION;
    } else if w.has_aura(ProcUnit::Owner, POISONOUS_AMMUNITION) {
        next = ENCHANTED_AMMUNITION;
    } else if w.has_aura(ProcUnit::Owner, ENCHANTED_AMMUNITION) {
        next = EXPLOSIVE_AMMUNITION;
    }
    // uint32 damage times a non-negative int32: the product is unsigned.
    let elemental = (ctx
        .amount
        .wrapping_mul(aura.amount.wrapping_add(1).max(0) as u32)
        / 100) as i32;
    if elemental == 0 {
        return ProcResult::Failed;
    }
    for s in [
        EXPLOSIVE_AMMUNITION,
        POISONOUS_AMMUNITION,
        ENCHANTED_AMMUNITION,
    ] {
        out.push(ProcAction::RemoveSpell { spell: s });
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Victim,
        next,
        elemental,
        h,
    ));
    let state = match next {
        EXPLOSIVE_AMMUNITION => POISONOUS_AMMUNITION,
        POISONOUS_AMMUNITION => ENCHANTED_AMMUNITION,
        _ => EXPLOSIVE_AMMUNITION,
    };
    out.push(ProcAction::HolderState { state: state.into() });
    ProcResult::Ok
}

/** @brief `spell_hunter_improved_mend_pet::OnProc`: a talent-percent chance to dispel the pet. */
pub(super) fn improved_mend_pet(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    if aura.amount <= rng.irand(0, 99) {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, IMPROVED_MEND_PET_DISPEL, h));
    ProcResult::Ok
}

/** @brief `spell_hunter_improved_primal_aspects::OnCheckProc`: melee in Aspect of the Wolf. */
pub(super) fn improved_primal_aspects_check(
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    if q.is_victim
        || q.proc_flag & (PROC_FLAG_DEAL_MELEE_SWING | PROC_FLAG_DEAL_MELEE_ABILITY) == 0
        || !has_wolf(world)
    {
        return Some(TriggerCheck::Failed);
    }
    None
}

/** @brief `spell_hunter_improved_primal_aspects::OnProc`: effect 1 heals the owner for a share of the hit. */
pub(super) fn improved_primal_aspects(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if ctx.amount == 0 {
        return ProcResult::Failed;
    }
    if eff != 1 || aura.aura_type != SPELL_AURA_DUMMY {
        return ProcResult::CantTrigger;
    }
    let heal = ctx.amount.wrapping_mul(aura.amount as u32) / 100;
    if heal == 0 {
        return ProcResult::Failed;
    }
    out.push(ProcAction::Heal {
        amount: heal,
        spell: h.spell.id,
    });
    ProcResult::Ok
}

/** @brief `OnCheckProc` of Lock and Load and Piercing Shots: dealt to a living victim. */
pub(super) fn alive_victim_check(q: &ProcQuery, world: &dyn ProcWorld) -> Option<TriggerCheck> {
    if dealt_to_living(q, world) {
        None
    } else {
        Some(TriggerCheck::Failed)
    }
}

/** @brief `spell_hunter_lock_and_load::OnProc`: Aimed Shot is ready again. */
pub(super) fn lock_and_load(h: &ProcHolder, out: &mut Vec<ProcAction>) -> ProcResult {
    for spell in AIMED_SHOT {
        out.push(ProcAction::ClearCooldown { spell });
    }
    out.push(cast(ProcUnit::Owner, LOCK_AND_LOAD_AURA, h));
    ProcResult::Ok
}

/** @brief `spell_hunter_piercing_shots::OnProc`: a bleed worth a share of the hit, spread over its ticks. */
pub(super) fn piercing_shots(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive || ctx.amount == 0 {
        return ProcResult::Failed;
    }
    let percent = aura.amount.max(0);
    if percent == 0 {
        return ProcResult::Failed;
    }
    let mut ticks = 1u32;
    if let Some(p) = ctx.spells.get(PIERCING_SHOTS) {
        let duration = ctx.world.spell_duration(p);
        let amplitude = p.effect_amplitude[0];
        if duration > 0 && amplitude != 0 {
            ticks = (duration as u32 / amplitude).max(1);
        }
    }
    let total = (ctx.amount.wrapping_mul(percent as u32) / 100) as i32;
    let tick = total.wrapping_div(ticks as i32);
    if tick <= 0 {
        return ProcResult::Failed;
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Victim,
        PIERCING_SHOTS,
        tick,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_hunter_swift_aspects::OnCheckProc`: ranged auto shots in Hawk, white melee in Wolf. */
pub(super) fn swift_aspects_check(q: &ProcQuery, world: &dyn ProcWorld) -> Option<TriggerCheck> {
    if q.is_victim {
        return Some(TriggerCheck::Failed);
    }
    let hawk = ASPECT_OF_THE_HAWK
        .iter()
        .any(|&s| world.has_aura(ProcUnit::Owner, s));
    if q.proc_flag & PROC_FLAG_DEAL_RANGED_ATTACK != 0 && q.att == RANGED_ATTACK && hawk {
        return None;
    }
    if q.proc_flag & PROC_FLAG_DEAL_MELEE_SWING != 0 && q.att < RANGED_ATTACK && has_wolf(world) {
        return None;
    }
    Some(TriggerCheck::Failed)
}

/** @brief `spell_hunter_swift_aspects::OnProc`: Quick Shots or Quick Strikes of the talent's rank. */
pub(super) fn swift_aspects(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(rank) = SWIFT_ASPECTS.iter().position(|&s| s == h.spell.id) else {
        return ProcResult::Failed;
    };
    if ctx.proc_flag & PROC_FLAG_DEAL_RANGED_ATTACK != 0 {
        out.push(cast(ProcUnit::Owner, QUICK_SHOTS[rank], h));
        return ProcResult::Ok;
    }
    if ctx.proc_flag & PROC_FLAG_DEAL_MELEE_SWING != 0 {
        out.push(cast(ProcUnit::Owner, QUICK_STRIKES[rank], h));
        return ProcResult::Ok;
    }
    ProcResult::Failed
}

/** @brief `spell_hunter_eyes_of_the_beast::OnAfterApply`: the talent's bond buff follows the possession. */
pub(super) fn eyes_of_the_beast_after_apply(hk: &super::AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    let caster = ProcUnit::Unit(hk.caster);
    if !world.unit_exists(caster) {
        return;
    }
    let bond = if world.unit_has_spell(caster, 19557) {
        45662
    } else if world.unit_has_spell(caster, 19558) {
        45663
    } else {
        return;
    };
    out.push(if hk.apply { super::hook_cast(hk, caster, caster, bond, false) } else { super::hook_remove(caster, bond) });
}
