/*!
 * @brief spell_shaman.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{ProcWorld, cast};
use crate::defines::proc_ex::{PROC_EX_CRITICAL_HIT, PROC_EX_NORMAL_HIT};
use crate::defines::proc_flag::PROC_FLAG_DEAL_HELPFUL_SPELL;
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
    if w.has_aura(ProcUnit::Owner, trigger) {
        out.push(ProcAction::RemoveSpell { spell: trigger });
    }
    if w.has_aura(ProcUnit::Owner, IMPROVED_CLEARCASTING) {
        out.push(ProcAction::RemoveSpell {
            spell: IMPROVED_CLEARCASTING,
        });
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
