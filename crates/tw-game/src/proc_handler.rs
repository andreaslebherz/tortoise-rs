/*!
 * @brief Spell proc handlers (spell pipeline slice S8b): `Unit::HandleTriggers` for one aura holder and the
 * `AuraProcHandler` table of UnitAuraProcHandler.cpp. Handlers do not touch the world: they return intents
 * (`ProcAction`) that the caller applies, so a proc runs in the same tick phase as the hit that caused it.
 * Aura scripts (`OnProc`, class procs) are slice S8d.
 */

use tw_common::rng::MtRand;

use crate::defines::aura::*;
use crate::defines::proc_ex::*;
use crate::defines::proc_flag::*;
use crate::proc_event::ProcEvent;
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore};
use crate::spell_rules::SpellRules;

/** @brief `SpellAuraProcResult`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcResult {
    Ok,
    Failed,
    CantTrigger,
}

/** @brief Who a proc action acts on. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcUnit {
    /** @brief The unit the handler runs on (`this` of the handler, normally the aura owner). */
    Owner,
    /** @brief The other unit of the event (`pVictim` of the handler). */
    Victim,
    /** @brief A third unit a script picked (Sweeping Strikes). */
    Unit(u64),
}

/** @brief One world change a handler asks for, in handler order. */
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcAction {
    /** @brief Triggered `CastSpell` by `caster` on `target`, credited to aura `by_spell`. */
    Cast { caster: ProcUnit, target: ProcUnit, spell: u32, by_spell: u32, cast_item: u64 },
    /** @brief Triggered `CastCustomSpell`; a base point of None is the C++ nullptr (spell default). */
    CastCustom { caster: ProcUnit, target: ProcUnit, spell: u32, bp: [Option<i32>; MAX_EFFECT_INDEX], by_spell: u32, cast_item: u64 },
    /** @brief `RemoveAuraHolderFromStack(spell)` on the owner. */
    RemoveFromStack { spell: u32 },
    /** @brief `Spell::AddTriggeredSpell` on the owner's current generic spell (combo point finishers). */
    AddToCurrentSpell { spell: u32 },
    /** @brief `HandleProcTriggerDamageAuraProc`: the aura spell's effect hits the victim as a spell. */
    TriggerDamage { spell: u32, eff: usize },
    /** @brief `RemoveAurasByCasterSpell(spell, caster)` on the owner. */
    RemoveByCasterSpell { spell: u32, caster: u64 },
    /** @brief `RemoveAurasDueToSpell` (`caster` None) or `RemoveAurasByCasterSpell` on any unit, with the
     * `AuraRemoveMode` the hooks of the removed auras see. */
    RemoveAuras { unit: ProcUnit, spell: u32, caster: Option<u64>, mode: u32 },
    /** @brief `RemoveSpellsCausingAura(aura_type)`. */
    RemoveAuraType { unit: ProcUnit, aura_type: u32 },
    /** @brief `caster->DealHeal(target, amount, spell)`: heal with a log, outside a spell hit. */
    DealHeal { caster: ProcUnit, target: ProcUnit, spell: u32, amount: u32 },
    /** @brief `owner->ModifyHealth(amount)`: health changes without a heal log. */
    ModifyHealth { amount: i32 },
    /** @brief `caster` hits `target` with `spell` outside the spell pipeline: the damage log shows `damage` with
     * `absorb` and `resist`, `dealt` is what actually comes off. */
    SpellDamage { caster: ProcUnit, target: ProcUnit, spell: u32, school_mask: u32, damage: u32, absorb: u32, resist: i32, dealt: u32 },
    /** @brief `RemoveAurasDueToSpell(spell)` on the owner. */
    RemoveSpell { spell: u32 },
    /** @brief `Player::RewardRage(amount, false)`. */
    RewardRage { amount: u32 },
    /** @brief `AddSpellCooldown(spell, 0, now + seconds)` on the owner. */
    Cooldown { spell: u32, seconds: u32 },
    /** @brief `DespawnOrUnsummon(1)` (Illusion Passive). */
    Despawn,
    /** @brief `AddSpellCooldown(spell, 0, now + seconds)` on another unit (an aura's caster). */
    UnitCooldown { unit: ProcUnit, spell: u32, seconds: u32 },
    /** @brief `RefreshHolder()` of `target`'s first holder of `spell` cast by `caster`: full duration again. */
    RefreshAura { target: ProcUnit, spell: u32, caster: u64 },
    /** @brief `caster->CastSpell(target, spell, ..., originalCaster)`: cast in the name of another unit. */
    CastAs { caster: ProcUnit, target: ProcUnit, spell: u32, by_spell: u32, original: ProcUnit },
    /** @brief `EnergizeBySpell(owner, spell, amount, power)`. */
    Energize { spell: u32, amount: u32, power: u32 },
    /** @brief `Player::CastItemCombatSpell(victim, att)`: the weapon's chance-on-hit spells. */
    ItemCombatSpell { att: usize },
    /** @brief `SetAuraCharges(charges)` on the owner's first holder of `spell`. */
    SetCharges { spell: u32, charges: u32 },
    /** @brief `DropAuraCharge()` on the owner's first holder of `spell` (removal is a separate `RemoveHolder`). */
    DropCharge { spell: u32 },
    /** @brief `RemoveSpellAuraHolder` of the owner's first holder of `spell`. */
    RemoveHolder { spell: u32 },
    /** @brief Sets the amount of the owner's aura (`spell`, `eff`) in place and refreshes its holder. */
    SetAuraAmount { spell: u32, eff: usize, amount: i32 },
    /** @brief `GetModifier()->m_amount = amount` of the owner's first holder of `spell` without reapplying it
     * (the stat code reads the amount live). */
    ModifyAuraAmount { spell: u32, eff: usize, amount: i32 },
    /** @brief `Unit::Kill(unit, spell)`: the unit dies at once (no damage, no durability loss). */
    Kill { unit: ProcUnit, spell: u32 },
    /** @brief `RemoveSpellCooldown(spell)` of the owner. */
    ClearCooldown { spell: u32 },
    /** @brief `DealHeal(owner, amount)`: a direct heal of the owner without a spell cast. */
    Heal { amount: u32, spell: u32 },
    /** @brief The aura script's new member state for this holder. */
    HolderState { state: u64 },
    /** @brief `ModifyPower(power, delta)` on the owner. */
    ModifyPower { power: u32, delta: i32 },
    /** @brief A script resizing an aura already on `target` (Ignite): `SetStackAmount(stack)`, the effect's
     * amount set when given (modifier reapplied), then `Refresh` (full duration, tick timer restarted). */
    StackAura { target: ProcUnit, spell: u32, eff: usize, stack: u32, amount: Option<i32> },
    /** @brief A script's memory kept per owner (C++ static maps keyed by the owner's GUID). */
    OwnerState { script: &'static str, state: [i64; 4] },
}

/** @brief One aura effect of the holder. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcAura {
    pub aura_type: u32,
    pub amount: i32,
    pub misc: i32,
}

/** @brief The aura holder that passed `is_triggered`. */
pub struct ProcHolder<'a> {
    pub spell: &'a SpellEntry,
    pub caster: u64,
    pub cast_item: u64,
    pub charges: u32,
    pub auras: [Option<ProcAura>; MAX_EFFECT_INDEX],
    pub event: Option<&'a ProcEvent>,
    /** @brief The aura script's member state (`Holder::script_state`). */
    pub script_state: u64,
}

/** @brief What the handlers know about the event and both units. */
pub struct ProcContext<'a> {
    pub spells: &'a SpellStore,
    pub rules: &'a SpellRules,
    pub proc_spell: Option<&'a SpellEntry>,
    /** @brief `GetCastTime(this)` of the proc spell. */
    pub proc_cast_time: u32,
    pub proc_flag: u32,
    pub proc_extra: u32,
    pub amount: u32,
    /** @brief The amount before absorb and resist (`originalAmount`). */
    pub original_amount: i32,
    pub owner_is_player: bool,
    pub owner_is_creature: bool,
    pub owner_alive: bool,
    pub owner_level: u32,
    pub owner_uses_rage: bool,
    pub owner_max_health: u32,
    /** @brief The owner has a Mage Armor `SPELL_AURA_MOD_MANA_REGEN_INTERRUPT` aura. */
    pub owner_has_mage_armor: bool,
    /** @brief The owner has a current generic spell (`GetCurrentSpell(CURRENT_GENERIC_SPELL)`). */
    pub owner_casting: bool,
    pub victim_exists: bool,
    pub victim_alive: bool,
    /** @brief `pVictim == this`. */
    pub victim_is_owner: bool,
    /** @brief `itr.target->HasAuraState(AURA_STATE_HEALTHLESS_20_PERCENT)`. */
    pub target_healthless_20: bool,
    /** @brief `HasSpellCooldown` of the owner. */
    pub has_cooldown: &'a dyn Fn(u32) -> bool,
    /** @brief World queries of the aura scripts. */
    pub world: &'a dyn crate::scripts::spells::ProcWorld,
}

/** @brief The result of one holder: actions in order, and whether a charge drops. */
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HolderOutcome {
    pub actions: Vec<ProcAction>,
    pub drop_charge: bool,
}

/** @brief `Aura::CanProcFrom`. */
#[allow(clippy::too_many_arguments)]
pub fn can_proc_from(rules: &SpellRules, aura_spell: &SpellEntry, eff: usize, event: Option<&ProcEvent>, spell: &SpellEntry, event_proc_ex: u32, proc_ex: u32, active: bool, use_class_mask: bool) -> bool {
    let mut mask = rules.affect_mask(aura_spell, eff);
    if mask == 0
        && let Some(e) = event
    {
        mask = e.family_mask[eff];
    }
    if !use_class_mask || mask == 0 {
        if event_proc_ex & PROC_EX_EX_TRIGGER_ALWAYS == 0 {
            if event_proc_ex == PROC_EX_NONE {
                return proc_ex & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) != 0 && active;
            }
            if event_proc_ex & (PROC_EX_NORMAL_HIT | PROC_EX_CRITICAL_HIT) & proc_ex != 0 && !active && event_proc_ex & PROC_EX_NO_DAMAGE_MASK & proc_ex == 0 {
                return false;
            }
        }
        return true;
    }
    mask & spell.spell_family_flags != 0
}

/** @brief `PROX_EX_NO_DAMAGE_MASK`. */
pub const PROC_EX_NO_DAMAGE_MASK: u32 = PROC_EX_MISS
    | PROC_EX_RESIST
    | PROC_EX_DODGE
    | PROC_EX_PARRY
    | PROC_EX_BLOCK
    | PROC_EX_EVADE
    | PROC_EX_IMMUNE
    | PROC_EX_DEFLECT
    | PROC_EX_ABSORB
    | PROC_EX_REFLECT;

/** @brief `AURA_STATE_HEALTHLESS_20_PERCENT`. */
const AURA_STATE_HEALTHLESS_20_PERCENT: u32 = 2;

/** @brief `Unit::HandleTriggers` for one holder, without aura scripts. `cooldown` is the event cooldown after
 * the owner's `SPELLMOD_PROC_COOLDOWN`. */
pub fn handle_holder(ctx: &ProcContext, h: &ProcHolder, cooldown: u32, rng: &mut MtRand) -> HolderOutcome {
    let mut out = HolderOutcome::default();
    let use_charges = h.charges > 0;
    let mut success = true;
    let mut any = false;
    for (i, aura) in h.auras.iter().enumerate() {
        let Some(aura) = aura else { continue };
        if let Some(p) = ctx.proc_spell {
            let fits = match h.event {
                Some(e) if e.family_mask[i] != 0 => p.spell_family_flags & e.family_mask[i] != 0,
                Some(e) => can_proc_from(ctx.rules, h.spell, i, h.event, p, e.proc_ex, ctx.proc_extra, ctx.amount != 0, e.school_mask == 0),
                None => can_proc_from(ctx.rules, h.spell, i, None, p, PROC_EX_NONE, ctx.proc_extra, ctx.amount != 0, true),
            };
            if !fits {
                continue;
            }
        }
        if h.spell.target_aura_state == AURA_STATE_HEALTHLESS_20_PERCENT && !ctx.target_healthless_20 {
            continue;
        }
        let result = match crate::scripts::spells::on_proc(ctx, h, i, aura, cooldown, rng, &mut out.actions) {
            Some(r) => r,
            None => handle(ctx, h, i, aura, cooldown, rng, &mut out.actions),
        };
        match result {
            ProcResult::CantTrigger => continue,
            ProcResult::Failed => success = false,
            ProcResult::Ok => {}
        }
        any = true;
    }
    out.drop_charge = use_charges && success && any;
    out
}

/** @brief `AuraProcHandler[aura type]`. */
fn handle(ctx: &ProcContext, h: &ProcHolder, eff: usize, aura: &ProcAura, cooldown: u32, rng: &mut MtRand, out: &mut Vec<ProcAction>) -> ProcResult {
    let school_fits = |p: &SpellEntry| aura.misc & (1 << p.school) != 0;
    match aura.aura_type {
        SPELL_AURA_DUMMY => dummy(ctx, h, aura, cooldown, out),
        SPELL_AURA_MOD_DAMAGE_DONE => ok_if(ctx.proc_spell.is_none_or(school_fits)),
        SPELL_AURA_MOD_INVISIBILITY => {
            if h.spell.attributes & crate::defines::attr::SPELL_ATTR_PASSIVE != 0 || !h.spell.is_positive_spell(ctx.spells) {
                return ProcResult::Failed;
            }
            out.push(ProcAction::RemoveSpell { spell: h.spell.id });
            ProcResult::Ok
        }
        SPELL_AURA_MOD_RESISTANCE => {
            // Inner Fire loses charges only on real damage.
            ok_if(!(h.spell.spell_family_name == SPELLFAMILY_PRIEST && h.spell.spell_family_flags & (1 << CF_PRIEST_INNER_FIRE) != 0 && ctx.amount == 0))
        }
        SPELL_AURA_MOD_ROOT | SPELL_AURA_MOD_PACIFY_SILENCE => {
            let max_dmg = if ctx.owner_level > 8 { 25 * ctx.owner_level - 150 } else { 50 };
            let chance = ctx.amount as f32 / max_dmg as f32 * 100.0;
            if f64::from(chance) > rng.rand_chance() {
                out.push(ProcAction::RemoveByCasterSpell { spell: h.spell.id, caster: h.caster });
                ProcResult::Ok
            } else {
                ProcResult::Failed
            }
        }
        SPELL_AURA_PROC_TRIGGER_SPELL => trigger_spell(ctx, h, eff, cooldown, out),
        SPELL_AURA_PROC_TRIGGER_DAMAGE => {
            out.push(ProcAction::TriggerDamage { spell: h.spell.id, eff });
            ProcResult::Ok
        }
        SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK => ok_if(ctx.proc_spell.is_some() && ctx.proc_cast_time != 0),
        SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT | SPELL_AURA_MOD_POWER_COST_SCHOOL => {
            ok_if(ctx.proc_spell.is_some_and(|p| (p.mana_cost != 0 || p.mana_cost_percentage != 0) && school_fits(p)))
        }
        SPELL_AURA_REFLECT_SPELLS_SCHOOL => ok_if(ctx.proc_spell.is_some_and(school_fits)),
        SPELL_AURA_MECHANIC_IMMUNITY | SPELL_AURA_MOD_MECHANIC_RESISTANCE => ok_if(ctx.proc_spell.is_some_and(|p| p.mechanic as i32 == aura.misc)),
        SPELL_AURA_MOD_POWER_REGEN | SPELL_AURA_RESIST_PUSHBACK => ProcResult::CantTrigger,
        SPELL_AURA_ADD_TARGET_TRIGGER => add_target_trigger(ctx, h, rng, out),
        SPELL_AURA_OVERRIDE_CLASS_SCRIPTS => override_class_script(ctx, h, aura, cooldown, out),
        SPELL_AURA_MOD_MELEE_HASTE => {
            // Flurry: a crit on the last charge reapplies the buff, keep the charge.
            let flurry = h.spell.spell_icon_id == 108 && h.spell.spell_visual == 2759;
            ok_if(!(flurry && h.charges <= 1 && ctx.proc_extra & PROC_EX_CRITICAL_HIT != 0))
        }
        SPELL_AURA_MOD_BLOCK_DAMAGE_PERCENT => {
            if ctx.proc_extra & PROC_EX_BLOCK != 0 {
                ProcResult::Ok
            } else {
                ProcResult::CantTrigger
            }
        }
        SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT => {
            let taken = PROC_FLAG_TAKE_MELEE_SWING
                | PROC_FLAG_TAKE_MELEE_ABILITY
                | PROC_FLAG_TAKE_RANGED_ATTACK
                | PROC_FLAG_TAKE_RANGED_ABILITY
                | PROC_FLAG_TAKE_HARMFUL_ABILITY
                | PROC_FLAG_TAKE_HARMFUL_SPELL
                | PROC_FLAG_TAKE_HARMFUL_PERIODIC
                | PROC_FLAG_TAKEN_ANY_DAMAGE;
            if ctx.amount == 0 || !ctx.victim_exists || ctx.victim_is_owner || !ctx.owner_uses_rage || !ctx.owner_is_player || ctx.proc_flag & taken == 0 || aura.amount <= 0 {
                return ProcResult::Failed;
            }
            out.push(ProcAction::RewardRage { amount: ctx.amount.wrapping_mul(aura.amount as u32) / 100 });
            ProcResult::Ok
        }
        _ => null_proc(ctx, h, cooldown, out),
    }
}

/** @brief `SPELLFAMILY_PRIEST`. */
const SPELLFAMILY_PRIEST: u32 = 6;
/** @brief `CF_PRIEST_INNER_FIRE`. */
const CF_PRIEST_INNER_FIRE: u32 = 1;
/** @brief `SPELLFAMILY_MAGE`. */
const SPELLFAMILY_MAGE: u32 = 3;
/** @brief `CF_MAGE_BLIZZARD`. */
const CF_MAGE_BLIZZARD: u32 = 7;

/** @brief Ok or Failed. */
fn ok_if(ok: bool) -> ProcResult {
    if ok { ProcResult::Ok } else { ProcResult::Failed }
}

/** @brief `HandleNULLProc`: a cooldown under a fake id (aura id + 65535) keeps procs without a trigger spell
 * from firing on every hit. */
fn null_proc(ctx: &ProcContext, h: &ProcHolder, cooldown: u32, out: &mut Vec<ProcAction>) -> ProcResult {
    if cooldown != 0 {
        let id = h.spell.id + u32::from(u16::MAX);
        if (ctx.has_cooldown)(id) {
            return ProcResult::Failed;
        }
        out.push(ProcAction::Cooldown { spell: id, seconds: cooldown });
    }
    ProcResult::Ok
}

/** @brief The tail every trigger handler shares: target alive, cooldown free, cast, cooldown. */
fn cast_triggered(ctx: &ProcContext, h: &ProcHolder, spell: u32, target: ProcUnit, cooldown: u32, out: &mut Vec<ProcAction>) -> ProcResult {
    let target_ok = match target {
        ProcUnit::Owner | ProcUnit::Unit(_) => true,
        ProcUnit::Victim => ctx.victim_exists && (ctx.victim_is_owner || ctx.victim_alive),
    };
    if !target_ok {
        return ProcResult::Failed;
    }
    if cooldown != 0 && (ctx.has_cooldown)(spell) {
        return ProcResult::Failed;
    }
    out.push(ProcAction::Cast { caster: ProcUnit::Owner, target, spell, by_spell: h.spell.id, cast_item: item(ctx, h) });
    if cooldown != 0 {
        out.push(ProcAction::Cooldown { spell, seconds: cooldown });
    }
    ProcResult::Ok
}

/** @brief `HandleDummyAuraProc`. Class dummies are aura scripts (S8d); Viscidus Freeze (25937, boss script) is
 * not ported. Every other dummy proc only counts a charge. */
fn dummy(ctx: &ProcContext, h: &ProcHolder, aura: &ProcAura, cooldown: u32, out: &mut Vec<ProcAction>) -> ProcResult {
    let mut bp = [0i32; MAX_EFFECT_INDEX];
    let mut target = ProcUnit::Victim;
    let first_school = |p: &SpellEntry| p.school;
    // The item and boss cases are generic family spells.
    let id = if h.spell.spell_family_name == 0 { h.spell.id } else { 0 };
    let spell = match id {
        // Illusion Passive.
        7131 => {
            if ctx.owner_is_creature {
                out.push(ProcAction::Despawn);
            }
            return ProcResult::Ok;
        }
        // Eye for an Eye: spell damage back to the attacker, at most half the own health.
        9799 | 25988 => {
            if ctx.proc_spell.is_none_or(|p| p.dmg_class != crate::spell_damage::SPELL_DAMAGE_CLASS_MAGIC) {
                return ProcResult::Failed;
            }
            bp[0] = aura.amount.wrapping_mul(ctx.original_amount) / 100;
            bp[0] = bp[0].min(ctx.owner_max_health as i32 / 2);
            25997
        }
        // Twisted Reflection.
        21063 => 21064,
        // Unstable Power: one stack per spell, Holy Nova heals and damages but takes one.
        24658 => {
            if let Some(p) = ctx.proc_spell
                && p.spell_family_flags & (1 << CF_PRIEST_HOLY_NOVA1) == 0
                && p.effect_bonus_coefficient.iter().any(|&c| c > 0.0)
            {
                out.push(ProcAction::RemoveFromStack { spell: 24659 });
            }
            return ProcResult::Ok;
        }
        // Restless Strength.
        24661 => {
            out.push(ProcAction::RemoveFromStack { spell: 24662 });
            return ProcResult::Ok;
        }
        // Adaptive Warding (Frostfire Regalia) with Mage Armor up.
        28764 => {
            let Some(p) = ctx.proc_spell else { return ProcResult::Failed };
            if !ctx.owner_has_mage_armor {
                return ProcResult::Failed;
            }
            target = ProcUnit::Owner;
            match first_school(p) {
                2 => 28765,
                3 => 28768,
                4 => 28766,
                5 => 28769,
                6 => 28770,
                _ => return ProcResult::Failed,
            }
        }
        // Obsidian Armor (Justice Bearer's Pauldrons).
        27539 => {
            let Some(p) = ctx.proc_spell else { return ProcResult::Failed };
            target = ProcUnit::Owner;
            match first_school(p) {
                1 => 27536,
                2 => 27533,
                3 => 27538,
                4 => 27534,
                5 => 27535,
                6 => 27540,
                _ => return ProcResult::Failed,
            }
        }
        _ => return ProcResult::Ok,
    };
    if ctx.spells.get(spell).is_none() {
        return ProcResult::Failed;
    }
    let target_ok = match target {
        ProcUnit::Owner | ProcUnit::Unit(_) => true,
        ProcUnit::Victim => ctx.victim_exists && (ctx.victim_is_owner || ctx.victim_alive),
    };
    if !target_ok || cooldown != 0 && (ctx.has_cooldown)(spell) {
        return ProcResult::Failed;
    }
    let cast_item = item(ctx, h);
    if bp.iter().any(|&b| b != 0) {
        out.push(ProcAction::CastCustom { caster: ProcUnit::Owner, target, spell, bp: bp.map(|b| (b != 0).then_some(b)), by_spell: h.spell.id, cast_item });
    } else {
        out.push(ProcAction::Cast { caster: ProcUnit::Owner, target, spell, by_spell: h.spell.id, cast_item });
    }
    if cooldown != 0 {
        out.push(ProcAction::Cooldown { spell, seconds: cooldown });
    }
    ProcResult::Ok
}

/** @brief `CF_PRIEST_HOLY_NOVA1`. */
const CF_PRIEST_HOLY_NOVA1: u32 = 22;

/** @brief The aura's cast item: only players look it up (`GetItemByGuid`). */
fn item(ctx: &ProcContext, h: &ProcHolder) -> u64 {
    if ctx.owner_is_player { h.cast_item } else { 0 }
}

/** @brief `HandleProcTriggerSpellAuraProc`. */
fn trigger_spell(ctx: &ProcContext, h: &ProcHolder, eff: usize, cooldown: u32, out: &mut Vec<ProcAction>) -> ProcResult {
    let s = h.spell;
    let mut spell = s.effect_trigger_spell[eff];
    let mut target = None;
    let generic_id = if s.spell_family_name == 0 { s.id } else { 0 };
    match generic_id {
        // Aegis of Preservation.
        23780 => spell = 23781,
        // Mana Drain Trigger: gain mana, drain the target.
        27522 => {
            if ctx.owner_alive {
                out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell: 29471, by_spell: s.id, cast_item: item(ctx, h) });
            }
            if ctx.victim_exists && ctx.victim_alive {
                out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: ProcUnit::Victim, spell: 27526, by_spell: s.id, cast_item: item(ctx, h) });
            }
            return ProcResult::Ok;
        }
        // Deadly Swiftness.
        31255 => {
            target = Some(ProcUnit::Owner);
            spell = 22588;
        }
        // Talisman of Ascendance: single target spells only.
        28200 if ctx.proc_spell.is_some_and(|p| p.internal & crate::defines::internal::SPELL_INTERNAL_AOE != 0 || p.effect[0] == SPELL_EFFECT_SCRIPT_EFFECT) => {
            return ProcResult::Failed;
        }
        _ => {}
    }
    let Some(entry) = ctx.spells.get(spell) else { return ProcResult::Failed };
    match spell {
        // Curse of Mending, Improved Lay on Hands: positive spells cast on the enemy.
        // A missing victim leaves the target to the positivity rule below.
        7099 | 20233 if ctx.victim_exists => target = Some(ProcUnit::Victim),
        // Seal Fate, Ruthlessness: combo points after the finisher.
        14189 | 14157 => {
            if ctx.owner_casting {
                out.push(ProcAction::AddToCurrentSpell { spell });
                return ProcResult::Ok;
            }
            return ProcResult::Failed;
        }
        _ => {}
    }
    let target = target.unwrap_or(if ctx.proc_flag & PROC_FLAG_DEAL_HELPFUL_SPELL == 0 && entry.is_positive_spell(ctx.spells) { ProcUnit::Owner } else { ProcUnit::Victim });
    cast_triggered(ctx, h, spell, target, cooldown, out)
}

/** @brief `SPELL_EFFECT_SCRIPT_EFFECT`. */
const SPELL_EFFECT_SCRIPT_EFFECT: u32 = 77;

/** @brief `HandleOverrideClassScriptAuraProc`: only Crepuscule (4309) triggers a spell. */
fn override_class_script(ctx: &ProcContext, h: &ProcHolder, aura: &ProcAura, cooldown: u32, out: &mut Vec<ProcAction>) -> ProcResult {
    if !ctx.victim_exists || !ctx.victim_alive {
        return ProcResult::Failed;
    }
    if aura.misc != 4309 {
        return ProcResult::Ok;
    }
    let spell = 17941;
    if ctx.spells.get(spell).is_none() {
        return ProcResult::Failed;
    }
    if cooldown != 0 && (ctx.has_cooldown)(spell) {
        return ProcResult::Failed;
    }
    out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: ProcUnit::Victim, spell, by_spell: h.spell.id, cast_item: item(ctx, h) });
    if cooldown != 0 {
        out.push(ProcAction::Cooldown { spell, seconds: cooldown });
    }
    ProcResult::Ok
}

/** @brief `HandleAddTargetTriggerAuraProc` (Frostbite, Improved Blizzard and the like): the victim casts the
 * trigger spell on itself, except for the self-buff cases. */
fn add_target_trigger(ctx: &ProcContext, h: &ProcHolder, rng: &mut MtRand, out: &mut Vec<ProcAction>) -> ProcResult {
    let s = h.spell;
    let spell = s.effect_trigger_spell[0];
    let mut chance = if s.effect_base_points[0] != -1 { s.effect_base_points[0] as f32 } else { 0.0 };
    // Blizzard ticks 8 times.
    if s.spell_family_name == SPELLFAMILY_MAGE && s.spell_family_flags & (1 << CF_MAGE_BLIZZARD) != 0 {
        chance /= 8.0;
    }
    if f64::from(chance) <= rng.rand_chance() {
        return ProcResult::Failed;
    }
    if spell != 0 {
        if matches!(s.id, 17768 | 24392 | 14179) {
            out.push(ProcAction::Cast { caster: ProcUnit::Owner, target: ProcUnit::Owner, spell, by_spell: s.id, cast_item: 0 });
        } else {
            // Cone of Cold hitting the caster itself.
            if ctx.victim_is_owner {
                return ProcResult::Failed;
            }
            out.push(ProcAction::Cast { caster: ProcUnit::Victim, target: ProcUnit::Victim, spell, by_spell: s.id, cast_item: 0 });
        }
    }
    ProcResult::Ok
}
