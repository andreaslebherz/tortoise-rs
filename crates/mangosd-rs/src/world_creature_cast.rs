/*!
 * @brief Creature spell lists (S9): `CreatureAI::UpdateSpellsList` / `DoSpellsListCasts` for fighting
 * creatures, `Creature::TryToCast` with a subset of `CheckCast`, cast bars, and the effects of a finished
 * cast on the player victim (school and weapon damage, auras) or on the creature itself (auras, heals).
 * Creatures never crit with spells (C++ `IsSpellCrit` returns before any roll).
 * Not yet: target types other than self / victim (friendly searches, second aggro), spell scripts of list
 * entries, missiles, area effects, other effects (reported once). Player interrupts (`EffectInterruptCast`)
 * stop silenceable casts and lock their school.
 */

use tw_game::aura::{AuraData, UnitAuras};
use tw_game::defines::effect::*;
use tw_game::melee;
use tw_game::spell::{SpellEntry, is_effect_applies_aura};
use tw_game::spell_damage as sd;
use tw_proto::update_fields::unit::*;
use tw_world::creature::CreatureSpell;

use super::combat::{behind, f32_field, in_melee, los, terrain_around};
use super::*;

/** @brief `CREATURE_CASTING_DELAY`: the spell list is looked at this often. */
const CASTING_DELAY: u32 = 1200;

const CF_INTERRUPT_PREVIOUS: u32 = 0x001;
const CF_TRIGGERED: u32 = 0x002;
const CF_FORCE_CAST: u32 = 0x004;
const CF_MAIN_RANGED_SPELL: u32 = 0x008;
const CF_TARGET_UNREACHABLE: u32 = 0x010;
const CF_AURA_NOT_PRESENT: u32 = 0x020;
const CF_ONLY_IN_MELEE: u32 = 0x040;
const CF_NOT_IN_MELEE: u32 = 0x080;
const CF_TARGET_CASTING: u32 = 0x100;
const CF_IGNORE_LOS: u32 = 0x200;

/** @brief `ScriptTarget` values the spell lists use for the unit itself and its victim. */
const TARGET_T_PROVIDED_TARGET: u32 = 0;
const TARGET_T_HOSTILE: u32 = 1;
const TARGET_T_HOSTILE_RANDOM: u32 = 4;
const TARGET_T_OWNER_OR_SELF: u32 = 6;
const TARGET_T_FRIENDLY_INJURED: u32 = 15;
const TARGET_T_FRIENDLY_INJURED_EXCEPT: u32 = 16;
const TARGET_T_FRIENDLY_MISSING_BUFF: u32 = 17;
const TARGET_T_FRIENDLY_MISSING_BUFF_EXCEPT: u32 = 18;

use tw_game::defines::cast_result::{SPELL_CAST_OK, SPELL_FAILED_FLEEING, SPELL_FAILED_SPELL_IN_PROGRESS, SPELL_FAILED_TRY_AGAIN};
/** @brief Every other refusal; the AI treats them alike. */
const SPELL_FAILED_OTHER: u32 = tw_game::defines::cast_result::SPELL_FAILED_UNKNOWN;

/** @brief UNIT_FLAG_SILENCED, UNIT_FLAG_PACIFIED. */
const UNIT_FLAG_SILENCED: u32 = 0x2000;
const UNIT_FLAG_PACIFIED: u32 = 0x0002_0000;
/** @brief `SPELL_PREVENTION_TYPE_SILENCE`, `SPELL_PREVENTION_TYPE_PACIFY`. */
const PREVENTION_SILENCE: u32 = 1;
const PREVENTION_PACIFY: u32 = 2;
/** @brief `SPELL_INTERRUPT_FLAG_MOVEMENT`, `SPELL_INTERRUPT_FLAG_DAMAGE`. */
const INTERRUPT_MOVEMENT: u32 = 0x1;
const SPELL_INTERRUPT_FLAG_DAMAGE: u32 = 0x2;
/** @brief `TARGET_UNIT_CASTER`. */
const TARGET_UNIT_CASTER: u32 = 1;

/** @brief One spell of the creature's AI list with its cooldown (`CreatureAISpellsEntry`). */
#[derive(Clone, Debug)]
pub struct AiSpell {
    pub entry: CreatureSpell,
    pub cooldown: u32,
}

/** @brief `CreatureAI` spell list state. */
#[derive(Clone, Debug, Default)]
pub struct CreatureAi {
    pub spells: Vec<AiSpell>,
    pub casting_delay: u32,
    /** @brief `SetCombatMovement(false)` + `SetMeleeAttack(false)` after a CF_MAIN_RANGED_SPELL cast. */
    pub ranged: bool,
    /** @brief `ProhibitSpellSchool`: world ms until which each school is locked. */
    pub school_lock_until: [u32; 7],
}

/** @brief A creature's spell in progress (`CURRENT_GENERIC_SPELL`). */
#[derive(Clone, Copy, Debug)]
pub struct CreatureCast {
    pub spell: u32,
    pub target: CastTarget,
    pub remaining_ms: i32,
    /** @brief `IsNoMovementSpellCasted`: the chase stands while it runs. */
    pub stops_movement: bool,
}

/** @brief Whom a creature's spell is aimed at. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastTarget {
    Itself,
    Player(u32),
    /** @brief Another creature (friendly target types). */
    Creature(usize),
}

impl World {
    /** @brief The creature's AI list from its template (`SetSpellsList`): cooldowns from the initial delays. */
    fn init_creature_ai(&mut self, index: usize) -> CreatureAi {
        let entry = self.creatures.unit(index).map_or(0, |c| c.entry);
        let list = self.creatures.data().template(entry).map_or(0, |t| t.spell_list_id);
        let spells: Vec<CreatureSpell> = self
            .creatures
            .data()
            .spell_lists
            .get(&list)
            .map(|l| l.iter().filter(|s| self.game.spells.get(s.spell_id).is_some()).cloned().collect())
            .unwrap_or_default();
        let spells: Vec<AiSpell> = spells
            .into_iter()
            .map(|entry| {
                let (lo, hi) = entry.delay_initial;
                let cooldown = self.rng.urand(lo, hi);
                AiSpell { entry, cooldown }
            })
            .collect();
        if super::proc::trace_procs() {
            eprintln!("mangosd-rs: creature {index} (entry {entry}) spell list {list}: {} spells", spells.len());
        }
        CreatureAi { spells, casting_delay: CASTING_DELAY, ranged: false, school_lock_until: [0; 7] }
    }

    /** @brief Per tick, before the swings: casts in progress, then the AI spell lists of fighting creatures. */
    pub(super) fn update_creature_spells(&mut self, dt: i32) {
        for index in self.creatures.active() {
            let Some(c) = self.creatures.unit(index) else { continue };
            if c.died_at.is_some() {
                continue;
            }
            let Some(fight) = c.fight else {
                if let Some(cm) = self.creatures.unit_mut(index) {
                    cm.cast = None;
                }
                continue;
            };
            let control = self.creature_control(index);
            if let Some(cast) = c.cast {
                if control.stunned || control.fear_caster.is_some() {
                    self.interrupt_creature_cast(index);
                } else if cast.remaining_ms <= dt {
                    if let Some(cm) = self.creatures.unit_mut(index) {
                        cm.cast = None;
                    }
                    self.finish_creature_cast(index, cast.spell, cast.target);
                } else if let Some(cm) = self.creatures.unit_mut(index) {
                    cm.cast = Some(CreatureCast { remaining_ms: cast.remaining_ms - dt, ..cast });
                }
            }
            if self.creatures.unit(index).is_none_or(|c| c.ai.is_none()) {
                let ai = self.init_creature_ai(index);
                if let Some(cm) = self.creatures.unit_mut(index) {
                    cm.ai = Some(ai);
                }
            }
            let Some(ai) = self.creatures.unit_mut(index).and_then(|c| c.ai.as_mut()) else { continue };
            if ai.spells.is_empty() {
                continue;
            }
            // UpdateSpellsList.
            if ai.casting_delay >= CASTING_DELAY {
                let diff = ai.casting_delay;
                ai.casting_delay = 0;
                self.do_spells_list_casts(index, fight.target, diff);
            } else {
                ai.casting_delay += dt as u32;
            }
        }
    }

    /** @brief `DoSpellsListCasts`: cooldowns run down; due spells are tried in list order, one cast per pass
     * unless triggered. */
    fn do_spells_list_casts(&mut self, index: usize, victim: u64, diff: u32) {
        let n = self.creatures.unit(index).and_then(|c| c.ai.as_ref()).map_or(0, |a| a.spells.len());
        let mut dont_cast = false;
        for k in 0..n {
            let Some(ai) = self.creatures.unit_mut(index).and_then(|c| c.ai.as_mut()) else { return };
            let sp = &mut ai.spells[k];
            if sp.cooldown > diff {
                sp.cooldown -= diff;
                continue;
            }
            sp.cooldown = 0;
            let e = sp.entry.clone();
            let casting = self.creatures.unit(index).is_some_and(|c| c.cast.is_some());
            if e.cast_flags & (CF_TRIGGERED | CF_INTERRUPT_PREVIOUS) == 0 && (dont_cast || casting) {
                continue;
            }
            let Some(s) = self.game.spells.get(e.spell_id).cloned() else { continue };
            let target = match e.cast_target {
                TARGET_T_PROVIDED_TARGET | TARGET_T_OWNER_OR_SELF => Some(CastTarget::Itself),
                // A solo victim is the whole threat list.
                TARGET_T_HOSTILE | TARGET_T_HOSTILE_RANDOM => self.account_of(victim).map(CastTarget::Player),
                TARGET_T_FRIENDLY_INJURED | TARGET_T_FRIENDLY_INJURED_EXCEPT => {
                    let range = self.friendly_search_range(&s, e.target_param1);
                    let min_pct = if e.target_param2 != 0 { e.target_param2 } else { 50 };
                    let except = e.cast_target == TARGET_T_FRIENDLY_INJURED_EXCEPT;
                    self.lowest_hp_friendly(index, victim, range, min_pct, except).map(|i| if i == index { CastTarget::Itself } else { CastTarget::Creature(i) })
                }
                TARGET_T_FRIENDLY_MISSING_BUFF | TARGET_T_FRIENDLY_MISSING_BUFF_EXCEPT => {
                    let range = self.friendly_search_range(&s, e.target_param1);
                    let except = e.cast_target == TARGET_T_FRIENDLY_MISSING_BUFF_EXCEPT;
                    self.friendly_missing_buff(index, victim, range, e.target_param2, except).map(|i| if i == index { CastTarget::Itself } else { CastTarget::Creature(i) })
                }
                _ => {
                    self.report_creature_spell(s.id, "target type of the spell list is not ported yet");
                    None
                }
            };
            let result = self.try_to_cast(index, target, &s, e.cast_flags, e.probability);
            if super::proc::trace_procs() {
                eprintln!("mangosd-rs: creature {index} spell list {} -> {target:?}: result {result}", s.id);
            }
            let Some(ai) = self.creatures.unit_mut(index).and_then(|c| c.ai.as_mut()) else { return };
            let repeat = || e.delay_repeat;
            match result {
                SPELL_CAST_OK => {
                    dont_cast = e.cast_flags & CF_TRIGGERED == 0;
                    let (lo, hi) = repeat();
                    let cd = self.rng.urand(lo, hi);
                    let ai = self.creatures.unit_mut(index).and_then(|c| c.ai.as_mut()).expect("ai");
                    ai.spells[k].cooldown = cd;
                    if e.cast_flags & CF_MAIN_RANGED_SPELL != 0 {
                        ai.ranged = true;
                        let ms = self.world_ms();
                        if self.creatures.unit_mut(index).is_some_and(|c| c.moving(ms)) {
                            self.stop_moving(index);
                        }
                    }
                    if e.script_id != 0 {
                        self.report_creature_spell(s.id, "creature spell scripts are not ported yet");
                    }
                }
                SPELL_FAILED_FLEEING | SPELL_FAILED_SPELL_IN_PROGRESS => {}
                SPELL_FAILED_TRY_AGAIN => {
                    if e.cast_flags & CF_MAIN_RANGED_SPELL != 0 {
                        ai.ranged = false;
                    }
                    let (lo, hi) = repeat();
                    let cd = self.rng.urand(lo, hi);
                    if let Some(ai) = self.creatures.unit_mut(index).and_then(|c| c.ai.as_mut()) {
                        ai.spells[k].cooldown = cd;
                    }
                }
                _ => {
                    if e.cast_flags & CF_MAIN_RANGED_SPELL != 0 {
                        ai.ranged = false;
                    }
                }
            }
        }
    }

    /** @brief `Creature::TryToCast` and `Spell::prepare`: the list flags, a subset of `CheckCast` (stun,
     * silence, pacify, range, line of sight, power), the chance roll, then the cast bar or the cast. */
    fn try_to_cast(&mut self, index: usize, target: Option<CastTarget>, s: &SpellEntry, flags: u32, chance: u32) -> u32 {
        let Some(target) = target else { return SPELL_FAILED_OTHER };
        let ms = self.world_ms();
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let map = self.creatures.spawn(index).map;
        let Some(c) = self.creatures.unit_mut(index) else { return SPELL_FAILED_OTHER };
        let c_pos = c.position(ms);
        let c_fields = c.fields.clone();
        let casting = c.cast.is_some();
        let fleeing = c.flee.is_some();
        let c_has_aura = c.auras.as_ref().is_some_and(|a| a.holders.iter().any(|h| h.spell == s.id));
        let victim = match target {
            CastTarget::Player(account) => {
                let Some(p) = self.player(account) else { return SPELL_FAILED_OTHER };
                if p.combat.dead {
                    return SPELL_FAILED_OTHER;
                }
                Some((Some(account), p.guid, [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]], p.fields.clone(), p.casting.current.is_some(), p.auras.holders.iter().any(|h| h.spell == s.id)))
            }
            CastTarget::Creature(i) => {
                let t_guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i));
                let Some(t) = self.creatures.unit_mut(i) else { return SPELL_FAILED_OTHER };
                if t.died_at.is_some() {
                    return SPELL_FAILED_OTHER;
                }
                let q = t.position(ms);
                let has = t.auras.as_ref().is_some_and(|a| a.holders.iter().any(|h| h.spell == s.id));
                Some((None, t_guid, [q[0], q[1], q[2]], t.fields.clone(), t.cast.is_some(), has))
            }
            CastTarget::Itself => None,
        };
        if flags & CF_AURA_NOT_PRESENT != 0 && victim.as_ref().map_or(c_has_aura, |v| v.5) {
            return SPELL_FAILED_OTHER;
        }
        if fleeing {
            return SPELL_FAILED_FLEEING;
        }
        let reach = victim.as_ref().is_some_and(|v| in_melee(&c_fields, [c_pos[0], c_pos[1], c_pos[2]], &v.3, v.2));
        if flags & CF_TARGET_CASTING != 0 && !victim.as_ref().is_some_and(|v| v.4) {
            return SPELL_FAILED_OTHER;
        }
        if flags & CF_ONLY_IN_MELEE != 0 && !reach {
            return SPELL_FAILED_OTHER;
        }
        if flags & CF_NOT_IN_MELEE != 0 && reach {
            return SPELL_FAILED_OTHER;
        }
        if flags & CF_TARGET_UNREACHABLE != 0 {
            let reachable = self.creatures.unit(index).and_then(|c| c.fight).is_some_and(|f| f.reachable);
            if reach || reachable {
                return SPELL_FAILED_OTHER;
            }
        }
        let positive = s.is_positive_spell(&self.game.spells);
        if flags & CF_FORCE_CAST == 0
            && let Some((Some(account), ..)) = &victim
            && !positive
        {
            let Some(p) = self.player(*account) else { return SPELL_FAILED_OTHER };
            let vc = Self::player_combatant(&self.game, p);
            if vc.immune_school_mask & sd::school_mask(s) != 0 {
                return SPELL_FAILED_OTHER;
            }
        }
        if flags & CF_INTERRUPT_PREVIOUS != 0 && casting {
            self.interrupt_creature_cast(index);
        }
        let triggered = flags & CF_TRIGGERED != 0;
        if !triggered && self.creatures.unit(index).is_some_and(|c| c.cast.is_some()) {
            return SPELL_FAILED_SPELL_IN_PROGRESS;
        }
        // CheckCast subset.
        let control = self.creature_control(index);
        if control.stunned {
            return SPELL_FAILED_OTHER;
        }
        let mask = sd::school_mask(s);
        let locked = self.creatures.unit(index).and_then(|c| c.ai.as_ref()).is_some_and(|ai| {
            (0..7).any(|school| mask & (1 << school) != 0 && ai.school_lock_until[school] > ms)
        });
        if locked {
            return SPELL_FAILED_OTHER;
        }
        let uflags = c_fields.get(UNIT_FIELD_FLAGS);
        if (uflags & UNIT_FLAG_SILENCED != 0 && s.prevention_type == PREVENTION_SILENCE)
            || (uflags & UNIT_FLAG_PACIFIED != 0 && s.prevention_type == PREVENTION_PACIFY)
        {
            return SPELL_FAILED_OTHER;
        }
        if let Some(v) = &victim {
            let (min, max) = self.game.cast.ranges.get(&s.range_index).copied().unwrap_or((0.0, 0.0));
            let d = ((v.2[0] - c_pos[0]).powi(2) + (v.2[1] - c_pos[1]).powi(2) + (v.2[2] - c_pos[2]).powi(2)).sqrt();
            let reaches = f32_field(&c_fields, UNIT_FIELD_COMBATREACH) + f32_field(&v.3, UNIT_FIELD_COMBATREACH);
            if d - reaches > max || (min > 0.0 && d < min) {
                return SPELL_FAILED_OTHER;
            }
            if flags & CF_IGNORE_LOS == 0 && s.attributes_ex2 & tw_game::defines::attr_ex2::SPELL_ATTR_EX2_IGNORE_LOS == 0 {
                let a = [c_pos[0], c_pos[1], c_pos[2]];
                let terrain = terrain_around(&mut self.terrain, &self.data_dir, map, &[a, v.2]);
                if !los(terrain, a, v.2) {
                    return SPELL_FAILED_OTHER;
                }
            }
        }
        let cost = if triggered { 0 } else { self.creature_power_cost(index, s) };
        if s.power_type == 0 && cost > c_fields.get(UNIT_FIELD_POWER1) {
            if super::proc::trace_procs() {
                eprintln!("mangosd-rs: creature {index} spell {}: mana {} < cost {cost}", s.id, c_fields.get(UNIT_FIELD_POWER1));
            }
            return SPELL_FAILED_OTHER;
        }
        // roll_chance_u.
        if chance != 0 && chance <= self.rng.urand(0, 99) {
            return SPELL_FAILED_TRY_AGAIN;
        }
        let cast_time = if triggered { 0 } else { self.creature_cast_time(index, s) };
        if cast_time == 0 {
            self.finish_creature_cast(index, s.id, target);
            return SPELL_CAST_OK;
        }
        let unit = match target {
            CastTarget::Itself => guid,
            CastTarget::Player(_) | CastTarget::Creature(_) => victim.as_ref().map_or(guid, |v| v.1),
        };
        let t = tw_game::cast::CastTargets { mask: tw_game::defines::target_flag::TARGET_FLAG_UNIT, unit, ..Default::default() };
        let start = Packet::new(op::SMSG_SPELL_START, tw_game::cast::spell_start(guid, s.id, 0, cast_time, &t));
        self.send_to_viewers(guid, &start);
        let stops_movement = s.interrupt_flags & INTERRUPT_MOVEMENT != 0;
        if let Some(c) = self.creatures.unit_mut(index) {
            c.cast = Some(CreatureCast { spell: s.id, target, remaining_ms: cast_time as i32, stops_movement });
        }
        if stops_movement && self.creatures.unit_mut(index).is_some_and(|c| c.moving(ms)) {
            self.stop_moving(index);
        }
        SPELL_CAST_OK
    }

    /** @brief `Spell::CalculatePowerCost` for a creature (no spell mods). */
    fn creature_power_cost(&self, index: usize, s: &SpellEntry) -> u32 {
        let Some(c) = self.creatures.unit(index) else { return 0 };
        let f = &c.fields;
        let level = f.get(UNIT_FIELD_LEVEL);
        let inputs = tw_game::cast::PowerInputs {
            level,
            spell_rank: tw_game::cast::spell_rank(s, false, level, None),
            health: f.get(UNIT_FIELD_HEALTH),
            create_health: f.get(UNIT_FIELD_BASE_HEALTH),
            create_mana: f.get(UNIT_FIELD_BASE_MANA),
            power: std::array::from_fn(|i| f.get(UNIT_FIELD_POWER1 + i as u16)),
            max_power: std::array::from_fn(|i| f.get(UNIT_FIELD_MAXPOWER1 + i as u16)),
            cost_modifier: std::array::from_fn(|i| f.get(UNIT_FIELD_POWER_COST_MODIFIER + i as u16) as i32),
            cost_multiplier: std::array::from_fn(|i| f32_field(f, UNIT_FIELD_POWER_COST_MULTIPLIER + i as u16)),
            from_item: false,
        };
        tw_game::cast::power_cost(s, &inputs, &mut |_, _| {}).unwrap_or(0)
    }

    /** @brief `SpellEntry::GetCastTime` for a creature (its cast speed, no spell mods). */
    fn creature_cast_time(&self, index: usize, s: &SpellEntry) -> u32 {
        let Some(c) = self.creatures.unit(index) else { return 0 };
        let level = c.fields.get(UNIT_FIELD_LEVEL);
        let speed = f32_field(&c.fields, UNIT_MOD_CAST_SPEED);
        let inputs = tw_game::cast::CastTimeInputs {
            spell_rank: tw_game::cast::spell_rank(s, false, level, None),
            cast_speed: if speed > 0.0 { speed } else { 1.0 },
            ranged_speed_pct: 1.0,
            ranged_spell: false,
            auto_repeat: false,
        };
        tw_game::cast::cast_time(&self.game.cast, s, &inputs, &mut |_, _| {})
    }

    /** @brief A creature's cast stops (stun, fear, interrupt): SMSG_SPELL_FAILED_OTHER to the viewers. */
    pub(super) fn interrupt_creature_cast(&mut self, index: usize) {
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let Some(cast) = self.creatures.unit_mut(index).and_then(|c| c.cast.take()) else { return };
        self.send_to_viewers(guid, &super::cast::interrupted(guid, cast.spell));
    }

    /** @brief `EffectInterruptCast` on a creature: a silenceable cast that damage interrupts stops and its
     * school is locked for the interrupting spell's duration. */
    pub(super) fn effect_interrupt_cast(&mut self, index: usize, s: &SpellEntry) {
        let Some(cast) = self.creatures.unit(index).filter(|c| c.died_at.is_none()).and_then(|c| c.cast) else { return };
        let Some(cur) = self.game.spells.get(cast.spell) else { return };
        if cur.prevention_type != PREVENTION_SILENCE || cur.interrupt_flags & SPELL_INTERRUPT_FLAG_DAMAGE == 0 {
            return;
        }
        let mask = sd::school_mask(cur);
        let until = self.world_ms().saturating_add(self.game.rules.duration(s).max(0) as u32);
        if let Some(ai) = self.creatures.unit_mut(index).and_then(|c| c.ai.as_mut()) {
            for (school, lock) in ai.school_lock_until.iter_mut().enumerate() {
                if mask & (1 << school) != 0 {
                    *lock = until;
                }
            }
        }
        self.interrupt_creature_cast(index);
    }

    /** @brief `Spell::cast` of a creature: power, SMSG_SPELL_GO with the hit roll, then the effects. */
    fn finish_creature_cast(&mut self, index: usize, spell: u32, target: CastTarget) {
        let Some(s) = self.game.spells.get(spell).cloned() else { return };
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        if self.creatures.unit(index).is_none_or(|c| c.died_at.is_some()) {
            return;
        }
        let cost = self.creature_power_cost(index, &s);
        if let Some(c) = self.creatures.unit_mut(index)
            && s.power_type == 0
            && cost > 0
        {
            let mana = c.fields.get(UNIT_FIELD_POWER1).saturating_sub(cost);
            c.fields.set(UNIT_FIELD_POWER1, mana);
            c.last_mana_use_ms = 5000;
            self.pending_values.insert(index);
        }
        let t_guid = match target {
            CastTarget::Itself => guid,
            CastTarget::Player(account) => match self.player(account) {
                Some(p) if !p.combat.dead => p.guid,
                _ => return,
            },
            CastTarget::Creature(i) => {
                if self.creatures.unit(i).is_none_or(|c| c.died_at.is_some()) {
                    return;
                }
                tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i))
            }
        };
        let miss = match target {
            CastTarget::Player(account) if !s.is_positive_spell(&self.game.spells) => self.creature_spell_hit_roll(index, account, &s),
            _ => sd::SPELL_MISS_NONE,
        };
        let t = tw_game::cast::CastTargets { mask: tw_game::defines::target_flag::TARGET_FLAG_UNIT, unit: t_guid, ..Default::default() };
        let (hits, misses): (Vec<u64>, Vec<(u64, u8)>) = if miss == sd::SPELL_MISS_NONE { (vec![t_guid], vec![]) } else { (vec![], vec![(t_guid, miss)]) };
        let go = Packet::new(op::SMSG_SPELL_GO, tw_game::cast::spell_go(guid, s.id, 0, &hits, &misses, &t));
        self.send_to_viewers(guid, &go);
        // Effects on the caster itself (self-cast spells, TARGET_UNIT_CASTER auras of hostile spells).
        let self_mask: u32 = (0..3)
            .filter(|&i| {
                s.effect[i] != 0 && (target == CastTarget::Itself || s.effect_implicit_target_a[i] == TARGET_UNIT_CASTER)
            })
            .fold(0, |m, i| m | 1 << i);
        if self_mask != 0 {
            self.creature_effects_on(index, index, &s, self_mask);
        }
        if let CastTarget::Creature(i) = target {
            let mask = (0..3).filter(|&k| s.effect[k] != 0 && self_mask & (1 << k) == 0).fold(0, |m, k| m | 1 << k);
            if mask != 0 {
                self.creature_effects_on(index, i, &s, mask);
            }
        }
        if let CastTarget::Player(account) = target
            && miss == sd::SPELL_MISS_NONE
        {
            self.creature_spell_hit_player(index, account, &s);
        }
    }

    /** @brief `SpellHitResult` of a creature's hostile spell on a player (melee or magic table). */
    fn creature_spell_hit_roll(&mut self, index: usize, account: u32, s: &SpellEntry) -> u8 {
        let Some(p) = self.player(account) else { return sd::SPELL_MISS_NONE };
        let v = Self::player_combatant(&self.game, p);
        let p_pos = p.movement.pos;
        let Some(a) = self.creature_combatant(index, v.level) else { return sd::SPELL_MISS_NONE };
        let ms = self.world_ms();
        let Some(c_pos) = self.creatures.unit_mut(index).map(|c| c.position(ms)) else { return sd::SPELL_MISS_NONE };
        let from_behind = behind(p_pos, [c_pos[0], c_pos[1], c_pos[2]]);
        sd::spell_hit_result(&a, None, &v, s, false, from_behind, &mut self.rng)
    }

    /** @brief Effects of a creature's spell on itself or another creature: auras through the target's aura
     * engine, heals (rolled at the caster's level); others are reported. */
    fn creature_effects_on(&mut self, caster: usize, index: usize, s: &SpellEntry, mask: u32) {
        let caster_guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(caster));
        let caster_level = self.creatures.unit(caster).map_or(1, |c| c.fields.get(UNIT_FIELD_LEVEL));
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let mut aura_mask = 0u32;
        let mut heal = 0i32;
        let mut unported = false;
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let level = c.fields.get(UNIT_FIELD_LEVEL);
        let roller = UnitAuras::new(caster_guid, caster_level, false);
        for i in 0..3 {
            if mask & (1 << i) == 0 {
                continue;
            }
            match s.effect[i] {
                e if is_effect_applies_aura(e) => aura_mask |= 1 << i,
                SPELL_EFFECT_HEAL => heal += roller.effect_value_roll(&ad, s, i, None, &mut |lo, hi| self.rng.irand(lo, hi)),
                SPELL_EFFECT_DUMMY => {}
                _ => unported = true,
            }
        }
        if aura_mask != 0 {
            let ua = c.auras.get_or_insert_with(|| UnitAuras::new(guid, level, false));
            if caster == index {
                ua.cast_self_masked(&ad, s.id, 0, [None; 3], aura_mask);
            } else {
                ua.add_from_caster(&ad, s.id, caster_guid, [None; 3], None, None);
            }
            ua.events.clear();
            ua.packets.clear();
            let ua = c.auras.take().expect("auras");
            super::spell::creature_aura_fields(&mut c.fields, &ua);
            c.auras = Some(ua);
            self.pending_values.insert(index);
            self.recalc_creature_stats(index);
        }
        if heal > 0
            && let Some(c) = self.creatures.unit_mut(index)
        {
            let max = c.fields.get(UNIT_FIELD_MAXHEALTH);
            let gain = (heal as u32).min(max.saturating_sub(c.fields.get(UNIT_FIELD_HEALTH)));
            c.fields.set(UNIT_FIELD_HEALTH, c.fields.get(UNIT_FIELD_HEALTH) + gain);
            self.pending_values.insert(index);
            let log = Packet::new(op::SMSG_SPELLHEALLOG, sd::heal_log(guid, caster_guid, s.id, heal as u32, false));
            self.send_to_viewers(guid, &log);
        }
        if unported {
            self.report_creature_spell(s.id, "an effect of this creature spell on a creature is not ported yet");
        }
    }

    /** @brief `DoAllEffectOnTarget` of a creature's spell on a player: auras, then school / weapon damage
     * (done, taken, resist, absorb, log, deal). */
    fn creature_spell_hit_player(&mut self, index: usize, account: u32, s: &SpellEntry) {
        let caster = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let target_effects: Vec<usize> = (0..3).filter(|&i| s.effect[i] != 0 && s.effect_implicit_target_a[i] != TARGET_UNIT_CASTER).collect();
        if target_effects.iter().any(|&i| is_effect_applies_aura(s.effect[i])) {
            self.apply_creature_aura_bp(account, caster, s.id, [None; 3]);
        }
        let weapon = |e: u32| {
            matches!(e, SPELL_EFFECT_WEAPON_DAMAGE | SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL | SPELL_EFFECT_NORMALIZED_WEAPON_DMG | SPELL_EFFECT_WEAPON_PERCENT_DAMAGE)
        };
        if target_effects.iter().any(|&i| !is_effect_applies_aura(s.effect[i]) && s.effect[i] != SPELL_EFFECT_SCHOOL_DAMAGE && !weapon(s.effect[i]) && s.effect[i] != SPELL_EFFECT_DUMMY) {
            self.report_creature_spell(s.id, "an effect of this creature spell on a player is not ported yet");
        }
        let has_damage = target_effects.iter().any(|&i| s.effect[i] == SPELL_EFFECT_SCHOOL_DAMAGE || weapon(s.effect[i]));
        if !has_damage {
            return;
        }
        let Some(p) = self.player(account) else { return };
        if p.combat.dead {
            return;
        }
        let v = Self::player_combatant(&self.game, p);
        let Some(a) = self.creature_combatant(index, v.level) else { return };
        let level = a.level;
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let roller = UnitAuras::new(caster, level, false);
        let rng = &mut self.rng;
        let mut damage = 0i32;
        let mut first_eff = None;
        let (mut bonus, mut pct, mut any_weapon) = (0i32, 1.0f32, false);
        for &i in &target_effects {
            match s.effect[i] {
                SPELL_EFFECT_SCHOOL_DAMAGE => {
                    first_eff.get_or_insert(i);
                    damage += roller.effect_value_roll(&ad, s, i, None, &mut |lo, hi| rng.irand(lo, hi));
                }
                SPELL_EFFECT_WEAPON_DAMAGE | SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL | SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                    any_weapon = true;
                    bonus += roller.effect_value_roll(&ad, s, i, None, &mut |lo, hi| rng.irand(lo, hi));
                }
                SPELL_EFFECT_WEAPON_PERCENT_DAMAGE => {
                    any_weapon = true;
                    pct *= roller.effect_value_roll(&ad, s, i, None, &mut |lo, hi| rng.irand(lo, hi)) as f32 / 100.0;
                    bonus = (bonus as f32 * pct) as i32;
                }
                _ => {}
            }
        }
        if any_weapon {
            let att = if s.dmg_class == sd::SPELL_DAMAGE_CLASS_RANGED { melee::RANGED_ATTACK } else { melee::BASE_ATTACK };
            if bonus != 0 {
                bonus = (bonus as f32 * a.damage_total_pct[att]) as i32;
            }
            if v.immune_school_mask & 1 == 0 {
                let (mut lo, mut hi) = a.damage[att];
                lo = lo.max(0.0);
                hi = hi.max(0.0);
                if lo > hi {
                    std::mem::swap(&mut lo, &mut hi);
                }
                if hi == 0.0 {
                    hi = 5.0;
                }
                bonus += (rng.urand(lo as u32, hi as u32) as f32 * pct) as i32;
            }
            first_eff.get_or_insert(target_effects.iter().copied().find(|&i| weapon(s.effect[i])).unwrap_or(0));
            damage += bonus.max(0);
        }
        let Some(first_eff) = first_eff else { return };
        let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
        let timing = Self::spell_timing(game, s);
        let auras = &p.auras;
        let spell_mod = |op: u32, val: &mut f32| auras.apply_spell_mod_f32(&ad, s, op, val);
        let xv = sd::CasterExtra { class: p.class, spell_mod: &spell_mod };
        let (mut dealt, hit_info) = sd::calculate(&a, None, &v, Some(&xv), s, &game.spells, timing, first_eff, damage, false, 1.0, false);
        let mask = sd::school_mask(s);
        let mut resist = 0i32;
        if dealt > 0 {
            let can_resist = mask & 1 == 0 && !s.is_binary && s.attributes_ex4 & tw_game::defines::attr_ex4::SPELL_ATTR_EX4_IGNORE_RESISTANCES == 0;
            let chance = melee::spell_resist_chance(&a, &v, mask, true);
            if can_resist || chance < 0.0 {
                resist = (dealt as i64 as f32 * melee::roll_resist_multiplier(chance, rng)) as i32;
            }
            if resist < 0 {
                dealt += resist.unsigned_abs();
            } else {
                dealt = dealt.saturating_sub(resist as u32);
            }
        }
        let absorb = p.auras.absorb_damage(&ad, mask, dealt as i32);
        dealt = dealt.saturating_sub(absorb);
        if absorb > 0 {
            tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        }
        let shield_packets: Vec<Packet> = p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect();
        let me = p.guid;
        let health = p.fields.get(UNIT_FIELD_HEALTH).saturating_sub(dealt);
        p.fields.set(UNIT_FIELD_HEALTH, health);
        if let Some(x) = self.sessions.get_mut(&account) {
            x.outbox.extend(shield_packets);
        }
        let log = Packet::new(op::SMSG_SPELLNONMELEEDAMAGELOG, sd::damage_log(me, caster, s.id, dealt, s.school as u8, absorb, resist, hit_info));
        self.send_to_viewers(caster, &log);
        if health == 0 {
            if let Some(p) = self.player_mut(account)
                && let Some(t) = p.combat.target.take()
            {
                let g = p.guid;
                self.send_to_viewers(g, &super::combat::attack_stop(g, t));
            }
            self.kill_player(account);
            self.evade(index);
        } else if dealt > 0 {
            self.pushback_on_damage(account, caster);
        }
    }

    /** @brief Search radius of the friendly target types: param1, else the spell's max range, else 30. */
    fn friendly_search_range(&self, s: &SpellEntry, param1: u32) -> f32 {
        let r = if param1 != 0 { param1 as f32 } else { self.game.cast.ranges.get(&s.range_index).map_or(0.0, |r| r.1) };
        if r > 0.0 { r } else { 30.0 }
    }

    /** @brief `IsWithinDistInMap` between two creatures: 3D distance minus both bounding radii. */
    fn creatures_within(&mut self, a: usize, b: usize, range: f32) -> bool {
        let ms = self.world_ms();
        let Some(ca) = self.creatures.unit_mut(a) else { return false };
        let (pa, ra) = (ca.position(ms), f32_field(&ca.fields, UNIT_FIELD_BOUNDINGRADIUS));
        let Some(cb) = self.creatures.unit_mut(b) else { return false };
        let (pb, rb) = (cb.position(ms), f32_field(&cb.fields, UNIT_FIELD_BOUNDINGRADIUS));
        let d2 = (pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2);
        let max = range + ra + rb;
        d2 < max * max
    }

    /** @brief `FindLowestHpFriendlyUnit(range, minPct, true, except)` with a player victim: the creatures on
     * the victim's hostile list (newest attacker first, the caster included) that are alive, friendly, in
     * range and missing more than `min_pct` percent of their health; the first one wins. */
    fn lowest_hp_friendly(&mut self, index: usize, victim: u64, range: f32, min_pct: u32, except_self: bool) -> Option<usize> {
        let mine = self.creatures.unit(index)?.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
        let mut haters: Vec<(u64, usize)> = self
            .creatures
            .active()
            .into_iter()
            .filter_map(|i| self.creatures.unit(i).and_then(|c| c.fight).filter(|f| f.target == victim).map(|f| (f.hate_seq, i)))
            .collect();
        haters.sort_by_key(|h| std::cmp::Reverse(h.0));
        for (_, i) in haters {
            if except_self && i == index {
                continue;
            }
            let Some(c) = self.creatures.unit(i) else { continue };
            // IsFriendlyTo(this) is true before any faction lookup.
            if c.died_at.is_some() || i != index && !self.factions_friendly(mine, c.fields.get(UNIT_FIELD_FACTIONTEMPLATE)) {
                continue;
            }
            let (hp, max) = (c.fields.get(UNIT_FIELD_HEALTH), c.fields.get(UNIT_FIELD_MAXHEALTH));
            let pct = if max == 0 { 100.0 } else { hp as f32 * 100.0 / max as f32 };
            if 100.0 - pct > min_pct as f32 && self.creatures_within(index, i, range) {
                return Some(i);
            }
        }
        None
    }

    /** @brief `FindFriendlyUnitMissingBuff(range, spell, except)`: a creature the caster is not hostile to,
     * alive, in combat, in range, without any effect of `spell`. The C++ grid order is not reproduced:
     * the caster first, then the creatures the victim sees. Players are not searched. */
    fn friendly_missing_buff(&mut self, index: usize, victim: u64, range: f32, spell: u32, except_self: bool) -> Option<usize> {
        let mine = self.creatures.unit(index)?.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
        let mut candidates = vec![index];
        if let Some(p) = self.account_of(victim).and_then(|a| self.player(a)) {
            candidates.extend(p.visible.iter().filter_map(|&g| self.creatures.index_of(g)).filter(|&i| i != index));
        }
        for i in candidates {
            if except_self && i == index {
                continue;
            }
            let Some(c) = self.creatures.unit(i) else { continue };
            if c.died_at.is_some() || c.fight.is_none() || i != index && self.factions_hostile(mine, c.fields.get(UNIT_FIELD_FACTIONTEMPLATE)) {
                continue;
            }
            if c.auras.as_ref().is_some_and(|a| a.holders.iter().any(|h| h.spell == spell)) {
                continue;
            }
            if i == index || self.creatures_within(index, i, range) {
                return Some(i);
            }
        }
        None
    }

    /** @brief `Creature::RegenerateAll` every 2 s for living creatures: out of combat a third of the
     * maximum health and mana; in combat only mana, `m_manaRegen` outside the five-second rule. Creatures
     * have no stats (`Creature::UpdateStats` is empty), so `m_manaRegen` is the class constant of
     * `GetRegenMPPerSpirit` at spirit 0 (intellect 1). Not yet: power regen auras, polymorph and
     * unreachable-target health regen in combat. */
    pub(super) fn update_creature_regen(&mut self, dt: i32) {
        let rate = self.combat_rates.mana;
        for index in self.creatures.built_indices() {
            let Some(c) = self.creatures.unit_mut(index) else { continue };
            if c.died_at.is_some() {
                continue;
            }
            c.last_mana_use_ms = c.last_mana_use_ms.saturating_sub(dt as u32);
            c.regen_ms -= dt;
            if c.regen_ms > 0 {
                continue;
            }
            c.regen_ms = 2000;
            let entry = c.entry;
            let Some(t) = self.creatures.data().template(entry) else { continue };
            let (flags, class) = (t.regeneration, t.unit_class);
            let Some(c) = self.creatures.unit_mut(index) else { continue };
            let in_combat = c.fight.is_some();
            let mut changed = false;
            let (hp, max_hp) = (c.fields.get(UNIT_FIELD_HEALTH), c.fields.get(UNIT_FIELD_MAXHEALTH));
            if flags & 1 != 0 && !in_combat && hp < max_hp {
                c.fields.set(UNIT_FIELD_HEALTH, (hp + max_hp / 3).min(max_hp));
                changed = true;
            }
            let (mana, max_mana) = (c.fields.get(UNIT_FIELD_POWER1), c.fields.get(UNIT_FIELD_MAXPOWER1));
            if flags & 2 != 0 && mana < max_mana {
                let add = if !in_combat {
                    max_mana / 3
                } else if c.last_mana_use_ms == 0 {
                    let per_spirit = match class {
                        2 => 15.0f32,
                        8 => 12.5,
                        _ => 0.0,
                    } / 2.0;
                    (per_spirit * rate) as u32
                } else {
                    0
                };
                if add > 0 {
                    c.fields.set(UNIT_FIELD_POWER1, (mana + add).min(max_mana));
                    changed = true;
                }
            }
            if changed {
                self.pending_values.insert(index);
            }
        }
    }

    /** @brief Logs a creature spell gap once per spell. */
    pub(super) fn report_creature_spell(&mut self, spell: u32, why: &str) {
        if self.creature_spell_reported.insert(spell) {
            eprintln!("mangosd-rs: creature spell {spell}: {why}");
        }
    }
}
