/*!
 * @brief spell_mage.cpp proc hooks. Not ported: Ignite's per-contributor threat split (`s_igniteContributions`,
 * used by the periodic hooks; no threat tables yet).
 */

use tw_common::rng::MtRand;

use super::{AuraHook, ModEdit, ModHook, ProcWorld, cast, custom, float_to_int32, ms_diff};
use crate::aura::SpellMod;
use crate::defines::class_flag::{CF_MAGE_ARCANE_MISSILES, CF_MAGE_D_A_MAGIC};
use crate::defines::spellmod::SPELLMOD_DAMAGE;
use crate::defines::proc_ex::{PROC_EX_CRITICAL_HIT, PROC_EX_IMMUNE};
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};

const POWER_MANA: u32 = 0;
const SPELL_SCHOOL_MASK_ARCANE: u32 = 1 << 6;
/** @brief `UI64LIT(1) << CF_MAGE_ARCANE_EXPLOSION`. */
const ARCANE_EXPLOSION_FLAG: u64 = 1 << 12;
const IGNITE: u32 = 12654;
const COMBUSTION: u32 = 11129;
const COMBUSTION_PROC: u32 = 28682;
const MASTER_OF_ELEMENTS_ENERGIZE: u32 = 29077;
const MAGIC_ABSORPTION_ENERGIZE: u32 = 29442;
const ICICLES_ROOT: u32 = 51993;
const ICICLES_SHATTER: u32 = 51994;
const SPELL_VISUAL_MAGE_BLIZZARD: u32 = 259;
/** @brief `MAGE_FLASH_FREEZE_IMMUNE_MASK`: MECHANIC_ROOT (7) and MECHANIC_FREEZE (13). */
const FLASH_FREEZE_IMMUNE_MASK: u32 = (1 << 6) | (1 << 12);
const RESONANCE_CASCADE: &str = "spell_mage_resonance_cascade";

/** @brief `spell_mage_magic_absorption::OnProc`. */
pub(super) fn magic_absorption(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if eff != 0 {
        return ProcResult::CantTrigger;
    }
    if ctx.world.owner_power_type() != POWER_MANA {
        return ProcResult::Failed;
    }
    let mana = (aura.amount as u32).wrapping_mul(ctx.world.owner_max_power(POWER_MANA)) / 100;
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        MAGIC_ABSORPTION_ENERGIZE,
        mana as i32,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_mage_master_of_elements::OnProc`. */
pub(super) fn master_of_elements(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    let cost = p.mana_cost.wrapping_add(
        p.mana_cost_percentage
            .wrapping_mul(ctx.world.owner_create_mana())
            / 100,
    ) as i32;
    let mana = cost.wrapping_mul(aura.amount) / 100;
    if mana <= 0 {
        return ProcResult::Failed;
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        MASTER_OF_ELEMENTS_ENERGIZE,
        mana,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_mage_ignite::OnProc`: a share of the crit (and what the cast's target absorbed) ticks as
 * Ignite; a running Ignite grows by a stack and the share, up to 5 stacks, and is refreshed. */
pub(super) fn ignite(ctx: &ProcContext, h: &ProcHolder, out: &mut Vec<ProcAction>) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    let total = ctx
        .amount
        .wrapping_add(ctx.world.current_spell().map_or(0, |c| c.absorbed));
    let tick_pct = match h.spell.id {
        11119 => 4,
        11120 => 8,
        12846 => 12,
        12847 => 16,
        12848 => 20,
        _ => 0,
    };
    let basepoints = (total.wrapping_mul(tick_pct) / 100) as i32;
    if basepoints <= 0 {
        return ProcResult::Failed;
    }
    if let Some((stack, amount)) = ctx.world.aura_stack(ProcUnit::Victim, IGNITE, 0) {
        let grow = stack < 5;
        let (stack, amount) = if grow {
            (stack + 1, Some(amount.wrapping_add(basepoints)))
        } else {
            (5, None)
        };
        out.push(ProcAction::StackAura {
            target: ProcUnit::Victim,
            spell: IGNITE,
            eff: 0,
            stack,
            amount,
        });
        return ProcResult::Ok;
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Victim,
        IGNITE,
        basepoints,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_mage_combustion::OnProc`: each fire hit stacks the crit bonus; the last crit ends both. */
pub(super) fn combustion(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.victim_exists {
        return ProcResult::Failed;
    }
    if !ctx.world.has_aura(ProcUnit::Owner, COMBUSTION_PROC) {
        out.push(ProcAction::RemoveSpell { spell: COMBUSTION });
        return ProcResult::Failed;
    }
    let crit = ctx.proc_extra & PROC_EX_CRITICAL_HIT != 0;
    if h.charges <= 1 && crit {
        out.push(ProcAction::RemoveSpell {
            spell: COMBUSTION_PROC,
        });
        return ProcResult::Ok;
    }
    out.push(cast(ProcUnit::Owner, COMBUSTION_PROC, h));
    if crit {
        ProcResult::Ok
    } else {
        ProcResult::Failed
    }
}

/** @brief `spell_mage_resonance_cascade::OnProc`: arcane damage repeats itself, at most 4 times within 3
 * seconds, once per Arcane Explosion cast. Memory per owner: count, last proc, last Arcane Explosion cast and
 * its time. */
pub(super) fn resonance_cascade(
    ctx: &ProcContext,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    if ctx.amount == 0
        || (1u32 << p.school) & SPELL_SCHOOL_MASK_ARCANE == 0
        || !ctx.victim_exists
        || !ctx.victim_alive
    {
        return ProcResult::Failed;
    }
    let duplicated = float_to_int32(ctx.amount as f32 * (aura.amount as f32 / 100.0));
    if duplicated == 0 {
        return ProcResult::Failed;
    }
    let w = ctx.world;
    let mut st = w.owner_state(RESONANCE_CASCADE);
    if p.spell_family_flags & ARCANE_EXPLOSION_FLAG != 0
        && let Some(cur) = w.current_spell()
        && cur.spell == p.id
    {
        let now = w.ms_time();
        if st[2] == cur.cast as i64 && ms_diff(st[3] as u32, now) < 1000 {
            return ProcResult::Failed;
        }
        st[2] = cur.cast as i64;
        st[3] = now as i64;
    }
    let now = w.game_time();
    if st[1] + 3 < now {
        st[0] = 0;
    }
    if st[0] >= 4 {
        out.push(ProcAction::OwnerState {
            script: RESONANCE_CASCADE,
            state: st,
        });
        return ProcResult::Failed;
    }
    st[1] = now;
    st[0] += 1;
    out.push(ProcAction::OwnerState {
        script: RESONANCE_CASCADE,
        state: st,
    });
    let mut bp = [0; crate::spell::MAX_EFFECT_INDEX];
    bp[0] = duplicated;
    out.push(ProcAction::CastCustom {
        caster: ProcUnit::Owner,
        target: ProcUnit::Victim,
        spell: p.id,
        bp,
        by_spell: 0,
        cast_item: 0,
    });
    ProcResult::Ok
}

/** @brief `spell_mage_arcane_instability::OnProc`: arcane damage adds a bonus hit for 2 % of base mana. */
pub(super) fn arcane_instability(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell else {
        return ProcResult::Failed;
    };
    if (1u32 << p.school) & SPELL_SCHOOL_MASK_ARCANE == 0
        || !ctx.victim_exists
        || !ctx.victim_alive
        || ctx.amount == 0
    {
        return ProcResult::Failed;
    }
    if !ctx.owner_is_player {
        return ProcResult::Failed;
    }
    let create_mana = ctx.world.owner_create_mana();
    let cost = create_mana.wrapping_mul(2) / 100;
    if cost != 0 && ctx.world.owner_power(POWER_MANA) < cost {
        return ProcResult::Failed;
    }
    let bonus = ((aura.amount as u32).wrapping_mul(ctx.amount) / 100).max(1) as i32;
    if cost != 0 {
        out.push(ProcAction::ModifyPower {
            power: POWER_MANA,
            delta: -(cost as i32),
        });
    }
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Victim,
        h.spell.effect_trigger_spell[eff],
        bonus,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_mage_improved_blizzard::OnProc`: Blizzard chills by rank; other effects go to the handler. */
pub(super) fn improved_blizzard(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    if !ctx.victim_exists {
        return Some(ProcResult::Failed);
    }
    let chill = match aura.misc {
        836 => 12484,
        988 => 12485,
        989 => 12486,
        _ => return None,
    };
    if ctx
        .proc_spell
        .is_none_or(|p| p.spell_visual != SPELL_VISUAL_MAGE_BLIZZARD)
    {
        return Some(ProcResult::Failed);
    }
    out.push(cast(ProcUnit::Victim, chill, h));
    Some(ProcResult::Ok)
}

/** @brief `spell_mage_icicles_root::OnProc`: damage shatters the ice (75 %) for 30 % of base health. */
pub(super) fn icicles_root(
    ctx: &ProcContext,
    h: &ProcHolder,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.owner_alive || ctx.amount == 0 || h.spell.id != ICICLES_ROOT {
        return ProcResult::Failed;
    }
    if 75 <= rng.irand(0, 99) {
        return ProcResult::Failed;
    }
    let shatter = (ctx.world.owner_create_health().wrapping_mul(30) / 100) as i32;
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        ICICLES_SHATTER,
        shatter,
        h,
    ));
    out.push(ProcAction::RemoveByCasterSpell {
        spell: ICICLES_ROOT,
        caster: h.caster,
    });
    ProcResult::Ok
}

/** @brief `spell_mage_flash_freeze::OnCheckProc`: only roots and freezes a creature is permanently immune to;
 * None lets the normal check decide. */
pub(super) fn flash_freeze_check(q: &ProcQuery, world: &dyn ProcWorld) -> Option<TriggerCheck> {
    let fail = Some(TriggerCheck::Failed);
    let Some(p) = q.proc_spell else { return fail };
    if world.victim_guid() == 0 || q.proc_extra & PROC_EX_IMMUNE == 0 {
        return fail;
    }
    let Some(immune) = world.victim_creature_immune_mask() else {
        return fail;
    };
    let mut mask = 0u32;
    if p.mechanic != 0 {
        mask |= 1u32.wrapping_shl(p.mechanic - 1);
    }
    for &m in &p.effect_mechanic {
        if m != 0 {
            mask |= 1u32.wrapping_shl(m - 1);
        }
    }
    if mask & FLASH_FREEZE_IMMUNE_MASK == 0 || mask & immune & FLASH_FREEZE_IMMUNE_MASK == 0 {
        return fail;
    }
    None
}

/** @brief `spell_mage_icicles_aura::OnAfterApply`: Icicles end Flash Freeze. */
pub(super) fn icicles_after_apply(hk: &super::AuraHook, out: &mut Vec<ProcAction>) {
    if hk.apply && hk.eff == 0 {
        out.push(super::hook_remove(ProcUnit::Owner, 52500));
    }
}

/** @brief `spell_mage_arcane_rupture_buff::OnAfterApply`: the buff's mods affect Arcane Missiles only, plus a
 * damage mod with the holder's charges. */
pub fn arcane_rupture_buff_after_apply(h: &ModHook, out: &mut Vec<ModEdit>) {
    if !h.apply || !h.has_spell_mod {
        return;
    }
    let mask = 1u64 << CF_MAGE_ARCANE_MISSILES;
    out.push(ModEdit::SetMask(mask));
    out.push(ModEdit::AddExtra(SpellMod {
        op: SPELLMOD_DAMAGE,
        kind: h.aura_type,
        value: h.amount,
        mask,
        spell: h.spell.id,
        // The SpellModifier constructor takes int16 charges.
        charges: i32::from(h.charges as i16),
        serial: 0,
    }));
}

/** @brief `spell_mage_magic_attunement::OnAfterApply`: effect 0 affects Amplify/Dampen Magic. */
pub fn magic_attunement_after_apply(h: &ModHook, out: &mut Vec<ModEdit>) {
    if !h.apply || h.eff != 0 || !h.has_spell_mod {
        return;
    }
    out.push(ModEdit::SetMask(1u64 << CF_MAGE_D_A_MAGIC));
}

/** @brief `IsArcaneMeditationSpell`. */
pub(super) fn is_arcane_meditation(spell: u32) -> bool {
    matches!(spell, 18462..=18464)
}

/** @brief `UpdateArcaneMeditationManaRegen`: the talent's regen-while-casting percent (effect 0) triples while
 * mana is below the threshold of effect 1. */
fn update_arcane_meditation(hk: &AuraHook, world: &dyn ProcWorld, force_base: bool, out: &mut Vec<ProcAction>) {
    use crate::defines::aura::SPELL_AURA_MOD_MANA_REGEN_INTERRUPT;
    use crate::defines::powers::POWER_MANA;
    if !is_arcane_meditation(hk.spell.id) || !world.owner_is_player() {
        return;
    }
    let Some(regen) = world.unit_auras(ProcUnit::Owner).into_iter().find(|a| a.spell == hk.spell.id && a.eff == 0) else { return };
    if regen.aura_type != SPELL_AURA_MOD_MANA_REGEN_INTERRUPT {
        return;
    }
    let base_pct = hk.spell.simple_value(0);
    let threshold_pct = hk.spell.simple_value(1);
    let max_mana = world.owner_max_power(POWER_MANA);
    let below = !force_base
        && max_mana != 0
        && u64::from(world.owner_power(POWER_MANA)) * 100 < u64::from(max_mana).wrapping_mul(threshold_pct as i64 as u64);
    let pct = if below { base_pct.wrapping_mul(3) } else { base_pct };
    if regen.amount != pct {
        out.push(ProcAction::ModifyAuraAmount { spell: hk.spell.id, eff: 0, amount: pct });
    }
}

/** @brief `spell_mage_arcane_meditation::OnAfterApply`. */
pub(super) fn arcane_meditation_after_apply(hk: &AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    if hk.apply {
        update_arcane_meditation(hk, world, false, out);
    } else if hk.eff == 1 {
        update_arcane_meditation(hk, world, true, out);
    }
}

/** @brief `spell_mage_arcane_meditation::OnPeriodicDummy`. */
pub(super) fn arcane_meditation_dummy(hk: &AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    if hk.eff == 1 {
        update_arcane_meditation(hk, world, false, out);
    }
}

/** @brief `spell_mage_arcane_power::OnPeriodicCalculateAmount`: the mana drain of effect 1 is a percent of max
 * mana. */
pub(super) fn arcane_power_calculate_amount(hk: &AuraHook, world: &dyn ProcWorld, amount: &mut f32) {
    if hk.eff != 1 {
        return;
    }
    *amount = world.owner_max_power(crate::defines::powers::POWER_MANA) as f32 * *amount / 100.0;
}

/** @brief `spell_mage_arcane_power::OnPeriodicTickEnd`: below 10 % mana the mage dies. */
pub(super) fn arcane_power_tick_end(hk: &AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    use crate::defines::powers::POWER_MANA;
    if hk.eff != 1 || !world.unit_alive(ProcUnit::Owner) {
        return;
    }
    let max_mana = world.owner_max_power(POWER_MANA);
    if max_mana == 0 || u64::from(world.owner_power(POWER_MANA)) * 10 >= u64::from(max_mana) {
        return;
    }
    out.push(ProcAction::Kill { unit: ProcUnit::Owner, spell: hk.spell.id });
}

