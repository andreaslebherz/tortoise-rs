/*!
 * @brief Auras on a unit as the C++ `SpellAuraHolder`/`Aura`/`Unit` aura code keeps them: holder creation
 * (duration, charges, passive), aura amounts (`CalculateSpellDamage` with spell mods), adding with the
 * stacking rules (`AddSpellAuraHolder`, `RemoveNoStackAurasDueToAuraHolder`), visible slots and the aura
 * update fields, spell modifiers (`HandleAddModifier`, `ApplySpellMod`) and the re-cast of passives a new
 * spell mod affects (`ReapplyAffectedPassiveAuras`).
 *
 * Holders are kept like the C++ `std::multimap<spellId, holder>`: ordered by spell id, insertion order inside
 * an id. Stat effects of modifiers are applied by the stat system through `AuraEvent`s.
 */

use crate::defines::attr::*;
use crate::defines::attr_ex::*;
use crate::defines::attr_ex3::*;
use crate::defines::aura::*;
use crate::defines::class_flag::*;
use crate::defines::custom::*;
use crate::defines::effect::*;
use crate::defines::family::*;
use crate::defines::internal::*;
use crate::defines::spellmod::*;
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore, is_effect_applies_aura};
use crate::spell_maps::SpellMaps;
use crate::spell_rules::{
    SpellRules, SpellSpecific, StackRule, compare_aura_ranks, is_rank_spell_due_to_spell, single_per_target,
    single_per_target_per_caster, single_ranks_per_target,
};

pub const MAX_AURAS: usize = 48;
pub const MAX_POSITIVE_AURAS: usize = 32;
pub const NULL_AURA_SLOT: u8 = 0xFF;

const AFLAG_CANCELABLE: u32 = 0x01;
const AFLAG_UNK3: u32 = 0x04;
const AFLAG_UNK4: u32 = 0x08;

/** @brief One effect of a holder (`Aura` with its `Modifier`). */
#[derive(Clone, Debug, PartialEq)]
pub struct Aura {
    pub eff: usize,
    pub aura_type: u32,
    pub amount: i32,
    pub misc: i32,
    pub periodic: i32,
    pub positive: bool,
    /** @brief Spell mod registered by this aura (ADD_FLAT/PCT_MODIFIER). */
    pub spell_mod: Option<SpellMod>,
    /** @brief `m_extraSpellMods`: mods a script added on apply, removed before `spell_mod`. */
    pub extra_mods: Vec<SpellMod>,
    /** @brief `m_periodicTimer`: ms to the next periodic tick (runtime auras). */
    pub tick_timer: i32,
    /** @brief `m_isPeriodic`: set by the periodic aura handlers (and `SetPeriodicTimer` of scripts). */
    pub is_periodic: bool,
    /** @brief `m_periodicTick`: ticks done so far. */
    pub periodic_tick: u32,
    /** @brief `m_initialAbsorbAmount`: the amount an absorb or mana shield started with. */
    pub initial_absorb: i32,
}

/** @brief One periodic tick due (`Aura::PeriodicTick`), in holder and effect order. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeriodicTick {
    pub serial: u64,
    pub spell: u32,
    pub eff: usize,
    pub caster: u64,
    pub aura_type: u32,
    pub amount: i32,
    pub misc: i32,
    /** @brief `m_periodicTick` after the increment. */
    pub tick: u32,
}

/** @brief `SpellAuraHolder`. */
#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub spell: u32,
    pub caster: u64,
    pub cast_item: u64,
    pub stack: u32,
    pub charges: u32,
    pub slot: u8,
    pub duration: i32,
    pub max_duration: i32,
    pub passive: bool,
    pub permanent: bool,
    pub auras: [Option<Aura>; MAX_EFFECT_INDEX],
    /** @brief Unique id, so a holder removed during a cascade can be told apart from a re-added one. */
    pub serial: u64,
    /** @brief State an aura script keeps between procs (Book of Prayer: the last heal's first rank). */
    pub script_state: u64,
    /** @brief `m_skippedTime`: duration lost to channel pushback (fewer catch-up ticks). */
    pub skipped: i32,
    /** @brief `IsAddedBySpell`: made by a spell hit, not by `AddAura` or loading. */
    pub added_by_spell: bool,
}

impl Holder {
    /** @brief `SpellAuraHolder::IsPositive`: every aura positive. */
    pub fn is_positive(&self) -> bool {
        self.auras.iter().flatten().all(|a| a.positive)
    }

    fn is_empty(&self) -> bool {
        self.auras.iter().all(Option::is_none)
    }
}

/** @brief `SpellModifier`. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpellMod {
    pub op: u32,
    /** @brief The aura type it comes from: ADD_FLAT_MODIFIER or ADD_PCT_MODIFIER. */
    pub kind: u32,
    pub value: i32,
    pub mask: u64,
    pub spell: u32,
    pub charges: i32,
    pub serial: u64,
}

/** @brief What a modifier change asks the stat system (and others) to do. */
#[derive(Clone, Debug, PartialEq)]
pub struct AuraEvent {
    /** @brief The holder's serial (identifies the aura across apply and remove). */
    pub serial: u64,
    pub apply: bool,
    pub spell: u32,
    pub aura: Aura,
    pub cast_item: u64,
    /** @brief A script's `ApplyCastTimePercentMod`: changes the cast speed only, not tracked as an aura. */
    pub script_cast_speed: bool,
}

/** @brief C++ `AuraRemoveMode`. */
pub mod remove_mode {
    pub const AURA_REMOVE_BY_DEFAULT: u32 = 0;
    pub const AURA_REMOVE_BY_STACK: u32 = 1;
    pub const AURA_REMOVE_BY_CANCEL: u32 = 2;
    pub const AURA_REMOVE_BY_DISPEL: u32 = 3;
    pub const AURA_REMOVE_BY_DEATH: u32 = 4;
    pub const AURA_REMOVE_BY_DELETE: u32 = 5;
    pub const AURA_REMOVE_BY_SHIELD_BREAK: u32 = 6;
    pub const AURA_REMOVE_BY_EXPIRE: u32 = 7;
}
use remove_mode::*;

/** @brief One `Aura::ApplyModifier` of a holder whose spell has an aura script: what `OnAfterApply` reads,
 * captured at the time (on removal the holder is gone by the time the world runs the hook). */
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptEvent {
    pub serial: u64,
    pub spell: u32,
    pub apply: bool,
    pub remove_mode: u32,
    pub caster: u64,
    pub stack: u32,
    pub charges: u32,
    pub duration: i32,
    pub aura: Aura,
    pub script_state: u64,
}

/** @brief Aura state of one unit, plus the aura update fields. */
#[derive(Clone, Debug)]
pub struct UnitAuras {
    pub guid: u64,
    pub level: u32,
    pub is_player: bool,
    pub holders: Vec<Holder>,
    /** @brief UNIT_FIELD_AURA .. : spell per slot. */
    pub field_aura: [u32; MAX_AURAS],
    pub field_flags: [u32; 6],
    pub field_levels: [u32; 12],
    pub field_applications: [u32; 12],
    pub flag_auras_visible: bool,
    /** @brief `m_spellMods[op]`, in insertion order. */
    pub spell_mods: Vec<Vec<SpellMod>>,
    /** @brief Modifier applies and removes, in order, for the stat system. */
    pub events: Vec<AuraEvent>,
    /** @brief Modifier applies and removes of scripted spells, in order, for the aura scripts. */
    pub script_events: Vec<ScriptEvent>,
    /** @brief `AuraRemoveMode` of the removal in progress. */
    remove_mode: u32,
    /** @brief Self casts whose hit C++ delays to a later tick (`m_delayed`: spells with a speed hit after
     * `SpellsCCDelay` even on self): (spell, cast item). */
    pub delayed: Vec<(u32, u64)>,
    /** @brief Current shapeshift form (UNIT_FIELD_BYTES_1 byte 2). */
    pub form: u32,
    /** @brief UNIT_FIELD_AURASTATE: bit (state - 1) per active aura state. */
    pub aura_state: u32,
    /** @brief The owner's known spells (players), for spells cast at form apply. */
    pub known_spells: Vec<u32>,
    /** @brief Druids return to mana when a form ends. */
    pub class_is_druid: bool,
    /** @brief Packets the aura code sends to its own player, in order (opcode, payload): proficiencies,
     * spell modifier totals, aura durations. */
    pub packets: Vec<(u16, Vec<u8>)>,
    /** @brief Weapon and armor proficiency masks (SPELL_EFFECT_PROFICIENCY). */
    pub weapon_proficiency: u32,
    pub armor_proficiency: u32,
    /** @brief Set by SPELL_EFFECT_PARRY, BLOCK and DUAL_WIELD of casts on this unit. */
    pub can_parry: bool,
    pub can_block: bool,
    pub can_dual_wield: bool,
    /** @brief False for a ghost (a GHOST aura loaded); explicit-target casts then fail CheckCast. */
    pub alive: bool,
    /** @brief The unit's power type (UNIT_FIELD_BYTES_0 byte 3); regen auras pick their tick from it. */
    pub power_type: u32,
    /** @brief The unit's own values for aura value hooks, refreshed by the world before its casts. */
    pub self_values: SelfValues,
    next_serial: u64,
}

/** @brief A unit's own values that `OnAuraValueCalculate` hooks read when it is the caster. */
#[derive(Clone, Debug)]
pub struct SelfValues {
    pub attack_power: f32,
    pub combo_points: u32,
    pub max_health: u32,
    pub spirit: f32,
    /** @brief UNIT_MOD_CAST_SPEED. */
    pub cast_speed_mod: f32,
    /** @brief `SpellBaseDamageBonusDone` for fire and shadow. */
    pub spell_power: [i32; 2],
    /** @brief `GetCreatureTypeMask`. */
    pub creature_type_mask: u32,
    /** @brief `GetComboTargetGuid` (players). */
    pub combo_target: u64,
}

impl Default for SelfValues {
    fn default() -> Self {
        Self { attack_power: 0.0, combo_points: 0, max_health: 0, spirit: 0.0, cast_speed_mod: 1.0, spell_power: [0; 2], creature_type_mask: 0, combo_target: 0 }
    }
}

/** @brief Static data for the aura code. */
pub struct AuraData<'a> {
    pub spells: &'a SpellStore,
    pub maps: &'a SpellMaps,
    pub rules: &'a SpellRules,
}

/** @brief A cast from the caster onto itself: spell, triggering item (low guid), saved state. */
#[derive(Clone, Copy, Debug, Default)]
pub struct SelfCast {
    pub spell: u32,
    pub item: u32,
}

impl UnitAuras {
    /** @brief An empty aura state for a unit. */
    pub fn new(guid: u64, level: u32, is_player: bool) -> Self {
        Self {
            guid,
            level,
            is_player,
            holders: Vec::new(),
            field_aura: [0; MAX_AURAS],
            field_flags: [0; 6],
            field_levels: [0; 12],
            field_applications: [0; 12],
            flag_auras_visible: false,
            spell_mods: vec![Vec::new(); MAX_SPELLMOD as usize],
            events: Vec::new(),
            script_events: Vec::new(),
            remove_mode: AURA_REMOVE_BY_DEFAULT,
            delayed: Vec::new(),
            power_type: 0,
            self_values: SelfValues::default(),
            alive: true,
            packets: Vec::new(),
            weapon_proficiency: 0,
            armor_proficiency: 0,
            can_parry: false,
            can_block: false,
            can_dual_wield: false,
            form: 0,
            aura_state: 0,
            class_is_druid: false,
            known_spells: Vec::new(),
            next_serial: 0,
        }
    }

    fn serial(&mut self) -> u64 {
        self.next_serial += 1;
        self.next_serial
    }

    /** @brief `ApplySpellMod`: flat sum plus percent of the base, in float as C++. */
    pub fn apply_spell_mod_i32(&self, data: &AuraData, spell: &SpellEntry, op: u32, base: &mut i32) {
        if spell.attributes_ex3 & SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS != 0 {
            return;
        }
        let (mut pct, mut flat) = (0i32, 0i32);
        for m in &self.spell_mods[op as usize] {
            if !self.mod_affects(data, m, spell) {
                continue;
            }
            if m.kind == SPELL_AURA_ADD_FLAT_MODIFIER {
                flat += m.value;
            } else {
                if *base == 0 {
                    continue;
                }
                if m.op == SPELLMOD_CASTING_TIME && *base >= 10_000 && m.value <= -100 {
                    continue;
                }
                pct += m.value;
            }
            if m.op == SPELLMOD_CASTING_TIME && m.kind == SPELL_AURA_ADD_PCT_MODIFIER && m.value == -100 {
                pct = -100;
                flat = 0;
                break;
            }
        }
        let diff = *base as f32 * pct as f32 / 100.0 + flat as f32;
        *base = (*base as f32 + diff) as i32;
    }

    /** @brief `ApplySpellMod` on a float value. */
    pub fn apply_spell_mod_f32(&self, data: &AuraData, spell: &SpellEntry, op: u32, base: &mut f32) {
        if spell.attributes_ex3 & SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS != 0 {
            return;
        }
        let (mut pct, mut flat) = (0i32, 0i32);
        for m in &self.spell_mods[op as usize] {
            if !self.mod_affects(data, m, spell) {
                continue;
            }
            if m.kind == SPELL_AURA_ADD_FLAT_MODIFIER {
                flat += m.value;
            } else if *base != 0.0 {
                pct += m.value;
            }
        }
        *base += *base * pct as f32 / 100.0 + flat as f32;
    }

    /** @brief `SpellModifier::isAffectedOnSpell`. */
    fn mod_affects(&self, data: &AuraData, m: &SpellMod, spell: &SpellEntry) -> bool {
        let Some(owner) = data.spells.get(m.spell) else { return false };
        if owner.spell_family_name != spell.spell_family_name {
            return false;
        }
        // Arcane Potency on arcane mage spells (HasOverrideAttributes).
        if m.op == SPELLMOD_CRIT_DAMAGE_BONUS
            && spell.spell_family_name == SPELLFAMILY_MAGE
            && owner.spell_icon_id == 1708
            && spell.school == crate::defines::school::SPELL_SCHOOL_ARCANE
        {
            return true;
        }
        spell.spell_family_flags & m.mask != 0
    }

    /** @brief `CalculateSpellDamage` for an effect cast by this unit (no combo points; the dice take their low
     * end, as for login passives). */
    pub fn effect_value(&self, data: &AuraData, s: &SpellEntry, i: usize, base_points: Option<i32>) -> i32 {
        // The C++ draws irand(min(dice, random), max(...)); login passives use one-sided dice.
        self.effect_value_roll(data, s, i, base_points, &mut |lo, _| lo)
    }

    /** @brief `CalculateSpellDamage` with the dice roll (`roll(min, max)`, the C++ `irand`), no target. */
    pub fn effect_value_roll(
        &self,
        data: &AuraData,
        s: &SpellEntry,
        i: usize,
        base_points: Option<i32>,
        roll: &mut dyn FnMut(i32, i32) -> i32,
    ) -> i32 {
        self.effect_value_roll_on(data, s, i, base_points, 0, roll)
    }

    /** @brief `CalculateSpellDamage` on `target`: a player's combo points count when it is the combo target. */
    pub fn effect_value_roll_on(
        &self,
        data: &AuraData,
        s: &SpellEntry,
        i: usize,
        base_points: Option<i32>,
        target: u64,
        roll: &mut dyn FnMut(i32, i32) -> i32,
    ) -> i32 {
        let mut level = self.level as i32;
        if level > s.max_level as i32 && s.max_level > 0 {
            level = s.max_level as i32;
        } else if level < s.base_level as i32 {
            level = s.base_level as i32;
        }
        level -= s.spell_level as i32;
        let base_dice = s.effect_base_dice[i] as i32;
        let mut base = match base_points {
            Some(bp) => bp - base_dice,
            None => s.effect_base_points[i],
        };
        base += (level as f32 * s.effect_real_points_per_level[i]) as i32;
        let random = (s.effect_die_sides[i] as f32 + level as f32 * s.effect_dice_per_level[i]) as i32;
        match random {
            0 | 1 => base += base_dice,
            _ => base += roll(base_dice.min(random), base_dice.max(random)),
        }
        let mut value = base;
        let combo_damage = s.effect_points_per_combo_point[i];
        if combo_damage != 0.0 && self.is_player && target != 0 && target == self.self_values.combo_target {
            value = value.wrapping_add((combo_damage * f32::from(self.self_values.combo_points as u8)) as i32);
        }
        if self.is_player {
            self.apply_spell_mod_i32(data, s, SPELLMOD_ALL_EFFECTS, &mut value);
            if i == 2 && s.fits_family(SPELLFAMILY_ROGUE, 1u64 << CF_ROGUE_HEMORRHAGE) {
                self.apply_spell_mod_i32(data, s, SPELLMOD_EFFECT_PAST_FIRST, &mut value);
            }
            if matches!(
                s.effect_apply_aura_name[i],
                SPELL_AURA_MOD_INCREASE_SPEED
                    | SPELL_AURA_MOD_SPEED_ALWAYS
                    | SPELL_AURA_MOD_SPEED_NOT_STACK
                    | SPELL_AURA_MOD_DECREASE_SPEED
            ) {
                self.apply_spell_mod_i32(data, s, SPELLMOD_SPEED, &mut value);
            }
        }
        if s.attributes & SPELL_ATTR_LEVEL_DAMAGE_CALCULATION != 0
            && s.spell_level != 0
            && s.effect[i] != SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
            && s.effect[i] != SPELL_EFFECT_KNOCK_BACK
            && (s.effect[i] != SPELL_EFFECT_APPLY_AURA || s.effect_apply_aura_name[i] != SPELL_AURA_MOD_DECREASE_SPEED)
        {
            let e = (self.level as f32 * (70 - s.spell_level as i32) as f32 / 1000.0).exp();
            value = (value as f32 * 0.25 * e) as i32;
        }
        value
    }

    /** @brief `SpellAuraHolder` constructor: passive flag, duration with mods, charges. */
    /** @brief `SpellEntry::CalculateDuration` with this unit as the caster: combo points stretch the duration
     * towards the max duration, then the Rip script, the duration spell mods and Planning Ahead. */
    pub fn calculate_duration(&self, data: &AuraData, s: &SpellEntry) -> i32 {
        let mut duration = data.rules.duration(s);
        let rip = s.script_name == "spell_druid_rip";
        if duration == -1 {
            if rip {
                duration = self.rip_duration();
            }
            return duration;
        }
        let max = data.rules.max_duration(s);
        if duration != max && self.is_player {
            duration += (max - duration) * self.self_values.combo_points as i32 / 5;
        }
        if rip {
            duration = self.rip_duration();
        }
        if self.is_player {
            let before = duration;
            self.apply_spell_mod_i32(data, s, SPELLMOD_DURATION, &mut duration);
            let dummy = self.holders.iter().any(|h| h.spell == 51578);
            for h in &self.holders {
                for a in h.auras.iter().flatten() {
                    if a.aura_type != crate::defines::aura::SPELL_AURA_OVERRIDE_CLASS_SCRIPTS || a.misc != 5066 || dummy {
                        continue;
                    }
                    // Aura::isAffectedOnSpell.
                    let Some(owner) = data.spells.get(h.spell) else { continue };
                    if owner.spell_family_name != s.spell_family_name || s.spell_family_flags & data.rules.affect_mask(owner, a.eff) == 0 {
                        continue;
                    }
                    duration += (before as f32 * a.amount as f32 / 100.0) as i32;
                }
            }
            if duration < 0 {
                duration = 0;
            }
        }
        duration
    }

    /** @brief `spell_druid_rip::OnDurationCalculate`: 8 s + 2 s per combo point, 0 without points. */
    fn rip_duration(&self) -> i32 {
        if !self.is_player {
            return 0;
        }
        let combo = self.self_values.combo_points.min(5) as i32;
        if combo != 0 { 8000 + combo * 2000 } else { 0 }
    }

    fn new_holder(&mut self, data: &AuraData, s: &SpellEntry, caster: u64, item: u64, caster_is_self: bool) -> Holder {
        let d = if caster_is_self { Some(self.calculate_duration(data, s)) } else { None };
        self.new_holder_with(data, s, caster, item, caster_is_self, d)
    }

    /** @brief A holder whose `CalculateDuration` came from the caster (`None`: a caster without modifiers). */
    fn new_holder_with(
        &mut self, data: &AuraData, s: &SpellEntry, caster: u64, item: u64, caster_is_self: bool, cast_duration: Option<i32>,
    ) -> Holder {
        let passive = s.is_passive() || (s.attributes == SPELL_ATTR_HIDDEN_CLIENTSIDE && s.duration_index == 21);
        let mut duration = cast_duration.unwrap_or_else(|| data.rules.duration(s));
        let mut max_duration = duration;
        if max_duration > 0 {
            let mechanics = mechanic_mask(s);
            if mechanics != 0 {
                for h in &self.holders {
                    for a in h.auras.iter().flatten() {
                        if a.aura_type == SPELL_AURA_MOD_MECHANIC_DURATION {
                            let m = a.misc as u32;
                            if m != 0 && mechanics & (1 << (m - 1)) != 0 {
                                max_duration += max_duration * a.amount / 100;
                                if max_duration < 0 {
                                    max_duration = 0;
                                }
                            }
                        }
                    }
                }
                duration = max_duration;
            }
        }
        let mut permanent = false;
        if max_duration == -1 || (passive && s.duration_index == 0) {
            permanent = true;
        } else if max_duration < 200 {
            duration = 300;
            max_duration = 300;
        }
        let mut charges = s.proc_charges as i32;
        if caster_is_self && self.is_player {
            self.apply_spell_mod_i32(data, s, SPELLMOD_CHARGES, &mut charges);
        }
        let stack = if matches!(s.id, 24575 | 24659 | 24662 | 26464) { s.stack_amount } else { 1 };
        Holder {
            spell: s.id,
            caster,
            cast_item: item,
            stack,
            charges: charges as u32,
            slot: NULL_AURA_SLOT,
            duration,
            max_duration,
            passive,
            permanent,
            auras: [None, None, None],
            serial: self.serial(),
            script_state: 0,
            skipped: 0,
            added_by_spell: false,
        }
    }

    /** @brief This unit as the caster of an aura on a target with `target_type_mask` (value hooks). */
    pub fn value_caster(&self, target_type_mask: u32) -> crate::scripts::spells::ValueCaster {
        let v = &self.self_values;
        let all = || self.holders.iter().flat_map(|h| h.auras.iter().flatten().map(move |a| (h.spell, a)));
        crate::scripts::spells::ValueCaster {
            is_player: self.is_player,
            attack_power: v.attack_power,
            ap_versus_target: all()
                .filter(|(_, a)| a.aura_type == SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS && a.misc as u32 & target_type_mask != 0)
                .map(|(_, a)| a.amount)
                .fold(0i32, i32::wrapping_add),
            combo_points: v.combo_points,
            auras: all().map(|(s, a)| (s, a.eff, a.amount)).collect(),
            max_health: v.max_health,
            spirit: v.spirit,
            cast_speed_mod: v.cast_speed_mod,
            mod_owner_auras: self.is_player.then(|| self.holders.iter().map(|h| h.spell).collect()),
            spell_power: v.spell_power,
        }
    }

    /** @brief The value hook context of an aura from `caster` (None: no caster) on this unit. */
    fn value_ctx(&self, caster: Option<&crate::scripts::spells::ValueCaster>) -> crate::scripts::spells::AuraValueCtx {
        crate::scripts::spells::AuraValueCtx {
            caster: caster.cloned(),
            target_auras: self.holders.iter().map(|h| h.spell).collect(),
            target_cast_speed_mod: self.self_values.cast_speed_mod,
            // No pets yet: the controlling player is the caster when it is one.
            owner_spell_power: caster.filter(|c| c.is_player).map(|c| c.spell_power),
            death_ray_roll: 0,
        }
    }

    /** @brief Runs the spell's `OnAuraValueCalculate` over the amounts of a new holder (`Aura` constructor). */
    fn apply_value_hooks(&self, data: &AuraData, s: &SpellEntry, h: &mut Holder, caster: Option<&crate::scripts::spells::ValueCaster>) {
        if !crate::scripts::spells::has_value_hook(&s.script_name) {
            return;
        }
        let ctx = self.value_ctx(caster);
        let (stack, added) = (h.stack, h.added_by_spell);
        for a in h.auras.iter_mut().flatten() {
            a.amount = crate::scripts::spells::on_aura_value_calculate(s, a.eff, stack, added, &ctx, data.spells, a.amount);
        }
    }

    /** @brief `Aura` constructor for an effect: amount, misc value, amplitude with mods. */
    fn new_aura(&self, data: &AuraData, s: &SpellEntry, i: usize, stack: u32, base_points: Option<i32>) -> Aura {
        let amount = self.effect_value(data, s, i, base_points).wrapping_mul(stack as i32);
        let mut periodic = s.effect_amplitude[i] as i32;
        if is_periodic_aura(s.effect_apply_aura_name[i]) && periodic != 0 && self.is_player {
            self.apply_spell_mod_i32(data, s, SPELLMOD_ACTIVATION_TIME, &mut periodic);
        }
        Aura {
            eff: i,
            aura_type: s.effect_apply_aura_name[i],
            amount,
            misc: s.effect_misc_value[i],
            periodic,
            positive: s.is_positive_effect(i, data.spells),
            spell_mod: None,
            extra_mods: Vec::new(),
            is_periodic: false,
            periodic_tick: 0,
            initial_absorb: 0,
            tick_timer: periodic,
        }
    }

    /** @brief A triggered cast of `spell` by this unit on itself: one holder with every aura effect that
     * targets the caster, added with the stacking rules. Non-aura effects are the caller's business. */
    pub fn cast_self(&mut self, data: &AuraData, spell: u32, item: u64) {
        self.cast_self_custom(data, spell, item, [None; MAX_EFFECT_INDEX]);
    }

    /** @brief `cast_self` with custom base points (`CastCustomSpell`); None keeps the spell's own. */
    pub fn cast_self_custom(&mut self, data: &AuraData, spell: u32, item: u64, bp: [Option<i32>; MAX_EFFECT_INDEX]) {
        let Some(s) = data.spells.get(spell) else { return };
        self.cast_self_masked(data, spell, item, bp, self_effect_mask(s));
    }

    /** @brief `cast_self_custom` limited to the effects in `mask` (the caster-targeted part of a spell aimed
     * at someone else). */
    pub fn cast_self_masked(&mut self, data: &AuraData, spell: u32, item: u64, bp: [Option<i32>; MAX_EFFECT_INDEX], mask: u32) {
        let Some(s) = data.spells.get(spell) else { return };
        if !self.alive && !can_target_alive_state(s, false) && s.effect_implicit_target_a.iter().any(|&t| is_explicit_unit_target(t)) {
            return;
        }
        if s.speed > 0.0 {
            self.delayed.push((spell, item));
            return;
        }

        for i in 0..MAX_EFFECT_INDEX {
            if mask & (1 << i) != 0 && self.is_player {
                match s.effect[i] {
                    SPELL_EFFECT_PARRY => self.can_parry = true,
                    SPELL_EFFECT_BLOCK => self.can_block = true,
                    SPELL_EFFECT_DUAL_WIELD => self.can_dual_wield = true,
                    SPELL_EFFECT_PROFICIENCY => {
                        let sub = s.equipped_item_sub_class_mask as u32;
                        let target = match s.equipped_item_class {
                            2 => Some((2u8, &mut self.weapon_proficiency)),
                            4 => Some((4u8, &mut self.armor_proficiency)),
                            _ => None,
                        };
                        if let Some((class, mask)) = target
                            && *mask & sub == 0
                        {
                            *mask |= sub;
                            let mut b = vec![class];
                            b.extend_from_slice(&mask.to_le_bytes());
                            self.packets.push((0x127, b));
                        }
                    }
                    _ => {}
                }
            }
        }
        let applies = (0..MAX_EFFECT_INDEX)
            .any(|i| mask & (1 << i) != 0 && is_effect_applies_aura(s.effect[i]) && s.effect_apply_aura_name[i] != 0);
        if !applies {
            return;
        }
        let mut h = self.new_holder(data, s, self.guid, item, true);
        h.added_by_spell = true;
        for i in 0..MAX_EFFECT_INDEX {
            if mask & (1 << i) == 0 || !is_effect_applies_aura(s.effect[i]) || s.effect_apply_aura_name[i] == 0 {
                continue;
            }
            // EffectApplyAreaAura has no loading exception for dead targets.
            if !self.alive && (crate::spell::is_area_aura_effect(s.effect[i]) || s.effect[i] == SPELL_EFFECT_APPLY_AURA_PET) {
                continue;
            }
            let mut a = self.new_aura(data, s, i, h.stack, Some(bp[i].unwrap_or_else(|| s.simple_value(i))));
            // AreaAura constructor: owner and enemy area auras do nothing on their own caster.
            if matches!(
                s.effect[i],
                SPELL_EFFECT_APPLY_AREA_AURA_OWNER | SPELL_EFFECT_APPLY_AURA_PET | SPELL_EFFECT_APPLY_AREA_AURA_ENEMY
            ) {
                a.aura_type = SPELL_AURA_NONE;
            }
            h.auras[i] = Some(a);
        }
        if !h.is_empty() {
            let me = self.value_caster(self.self_values.creature_type_mask);
            self.apply_value_hooks(data, s, &mut h, Some(&me));
            self.add_holder(data, h);
        }
    }

    /** @brief `EffectApplyAura` from another unit's cast: one holder with the aura effects that target this
     * unit (not the caster's own), amounts computed by the caster (`amounts`, None keeps the own value).
     * Returns false when the stacking rules refused it. */
    pub fn add_from_caster(
        &mut self, data: &AuraData, spell: u32, caster: u64, amounts: [Option<i32>; MAX_EFFECT_INDEX],
        caster_values: Option<&crate::scripts::spells::ValueCaster>, cast_duration: Option<i32>,
    ) -> bool {
        let Some(s) = data.spells.get(spell) else { return false };
        let own = caster == self.guid;
        let cast_duration = if own { Some(self.calculate_duration(data, s)) } else { cast_duration };
        let mut h = self.new_holder_with(data, s, caster, 0, own, cast_duration);
        h.added_by_spell = true;
        for i in 0..MAX_EFFECT_INDEX {
            if !is_effect_applies_aura(s.effect[i]) || s.effect_apply_aura_name[i] == 0 || s.effect_implicit_target_a[i] == 1 {
                continue;
            }
            let mut a = self.new_aura(data, s, i, h.stack, None);
            if let Some(v) = amounts[i] {
                a.amount = v;
            }
            h.auras[i] = Some(a);
        }
        if h.is_empty() {
            return false;
        }
        // The caster's values before the hook: SetStackAmount recomputes from them.
        let raw = h.auras.clone();
        self.apply_value_hooks(data, s, &mut h, caster_values);
        // SetStackAmount with the caster present: a stacking aura of the same caster grows by one stack,
        // its amounts become stack x value (modifiers reapplied) and its duration refreshes.
        if s.stack_amount != 0
            && let Some(idx) = self.holders.iter().position(|o| o.spell == spell && o.caster == caster && o.cast_item == 0)
        {
            let serial = self.holders[idx].serial;
            let stack = (self.holders[idx].stack + h.stack).min(s.stack_amount);
            if stack != self.holders[idx].stack {
                self.apply_modifiers(data, serial, false);
                let idx = self.holder_index(serial).expect("holder");
                let old = &mut self.holders[idx];
                old.stack = stack;
                for i in 0..MAX_EFFECT_INDEX {
                    if let (Some(a), Some(n)) = (old.auras[i].as_mut(), raw[i].as_ref()) {
                        a.amount = n.amount.wrapping_mul(stack as i32);
                    }
                }
                // SetStackAmount runs the value hook on stack x value.
                if crate::scripts::spells::has_value_hook(&s.script_name) {
                    let ctx = self.value_ctx(caster_values);
                    let old = &mut self.holders[idx];
                    let added = old.added_by_spell;
                    for a in old.auras.iter_mut().flatten() {
                        a.amount = crate::scripts::spells::on_aura_value_calculate(s, a.eff, stack, added, &ctx, data.spells, a.amount);
                    }
                }
                self.update_application(idx);
                self.apply_modifiers(data, serial, true);
            }
            let idx = self.holder_index(serial).expect("holder");
            self.holders[idx].duration = h.duration;
            self.holders[idx].max_duration = h.max_duration;
            return true;
        }
        self.add_holder(data, h)
    }

    /** @brief `Unit::AddAura(spellId, 0, self)`: a holder with every aura effect, no cast checks. */
    pub fn add_aura(&mut self, data: &AuraData, spell: u32) {
        let Some(s) = data.spells.get(spell) else { return };
        let mut h = self.new_holder(data, s, self.guid, 0, true);
        for i in 0..MAX_EFFECT_INDEX {
            let e = s.effect[i];
            if !(crate::spell::is_area_aura_effect(e) || e == SPELL_EFFECT_APPLY_AURA) || s.effect_apply_aura_name[i] == 0 {
                continue;
            }
            let mut a = self.new_aura(data, s, i, h.stack, None);
            if matches!(e, SPELL_EFFECT_APPLY_AREA_AURA_OWNER | SPELL_EFFECT_APPLY_AREA_AURA_ENEMY) {
                a.aura_type = SPELL_AURA_NONE;
            }
            h.auras[i] = Some(a);
        }
        if !h.is_empty() {
            let me = self.value_caster(self.self_values.creature_type_mask);
            self.apply_value_hooks(data, s, &mut h, Some(&me));
            self.add_holder(data, h);
        }
    }

    /** @brief `Unit::ModifyAuraState`: setting a state casts the owner's passives that need it, clearing it
     * removes auras that needed it (all but Berserking). */
    pub fn modify_aura_state(&mut self, data: &AuraData, state: u32, apply: bool) {
        let bit = 1u32 << (state - 1);
        if apply {
            if self.aura_state & bit == 0 {
                self.aura_state |= bit;
                if self.is_player {
                    let known = self.known_spells.clone();
                    for id in known {
                        if data.spells.get(id).is_some_and(|s| s.is_passive() && s.caster_aura_state == state) {
                            self.cast_self(data, id, 0);
                        }
                    }
                }
            }
        } else if self.aura_state & bit != 0 {
            self.aura_state &= !bit;
            if state != 3 {
                loop {
                    let victim = self
                        .holders
                        .iter()
                        .find(|h| data.spells.get(h.spell).is_some_and(|s| s.caster_aura_state == state))
                        .map(|h| h.serial);
                    match victim {
                        Some(v) => self.remove_holder(data, v),
                        None => break,
                    }
                }
            }
        }
    }

    /** @brief `HandleAuraModShapeshift` + `HandleShapeshiftBoosts` (the parts that change auras, form and
     * power type). */
    fn shapeshift(&mut self, data: &AuraData, serial: u64, form: u32, apply: bool) {
        use crate::defines::powers::*;
        let (s1, s2) = match form {
            1 => (3025, 0),
            2 => (5420, 0),
            3 => (5419, 0),
            4 => (5421, 0),
            5 => (1178, 21178),
            8 => (9635, 21178),
            0x11 => (21156, 0),
            0x12 => (7376, 0),
            0x13 => (7381, 0),
            0x1F => (24905, 0),
            9 => (45707, 45706),
            0x20 => (27792, 27795),
            0x10 | 6 | 7 | 0x1C => {
                if self.known_spells.binary_search(&45553).is_ok() { (45553, 0) } else { (0, 0) }
            }
            _ => (0, 0),
        };
        if apply {
            // RemoveSpellsCausingAura(SPELL_AURA_MOD_SHAPESHIFT, this holder)
            let others: Vec<u64> = self
                .holders
                .iter()
                .filter(|h| h.serial != serial && h.auras.iter().flatten().any(|a| a.aura_type == SPELL_AURA_MOD_SHAPESHIFT))
                .map(|h| h.serial)
                .collect();
            for o in others {
                self.remove_holder(data, o);
            }
            match form {
                1 => self.power_type = POWER_ENERGY,
                5 | 8 | 0x11 | 0x12 | 0x13 => self.power_type = POWER_RAGE,
                _ => {}
            }
            self.form = form;
            self.modify_aura_state(data, 16, true);
            if s1 != 0 {
                self.add_aura(data, s1);
            }
            if s2 != 0 {
                self.add_aura(data, s2);
            }
            if self.is_player {
                let known = self.known_spells.clone();
                for id in known {
                    if id == s1 || id == s2 {
                        continue;
                    }
                    let Some(sp) = data.spells.get(id) else { continue };
                    if need_cast_at_form_apply(sp, form) {
                        self.cast_self(data, id, 0);
                    }
                }
                if self.known_spells.binary_search(&17007).is_ok()
                    && data.spells.get(24932).is_some_and(|sp| form > 0 && sp.stances & (1 << (form - 1)) != 0)
                {
                    self.cast_self(data, 24932, 0);
                }
            }
        } else {
            if self.is_player && self.class_is_druid {
                self.power_type = POWER_MANA;
            }
            self.form = 0;
            self.modify_aura_state(data, 16, false);
            if s1 != 0 {
                self.remove_spell(data, s1);
            }
            if s2 != 0 {
                self.remove_spell(data, s2);
            }
            loop {
                let guid = self.guid;
                let victim = self.holders.iter().find(|h| {
                    h.caster == guid && data.spells.get(h.spell).is_some_and(removed_on_shape_lost)
                });
                match victim.map(|h| h.serial) {
                    Some(v) => self.remove_holder(data, v),
                    None => break,
                }
            }
        }
    }

    /** @brief `Player::LoadAura`: a saved holder with its stored amounts, duration, stack and charges. */
    #[allow(clippy::too_many_arguments)]
    pub fn load_saved(
        &mut self,
        data: &AuraData,
        spell: u32,
        caster: u64,
        item_low: u32,
        mut stack: u32,
        mut charges: u32,
        damage: [i32; 3],
        periodic: [u32; 3],
        max_duration: i32,
        remain: i32,
        eff_mask: u32,
        offline_secs: u32,
    ) {
        let Some(s) = data.spells.get(spell) else { return };
        let mut remain = remain;
        // Auras that expire offline lose the time since logout (C++ uint32 difference).
        if remain != -1 && s.attributes_ex4 & crate::defines::attr_ex4::SPELL_ATTR_EX4_AURA_EXPIRES_OFFLINE != 0 {
            if offline_secs > (i32::MAX as u32) / 1000 {
                return;
            }
            if remain <= (offline_secs as i32) * 1000 {
                return;
            }
            remain -= offline_secs as i32 * 1000;
        }
        if s.proc_charges == 0 {
            charges = 0;
        }
        if s.stack_amount == 0 {
            stack = 1;
        } else if s.stack_amount < stack {
            stack = s.stack_amount;
        } else if stack == 0 {
            stack = 1;
        }
        let mut h = self.new_holder(data, s, self.guid, 0, false);
        // SetLoadedState
        h.caster = if caster != 0 { caster } else { self.guid };
        h.cast_item = if item_low != 0 { (0x4000u64 << 48) | u64::from(item_low) } else { 0 };
        h.stack = stack;
        h.charges = charges;
        h.max_duration = max_duration;
        h.duration = remain;
        for i in 0..MAX_EFFECT_INDEX {
            if eff_mask & (1 << i) == 0 || s.effect_apply_aura_name[i] == 0 {
                continue;
            }
            // CreateAura with no caster: the base value times the stack SetLoadedState just set.
            let mut a = Aura {
                eff: i,
                aura_type: s.effect_apply_aura_name[i],
                amount: s.simple_value(i).wrapping_mul(stack as i32),
                misc: s.effect_misc_value[i],
                periodic: s.effect_amplitude[i] as i32,
                positive: s.is_positive_effect(i, data.spells),
                spell_mod: None,
            extra_mods: Vec::new(),
            is_periodic: false,
            periodic_tick: 0,
            initial_absorb: 0,
                tick_timer: periodic[i] as i32,
            };
            if damage[i] != 0 {
                a.amount = damage[i];
            }
            a.periodic = periodic[i] as i32;
            h.auras[i] = Some(a);
        }
        if !h.is_empty() {
            self.add_holder(data, h);
        }
    }

    fn holder_index(&self, serial: u64) -> Option<usize> {
        self.holders.iter().position(|h| h.serial == serial)
    }

    /** @brief `Unit::AddSpellAuraHolder`; returns false when the holder was not added. */
    pub fn add_holder(&mut self, data: &AuraData, mut holder: Holder) -> bool {
        let Some(s) = data.spells.get(holder.spell) else { return false };
        // The Aura constructor snapshots a shield's starting amount for the shield-break scripts.
        for a in holder.auras.iter_mut().flatten() {
            if matches!(a.aura_type, crate::defines::aura::SPELL_AURA_SCHOOL_ABSORB | crate::defines::aura::SPELL_AURA_MANA_SHIELD) {
                a.initial_absorb = a.amount;
            }
        }
        // SpellAuraHolder::AddAura runs OnAuraInit on each new aura.
        if !s.script_name.is_empty() {
            for a in holder.auras.iter_mut().flatten() {
                crate::scripts::spells::on_aura_init(s, a);
            }
        }
        let persistent = false;
        let area = s.effect.iter().any(|&e| crate::spell::is_area_aura_effect(e));
        if (!holder.passive && !persistent) || area {
            let same: Vec<u64> = self.holders.iter().filter(|h| h.spell == holder.spell).map(|h| h.serial).collect();
            for serial in same {
                let Some(idx) = self.holder_index(serial) else { continue };
                let found = self.holders[idx].clone();
                if (found.caster == holder.caster && found.cast_item == holder.cast_item)
                    || s.custom & SPELL_CUSTOM_ALLOW_STACK_BETWEEN_CASTER != 0
                {
                    // Refresh and weapon-buff coexistence are not needed at login; stacking is.
                    if s.stack_amount != 0 {
                        let h = &mut self.holders[idx];
                        h.caster = holder.caster;
                        h.stack = (h.stack + holder.stack).min(s.stack_amount.max(1));
                        return false;
                    }
                    self.remove_holder_by(data, serial, AURA_REMOVE_BY_STACK);
                    break;
                }
                if s.attributes_ex & (SPELL_ATTR_EX_CHANNELED_1 | SPELL_ATTR_EX_CHANNELED_2) != 0 {
                    continue;
                }
                let mut stop = false;
                for i in 0..MAX_EFFECT_INDEX {
                    if found.auras[i].is_none() || holder.auras[i].is_none() {
                        continue;
                    }
                    if s.id == 20007 {
                        break;
                    }
                    match s.effect_apply_aura_name[i] {
                        SPELL_AURA_DUMMY
                        | SPELL_AURA_PERIODIC_DAMAGE
                        | SPELL_AURA_PERIODIC_DAMAGE_PERCENT
                        | SPELL_AURA_PERIODIC_LEECH
                        | SPELL_AURA_PERIODIC_HEAL
                        | SPELL_AURA_OBS_MOD_HEALTH
                        | SPELL_AURA_PERIODIC_MANA_LEECH
                        | SPELL_AURA_OBS_MOD_MANA
                        | SPELL_AURA_POWER_BURN_MANA
                        | SPELL_AURA_CHANNEL_DEATH_ITEM => {}
                        _ => stop = s.attributes_ex3 & SPELL_ATTR_EX3_DOT_STACKING_RULE == 0,
                    }
                    if stop {
                        break;
                    }
                }
                if stop {
                    self.remove_holder_by(data, serial, AURA_REMOVE_BY_STACK);
                    break;
                }
            }
        }
        if s.internal & SPELL_INTERNAL_PASSIVE_STACK_WITH_RANKS == 0 && !self.remove_no_stack(data, &holder) {
            return false;
        }
        // Insert at the end of its spell id (multimap insert).
        let pos = self.holders.partition_point(|h| h.spell <= holder.spell);
        let serial = holder.serial;
        self.holders.insert(pos, holder);
        self.place_in_slot(data, serial);
        self.apply_modifiers(data, serial, true);
        true
    }

    /** @brief `_AddSpellAuraHolder`: visible slot and the aura fields. */
    fn place_in_slot(&mut self, data: &AuraData, serial: u64) {
        let Some(idx) = self.holder_index(serial) else { return };
        let h = &self.holders[idx];
        let Some(s) = data.spells.get(h.spell) else { return };
        let mut slot = NULL_AURA_SLOT;
        if need_visible_slot(s, h.passive) {
            if !h.is_positive() {
                if let Some(i) = (MAX_POSITIVE_AURAS..MAX_AURAS).find(|&i| self.field_aura[i] == 0) {
                    slot = i as u8;
                } else {
                    self.flag_auras_visible = true;
                }
            }
            if slot == NULL_AURA_SLOT
                && let Some(i) = (0..MAX_POSITIVE_AURAS).find(|&i| self.field_aura[i] == 0)
            {
                slot = i as u8;
            }
        }
        let positive = h.is_positive();
        let spell = h.spell;
        // SetAuraLevel: the caster's level, or the max player level when the caster is not in the world
        // (saved auras from other units at login).
        let level = if h.caster == self.guid { self.level } else { 60 };
        self.holders[idx].slot = slot;
        if (slot as usize) < MAX_AURAS {
            let slot = slot as usize;
            self.field_aura[slot] = spell;
            let flags = if positive {
                (if s.attributes & SPELL_ATTR_CANT_CANCEL == 0 { AFLAG_CANCELABLE } else { 0 }) | AFLAG_UNK3
            } else {
                AFLAG_UNK4
            };
            let (fi, fb) = (slot >> 3, (slot & 7) << 2);
            self.field_flags[fi] = (self.field_flags[fi] & !(0xF << fb)) | (flags << fb);
            let (li, lb) = (slot / 4, (slot % 4) * 8);
            self.field_levels[li] = (self.field_levels[li] & !(0xFF << lb)) | (level << lb);
            self.update_application(idx);
            let h = &self.holders[idx];
            if !h.passive && self.is_player {
                let mut b = vec![h.slot];
                b.extend_from_slice(&(h.duration as u32).to_le_bytes());
                self.packets.push((0x137, b));
            }
        }
        // Seals set the judgement aura state.
        if s.spell_family_name == crate::defines::family::SPELLFAMILY_PALADIN
            && s.spell_family_flags & ((1u64 << CF_PALADIN_SEAL_OF_THE_CRUSADER) | (1u64 << CF_PALADIN_SEAL_OF_COMMAND) | (1u64 << CF_PALADIN_SEALS)) != 0
        {
            self.modify_aura_state(data, 5, true);
        }
    }

    /** @brief `UpdateAuraApplication`: stack (or charges x stack) - 1 in the slot's byte. */
    fn update_application(&mut self, idx: usize) {
        let h = &self.holders[idx];
        if h.slot as usize >= MAX_AURAS {
            return;
        }
        let count = if h.charges > 0 { h.charges * h.stack } else { h.stack };
        let slot = h.slot as usize;
        let (i, b) = (slot / 4, (slot % 4) * 8);
        let v = if count <= 255 { count.wrapping_sub(1) as u8 } else { 254 };
        self.field_applications[i] = (self.field_applications[i] & !(0xFF << b)) | (u32::from(v) << b);
    }

    /** @brief `Player::SendSpellMod`: per family bit of the mod, the total of that op and kind on the bit. */
    fn send_spell_mod(&mut self, m: &SpellMod) {
        if !self.is_player {
            return;
        }
        let opcode = if m.kind == SPELL_AURA_ADD_FLAT_MODIFIER { 0x266 } else { 0x267 };
        for eff in 0..64u32 {
            let bit = 1u64 << eff;
            if m.mask & bit == 0 {
                continue;
            }
            let val: i32 = self.spell_mods[m.op as usize]
                .iter()
                .filter(|x| x.kind == m.kind && x.mask & bit != 0)
                .map(|x| x.value)
                .fold(0i32, i32::wrapping_add);
            let mut b = vec![eff as u8, m.op as u8];
            b.extend_from_slice(&val.to_le_bytes());
            self.packets.push((opcode, b));
        }
    }

    /**
     * @brief `SpellAuraHolder::Update` for every holder: the duration runs down, then each periodic aura's timer
     * (`Aura::Update`): a tick at <= 0, the timer reset when it fell more than a period behind, and an expired
     * channel catching up on the ticks it still owes. Returns the ticks in order; the caller runs them.
     */
    pub fn update(&mut self, data: &AuraData, dt: i32) -> Vec<PeriodicTick> {
        let mut out = Vec::new();
        for h in &mut self.holders {
            if h.duration > 0 {
                h.duration = (h.duration - dt).max(0);
            }
            let channeled = data.spells.get(h.spell).is_some_and(crate::spell_damage::is_channeled);
            for a in h.auras.iter_mut().flatten() {
                if !a.is_periodic {
                    continue;
                }
                a.tick_timer -= dt & 0x7FFF_FFFF;
                if a.tick_timer > 0 {
                    continue;
                }
                a.tick_timer = if a.tick_timer < -a.periodic { 0 } else { a.tick_timer + a.periodic };
                let needed = if h.duration == 0 && !h.permanent && channeled {
                    // GetRemainingTicks over GetAuraMaxTicks (max duration less the pushback, over the period).
                    let max = h.max_duration - h.skipped;
                    let max_ticks = if max > 0 && a.periodic > 0 { (max / a.periodic) as u32 } else { 0 };
                    max_ticks.saturating_sub(a.periodic_tick)
                } else {
                    1
                };
                for _ in 0..needed {
                    a.periodic_tick = a.periodic_tick.wrapping_add(1);
                    out.push(PeriodicTick {
                        serial: h.serial,
                        spell: h.spell,
                        eff: a.eff,
                        caster: h.caster,
                        aura_type: a.aura_type,
                        amount: a.amount,
                        misc: a.misc,
                        tick: a.periodic_tick,
                    });
                }
            }
        }
        out
    }

    /** @brief `RemoveSpellAuraHolder`: modifiers off, slot cleared, holder gone. */
    pub fn remove_holder(&mut self, data: &AuraData, serial: u64) {
        self.remove_holder_by(data, serial, AURA_REMOVE_BY_DEFAULT);
    }

    /** @brief `RemoveSpellAuraHolder(holder, mode)`. */
    pub fn remove_holder_by(&mut self, data: &AuraData, serial: u64, mode: u32) {
        if self.holder_index(serial).is_none() {
            return;
        }
        let outer = std::mem::replace(&mut self.remove_mode, mode);
        self.apply_modifiers(data, serial, false);
        self.remove_mode = outer;
        let Some(idx) = self.holder_index(serial) else { return };
        let h = self.holders.remove(idx);
        let slot = h.slot as usize;
        if slot < MAX_AURAS && self.field_aura[slot] != 0 {
            self.field_aura[slot] = 0;
            let (fi, fb) = (slot >> 3, (slot & 7) << 2);
            self.field_flags[fi] &= !(0xF << fb);
            let (li, lb) = (slot / 4, (slot % 4) * 8);
            self.field_levels[li] &= !(0xFF << lb);
            // UpdateAuraApplication with stack reset to 1 writes 0.
            let (ai, ab) = (slot / 4, (slot % 4) * 8);
            self.field_applications[ai] &= !(0xFF << ab);
        }
    }

    /** @brief `RemoveAllAurasOnDeath`: everything but passives and death-persistent auras. */
    pub fn remove_all_on_death(&mut self, data: &AuraData) {
        loop {
            let victim = self.holders.iter().find(|h| {
                !h.passive
                    && data.spells.get(h.spell).is_some_and(|s| s.attributes_ex3 & SPELL_ATTR_EX3_ALLOW_AURA_WHILE_DEAD == 0)
            });
            match victim.map(|h| h.serial) {
                Some(serial) => self.remove_holder_by(data, serial, AURA_REMOVE_BY_DEATH),
                None => break,
            }
        }
    }

    /** @brief `RemoveAurasDueToSpell`: every holder of the spell. */
    pub fn remove_spell(&mut self, data: &AuraData, spell: u32) {
        self.remove_spell_by(data, spell, AURA_REMOVE_BY_DEFAULT);
    }

    /** @brief `RemoveAurasDueToSpell(spell, nullptr, mode)`. */
    pub fn remove_spell_by(&mut self, data: &AuraData, spell: u32, mode: u32) {
        let serials: Vec<u64> = self.holders.iter().filter(|h| h.spell == spell).map(|h| h.serial).collect();
        for s in serials {
            self.remove_holder_by(data, s, mode);
        }
    }

    /** @brief `SpellAuraHolder::DropAuraCharge`; true when the last charge dropped. */
    pub fn drop_charge(&mut self, serial: u64) -> bool {
        let Some(idx) = self.holder_index(serial) else { return false };
        if self.holders[idx].charges == 0 {
            return false;
        }
        self.holders[idx].charges -= 1;
        self.update_application(idx);
        self.holders[idx].charges == 0
    }

    /** @brief A script resizing the first holder of `spell` with effect `eff` (Ignite's proc): the stack,
     * the effect's amount if given (modifiers reapplied), then `Refresh`: full duration, tick timer restarted. */
    pub fn restack(&mut self, data: &AuraData, spell: u32, eff: usize, stack: u32, amount: Option<i32>) {
        let Some(idx) = self.holders.iter().position(|h| h.spell == spell && h.auras[eff].is_some()) else { return };
        let serial = self.holders[idx].serial;
        self.apply_modifiers(data, serial, false);
        let idx = self.holder_index(serial).expect("holder");
        let h = &mut self.holders[idx];
        h.stack = stack;
        h.duration = h.max_duration;
        if let Some(a) = h.auras[eff].as_mut() {
            if let Some(v) = amount {
                a.amount = v;
            }
            if a.periodic > 0 {
                a.tick_timer = a.periodic;
            }
            a.periodic_tick = 0;
        }
        self.update_application(idx);
        self.apply_modifiers(data, serial, true);
    }

    /** @brief `RemoveAuraHolderFromStack(spell, 1)`: every holder of the spell loses a stack (amounts are
     * per stack), until one runs out and is removed. */
    pub fn remove_from_stack(&mut self, data: &AuraData, spell: u32) {
        let serials: Vec<u64> = self.holders.iter().filter(|h| h.spell == spell).map(|h| h.serial).collect();
        for serial in serials {
            let Some(idx) = self.holder_index(serial) else { continue };
            let stack = self.holders[idx].stack;
            if stack <= 1 {
                self.remove_holder(data, serial);
                return;
            }
            self.apply_modifiers(data, serial, false);
            let idx = self.holder_index(serial).expect("holder");
            let h = &mut self.holders[idx];
            h.stack = stack - 1;
            for a in h.auras.iter_mut().flatten() {
                a.amount = a.amount / stack as i32 * (stack - 1) as i32;
            }
            self.update_application(idx);
            self.apply_modifiers(data, serial, true);
        }
    }

    /** @brief The school absorb part of `CalculateDamageAbsorbAndResist`: shields of the damage school soak
     * `remaining` in holder order, a shield whose last charge drops is emptied, and empty shields are removed
     * (`AURA_REMOVE_BY_SHIELD_BREAK`). Returns the absorbed amount. */
    pub fn absorb_damage(&mut self, data: &AuraData, school_mask: u32, mut remaining: i32) -> u32 {
        let mut absorbed = 0u32;
        let mut expired = false;
        for h in &mut self.holders {
            for a in h.auras.iter_mut().flatten() {
                if remaining <= 0 {
                    break;
                }
                if a.aura_type != SPELL_AURA_SCHOOL_ABSORB || a.misc as u32 & school_mask == 0 {
                    continue;
                }
                if a.amount <= 0 {
                    expired = true;
                    continue;
                }
                let mut take = a.amount.min(remaining);
                let mut drop_charge = true;
                if let Some(s) = data.spells.get(h.spell)
                    && crate::scripts::spells::has_absorb_hook(&s.script_name)
                {
                    crate::scripts::spells::on_absorb(s, a.eff, &mut take, &mut remaining, &mut drop_charge);
                }
                remaining -= take;
                absorbed = absorbed.wrapping_add(take as u32);
                a.amount -= take;
                // DropAuraCharge.
                if drop_charge && h.charges > 0 {
                    h.charges -= 1;
                    if h.charges == 0 {
                        a.amount = 0;
                    }
                }
                if a.amount <= 0 {
                    expired = true;
                }
            }
        }
        if expired {
            let empty: Vec<u32> = self
                .holders
                .iter()
                .filter(|h| h.auras.iter().flatten().any(|a| a.aura_type == SPELL_AURA_SCHOOL_ABSORB && a.amount <= 0))
                .map(|h| h.spell)
                .collect();
            for spell in empty {
                self.remove_spell_by(data, spell, AURA_REMOVE_BY_SHIELD_BREAK);
            }
        }
        absorbed
    }

    /** @brief `DelaySpellAuraHolder`: channel pushback shortens the caster's holders of the spell; a player
     * target gets the new duration (`UpdateAuraDuration`). */
    pub fn delay_holder(&mut self, spell: u32, delay: i32, caster: u64) {
        let is_player = self.is_player;
        let mut out = Vec::new();
        for h in self.holders.iter_mut().filter(|h| h.spell == spell && h.caster == caster) {
            if h.duration < delay {
                h.skipped += h.duration;
                h.duration = 0;
            } else {
                if delay > 0 {
                    h.skipped += delay;
                }
                h.duration -= delay;
            }
            if usize::from(h.slot) < MAX_AURAS && !h.passive && is_player {
                let mut b = vec![h.slot];
                b.extend_from_slice(&(h.duration as u32).to_le_bytes());
                out.push((0x137, b));
            }
        }
        self.packets.extend(out);
    }

    /** @brief `RemoveAurasByCasterSpell`. */
    pub fn remove_spell_by_caster(&mut self, data: &AuraData, spell: u32, caster: u64) {
        let serials: Vec<u64> =
            self.holders.iter().filter(|h| h.spell == spell && h.caster == caster).map(|h| h.serial).collect();
        for s in serials {
            self.remove_holder(data, s);
        }
    }

    /** @brief Applies or removes every aura of a holder (`ApplyAuraModifiers`). Spell mods are handled here;
     * other modifiers become events for the stat system. */
    fn apply_modifiers(&mut self, data: &AuraData, serial: u64, apply: bool) {
        for i in 0..MAX_EFFECT_INDEX {
            let Some(idx) = self.holder_index(serial) else { return };
            let h = &self.holders[idx];
            let Some(a) = h.auras[i].clone() else { continue };
            let (spell, item) = (h.spell, h.cast_item);
            if data.spells.get(spell).is_some_and(|s| !s.script_name.is_empty()) {
                self.script_events.push(ScriptEvent {
                    serial,
                    spell,
                    apply,
                    remove_mode: if apply { AURA_REMOVE_BY_DEFAULT } else { self.remove_mode },
                    caster: h.caster,
                    stack: h.stack,
                    charges: h.charges,
                    duration: h.duration,
                    aura: a.clone(),
                    script_state: h.script_state,
                });
            }
            match a.aura_type {
                SPELL_AURA_ADD_FLAT_MODIFIER | SPELL_AURA_ADD_PCT_MODIFIER => {
                    if !self.is_player || a.misc as u32 >= MAX_SPELLMOD {
                        continue;
                    }
                    let Some(s) = data.spells.get(spell) else { continue };
                    if apply {
                        let charges = if s.stack_amount > 1 { 0 } else { self.holders[idx].charges as i32 };
                        let m = SpellMod {
                            op: a.misc as u32,
                            kind: a.aura_type,
                            value: a.amount,
                            mask: data.rules.affect_mask(s, i),
                            spell,
                            charges,
                            serial: self.serial(),
                        };
                        self.spell_mods[m.op as usize].push(m);
                        self.send_spell_mod(&m);
                        if let Some(aa) = self.holders[idx].auras[i].as_mut() {
                            aa.spell_mod = Some(m);
                        }
                    } else if let Some(m) = a.spell_mod {
                        for x in &a.extra_mods {
                            self.spell_mods[x.op as usize].retain(|y| y.serial != x.serial);
                            self.send_spell_mod(x);
                        }
                        if let Some(aa) = self.holders[idx].auras[i].as_mut() {
                            aa.extra_mods.clear();
                        }
                        self.spell_mods[m.op as usize].retain(|x| x.serial != m.serial);
                        self.send_spell_mod(&m);
                        if let Some(aa) = self.holders[idx].auras[i].as_mut() {
                            aa.spell_mod = None;
                        }
                    }
                    self.events.push(AuraEvent { serial, apply, spell, aura: a.clone(), cast_item: item, script_cast_speed: false });
                    // Spell mods with charges keep their original value (no reapply).
                    if s.proc_charges == 0 {
                        self.reapply_affected_passives(data, spell, i);
                    }
                }
                SPELL_AURA_MOD_SHAPESHIFT => {
                    self.events.push(AuraEvent { serial, apply, spell, aura: a.clone(), cast_item: item, script_cast_speed: false });
                    self.shapeshift(data, serial, a.misc as u32, apply);
                }
                _ => {
                    // The handlers that set m_isPeriodic (HandlePeriodicDamage, ..., HandleModPowerRegen).
                    if matches!(
                        a.aura_type,
                        SPELL_AURA_PERIODIC_DAMAGE
                            | SPELL_AURA_PERIODIC_HEAL
                            | SPELL_AURA_OBS_MOD_HEALTH
                            | SPELL_AURA_OBS_MOD_MANA
                            | SPELL_AURA_PERIODIC_TRIGGER_SPELL
                            | SPELL_AURA_PERIODIC_ENERGIZE
                            | SPELL_AURA_PERIODIC_LEECH
                            | SPELL_AURA_PERIODIC_HEALTH_FUNNEL
                            | SPELL_AURA_PERIODIC_MANA_FUNNEL
                            | SPELL_AURA_PERIODIC_MANA_LEECH
                            | SPELL_AURA_MOD_REGEN
                            | SPELL_AURA_MOD_POWER_REGEN
                            | SPELL_AURA_PERIODIC_DAMAGE_PERCENT
                            | SPELL_AURA_POWER_BURN_MANA
                            | SPELL_AURA_PERIODIC_TRIGGER_SPELL2
                    ) && let Some(aa) = self.holders[idx].auras[i].as_mut()
                    {
                        aa.is_periodic = apply;
                        // HandleModRegen and HandleModPowerRegen start the timer at 5 s.
                        if apply && matches!(a.aura_type, SPELL_AURA_MOD_REGEN | SPELL_AURA_MOD_POWER_REGEN) {
                            aa.tick_timer = 5000;
                        }
                    }
                    // Handlers that set a default tick (HandleAuraModTotalManaPercentRegen, HandleModRegen,
                    // HandleModPowerRegen).
                    let mut a = a;
                    if apply && a.periodic == 0 {
                        let tick = match a.aura_type {
                            SPELL_AURA_OBS_MOD_MANA => 1000,
                            SPELL_AURA_MOD_REGEN => 5000,
                            SPELL_AURA_MOD_POWER_REGEN => {
                                if self.power_type == crate::defines::powers::POWER_RAGE { 3000 } else { 2000 }
                            }
                            _ => 0,
                        };
                        if tick != 0 {
                            a.periodic = tick;
                            if let Some(aa) = self.holders[idx].auras[i].as_mut() {
                                aa.periodic = tick;
                            }
                        }
                    }
                    self.events.push(AuraEvent { serial, apply, spell, aura: a, cast_item: item, script_cast_speed: false })
                }
            }
            self.run_mod_script(data, serial, i, apply);
        }
    }

    /** @brief The spell-mod part of `OnAfterApply` (scripts that edit spell modifiers), inline as in C++. */
    fn run_mod_script(&mut self, data: &AuraData, serial: u64, i: usize, apply: bool) {
        use crate::scripts::spells::{ModEdit, ModHook, is_mod_script, on_after_apply_mods};
        let Some(idx) = self.holder_index(serial) else { return };
        let h = &self.holders[idx];
        let Some(s) = data.spells.get(h.spell) else { return };
        if !is_mod_script(&s.script_name) {
            return;
        }
        let Some(a) = h.auras[i].clone() else { return };
        let hook = ModHook {
            spell: s,
            eff: i,
            apply,
            aura_type: a.aura_type,
            amount: a.amount,
            has_spell_mod: a.spell_mod.is_some(),
            owner_is_player: self.is_player,
            charges: h.charges,
            slam_cast_time: data.spells.get(1464).map(|slam| data.rules.cast_time_without_caster(slam)),
            ghost_wolf_speed: self
                .holders
                .iter()
                .find(|g| g.spell == 2645)
                .filter(|g| g.auras[1].is_some())
                .and_then(|_| data.spells.get(2645))
                .map(|gw| self.effect_value(data, gw, 1, None)),
            script_state: h.script_state,
        };
        let mut edits = Vec::new();
        on_after_apply_mods(&hook, &mut edits);
        let (spell, item) = (h.spell, h.cast_item);
        for e in edits {
            match e {
                ModEdit::SetMask(mask) => {
                    if let Some(m) = self.holders[idx].auras[i].as_mut().and_then(|aa| aa.spell_mod.as_mut()) {
                        m.mask = mask;
                        let (op, serial) = (m.op as usize, m.serial);
                        if let Some(x) = self.spell_mods[op].iter_mut().find(|x| x.serial == serial) {
                            x.mask = mask;
                        }
                    }
                }
                ModEdit::AddExtra(mut m) => {
                    m.serial = self.serial();
                    self.spell_mods[m.op as usize].push(m);
                    self.send_spell_mod(&m);
                    if let Some(aa) = self.holders[idx].auras[i].as_mut() {
                        aa.extra_mods.push(m);
                    }
                }
                ModEdit::ScriptMod(mut m, true) => {
                    m.serial = self.serial();
                    self.spell_mods[m.op as usize].push(m);
                    self.send_spell_mod(&m);
                }
                ModEdit::ScriptMod(m, false) => {
                    let list = &mut self.spell_mods[m.op as usize];
                    if let Some(p) =
                        list.iter().position(|x| x.spell == m.spell && x.kind == m.kind && x.value == m.value && x.mask == m.mask)
                    {
                        let removed = list.remove(p);
                        self.send_spell_mod(&removed);
                    }
                }
                ModEdit::CastTimePercent(amount, on) => {
                    let mut aura = a.clone();
                    aura.amount = amount;
                    self.events.push(AuraEvent { serial, apply: on, spell, aura, cast_item: item, script_cast_speed: true });
                }
                ModEdit::State(st) => self.holders[idx].script_state = st,
                ModEdit::SetAuraAmount { spell, eff, amount } => {
                    if let Some(aa) = self.holders.iter_mut().find(|g| g.spell == spell).and_then(|g| g.auras[eff].as_mut()) {
                        aa.amount = amount;
                    }
                }
                // Speeds are derived from the auras; the world sends them when they change.
                ModEdit::UpdateRunSpeed => {}
            }
        }
    }

    /** @brief `Aura::ReapplyAffectedPassiveAuras`: own permanent passives the spell mod affects are removed
     * and cast again, in spell id order. */
    fn reapply_affected_passives(&mut self, data: &AuraData, mod_spell: u32, eff: usize) {
        let Some(ms) = data.spells.get(mod_spell) else { return };
        let mask = data.rules.affect_mask(ms, eff);
        let mut affected: std::collections::BTreeMap<u32, u64> = std::collections::BTreeMap::new();
        for h in &self.holders {
            if !(h.passive && h.permanent && h.spell != mod_spell && h.caster == self.guid) {
                continue;
            }
            let Some(s) = data.spells.get(h.spell) else { continue };
            if s.spell_family_name == ms.spell_family_name && s.spell_family_flags & mask != 0 {
                affected.insert(h.spell, h.cast_item);
            }
        }
        for (spell, item) in affected {
            self.remove_spell(data, spell);
            self.cast_self(data, spell, item);
        }
    }

    /** @brief `Unit::RemoveNoStackAurasDueToAuraHolder` (spell family exception table of
     * `IsNoStackSpellDueToSpell` reduced to its generic rules). */
    fn remove_no_stack(&mut self, data: &AuraData, holder: &Holder) -> bool {
        let Some(sp) = data.spells.get(holder.spell) else { return false };
        let spell_id = sp.id;
        if sp.attributes & (SPELL_ATTR_PASSIVE | SPELL_ATTR_HIDDEN_CLIENTSIDE) != 0
            && sp.internal & SPELL_INTERNAL_PASSIVE_STACK_WITH_RANKS != 0
        {
            return true;
        }
        let mut first_in_chain = 0;
        let mut dmg_periodic = false;
        for a in holder.auras.iter().flatten() {
            match a.aura_type {
                SPELL_AURA_PERIODIC_HEAL | SPELL_AURA_OBS_MOD_HEALTH => {
                    first_in_chain = data.maps.first_in_chain(spell_id);
                }
                SPELL_AURA_PERIODIC_DAMAGE | SPELL_AURA_PERIODIC_DAMAGE_PERCENT | SPELL_AURA_PERIODIC_LEECH => {
                    dmg_periodic = true
                }
                _ => {}
            }
            if first_in_chain != 0 {
                break;
            }
        }
        let spec = data.rules.spell_specific(sp);
        let is_area = sp.effect.contains(&SPELL_EFFECT_APPLY_AREA_AURA_PARTY);
        let mut i = 0;
        let mut guard = 0;
        let max_count = self.holders.len() * 2;
        while i < self.holders.len() {
            guard += 1;
            if guard >= max_count.max(1) {
                return false;
            }
            let other = self.holders[i].clone();
            let Some(os) = data.spells.get(other.spell) else {
                i += 1;
                continue;
            };
            let oid = os.id;
            if os.effect_trigger_spell.contains(&spell_id) || sp.effect_trigger_spell.contains(&oid) {
                i += 1;
                continue;
            }
            if os.attributes & (SPELL_ATTR_PASSIVE | SPELL_ATTR_HIDDEN_CLIENTSIDE) != 0 {
                if holder.caster != other.caster && !is_area && !os.effect.contains(&SPELL_EFFECT_APPLY_AREA_AURA_PARTY)
                {
                    i += 1;
                    continue;
                }
                if is_rank_spell_due_to_spell(data.maps, sp, os) {
                    if compare_aura_ranks(sp, os) < 0 {
                        return false;
                    }
                } else {
                    i += 1;
                    continue;
                }
            }
            if oid == spell_id {
                if first_in_chain != 0 {
                    self.remove_spell_by(data, oid, AURA_REMOVE_BY_STACK);
                } else if matches!(spell_id, 19977 | 19978 | 19979 | 25890) {
                    self.remove_spell(data, spell_id);
                }
                i += 1;
                continue;
            }
            let (rule, group) = data.rules.group_stack_rule(data.maps, oid, spell_id);
            if rule != StackRule::Default {
                if rule == StackRule::PowerfulChain && data.rules.is_more_powerful(oid, spell_id, group) {
                    return false;
                }
                self.remove_spell(data, oid);
                i = 0;
                continue;
            }
            if os.has_aura(SPELL_AURA_CHANNEL_DEATH_ITEM) {
                i += 1;
                continue;
            }
            let ospec = data.rules.spell_specific(os);
            let per_caster = single_per_target_per_caster(spec, ospec);
            let mut per_target = single_per_target(spec, ospec);
            if !per_target && first_in_chain != 0 && first_in_chain == data.maps.first_in_chain(oid) {
                per_target = true;
            }
            if (per_target || (per_caster && holder.caster == other.caster))
                && sp.custom & SPELL_CUSTOM_STACK_WITH_SPELL_SPECIFIC == 0
            {
                if matches!(spec, SpellSpecific::Snare | SpellSpecific::NegativeHaste) && !compare_specific_auras(data, sp, os) {
                    return false;
                }
                if is_rank_spell_due_to_spell(data.maps, sp, os) && compare_aura_ranks(sp, os) < 0 {
                    return false;
                }
                let mode = if first_in_chain != 0 { AURA_REMOVE_BY_STACK } else { AURA_REMOVE_BY_DEFAULT };
                self.remove_spell_by(data, oid, mode);
                i = 0;
                continue;
            }
            if single_ranks_per_target(spec, ospec)
                && holder.caster != other.caster
                && is_rank_spell_due_to_spell(data.maps, sp, os)
            {
                if compare_aura_ranks(sp, os) < 0 {
                    return false;
                }
                self.remove_spell(data, oid);
                i = 0;
                continue;
            }
            if dmg_periodic && holder.caster != other.caster && is_rank_spell_due_to_spell(data.maps, sp, os) {
                i += 1;
                continue;
            }
            if !per_caster && !per_target && is_no_stack_spell_due_to_spell(data, sp, os) {
                if is_rank_spell_due_to_spell(data.maps, sp, os) && compare_aura_ranks(sp, os) < 0 {
                    return false;
                }
                self.remove_spell_by_caster(data, oid, other.caster);
                i = 0;
                continue;
            }
            i += 1;
        }
        true
    }
}

/** @brief `Spells::CompareSpellSpecificAuras`. */
fn compare_specific_auras(data: &AuraData, a: &SpellEntry, b: &SpellEntry) -> bool {
    if a.id == b.id {
        return false;
    }
    for i in 0..MAX_EFFECT_INDEX {
        for j in 0..MAX_EFFECT_INDEX {
            if a.effect[i] == SPELL_EFFECT_APPLY_AURA && a.effect_apply_aura_name[i] == b.effect_apply_aura_name[j] {
                let (x, y) = (a.effect_base_points[i], b.effect_base_points[j]);
                if (x < y && y < 0) || (x > y && y >= 0) || (x == y && data.rules.duration(a) >= data.rules.duration(b)) {
                    return true;
                }
            }
        }
    }
    false
}

/** @brief `SpellMgr::IsNoStackSpellDueToSpell`, generic part (the per-family exception table is not ported
 * yet; it only matters for active buffs from casts, M5 step 7). */
fn is_no_stack_spell_due_to_spell(data: &AuraData, a: &SpellEntry, b: &SpellEntry) -> bool {
    if data.rules.group_stack_rule(data.maps, a.id, b.id).0 != StackRule::Default {
        return false;
    }
    if a.id == b.id {
        return false;
    }
    if (a.attributes & SPELL_ATTR_PASSIVE) != (b.attributes & SPELL_ATTR_PASSIVE) {
        return false;
    }
    let pos_a = a.internal & SPELL_INTERNAL_POSITIVE != 0;
    let pos_b = b.internal & SPELL_INTERNAL_POSITIVE != 0;
    if a.spell_icon_id == b.spell_icon_id
        && a.spell_icon_id != 0
        && a.spell_icon_id != 1
        && a.spell_family_name == b.spell_family_name
        && a.spell_visual == b.spell_visual
        && a.spell_icon_id != 516
        && pos_a == pos_b
    {
        let modifier = (0..MAX_EFFECT_INDEX).any(|i| {
            matches!(a.effect_apply_aura_name[i], SPELL_AURA_ADD_FLAT_MODIFIER | SPELL_AURA_ADD_PCT_MODIFIER)
                || matches!(b.effect_apply_aura_name[i], SPELL_AURA_ADD_FLAT_MODIFIER | SPELL_AURA_ADD_PCT_MODIFIER)
        });
        if !modifier {
            return true;
        }
    }
    if is_rank_spell_due_to_spell(data.maps, a, b) {
        return true;
    }
    if a.spell_family_name == 0 || b.spell_family_name == 0 || a.spell_family_name != b.spell_family_name {
        return false;
    }
    if pos_a != pos_b || a.spell_family_name == SPELLFAMILY_POTION {
        return false;
    }
    let mut dummy_only = true;
    for i in 0..MAX_EFFECT_INDEX {
        if a.effect[i] != b.effect[i]
            || a.effect_item_type[i] != b.effect_item_type[i]
            || a.effect_misc_value[i] != b.effect_misc_value[i]
            || a.effect_apply_aura_name[i] != b.effect_apply_aura_name[i]
        {
            return false;
        }
        if a.effect[i] != 0 && a.effect[i] != SPELL_EFFECT_DUMMY && a.effect_apply_aura_name[i] != SPELL_AURA_DUMMY {
            dummy_only = false;
        }
    }
    !dummy_only
}

/** @brief `SpellEntry::IsNeedCastSpellAtFormApply`. */
pub fn need_cast_at_form_apply(s: &SpellEntry, form: u32) -> bool {
    if s.attributes & (SPELL_ATTR_PASSIVE | SPELL_ATTR_HIDDEN_CLIENTSIDE) == 0 || form == 0 {
        return false;
    }
    (s.stances & (1 << (form - 1)) != 0 || (s.id == 24864 && form == 1))
        && s.attributes_ex2 & crate::defines::attr_ex2::SPELL_ATTR_EX2_NOT_NEED_SHAPESHIFT == 0
}

/** @brief `SpellEntry::IsRemovedOnShapeLostSpell`. */
fn removed_on_shape_lost(s: &SpellEntry) -> bool {
    (s.stances != 0 || s.id == 24864)
        && s.attributes_ex2 & crate::defines::attr_ex2::SPELL_ATTR_EX2_NOT_NEED_SHAPESHIFT == 0
        && s.attributes & SPELL_ATTR_NOT_SHAPESHIFT == 0
}

/** @brief `Spells::IsExplicitlySelectedUnitTarget`. */
pub fn is_explicit_unit_target(t: u32) -> bool {
    use crate::defines::target::*;
    matches!(
        t,
        TARGET_UNIT_ENEMY
            | TARGET_UNIT_FRIEND
            | TARGET_UNIT
            | TARGET_UNIT_PARTY
            | TARGET_UNIT_FRIEND_CHAIN_HEAL
            | TARGET_LOCATION_CASTER_TARGET_POSITION
            | TARGET_UNIT_RAID
            | TARGET_UNIT_RAID_AND_CLASS
    )
}

/** @brief `SpellEntry::CanTargetAliveState`. */
fn can_target_alive_state(s: &SpellEntry, alive: bool) -> bool {
    const TARGET_FLAG_CORPSES: u32 = 0x0200 | 0x0400 | 0x8000;
    let death_only =
        s.attributes_ex3 & SPELL_ATTR_EX3_ONLY_ON_GHOSTS != 0 || s.targets & TARGET_FLAG_CORPSES != 0 || s.id == 2584;
    if death_only {
        return !alive;
    }
    alive || s.attributes_ex2 & crate::defines::attr_ex2::SPELL_ATTR_EX2_CAN_TARGET_DEAD != 0
}

/** @brief `IsNeedVisibleSlot` for a unit caster that is not a totem. */
fn need_visible_slot(s: &SpellEntry, passive: bool) -> bool {
    if s.id == 22650 {
        return true;
    }
    if s.attributes & SPELL_ATTR_HIDDEN_CLIENTSIDE != 0 || s.internal & SPELL_INTERNAL_CUSTOM != 0 {
        return false;
    }
    !passive || (s.spell_visual != 0 && s.spell_icon_id != 1)
}

/** @brief `GetAllSpellMechanicMask`. */
fn mechanic_mask(s: &SpellEntry) -> u32 {
    let mut mask = 0;
    if s.mechanic != 0 {
        mask |= 1 << (s.mechanic - 1);
    }
    for &m in &s.effect_mechanic {
        if m != 0 {
            mask |= 1 << (m - 1);
        }
    }
    mask
}

/** @brief Aura types `CalculatePeriodic` treats as periodic. */
fn is_periodic_aura(a: u32) -> bool {
    matches!(
        a,
        SPELL_AURA_PERIODIC_DAMAGE
            | SPELL_AURA_PERIODIC_HEAL
            | SPELL_AURA_PERIODIC_ENERGIZE
            | SPELL_AURA_OBS_MOD_HEALTH
            | SPELL_AURA_PERIODIC_LEECH
            | SPELL_AURA_PERIODIC_HEALTH_FUNNEL
            | SPELL_AURA_PERIODIC_MANA_LEECH
            | SPELL_AURA_PERIODIC_DAMAGE_PERCENT
            | SPELL_AURA_POWER_BURN_MANA
            | SPELL_AURA_PERIODIC_TRIGGER_SPELL
    )
}

/** @brief Effects of a self cast that land on the caster: targets that resolve to the caster, or none. */
pub fn self_effect_mask(s: &SpellEntry) -> u32 {
    use crate::defines::target::*;
    let mut mask = 0;
    for i in 0..MAX_EFFECT_INDEX {
        if s.effect[i] == 0 {
            continue;
        }
        let a = s.effect_implicit_target_a[i];
        let on_self = matches!(
            a,
            TARGET_NONE
                | TARGET_UNIT_CASTER
                | TARGET_UNIT_ENEMY
                | TARGET_ENUM_UNITS_PARTY_WITHIN_CASTER_RANGE
                | TARGET_ENUM_UNITS_RAID_WITHIN_CASTER_RANGE
                | TARGET_UNIT_FRIEND
                | TARGET_UNIT
                | TARGET_UNIT_PARTY
                | TARGET_UNIT_RAID
                | TARGET_UNIT_RAID_AND_CLASS
                | TARGET_UNIT_FRIEND_AND_PARTY
        );
        if on_self {
            mask |= 1 << i;
        }
    }
    mask
}
