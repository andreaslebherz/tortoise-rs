/*!
 * @brief spell_paladin.cpp proc hooks.
 */

use tw_common::rng::MtRand;

use super::{ProcWorld, cast, custom, float_to_int32, ms_diff};
use crate::defines::aura::SPELL_AURA_PROC_TRIGGER_SPELL;
use crate::defines::proc_ex::{PROC_EX_CRITICAL_HIT, PROC_EX_IMMUNE, PROC_EX_RESIST};
use crate::defines::proc_flag::PROC_FLAG_TAKE_HARMFUL_SPELL;
use crate::defines::spellmod::SPELLMOD_SPELL_BONUS_DAMAGE;
use crate::proc_event::{ProcQuery, TriggerCheck};
use crate::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use crate::spell::SpellEntry;

const SPELLFAMILY_PALADIN: u32 = 10;
const CF_SEAL_OF_THE_CRUSADER: u64 = 1 << 9;
const CF_SEAL_OF_WISDOM_LIGHT: u64 = 1 << 18;
const CF_HOLY_SHOCK: u64 = 1 << 21;
const CF_SEAL_OF_COMMAND: u64 = 1 << 25;
const CF_SEALS: u64 = 1 << 27;
const CF_CRUSADER_STRIKE: u64 = 1 << 35;
const CONVICTION_PROC: [u32; 2] = [45619, 45620];
const ILLUMINATION_ENERGIZE: u32 = 20272;
const SANCTIFIED_COMMAND_MANA: u32 = 45987;
const RIGHTEOUS_FURY: u32 = 25780;
/** @brief Holy Shock heal rank to the Holy Shock rank it came from. */
const HOLY_SHOCK_HEAL: [(u32, u32); 4] = [
    (25914, 20473),
    (25913, 20929),
    (25903, 20930),
    (51787, 51786),
];
/** @brief Judgement of Command rank to its seal. */
const JUDGEMENT_OF_COMMAND: [(u32, u32); 5] = [
    (20467, 20375),
    (20963, 20915),
    (20964, 20918),
    (20965, 20919),
    (20966, 20920),
];
/** @brief Judgement of Light and Wisdom ranks to their proc spells. */
const JUDGEMENT_PROC: [(u32, u32); 9] = [
    (20185, 20267),
    (20344, 20341),
    (20345, 20342),
    (20346, 20343),
    (20186, 20268),
    (20354, 20352),
    (20355, 20353),
    (51751, 51749),
    (51752, 51750),
];
/** @brief Repentance rank to the aura a resisted Repentance leaves (`GetRepentAura`). */
const REPENT_AURA: [(u32, u32); 3] = [(20066, 51360), (51557, 51561), (51558, 51562)];
const BASE_ATTACK_TIME: u32 = 2000;
const POWER_MANA: u32 = 0;

/** @brief The second value of the pair whose first is `id`. */
fn lookup(table: &[(u32, u32)], id: u32) -> Option<u32> {
    table.iter().find(|p| p.0 == id).map(|p| p.1)
}

/** @brief `CastCustomSpell` without a triggering aura. */
fn custom_plain(caster: ProcUnit, target: ProcUnit, spell: u32, bp0: i32) -> ProcAction {
    ProcAction::CastCustom {
        caster,
        target,
        spell,
        bp: [Some(bp0), None, None],
        by_spell: 0,
        cast_item: 0,
    }
}

/** @brief `spell_paladin_blessed_strikes::OnProc`: Crusader Strike may reset Holy Shock. */
pub(super) fn blessed_strikes(
    ctx: &ProcContext,
    h: &ProcHolder,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let crusader_strike = ctx.proc_spell.is_some_and(|p| {
        p.spell_family_name == SPELLFAMILY_PALADIN && p.spell_family_flags & CF_CRUSADER_STRIKE != 0
    });
    if !crusader_strike {
        return ProcResult::Failed;
    }
    let reset_chance = (h.spell.effect_base_points[2] as u32).wrapping_add(1);
    if reset_chance as i32 <= rng.irand(0, 99) || !ctx.owner_is_player {
        return ProcResult::Failed;
    }
    // ResetHolyShockCooldowns
    for spell in ctx.world.owner_cooldown_spells() {
        if ctx.spells.get(spell).is_some_and(|s| {
            s.spell_family_name == SPELLFAMILY_PALADIN && s.spell_family_flags & CF_HOLY_SHOCK != 0
        }) {
            out.push(ProcAction::ClearCooldown { spell });
        }
    }
    ProcResult::Ok
}

/** @brief `spell_paladin_conviction_seals::OnCheckProc`: Conviction procs seals half the time. */
pub(super) fn conviction_seals_check(
    aura_spell: &SpellEntry,
    q: &ProcQuery,
    rng: &mut MtRand,
) -> Option<TriggerCheck> {
    if !q
        .proc_spell
        .is_some_and(|p| CONVICTION_PROC.contains(&p.id))
    {
        return None;
    }
    let seals = CF_SEAL_OF_THE_CRUSADER | CF_SEAL_OF_WISDOM_LIGHT | CF_SEAL_OF_COMMAND | CF_SEALS;
    if aura_spell.spell_family_name == SPELLFAMILY_PALADIN
        && aura_spell.spell_family_flags & seals != 0
    {
        return Some(if 50 > rng.urand(0, 99) {
            TriggerCheck::Ok
        } else {
            TriggerCheck::RollFailed
        });
    }
    None
}

/** @brief `spell_paladin_daybreak_proc::OnProc`: the owner casts the trigger on itself in the aura caster's name. */
pub(super) fn daybreak_proc(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let caster = ProcUnit::Unit(h.caster);
    if !ctx.world.unit_exists(caster) || !ctx.owner_alive {
        return ProcResult::Failed;
    }
    let spell = h.spell.effect_trigger_spell[eff];
    if spell == 0 {
        return ProcResult::Failed;
    }
    out.push(ProcAction::CastAs {
        caster: ProcUnit::Owner,
        target: ProcUnit::Owner,
        spell,
        by_spell: h.spell.id,
        original: caster,
    });
    ProcResult::Ok
}

/** @brief `spell_paladin_eye_for_an_eye::OnCheckProc`: spell crits taken. */
pub(super) fn eye_for_an_eye_check(q: &ProcQuery) -> TriggerCheck {
    if q.proc_flag & PROC_FLAG_TAKE_HARMFUL_SPELL != 0 && q.proc_extra & PROC_EX_CRITICAL_HIT != 0 {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    }
}

/** @brief `spell_paladin_illumination::OnProc`: refunds a share of the base mana cost (Holy Shock heals count as
 * the Holy Shock they came from). */
pub(super) fn illumination(
    ctx: &ProcContext,
    h: &ProcHolder,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell.filter(|_| ctx.owner_is_player) else {
        return ProcResult::Failed;
    };
    let original = if p.spell_family_flags & CF_HOLY_SHOCK != 0 {
        let Some(id) = lookup(&HOLY_SHOCK_HEAL, p.id) else {
            return ProcResult::Failed;
        };
        ctx.spells.get(id)
    } else {
        Some(p)
    };
    let Some(original) = original else {
        return ProcResult::Failed;
    };
    let mana = (original.mana_cost.wrapping_mul(aura.amount as u32) / 100) as i32;
    out.push(custom(
        ProcUnit::Owner,
        ProcUnit::Owner,
        ILLUMINATION_ENERGIZE,
        mana,
        h,
    ));
    ProcResult::Ok
}

/** @brief `spell_paladin_improved_lay_on_hands::OnCheckProc`: the owner's own Lay on Hands. */
pub(super) fn improved_lay_on_hands_check(q: &ProcQuery) -> TriggerCheck {
    let Some(p) = q.proc_spell else {
        return TriggerCheck::Failed;
    };
    if p.spell_family_name == SPELLFAMILY_PALADIN
        && p.spell_icon_id == 79
        && p.category == 56
        && !q.is_victim
    {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    }
}

/** @brief `spell_paladin_judgement_of_light_wisdom::OnProc`: the judged target casts the proc on itself. */
pub(super) fn judgement_of_light_wisdom(
    ctx: &ProcContext,
    h: &ProcHolder,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(spell) = lookup(&JUDGEMENT_PROC, h.spell.id).filter(|_| ctx.victim_exists) else {
        return ProcResult::Failed;
    };
    out.push(ProcAction::CastAs {
        caster: ProcUnit::Victim,
        target: ProcUnit::Victim,
        spell,
        by_spell: h.spell.id,
        original: ProcUnit::Victim,
    });
    ProcResult::Ok
}

/** @brief `spell_paladin_repent::OnProc`: like Daybreak, at most every 500 ms (`m_lastProcTime` in the holder
 * state, 0 = never). */
pub(super) fn repent(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let now = ctx.world.ms_time();
    if h.script_state != 0 && ms_diff(h.script_state as u32, now) < 500 {
        return ProcResult::Failed;
    }
    let caster = ProcUnit::Unit(h.caster);
    if !ctx.world.unit_exists(caster) || !ctx.owner_alive {
        return ProcResult::Failed;
    }
    let spell = h.spell.effect_trigger_spell[eff];
    if spell == 0 {
        return ProcResult::Failed;
    }
    out.push(ProcAction::CastAs {
        caster: ProcUnit::Owner,
        target: ProcUnit::Owner,
        spell,
        by_spell: h.spell.id,
        original: caster,
    });
    out.push(ProcAction::HolderState { state: now.into() });
    ProcResult::Ok
}

/** @brief The shared part of `spell_paladin_repentance_passive`: a resisted or immune Repentance on a creature
 * gives its Repent aura. */
fn repent_aura(
    proc_spell: Option<&SpellEntry>,
    extra: u32,
    victim: bool,
    victim_player: bool,
) -> Option<u32> {
    let p = proc_spell.filter(|_| victim && !victim_player)?;
    if extra & (PROC_EX_RESIST | PROC_EX_IMMUNE) == 0 {
        return None;
    }
    lookup(&REPENT_AURA, p.id)
}

/** @brief `spell_paladin_repentance_passive::OnCheckProc`. */
pub(super) fn repentance_passive_check(q: &ProcQuery, world: &dyn ProcWorld) -> TriggerCheck {
    let victim = world.victim_guid() != 0;
    if !q.is_victim
        && repent_aura(q.proc_spell, q.proc_extra, victim, world.victim_is_player()).is_some()
    {
        TriggerCheck::Ok
    } else {
        TriggerCheck::Failed
    }
}

/** @brief `spell_paladin_repentance_passive::OnProc`. */
pub(super) fn repentance_passive(ctx: &ProcContext, out: &mut Vec<ProcAction>) -> ProcResult {
    let Some(spell) = repent_aura(
        ctx.proc_spell,
        ctx.proc_extra,
        ctx.victim_exists,
        ctx.world.victim_is_player(),
    ) else {
        return ProcResult::Failed;
    };
    out.push(ProcAction::CastAs {
        caster: ProcUnit::Owner,
        target: ProcUnit::Victim,
        spell,
        by_spell: 0,
        original: ProcUnit::Owner,
    });
    ProcResult::Ok
}

/** @brief `spell_paladin_righteous_defense::OnProc`: under Righteous Fury, renews the trigger aura. */
pub(super) fn righteous_defense(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    if !ctx.world.has_aura(ProcUnit::Owner, RIGHTEOUS_FURY) {
        return ProcResult::Failed;
    }
    let spell = h.spell.effect_trigger_spell[eff];
    if ctx.world.has_aura(ProcUnit::Owner, spell) {
        out.push(ProcAction::RemoveSpell { spell });
    }
    out.push(cast(ProcUnit::Owner, spell, h));
    ProcResult::Ok
}

/** @brief `spell_paladin_sanctified_command::OnCheckProc`: Judgement of Command's damage. */
pub(super) fn sanctified_command_check(q: &ProcQuery) -> TriggerCheck {
    match q.proc_spell {
        Some(p) if p.spell_icon_id == 561 && p.dmg_class == 2 && p.spell_visual == 0 => {
            TriggerCheck::Ok
        }
        _ => TriggerCheck::Failed,
    }
}

/** @brief `spell_paladin_sanctified_command::OnProc`: refunds a share of the judged seal's mana cost. */
pub(super) fn sanctified_command(
    ctx: &ProcContext,
    aura: &ProcAura,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let Some(p) = ctx.proc_spell.filter(|_| ctx.owner_is_player) else {
        return ProcResult::Failed;
    };
    let Some(seal) = lookup(&JUDGEMENT_OF_COMMAND, p.id).and_then(|id| ctx.spells.get(id)) else {
        return ProcResult::Failed;
    };
    let mana = (seal.mana_cost.wrapping_mul(aura.amount as u32) / 100) as i32;
    out.push(custom_plain(
        ProcUnit::Owner,
        ProcUnit::Owner,
        SANCTIFIED_COMMAND_MANA,
        mana,
    ));
    ProcResult::Ok
}

/** @brief `spell_paladin_seal_of_righteousness::OnCheckProc`: Conviction procs the seal half the time. */
pub(super) fn seal_of_righteousness_check(q: &ProcQuery, rng: &mut MtRand) -> Option<TriggerCheck> {
    if !q
        .proc_spell
        .is_some_and(|p| CONVICTION_PROC.contains(&p.id))
    {
        return None;
    }
    Some(if 50 > rng.urand(0, 99) {
        TriggerCheck::Ok
    } else {
        TriggerCheck::RollFailed
    })
}

/** @brief `spell_paladin_seal_of_righteousness::OnProc`: holy damage scaled between 1/87 and 1/25 of the aura value
 * by weapon speed (1.5 to 4.0 s), rounded either way at random, plus a spell power share
 * (`CalculateSealOfRighteousnessSpellPowerBonus`); the hit also rolls the weapon's chance-on-hit spells. Other
 * effects go to their handlers (None). */
pub(super) fn seal_of_righteousness(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    aura: &ProcAura,
    rng: &mut MtRand,
    out: &mut Vec<ProcAction>,
) -> Option<ProcResult> {
    if eff != 0 || aura.aura_type != SPELL_AURA_PROC_TRIGGER_SPELL {
        return None;
    }
    if !ctx.victim_exists || !ctx.owner_is_player {
        return Some(ProcResult::Failed);
    }
    let w = ctx.world;
    let mainhand = w.owner_mainhand();
    let speed = mainhand.map_or(BASE_ATTACK_TIME, |m| m.0) as f32 / 1000.0;
    let min = aura.amount as f32 / 87.0;
    let max = aura.amount as f32 / 25.0;
    let base = (max - min) * ((speed - 1.5) / (4.0 - 1.5)) + min;
    let mut damage = float_to_int32(if rng.urand(0, 1) != 0 {
        base.floor()
    } else {
        base.ceil()
    });
    if damage >= 0 {
        let mut coefficient = match mainhand {
            Some((delay, one_handed)) => {
                (if one_handed { 0.10f32 } else { 0.125 }) * (delay as f32 / 1000.0)
            }
            None => 0.10 * (BASE_ATTACK_TIME as f32 / 1000.0),
        };
        coefficient *= 100.0;
        coefficient = w.owner_spell_mod(h.spell, SPELLMOD_SPELL_BONUS_DAMAGE, coefficient);
        coefficient /= 100.0;
        let power = w.owner_spell_power(1 << h.spell.school);
        damage = damage.wrapping_add(float_to_int32(power as f32 * coefficient));
    }
    let spell = h.spell.effect_trigger_spell[0];
    if spell == 0 {
        return Some(ProcResult::Failed);
    }
    out.push(custom(ProcUnit::Owner, ProcUnit::Victim, spell, damage, h));
    out.push(ProcAction::ItemCombatSpell { att: 0 });
    Some(ProcResult::Ok)
}

/** @brief `spell_paladin_shield_specialization::OnProc`: 2 % of maximum mana. */
pub(super) fn shield_specialization(
    ctx: &ProcContext,
    h: &ProcHolder,
    eff: usize,
    cooldown: u32,
    out: &mut Vec<ProcAction>,
) -> ProcResult {
    let spell = h.spell.effect_trigger_spell[eff];
    if spell == 0 || (cooldown != 0 && ctx.world.unit_has_cooldown(ProcUnit::Owner, spell)) {
        return ProcResult::Failed;
    }
    let mana = float_to_int32(ctx.world.owner_max_power(POWER_MANA) as f32 * 0.02);
    if mana == 0 {
        return ProcResult::Failed;
    }
    out.push(ProcAction::Energize {
        spell,
        amount: mana as u32,
        power: POWER_MANA,
    });
    if cooldown != 0 {
        out.push(ProcAction::Cooldown {
            spell,
            seconds: cooldown,
        });
    }
    ProcResult::Ok
}

/** @brief `spell_paladin_improved_devotion_aura::OnAfterApply`: the damage reduction leaves with the talent
 * aura. */
pub(super) fn improved_devotion_aura_after_apply(hk: &super::AuraHook, out: &mut Vec<ProcAction>) {
    if !hk.apply {
        out.push(super::hook_remove(ProcUnit::Owner, DEVOTION_AURA_DAMAGE_REDUCTION));
    }
}

const DEVOTION_AURA: [u32; 7] = [465, 10290, 643, 10291, 1032, 10292, 10293];
const DEVOTION_AURA_DAMAGE_REDUCTION: u32 = 45073;

/** @brief `spell_paladin_improved_devotion_aura::OnPeriodicDummy`: the damage reduction follows Devotion Aura. */
pub(super) fn improved_devotion_aura_dummy(hk: &super::AuraHook, world: &dyn ProcWorld, out: &mut Vec<ProcAction>) {
    let has_reduction = world.has_aura(ProcUnit::Owner, DEVOTION_AURA_DAMAGE_REDUCTION);
    if DEVOTION_AURA.iter().any(|&s| world.has_aura(ProcUnit::Owner, s)) {
        if !has_reduction {
            out.push(super::hook_cast(hk, ProcUnit::Owner, ProcUnit::Owner, DEVOTION_AURA_DAMAGE_REDUCTION, true));
        }
    } else if has_reduction {
        out.push(super::hook_remove(ProcUnit::Owner, DEVOTION_AURA_DAMAGE_REDUCTION));
    }
}


/** @brief `spell_paladin_vengeance::OnAuraValueCalculate`: no threat bonus from the helper ranks under Righteous Fury. */
pub(super) fn vengeance_value(s: &SpellEntry, ctx: &super::AuraValueCtx, eff: usize, value: i32) -> i32 {
    if ctx.target_auras.contains(&25780)
        && s.effect_apply_aura_name[eff] == crate::defines::aura::SPELL_AURA_MOD_THREAT
        && matches!(s.id, 20050 | 20052 | 20053 | 20054 | 20055)
    {
        return 0;
    }
    value
}
