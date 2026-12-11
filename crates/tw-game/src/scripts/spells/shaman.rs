/*!
 * @brief spell_shaman.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{HolderView, ModEdit, ModHook, ProcWorld, cast, custom};
use crate::defines::proc_ex::{
    PROC_EX_CAST_END, PROC_EX_CRITICAL_HIT, PROC_EX_NORMAL_HIT, PROC_EX_PERIODIC_POSITIVE,
};
use crate::defines::proc_flag::{
    PROC_FLAG_DEAL_HARMFUL_ABILITY, PROC_FLAG_DEAL_HARMFUL_PERIODIC, PROC_FLAG_DEAL_HARMFUL_SPELL,
    PROC_FLAG_DEAL_HELPFUL_SPELL, PROC_FLAG_DEAL_MELEE_ABILITY, PROC_FLAG_DEAL_MELEE_SWING,
    PROC_FLAG_DEAL_RANGED_ABILITY, PROC_FLAG_DEAL_RANGED_ATTACK, PROC_FLAG_OFF_HAND_WEAPON_SWING,
};
use crate::defines::spellmod::SPELLMOD_CHARGES;
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;

const SPELLFAMILY_SHAMAN: u32 = 11;
const CF_LIGHTNING_BOLT: u64 = 1 << 0;
const CF_EARTH_SHIELD: u64 = 1 << 40;
const CF_WATER_SHIELD_EFFECT: u64 = 1 << 43;
const IMPROVED_CLEARCASTING: u32 = 46761;
const IMPROVED_CLEARCASTING_SET: u32 = 46762;
const ELEMENTAL_SHELL: u32 = 51847;
const ELEMENTAL_SHELL_PASSIVE: u32 = 51848;
const STORMSTRIKE_AURA: u32 = 52412;
const LIGHTNING_STRIKE_NATURE: [u32; 3] = [51386, 52419, 52421];
const HEALING_WAY: u32 = 29203;
const TIDAL_SURGE: [u32; 2] = [51491, 51492];
/** @brief Lightning Shield rank to its damage spell (`GetLightningShieldDamageSpell`). */
const LIGHTNING_SHIELD_DAMAGE: [(u32, u32); 7] = [
    (324, 26364),
    (325, 26365),
    (905, 26366),
    (945, 26367),
    (8134, 26369),
    (10431, 26370),
    (10432, 26363),
];
const VISIBILITY_DISTANCE_NORMAL: f32 = 100.0;
const CALL_OF_EARTH: [u32; 2] = [58238, 58239];
const UNDERTOW: [u32; 2] = [51372, 51373];
const ELEMENTAL_WEAPONS: [u32; 3] = [16266, 29079, 29080];
const EARTHEN_BULWARK: [u32; 3] = [58128, 58129, 58130];
const EARTH_SHIELD: [u32; 3] = [45525, 51525, 51526];
const WATER_SHIELD: [u32; 5] = [45527, 51533, 51534, 51535, 51536];
/** @brief Rockbiter Weapon temporary enchantments (`IsRockbiterEnchantment`). */
const ROCKBITER: [u32; 7] = [1, 6, 29, 503, 683, 1663, 1664];
const SPELL_SCHOOL_MASK_NATURE: u32 = 1 << 3;
const POWER_MANA: u32 = 0;

/** @brief `IsFitToFamily<SPELLFAMILY_SHAMAN, ...>()`. */
fn shaman(s: &SpellEntry, mask: u64) -> bool {
    s.spell_family_name == SPELLFAMILY_SHAMAN && s.spell_family_flags & mask != 0
}

/** @brief `TriggerElementalShell`: with the passive, every shield proc casts the shell (no triggering aura). */
fn elemental_shell(world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    if world.has_aura(ProcUnit::Owner, ELEMENTAL_SHELL_PASSIVE) {
        out.push(ProcAction::Cast {
            caster: ProcUnit::Owner,
            target: ProcUnit::Owner,
            spell: ELEMENTAL_SHELL,
            by_spell: 0,
            cast_item: 0,
        });
    }
}

/** @brief `OnProc` of `spell_shaman_earth_shield` and `spell_shaman_water_shield`: effect 0 of the shield triggers
 * Elemental Shell; the effect's handler still runs (None). */
pub(super) fn shell_on_shield(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    let mask = if h.spell.script_name == "spell_shaman_earth_shield" {
        CF_EARTH_SHIELD
    } else {
        CF_WATER_SHIELD_EFFECT
    };
    if eff == 0 && shaman(h.spell, mask) {
        elemental_shell(ctx.world, out);
    }
    None
}

/** @brief `spell_shaman_elemental_focus::OnProc`: cancels Clearcasting and the improved one; the 2-piece set
 * turns it into Improved Clearcasting, otherwise the effect's handler recasts Clearcasting. */
pub(super) fn elemental_focus(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    if eff != 0 {
        return None;
    }
    let w = ctx.world;
    let trigger = h.spell.effect_trigger_spell[eff];
    let cancel = |spell| ProcAction::RemoveAuras {
        unit: ProcUnit::Owner,
        spell,
        caster: None,
        mode: crate::aura::remove_mode::AURA_REMOVE_BY_CANCEL,
    };
    if w.has_aura(ProcUnit::Owner, trigger) {
        out.push(cancel(trigger));
    }
    if w.has_aura(ProcUnit::Owner, IMPROVED_CLEARCASTING) {
        out.push(cancel(IMPROVED_CLEARCASTING));
    }
    if w.has_aura(ProcUnit::Owner, IMPROVED_CLEARCASTING_SET) {
        out.push(cast(ProcUnit::Owner, IMPROVED_CLEARCASTING, h));
        return Some(ProcResult::Ok);
    }
    None
}

/** @brief `spell_shaman_lightning_shield::OnProc`: the shield's caster, if near, strikes back in its own name. */
pub(super) fn lightning_shield(
    ctx: &ProcContext,
    h: &ProcHolder,
    cooldown: u32,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    let Some(spell) = LIGHTNING_SHIELD_DAMAGE
        .iter()
        .find(|p| p.0 == h.spell.id)
        .map(|p| p.1)
    else {
        return ProcResult::Failed;
    };
    let w = ctx.world;
    if cooldown != 0 && w.unit_has_cooldown(ProcUnit::Owner, spell) {
        return ProcResult::Failed;
    }
    let aura_caster = ProcUnit::Unit(h.caster);
    let caster =
        if w.unit_exists(aura_caster) && w.unit_within(aura_caster, VISIBILITY_DISTANCE_NORMAL) {
            aura_caster
        } else {
            ProcUnit::Owner
        };
    out.push(ProcAction::CastAs {
        caster,
        target: ProcUnit::Victim,
        spell,
        by_spell: h.spell.id,
        original: caster,
    });
    if cooldown != 0 {
        out.push(ProcAction::Cooldown {
            spell,
            seconds: cooldown,
        });
    }
    elemental_shell(w, out);
    ProcResult::Ok
}

/** @brief `spell_shaman_lightning_speed::OnCheckProc`: 10 % on Lightning Bolt, 50 % on icon 2210 spells. */
pub(super) fn lightning_speed_check(q: &ProcQuery, rng: &mut MtRand) -> TriggerCheck {
    let Some(p) = q.proc_spell else {
        return TriggerCheck::Failed;
    };
    let chance = if shaman(p, CF_LIGHTNING_BOLT) {
        10
    } else if p.spell_icon_id == 2210 {
        50
    } else {
        return TriggerCheck::Failed;
    };
    if chance > rng.urand(0, 99) {
        TriggerCheck::Ok
    } else {
        TriggerCheck::RollFailed
    }
}

/** @brief `spell_shaman_stormstrike::OnCheckProc`: Lightning Strike's nature hit does not use up Stormstrike. */
pub(super) fn stormstrike_check(aura_spell: &SpellEntry, q: &ProcQuery) -> Option<TriggerCheck> {
    if aura_spell.id == STORMSTRIKE_AURA
        && q.proc_spell
            .is_some_and(|p| LIGHTNING_STRIKE_NATURE.contains(&p.id))
    {
        return Some(TriggerCheck::Failed);
    }
    None
}

/** @brief `spell_shaman_tidal_surge::OnCheckProc`: helpful spells that land on a target with Healing Way. */
pub(super) fn tidal_surge_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    if !TIDAL_SURGE.contains(&aura_spell.id) {
        return None;
    }
    let healing_way = world.victim_guid() != 0 && world.has_aura(ProcUnit::Victim, HEALING_WAY);
    if q.is_victim || q.proc_spell.is_none() || !healing_way {
        return Some(TriggerCheck::Failed);
    }
    if q.proc_flag & PROC_FLAG_DEAL_HELPFUL_SPELL == 0
        || q.proc_extra & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) == 0
    {
        return Some(TriggerCheck::Failed);
    }
    None
}

/** @brief `spell_shaman_tidal_surge::OnProc`: returns a share of the spell's base mana cost. */
pub(super) fn tidal_surge(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    let p = ctx
        .proc_spell
        .filter(|_| TIDAL_SURGE.contains(&h.spell.id))?;
    let pct = aura.amount.max(0) as u32;
    let mana = ctx.world.owner_base_power_cost(p).wrapping_mul(pct) / 100;
    if mana != 0 {
        out.push(ProcAction::Energize {
            spell: h.spell.effect_trigger_spell[eff],
            amount: mana,
            power: POWER_MANA,
        });
    }
    Some(ProcResult::Ok)
}

/** @brief The owner's first holder among the ranks, with its spell. */
fn first_holder(world: &dyn ProcWorld, ranks: &[u32]) -> Option<(u32, HolderView)> {
    ranks
        .iter()
        .find_map(|&s| world.owner_holder(s).map(|h| (s, h)))
}

/** @brief `GetEarthShieldMaxCharges` / `GetWaterShieldMaxCharges`: the spell's charges with the owner's mods. */
fn max_charges(ctx: &ProcContext, spell: u32, holder: &HolderView) -> u32 {
    if !ctx.owner_is_player {
        return holder.proc_charges;
    }
    ctx.world
        .owner_spell_mod_int(spell, SPELLMOD_CHARGES, holder.proc_charges as i32) as u32
}

/** @brief `IsOffensiveNatureDirectSpell`: a direct, landed, harmful nature spell on an attackable victim. */
fn offensive_nature_direct(q: &ProcQuery, world: &dyn ProcWorld) -> bool {
    let Some(p) = q.proc_spell else { return false };
    if world.victim_guid() == 0 || q.is_victim || !world.victim_attackable() {
        return false;
    }
    if (1 << p.school) & SPELL_SCHOOL_MASK_NATURE == 0 || world.is_positive(p) {
        return false;
    }
    if q.proc_extra & (PROC_EX_CAST_END | PROC_EX_PERIODIC_POSITIVE) != 0 {
        return false;
    }
    let direct = PROC_FLAG_DEAL_HARMFUL_ABILITY | PROC_FLAG_DEAL_HARMFUL_SPELL;
    if q.proc_flag & direct == 0 || q.proc_flag & PROC_FLAG_DEAL_HARMFUL_PERIODIC != 0 {
        return false;
    }
    q.proc_extra & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) != 0
}

/** @brief `spell_shaman_call_of_earth::OnCheckProc`: offensive nature spells while Earth Shield is up. */
pub(super) fn call_of_earth_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    if !CALL_OF_EARTH.contains(&aura_spell.id) {
        return None;
    }
    if !offensive_nature_direct(q, world) {
        return Some(TriggerCheck::Failed);
    }
    // HasEarthShield
    let shield = world
        .unit_auras(ProcUnit::Owner)
        .iter()
        .any(|a| a.family == SPELLFAMILY_SHAMAN && a.family_flags & CF_EARTH_SHIELD != 0);
    Some(if shield {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    })
}

/** @brief `spell_shaman_call_of_earth::OnProc`: effect 2 gives Earth Shield charges back, up to its maximum. */
pub(super) fn call_of_earth(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    if !CALL_OF_EARTH.contains(&h.spell.id) {
        return None;
    }
    if eff != 2 {
        return Some(ProcResult::CantTrigger);
    }
    let Some((spell, shield)) = first_holder(ctx.world, &EARTH_SHIELD) else {
        return Some(ProcResult::Failed);
    };
    let max = max_charges(ctx, spell, &shield);
    let replenish = aura.amount.max(0) as u32;
    if max == 0 || replenish == 0 {
        return Some(ProcResult::Failed);
    }
    let charges = shield.charges.wrapping_add(replenish).min(max);
    if charges != shield.charges {
        out.push(ProcAction::SetCharges { spell, charges });
    }
    out.push(ProcAction::RefreshAura {
        target: ProcUnit::Owner,
        spell,
        caster: shield.caster,
    });
    Some(ProcResult::Ok)
}

/** @brief `spell_shaman_undertow::OnProc`: adds a Water Shield charge, or at the maximum uses one up. */
pub(super) fn undertow(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    if !UNDERTOW.contains(&h.spell.id) {
        return None;
    }
    let Some((spell, shield)) = first_holder(ctx.world, &WATER_SHIELD) else {
        return Some(ProcResult::Failed);
    };
    let max = max_charges(ctx, spell, &shield);
    if max == 0 {
        return Some(ProcResult::Failed);
    }
    if shield.charges >= max {
        out.push(ProcAction::DropCharge { spell });
        if shield.charges == 1 {
            out.push(ProcAction::RemoveHolder { spell });
        }
        return Some(ProcResult::Ok);
    }
    out.push(ProcAction::SetCharges {
        spell,
        charges: shield.charges + 1,
    });
    out.push(ProcAction::RefreshAura {
        target: ProcUnit::Owner,
        spell,
        caster: shield.caster,
    });
    Some(ProcResult::Ok)
}

/** @brief `IsDamageDealtProc`. */
fn damage_dealt(flag: u32, extra: u32) -> bool {
    if flag & PROC_FLAG_DEAL_HARMFUL_PERIODIC != 0 {
        return extra & PROC_EX_PERIODIC_POSITIVE == 0;
    }
    let damage = PROC_FLAG_DEAL_MELEE_SWING
        | PROC_FLAG_DEAL_MELEE_ABILITY
        | PROC_FLAG_DEAL_RANGED_ATTACK
        | PROC_FLAG_DEAL_RANGED_ABILITY
        | PROC_FLAG_DEAL_HARMFUL_ABILITY
        | PROC_FLAG_DEAL_HARMFUL_SPELL;
    flag & damage != 0 && extra & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) != 0
}

/** @brief `HasRockbiterEnchantment`: either weapon. */
fn rockbiter(world: &dyn ProcWorld) -> bool {
    ROCKBITER.contains(&world.owner_weapon_enchant(false))
        || ROCKBITER.contains(&world.owner_weapon_enchant(true))
}

/** @brief `HasRockbiterEnchantmentForSwing`: the weapon that swung. */
fn rockbiter_for_swing(world: &dyn ProcWorld, flag: u32) -> bool {
    ROCKBITER.contains(&world.owner_weapon_enchant(flag & PROC_FLAG_OFF_HAND_WEAPON_SWING != 0))
}

/** @brief `spell_shaman_elemental_weapons::OnCheckProc`: Rockbiter swings; with Earthen Bulwark any dealt damage
 * while a weapon carries Rockbiter. Spells go to the normal check. */
pub(super) fn elemental_weapons_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    world: &dyn ProcWorld,
) -> Option<TriggerCheck> {
    if !ELEMENTAL_WEAPONS.contains(&aura_spell.id) {
        return None;
    }
    if q.is_victim {
        return Some(TriggerCheck::Failed);
    }
    if q.proc_spell.is_some() {
        return None;
    }
    if !damage_dealt(q.proc_flag, q.proc_extra) {
        return Some(TriggerCheck::Failed);
    }
    let ok = if EARTHEN_BULWARK
        .iter()
        .any(|&s| world.has_aura(ProcUnit::Owner, s))
    {
        rockbiter(world)
    } else {
        q.proc_flag & PROC_FLAG_DEAL_MELEE_SWING != 0 && rockbiter_for_swing(world, q.proc_flag)
    };
    Some(if ok {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    })
}

/** @brief `spell_shaman_elemental_weapons::OnProc`: effect 2 builds the Earthen Bulwark shield from the damage
 * (three times with a shield), capped at a share of maximum health (`CastElementalWeaponsTrigger`). */
pub(super) fn elemental_weapons(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    if !ELEMENTAL_WEAPONS.contains(&h.spell.id) {
        return None;
    }
    match eff {
        0 | 1 => return Some(ProcResult::CantTrigger),
        2 => {}
        _ => return None,
    }
    let w = ctx.world;
    if ctx.amount == 0 || !damage_dealt(ctx.proc_flag, ctx.proc_extra) {
        return Some(ProcResult::Failed);
    }
    let bulwark = EARTHEN_BULWARK
        .iter()
        .any(|&s| w.has_aura(ProcUnit::Owner, s));
    if bulwark && !rockbiter(w) {
        return Some(ProcResult::Failed);
    }
    if !bulwark
        && (ctx.proc_spell.is_some()
            || ctx.proc_flag & PROC_FLAG_DEAL_MELEE_SWING == 0
            || !rockbiter_for_swing(w, ctx.proc_flag))
    {
        return Some(ProcResult::Failed);
    }
    let pct = u64::from(aura.amount.max(0) as u32);
    let mut amount = (u64::from(ctx.amount) * pct / 100) as u32;
    if w.owner_offhand_shield() {
        amount = amount.wrapping_mul(3);
    }
    let spell = h.spell.effect_trigger_spell[eff];
    if spell == 0 {
        return Some(ProcResult::Ok);
    }
    if amount == 0 {
        out.push(cast(ProcUnit::Owner, spell, h));
        return Some(ProcResult::Ok);
    }
    let cap = (u64::from(ctx.owner_max_health) * pct / 100) as u32;
    if cap == 0 {
        return Some(ProcResult::Ok);
    }
    if let Some((_, current)) = w.aura_stack(ProcUnit::Owner, spell, 0) {
        let amount = current.wrapping_add(amount as i32).min(cap as i32);
        out.push(ProcAction::SetAuraAmount {
            spell,
            eff: 0,
            amount,
        });
        let caster = w.owner_holder(spell).map_or(0, |x| x.caster);
        out.push(ProcAction::RefreshAura {
            target: ProcUnit::Owner,
            spell,
            caster,
        });
        return Some(ProcResult::Ok);
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        spell,
        amount.min(cap) as i32,
        h,
    ));
    Some(ProcResult::Ok)
}

/** @brief Elemental Weapons rank to its Frostbrand aura (`GetElementalWeaponsFrostbrandSpell`). */
const ELEMENTAL_WEAPONS_FROSTBRAND: [(u32, u32); 3] = [(16266, 58248), (29079, 58249), (29080, 58250)];

/** @brief `spell_shaman_elemental_weapons::OnAfterApply`: keeps exactly the matching Frostbrand rank. */
pub(super) fn elemental_weapons_after_apply(hk: &super::AuraHook, out: &mut Vec<ProcAction>) {
    if hk.eff != 0 {
        return;
    }
    let Some(&(_, frostbrand)) = ELEMENTAL_WEAPONS_FROSTBRAND.iter().find(|r| r.0 == hk.spell.id) else { return };
    if !hk.apply {
        out.push(super::hook_remove(ProcUnit::Owner, frostbrand));
        return;
    }
    for r in ELEMENTAL_WEAPONS_FROSTBRAND {
        out.push(super::hook_remove(ProcUnit::Owner, r.1));
    }
    out.push(super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, frostbrand, true));
}

/** @brief `GetActiveWaterShieldHolder`'s rank order. */
pub(super) const WATER_SHIELD_RANKS: [u32; 5] = [45527, 51533, 51534, 51535, 51536];
const IMPROVED_WATER_SHIELD: [u32; 3] = [51369, 51370, 51371];
const GHOST_WOLF: u32 = 2645;

/** @brief `spell_shaman_improved_water_shield::OnManaRegenCalculate`: flat mp5 from effect 0 while Water Shield
 * has charges, and a per-charge percent (tenths) on both parts. */
pub(super) fn improved_water_shield_mana_regen(
    spell: &SpellEntry,
    eff: usize,
    amount: i32,
    charges: u32,
    base: &mut f32,
    mp5: &mut f32,
) {
    if eff != 1 || !IMPROVED_WATER_SHIELD.contains(&spell.id) {
        return;
    }
    if charges == 0 {
        return;
    }
    *mp5 += spell.simple_value(0) as f32 / 5.0;
    let pct_tenths = amount.max(0);
    if pct_tenths != 0 {
        let multiplier = (1000.0 + (pct_tenths as u32).wrapping_mul(charges) as f32) / 1000.0;
        *base *= multiplier;
        *mp5 *= multiplier;
    }
}

/** @brief `spell_shaman_ghost_wolf_speed::OnAfterApply`: Ghost Wolf's speed is recalculated with the talent's
 * spell mod and the run speed updated. */
pub(super) fn ghost_wolf_speed_after_apply(h: &ModHook, out: &mut Vec<ModEdit>) {
    let Some(amount) = h.ghost_wolf_speed else { return };
    out.push(ModEdit::SetAuraAmount { spell: GHOST_WOLF, eff: 1, amount });
    out.push(ModEdit::UpdateRunSpeed);
}

/** @brief `spell_shaman_calming_river::OnPeriodicDummy`: every 5 s with Water Shield (rank 1) up and mana not
 * full, 47358 is cast. */
pub(super) fn calming_river_dummy(hk: &super::AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    use crate::defines::powers::POWER_MANA;
    if world.has_aura(ProcUnit::Owner, 45527) && world.owner_power(POWER_MANA) != world.owner_max_power(POWER_MANA) {
        out.push(super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, 47358, true));
    }
}

/** @brief `spell_shaman_mana_tide::OnPeriodicTrigger`: the trigger spell is cast with the aura's amount. */
pub(super) fn mana_tide_trigger(hk: &super::AuraHook, out: &mut Vec<ProcAction>) -> bool {
    let trigger = hk.spell.effect_trigger_spell[hk.eff];
    if trigger == 0 {
        return true;
    }
    let bp = [Some(hk.amount), None, None];
    out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: trigger, bp, by_spell: hk.spell.id, cast_item: 0 });
    false
}


/** @brief `spell_shaman_stoneskin::OnAuraValueCalculate`: Enhancing Totems raises effects 0 and 1 by its percent. */
/** @brief `spell_shaman_earthen_bulwark::OnAbsorb`: the shield soaks only its percent of the hit and keeps its
 * charge. */
pub(super) fn earthen_bulwark_absorb(s: &crate::spell::SpellEntry, eff: usize, current: &mut i32, remaining: &i32, drop_charge: &mut bool) {
    // GetEarthenBulwarkAbsorbPct.
    if !matches!(s.id, 58128..=58130) {
        return;
    }
    let pct = s.simple_value(eff).max(0);
    if pct <= 0 {
        return;
    }
    *drop_charge = false;
    *current = (*current).min(remaining.wrapping_mul(pct) / 100);
}

pub(super) fn stoneskin_value(ctx: &super::AuraValueCtx, spells: &crate::spell::SpellStore, eff: usize, value: i32) -> i32 {
    if eff > 1 {
        return value;
    }
    // GetEnhancingTotemsStoneskinPct of the caster's spell mod owner.
    let Some(owner) = ctx.caster.as_ref().and_then(|c| c.mod_owner_auras.as_ref()) else { return value };
    let pct = [16295u32, 16259]
        .into_iter()
        .find(|t| owner.contains(t))
        .and_then(|t| spells.get(t))
        .map_or(0, |t| t.simple_value(1));
    if pct <= 0 {
        return value;
    }
    value.wrapping_mul(100 + pct) / 100
}
