/*!
 * @brief spell_druid.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{AuraView, ProcWorld, cast, custom, float_to_int32};
use crate::defines::aura::{
    SPELL_AURA_DAMAGE_SHIELD, SPELL_AURA_PERIODIC_DAMAGE, SPELL_AURA_PERIODIC_HEAL,
};
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;

const SPELLFAMILY_DRUID: u32 = 7;
const EFFLORESCENCE: u32 = 51397;
const CF_WRATH: u64 = 1 << 0;
const CF_STARFIRE: u64 = 1 << 2;
const CF_REJUVENATION: u64 = 1 << 4;
const CF_HEALING_TOUCH: u64 = 1 << 5;
const CF_REGROWTH: u64 = 1 << 6;
const CF_MAUL_SWIPE: u64 = 1 << 11;
const CF_RAKE_CLAW: u64 = 1 << 12;
const CF_INSECT_SWARM: u64 = 1 << 21;
const CF_RIP_BITE: u64 = 1 << 23;
const CF_SAVAGE_BITE: u64 = 1 << 37;
const FORM_CAT: u32 = 1;
const SPELL_EFFECT_SCHOOL_DAMAGE: u32 = 2;
const SPELL_EFFECT_ADD_COMBO_POINTS: u32 = 80;
const AESSINAS_BLOOM: [u32; 2] = [51446, 51447];
const AESSINAS_BLOOM_BUFF: [u32; 2] = [46788, 46789];
const BALANCE_REFUND: u32 = 51671;
const CARNAGE_HEAL: u32 = 52735;
const CARNAGE_COMBO_POINT: u32 = 52736;
const CENARION_BLESSING_HEAL: u32 = 52324;
const NATURE_ECLIPSE: u32 = 51442;
const ARCANE_ECLIPSE: u32 = 51443;
const RAPID_SOLSTICE: u32 = 52336;
const RAPID_SOLSTICE_PASSIVE: u32 = 52337;

/** @brief `IsFitToFamily<SPELLFAMILY_DRUID, ...>()`. */
fn druid(s: &SpellEntry, mask: u64) -> bool {
    s.spell_family_name == SPELLFAMILY_DRUID && s.spell_family_flags & mask != 0
}

/** @brief An aura view of a druid spell with these class flags. */
fn druid_aura(a: &AuraView, mask: u64) -> bool {
    a.family == SPELLFAMILY_DRUID && a.family_flags & mask != 0
}

/** @brief `spell_druid_aessinas_bloom::OnCheckProc`: Healing Touch only, and for the talent only on a target with
 * Rejuvenation or Regrowth; None lets the normal check decide. */
pub(super) fn aessinas_bloom_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    let ht = q.proc_spell.is_some_and(|p| druid(p, CF_HEALING_TOUCH));
    if AESSINAS_BLOOM.contains(&aura_spell.id) {
        if !ht {
            return Some(TriggerCheck::Failed);
        }
        // TargetHasDruidPeriodicHeal<CF_DRUID_REJUVENATION, CF_DRUID_REGROWTH>(victim)
        let hot = world.unit_auras(ProcUnit::Victim).iter().any(|a| {
            a.aura_type == SPELL_AURA_PERIODIC_HEAL && druid_aura(a, CF_REJUVENATION | CF_REGROWTH)
        });
        if world.victim_guid() == 0 || !hot {
            return Some(TriggerCheck::Failed);
        }
        return None;
    }
    if AESSINAS_BLOOM_BUFF.contains(&aura_spell.id) && !ht {
        return Some(TriggerCheck::Failed);
    }
    None
}

/** @brief `spell_druid_aessinas_bloom::OnProc`: the buff ranks never use a charge here. */
pub(super) fn aessinas_bloom(ctx: &ProcContext, h: &ProcHolder) -> Option<ProcResult> {
    if ctx.proc_spell.is_none() {
        return Some(ProcResult::Failed);
    }
    AESSINAS_BLOOM_BUFF
        .contains(&h.spell.id)
        .then_some(ProcResult::CantTrigger)
}

/** @brief `spell_druid_balance_of_all_things::OnProc`: Wrath on a target with the owner's Insect Swarm refunds
 * part of its cost. */
pub(super) fn balance_of_all_things(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    if eff != 0 {
        return ProcResult::CantTrigger;
    }
    if ctx.amount == 0 || !druid(p, CF_WRATH) {
        return ProcResult::Ok;
    }
    let me = ctx.world.owner_guid();
    let swarm = ctx.world.unit_auras(ProcUnit::Victim).iter().any(|a| {
        a.aura_type == SPELL_AURA_PERIODIC_DAMAGE
            && a.caster == me
            && druid_aura(a, CF_INSECT_SWARM)
    });
    if !swarm {
        return ProcResult::Ok;
    }
    let refund = (ctx.world.power_cost(p).wrapping_mul(aura.amount as u32) / 100) as i32;
    if refund > 0 {
        out.push(custom(
            ProcUnit::Owner,
            ProcUnit::Owner,
            BALANCE_REFUND,
            refund,
            h,
        ));
    }
    ProcResult::Ok
}

/** @brief `spell_druid_carnage::OnProc`: Maul, Swipe and Savage Bite heal (effect 0); Ferocious Bite may refresh
 * the owner's Rake and Rip and give a combo point (effect 1). */
pub(super) fn carnage(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    if ctx.amount == 0 {
        return ProcResult::Failed;
    }
    match eff {
        0 => {
            if !druid(p, CF_MAUL_SWIPE | CF_SAVAGE_BITE) {
                return ProcResult::CantTrigger;
            }
            let heal = float_to_int32(ctx.amount as f32 * aura.amount as f32 / 100.0);
            if heal <= 0 {
                return ProcResult::Failed;
            }
            out.push(custom(
                ProcUnit::Owner,
                ProcUnit::Owner,
                CARNAGE_HEAL,
                heal,
                h,
            ));
            ProcResult::Ok
        }
        1 => {
            let ferocious_bite =
                druid(p, CF_RIP_BITE) && p.effect.contains(&SPELL_EFFECT_SCHOOL_DAMAGE);
            if !ctx.owner_is_player || !ctx.victim_exists || !ferocious_bite {
                return ProcResult::CantTrigger;
            }
            let combo = ctx.world.owner_combo_points();
            if combo == 0 {
                return ProcResult::Failed;
            }
            let chance = h
                .spell
                .simple_value(0)
                .wrapping_mul(2)
                .wrapping_mul(combo as i32) as f32;
            if f64::from(chance) <= rng.rand_chance() {
                return ProcResult::Failed;
            }
            let me = ctx.world.owner_guid();
            let auras = ctx.world.unit_auras(ProcUnit::Victim);
            // RefreshDruidCarnageBleed: Rake (icon 494), then Rip (icon 108).
            for (mask, icon) in [(CF_RAKE_CLAW, 494), (CF_RIP_BITE, 108)] {
                if let Some(a) = auras.iter().find(|a| {
                    a.aura_type == SPELL_AURA_PERIODIC_DAMAGE
                        && a.caster == me
                        && druid_aura(a, mask)
                        && a.icon == icon
                }) {
                    out.push(ProcAction::RefreshAura {
                        target: ProcUnit::Victim,
                        spell: a.spell,
                        caster: a.caster,
                    });
                }
            }
            if ctx.world.current_spell().is_some() {
                out.push(ProcAction::AddToCurrentSpell {
                    spell: CARNAGE_COMBO_POINT,
                });
            } else {
                out.push(cast(ProcUnit::Victim, CARNAGE_COMBO_POINT, h));
            }
            ProcResult::Ok
        }
        _ => ProcResult::CantTrigger,
    }
}

/** @brief `spell_druid_cenarion_blessing::OnProc`: heals the most hurt friend within 30 yards. */
pub(super) fn cenarion_blessing(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(target) = ctx.world.lowest_hp_friend(30.0) else {
        return ProcResult::Failed;
    };
    out.push(cast(ProcUnit::Unit(target), CENARION_BLESSING_HEAL, h));
    ProcResult::Ok
}

/** @brief `spell_druid_eclipse::OnProc`: Wrath opens the Arcane Eclipse, Starfire the Nature one, not while either
 * runs; bonus = the eclipse's value + a share of spell crit; Rapid Solstice rides along; 30 s cooldown by default. */
pub(super) fn eclipse(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    cooldown: u32,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    if eff != 0 {
        return ProcResult::CantTrigger;
    }
    let trigger = h.spell.effect_trigger_spell[eff];
    let excluded = match trigger {
        ARCANE_ECLIPSE if !druid(p, CF_WRATH) => return ProcResult::CantTrigger,
        ARCANE_ECLIPSE => NATURE_ECLIPSE,
        NATURE_ECLIPSE if !druid(p, CF_STARFIRE) => return ProcResult::CantTrigger,
        NATURE_ECLIPSE => ARCANE_ECLIPSE,
        _ => return ProcResult::Failed,
    };
    let w = ctx.world;
    if ctx.amount == 0
        || w.has_aura(ProcUnit::Owner, trigger)
        || w.has_aura(ProcUnit::Owner, excluded)
        || w.unit_has_cooldown(ProcUnit::Owner, trigger)
    {
        return ProcResult::Failed;
    }
    let Some(t) = ctx.spells.get(trigger) else {
        return ProcResult::Failed;
    };
    let mut bonus = t.simple_value(0);
    if ctx.owner_is_player {
        // GetFirstSchoolInMask of a single-school mask is the school itself.
        bonus = bonus.wrapping_add(float_to_int32(
            w.owner_spell_crit(p.school) * aura.amount as f32 / 100.0,
        ));
    }
    out.push(custom(ProcUnit::Owner, ProcUnit::Owner, trigger, bonus, h));
    if w.has_aura(ProcUnit::Owner, RAPID_SOLSTICE_PASSIVE) {
        out.push(cast(ProcUnit::Owner, RAPID_SOLSTICE, h));
    }
    out.push(ProcAction::Cooldown {
        spell: trigger,
        seconds: if cooldown != 0 { cooldown } else { 30 },
    });
    ProcResult::Ok
}

/** @brief `spell_druid_primal_fury::OnProc`: in cat form only combo point builders, effect 1; otherwise effect 0.
 * None hands the effect to its handler. */
pub(super) fn primal_fury(ctx: &ProcContext, eff: usize) -> Option<ProcResult> {
    if ctx.world.owner_form() == FORM_CAT {
        if eff == 0
            || ctx
                .proc_spell
                .is_none_or(|p| !p.effect.contains(&SPELL_EFFECT_ADD_COMBO_POINTS))
        {
            return Some(ProcResult::Failed);
        }
    } else if eff == 1 {
        return Some(ProcResult::Failed);
    }
    None
}

/** @brief `spell_druid_thorns_explosion::OnProc`: 46431 needs a damage shield (Thorns) on the owner. */
pub(super) fn thorns_explosion(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    if h.spell.id == 46431
        && !ctx
            .world
            .unit_auras(ProcUnit::Owner)
            .iter()
            .any(|a| a.aura_type == SPELL_AURA_DAMAGE_SHIELD)
    {
        return ProcResult::CantTrigger;
    }
    out.push(cast(ProcUnit::Victim, h.spell.effect_trigger_spell[eff], h));
    ProcResult::Ok
}

/** @brief `spell_druid_efflorescence::OnAfterApply`: a Rejuvenation or Regrowth replaced by a new cast heals
 * the caster's Efflorescence share of what it had left. */
pub(super) fn efflorescence_after_apply(hk: &super::AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    use crate::aura::remove_mode::AURA_REMOVE_BY_STACK;
    use crate::defines::aura::SPELL_AURA_PERIODIC_HEAL;
    if hk.apply || hk.remove_mode != AURA_REMOVE_BY_STACK || hk.aura_type != SPELL_AURA_PERIODIC_HEAL {
        return;
    }
    if hk.spell.spell_family_name != SPELLFAMILY_DRUID || hk.spell.spell_family_flags & (CF_REJUVENATION | CF_REGROWTH) == 0 {
        return;
    }
    let caster = ProcUnit::Unit(hk.caster);
    if !world.unit_exists(caster) || !world.unit_alive(ProcUnit::Owner) {
        return;
    }
    let Some(efflorescence) = world.unit_auras(caster).into_iter().find(|a| a.spell == EFFLORESCENCE && a.eff == 0) else { return };
    if hk.duration <= 0 || hk.period == 0 || hk.amount <= 0 {
        return;
    }
    let remaining = float_to_int32(hk.amount as f32 * hk.duration as f32 / hk.period as f32);
    let heal = remaining.wrapping_mul(efflorescence.amount).wrapping_div(100);
    if heal > 0 {
        out.push(ProcAction::DealHeal { caster, target: ProcUnit::Owner, spell: EFFLORESCENCE, amount: heal as u32 });
    }
}

/** @brief `spell_druid_moonclaw::OnAfterApply`: the owner's own Moonkin auras lose a point (down to 3) when
 * Moonclaw goes. */
pub(super) fn moonclaw_after_apply(hk: &super::AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    for spell in [24932, 24907] {
        // UpdateAura re-applies the modifier on apply too; only the removal changes it.
        let Some(a) = world.unit_auras(ProcUnit::Owner).into_iter().find(|a| a.spell == spell && a.eff == 0) else { continue };
        if a.caster != world.owner_guid() {
            continue;
        }
        if !hk.apply && a.amount > 3 {
            out.push(ProcAction::SetAuraAmount { spell, eff: 0, amount: a.amount - 1 });
        }
    }
}

/** @brief `spell_druid_frenzied_regeneration::OnPeriodicTrigger`: up to 10 rage turns into a heal of the
 * aura's percent of Stamina per rage point. */
pub(super) fn frenzied_regeneration_trigger(hk: &super::AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) -> bool {
    use crate::defines::powers::POWER_RAGE;
    let percent = hk.amount;
    let rage = (world.owner_power(POWER_RAGE) as i32).min(100);
    out.push(ProcAction::ModifyPower { power: POWER_RAGE, delta: -rage });
    let heal = super::float_to_int32(rage as f32 / 10.0 * world.owner_stat(2) * percent as f32 / 100.0);
    let bp = [Some(heal), None, None];
    out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: 22845, bp, by_spell: hk.spell.id, cast_item: 0 });
    false
}


/** @brief `spell_druid_tree_of_life_aura::OnAuraValueCalculate`: value % of the caster's Spirit, for holders a spell added. */
pub(super) fn tree_of_life_value(ctx: &super::AuraValueCtx, added_by_spell: bool, value: i32) -> i32 {
    let Some(c) = &ctx.caster else { return value };
    if !added_by_spell {
        return value;
    }
    super::float_to_int32(c.spirit * (value as f32 / 100.0))
}
