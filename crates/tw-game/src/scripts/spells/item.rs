/*!
 * @brief spell_item.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{ProcWorld, cast, custom, float_to_int32};
use crate::defines::effect::SPELL_EFFECT_HEAL;
use crate::defines::internal::SPELL_INTERNAL_AOE;
use crate::defines::powers::{POWER_ENERGY, POWER_MANA, POWER_RAGE};
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;

const SPELLFAMILY_PRIEST: u32 = 6;
const SPELLFAMILY_DRUID: u32 = 7;
const SPELLFAMILY_PALADIN: u32 = 10;
const SPELLFAMILY_SHAMAN: u32 = 11;
const CF_DRUID_REJUVENATION: u64 = 1 << 4;
const CF_DRUID_HEALING_TOUCH: u64 = 1 << 5;
const CF_DRUID_REGROWTH: u64 = 1 << 6;
const CF_PRIEST_GREATER_HEAL: u64 = 1 << 12;
const CF_SHAMAN_HEALING_WAVE: u64 = 1 << 6;
const CF_PALADIN_HOLY_LIGHT: u64 = (1 << 14) | (1 << 31);

/** @brief `IsFitToFamily<family, flags...>`. */
fn fits(p: &SpellEntry, family: u32, flags: u64) -> bool {
    p.spell_family_name == family && p.spell_family_flags & flags != 0
}

/** @brief `GetClassBuffForTarget`: the buff for the victim's class role, 0 for none. */
fn class_buff(world: &dyn ProcWorld, healer: u32, caster: u32, melee: u32, armor: u32) -> u32 {
    match world.victim_class() {
        2 | 5 | 7 | 11 => healer,
        8 | 9 => caster,
        3 | 4 => melee,
        1 => armor,
        _ => 0,
    }
}

/** @brief `spell_item_bonus_healing::OnCheckProc`: only heals on targets at or below half health. */
pub(super) fn bonus_healing_check(q: &ProcQuery, world: &dyn ProcWorld) -> Option<TriggerCheck> {
    if q.proc_spell.is_none() || (world.victim_guid() != 0 && world.victim_health_pct() > 50.0) {
        return Some(TriggerCheck::Failed);
    }
    None
}

/** @brief `spell_item_corrupted_healing::OnProc`. */
pub(super) fn corrupted_healing(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists
        || !ctx
            .proc_spell
            .is_some_and(|p| p.has_effect(SPELL_EFFECT_HEAL))
    {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, 23402, h));
    ProcResult::Ok
}

/** @brief `spell_item_dreamwalker_healing_touch::OnProc`: refunds 30 % of the mana cost. */
pub(super) fn dreamwalker_healing_touch(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        28742,
        (p.mana_cost.wrapping_mul(30) / 100) as i32,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_item_dreamwalker_regrowth::OnProc`. */
pub(super) fn dreamwalker_regrowth(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists
        || !ctx.victim_alive
        || !ctx
            .proc_spell
            .is_some_and(|p| fits(p, SPELLFAMILY_DRUID, CF_DRUID_REGROWTH))
    {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, 28750, h));
    ProcResult::Ok
}

/** @brief `spell_item_dreamwalker_rejuvenation::OnProc`: restores the target's own power type. */
pub(super) fn dreamwalker_rejuvenation(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists
        || !ctx.victim_alive
        || !ctx
            .proc_spell
            .is_some_and(|p| fits(p, SPELLFAMILY_DRUID, CF_DRUID_REJUVENATION))
    {
        return ProcResult::Failed;
    }
    let spell = match ctx.world.victim_power_type() {
        POWER_MANA => 28722,
        POWER_RAGE => 28723,
        POWER_ENERGY => 28724,
        _ => return ProcResult::Failed,
    };
    out.push(cast(ProcUnit::Victim, spell, h));
    ProcResult::Ok
}

/** @brief Item procs that only cast a spell on the owner: Greater Heal (T3), Healing Touch refund, Lesser
 * Healing Wave relic. */
pub(super) fn self_cast(h: &ProcHolder, spell: u32, out: &mut Vec<ProcAction>) -> ProcResult {
    out.push(cast(ProcUnit::Owner, spell, h));
    ProcResult::Ok
}

/** @brief `spell_item_holy_power` / `spell_item_totemic_power::OnProc`: a buff by the target's role. */
pub(super) fn class_buff_proc(
    ctx: &ProcContext,
    h: &ProcHolder,
    buffs: [u32; 4],
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let spell = class_buff(ctx.world, buffs[0], buffs[1], buffs[2], buffs[3]);
    if spell == 0 {
        return ProcResult::Failed;
    }
    out.push(cast(ProcUnit::Victim, spell, h));
    ProcResult::Ok
}

/** @brief `spell_item_mana_surge::OnProc`: 35 % of the mana cost back. */
pub(super) fn mana_surge(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        23571,
        (p.mana_cost.wrapping_mul(35) / 100) as i32,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_item_oracle_healing_bonus::OnProc`: heals for 10 % of the amount. */
pub(super) fn oracle_healing_bonus(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let heal = float_to_int32(ctx.amount as f32 * 0.1);
    if heal == 0 {
        return ProcResult::Failed;
    }
    out.push(custom(ProcUnit::Owner, ProcUnit::Owner, 26170, heal, h));
    ProcResult::Ok
}

/** @brief `spell_item_persistent_shield::OnProc`: absorb shield worth 15 % of the heal. */
pub(super) fn persistent_shield(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Victim,
        26470,
        (ctx.amount.wrapping_mul(15) / 100) as i32,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_item_ten_storms_lightning_shield::OnProc`. */
pub(super) fn ten_storms_lightning_shield(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    out.push(cast(
        ProcUnit::Victim,
        if h.spell.id == 23551 { 23552 } else { 27635 },
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_item_trifang_shredders::OnProc`: acid, frost or flame blast at random. */
pub(super) fn trifang_shredders(
    ctx: &ProcContext,
    h: &ProcHolder,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    let spell = match rng.urand(0, 2) {
        1 => 58187,
        2 => 58188,
        _ => 58186,
    };
    out.push(cast(ProcUnit::Victim, spell, h));
    ProcResult::Ok
}

/** @brief `spell_item_unrelenting_strikes::OnCheckProc`: only while extra attacks are locked. */
pub(super) fn unrelenting_strikes_check(
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    (q.is_victim || !world.owner_extra_attacks_locked()).then_some(TriggerCheck::Failed)
}

/** @brief `spell_item_vial_of_potent_venoms::OnCheckProc`: single-target spells only. */
pub(super) fn vial_of_potent_venoms_check(q: &ProcQuery) -> Option<TriggerCheck> {
    q.proc_spell
        .is_none_or(|p| p.internal & SPELL_INTERNAL_AOE != 0)
        .then_some(TriggerCheck::Failed)
}

/** @brief `spell_item_wild_regeneration::OnProc`: only below 35 % health, before or after the hit. */
pub(super) fn wild_regeneration(ctx: &ProcContext) -> Option<ProcResult> {
    if ctx.amount == 0 {
        return Some(ProcResult::Failed);
    }
    // HealthBelowPct / HealthBelowPctDamaged in uint32, as C++ promotes them.
    let health = ctx.world.owner_health();
    let cap = ctx.owner_max_health.wrapping_mul(35);
    if health.wrapping_mul(100) >= cap && health.wrapping_sub(ctx.amount).wrapping_mul(100) >= cap {
        return Some(ProcResult::Failed);
    }
    None
}

/** @brief The heal family a Loop of Infused Renewal spell belongs to, with its proc. */
fn infused_renewal_spell(p: &SpellEntry) -> Option<u32> {
    if fits(p, SPELLFAMILY_DRUID, CF_DRUID_HEALING_TOUCH) {
        Some(51018)
    } else if fits(p, SPELLFAMILY_PRIEST, CF_PRIEST_GREATER_HEAL) {
        Some(51019)
    } else if fits(p, SPELLFAMILY_SHAMAN, CF_SHAMAN_HEALING_WAVE) {
        Some(51020)
    } else if fits(p, SPELLFAMILY_PALADIN, CF_PALADIN_HOLY_LIGHT) {
        Some(51021)
    } else {
        None
    }
}

/** @brief `spell_loop_of_infused_renewal::OnCheckProc`: the big single-target heals. */
pub(super) fn loop_of_infused_renewal_check(q: &ProcQuery) -> Option<TriggerCheck> {
    q.proc_spell
        .and_then(infused_renewal_spell)
        .is_none()
        .then_some(TriggerCheck::Failed)
}

/** @brief `spell_loop_of_infused_renewal::OnProc`: the heal's follow-up, cast without the item aura. */
pub(super) fn loop_of_infused_renewal(ctx: &ProcContext, out: &mut Vec<ProcAction>) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    let Some(spell) = ctx.proc_spell.and_then(infused_renewal_spell) else {
        return ProcResult::Failed;
    };
    out.push(ProcAction::Cast {
        caster: ProcUnit::Owner,
        target: ProcUnit::Victim,
        spell,
        by_spell: 0,
        cast_item: 0,
    });
    ProcResult::Ok
}
