/*!
 * @brief A player's spell book and skills as `Player` keeps them: `AddSpell`, `RemoveSpell`, `SetSkill`,
 * `UpdateSkillTrainedSpells`, `UpdateSpellTrainedSkills`, talent point use, and the login sequence of
 * `Player::LoadFromDB` (skills, spells, talents, default spells).
 *
 * Casts at learn time (passives, talents with learn effects, skill steps) run only the effects that change
 * the spell book here (learn spell, skill step); auras come with the aura system.
 */

use std::collections::{BTreeMap, HashMap};

use crate::defines::attr::*;
use crate::defines::attr_ex2::*;
use crate::defines::effect::*;
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore};
use crate::spell_maps::{SkillLine, SkillRaceClassInfo, SpellMaps};

/** @brief `PLAYER_MAX_SKILLS`: skill slots in the update fields. */
pub const PLAYER_MAX_SKILLS: usize = 127;

pub const PLAYERSPELL_UNCHANGED: u8 = 0;
pub const PLAYERSPELL_CHANGED: u8 = 1;
pub const PLAYERSPELL_NEW: u8 = 2;
pub const PLAYERSPELL_REMOVED: u8 = 3;

pub const SKILL_UNCHANGED: u8 = 0;
pub const SKILL_CHANGED: u8 = 1;
pub const SKILL_NEW: u8 = 2;
pub const SKILL_DELETED: u8 = 3;

const SKILL_CATEGORY_WEAPON: i32 = 6;
const SKILL_CATEGORY_CLASS: i32 = 7;
const SKILL_CATEGORY_ARMOR: i32 = 8;
const SKILL_CATEGORY_SECONDARY: i32 = 9;
const SKILL_CATEGORY_LANGUAGES: i32 = 10;
const SKILL_CATEGORY_PROFESSION: i32 = 11;

const SKILL_FIRST_AID: u32 = 129;
const SKILL_SURVIVAL2: u32 = 142;
const SKILL_COOKING: u32 = 185;
const SKILL_FISHING: u32 = 356;
const SKILL_POISONS: u32 = 40;
const SKILL_LOCKPICKING: u32 = 633;

const ABILITY_LEARNED_ON_GET_RACE_OR_CLASS_SKILL: u32 = 2;
const SKILL_FLAG_ALWAYS_MAX_VALUE: u32 = 0x10;
const SKILL_FLAG_MONO_VALUE: u32 = 0x400;

/** @brief `CONFIG_UINT32_MAX_PRIMARY_TRADE_SKILL` (mangosd.conf MaxPrimaryTradeSkill). */
pub const MAX_PRIMARY_TRADE_SKILL: u32 = 2;

/** @brief `SkillRangeType`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillRange {
    Language,
    Level,
    Mono,
    Rank,
}

/** @brief An aura change the spell book causes, replayed by the aura system in order. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuraOp {
    /** @brief `CastSpell(this, id, true)`. */
    Cast(u32),
    /** @brief `RemoveAurasDueToSpell(id)` (from `RemoveSpell`). */
    Remove(u32),
}

/** @brief `PlayerSpell`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerSpell {
    pub state: u8,
    pub active: bool,
    pub dependent: bool,
    pub disabled: bool,
}

/** @brief One skill slot of the update fields: id and step, value and max, bonuses. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillSlot {
    pub index: u32,
    pub value: u32,
    pub bonus: u32,
}

/** @brief Static data the spell book needs. */
pub struct BookData<'a> {
    pub spells: &'a SpellStore,
    pub maps: &'a SpellMaps,
    /** @brief `playercreateinfo_spell` per (race, class), in table order. */
    pub default_spells: &'a HashMap<(u8, u8), Vec<u32>>,
    /** @brief SkillTiers.dbc ids (`GetSkillRangeType` checks existence only). */
    pub skill_tiers: &'a std::collections::HashSet<u32>,
}

/** @brief Spell book and skills of one player. */
#[derive(Clone, Debug)]
pub struct SpellBook {
    pub race: u8,
    pub class: u8,
    pub level: u32,
    pub in_world: bool,
    pub spells: HashMap<u32, PlayerSpell>,
    /** @brief Iteration order of the C++ `m_spells` unordered_map (SMSG_INITIAL_SPELLS order). */
    pub spell_order: tw_common::stdorder::UnorderedOrder,
    pub skills: [SkillSlot; PLAYER_MAX_SKILLS],
    /** @brief `mSkillStatus`: skill id -> (slot, state). */
    pub skill_status: BTreeMap<u32, (usize, u8)>,
    pub forgotten_skills: BTreeMap<u32, u16>,
    pub used_talent_count: u32,
    pub extra_bonus_talent_count: u32,
    /** @brief PLAYER_CHARACTER_POINTS1 (free talent points). */
    pub free_talent_points: u32,
    /** @brief PLAYER_CHARACTER_POINTS2 (free primary professions). */
    pub free_primary_professions: u32,
    /** @brief Spells cast on the player while learning (for the aura system), in cast order. */
    pub casts: Vec<AuraOp>,
    /** @brief Aura states while learning (passives with a caster aura state need it). */
    pub aura_state: u32,
    /** @brief Shapeshift form while learning (form passives are cast in their form only). */
    pub form: u32,
    /** @brief How many of `casts` happened while loading skills (before saved auras are loaded). */
    pub skill_casts: usize,
}

/** @brief `GetSkillRangeType`. */
pub fn skill_range_type(data: &BookData, skill: &SkillLine, rc: &SkillRaceClassInfo) -> SkillRange {
    if data.skill_tiers.contains(&rc.skill_tier_id) {
        return SkillRange::Rank;
    }
    match skill.category {
        SKILL_CATEGORY_ARMOR => SkillRange::Mono,
        SKILL_CATEGORY_LANGUAGES => SkillRange::Language,
        _ => SkillRange::Level,
    }
}

/** @brief `IsPrimaryProfessionSkill`. */
fn is_primary_profession_skill(maps: &SpellMaps, skill: u32) -> bool {
    maps.skill_lines.get(&skill).is_some_and(|s| s.category == SKILL_CATEGORY_PROFESSION)
}

/** @brief `IsProfessionSkill`. */
fn is_profession_skill(maps: &SpellMaps, skill: u32) -> bool {
    is_primary_profession_skill(maps, skill)
        || matches!(skill, SKILL_FISHING | SKILL_COOKING | SKILL_FIRST_AID | SKILL_SURVIVAL2)
}

impl SpellBook {
    /** @brief An empty book before `LoadFromDB` fills it. */
    pub fn new(race: u8, class: u8, level: u32) -> Self {
        Self {
            race,
            class,
            level,
            in_world: false,
            spells: HashMap::new(),
            spell_order: tw_common::stdorder::UnorderedOrder::new(),
            skills: [SkillSlot::default(); PLAYER_MAX_SKILLS],
            skill_status: BTreeMap::new(),
            forgotten_skills: BTreeMap::new(),
            used_talent_count: 0,
            extra_bonus_talent_count: 0,
            free_talent_points: 0,
            free_primary_professions: 0,
            casts: Vec::new(),
            skill_casts: 0,
            aura_state: 0,
            form: 0,
        }
    }

    fn race_mask(&self) -> u32 {
        1 << (self.race - 1)
    }

    fn class_mask(&self) -> u32 {
        1 << (self.class - 1)
    }

    /** @brief `GetSkillMaxForLevel`. */
    pub fn skill_max_for_level(&self) -> u16 {
        (self.level * 5) as u16
    }

    /** @brief `m_spells[id] = s`. */
    fn put(&mut self, id: u32, s: PlayerSpell) {
        self.spell_order.insert(id);
        self.spells.insert(id, s);
    }

    /** @brief `m_spells.erase(id)`. */
    fn del(&mut self, id: &u32) {
        self.spell_order.erase(*id);
        self.spells.remove(id);
    }

    /** @brief Spells SMSG_INITIAL_SPELLS lists: active, not disabled, not removed, in `m_spells` order. */
    pub fn initial_spells(&self) -> Vec<u32> {
        self.spell_order
            .keys()
            .iter()
            .copied()
            .filter(|id| self.spells.get(id).is_some_and(|s| s.state != PLAYERSPELL_REMOVED && s.active && !s.disabled))
            .collect()
    }

    /** @brief `HasSpell`: known, not removed, not disabled. */
    pub fn has_spell(&self, id: u32) -> bool {
        self.spells.get(&id).is_some_and(|s| s.state != PLAYERSPELL_REMOVED && !s.disabled)
    }

    /** @brief `HasActiveSpell`: known, not removed, active and not disabled. */
    pub fn has_active_spell(&self, id: u32) -> bool {
        self.spells.get(&id).is_some_and(|s| s.state != PLAYERSPELL_REMOVED && s.active && !s.disabled)
    }

    /** @brief `HasSkill`. */
    pub fn has_skill(&self, id: u32) -> bool {
        self.skill_status.get(&id).is_some_and(|&(_, st)| st != SKILL_DELETED)
    }

    /** @brief `GetSkillValuePure`. */
    pub fn skill_value_pure(&self, id: u32) -> u16 {
        self.skill_status
            .get(&id)
            .filter(|&&(_, st)| st != SKILL_DELETED)
            .map_or(0, |&(pos, _)| self.skills[pos].value as u16)
    }

    /** @brief `GetSkillMaxPure`. */
    pub fn skill_max_pure(&self, id: u32) -> u16 {
        self.skill_status
            .get(&id)
            .filter(|&&(_, st)| st != SKILL_DELETED)
            .map_or(0, |&(pos, _)| (self.skills[pos].value >> 16) as u16)
    }

    /** @brief `ModifySkillBonus`. */
    fn modify_skill_bonus(&mut self, id: u32, diff: i16, permanent: bool) -> bool {
        if id == 0 || diff == 0 {
            return false;
        }
        let Some(&(pos, st)) = self.skill_status.get(&id) else { return false };
        if st == SKILL_DELETED {
            return false;
        }
        let bonus = self.skills[pos].bonus;
        let (temp, perm) = (bonus as u16 as i16, (bonus >> 16) as u16 as i16);
        let (t, p) = if permanent { (temp, perm.wrapping_add(diff)) } else { (temp.wrapping_add(diff), perm) };
        self.skills[pos].bonus = u32::from(t as u16) | (u32::from(p as u16) << 16);
        true
    }

    /** @brief `Player::SetSkill`: sets, adds (first free slot) or removes a skill line. */
    pub fn set_skill(&mut self, data: &BookData, id: u16, cur: u16, max: u16, step: u16) {
        if id == 0 {
            return;
        }
        let sid = u32::from(id);
        let existing = self.skill_status.get(&sid).copied();
        if let Some((pos, st)) = existing.filter(|&(_, st)| st != SKILL_DELETED) {
            if cur != 0 {
                if step != 0 {
                    self.skills[pos].index = u32::from(id) | (u32::from(step) << 16);
                }
                self.skills[pos].value = u32::from(cur) | (u32::from(max) << 16);
                if st != SKILL_NEW {
                    self.skill_status.insert(sid, (pos, SKILL_CHANGED));
                }
                self.update_skill_trained_spells(data, id, cur);
            } else {
                // Skill bonuses from auras are unapplied by the aura system (not at login).
                self.skills[pos] = SkillSlot::default();
                if st != SKILL_NEW {
                    self.skill_status.insert(sid, (pos, SKILL_DELETED));
                } else {
                    self.skill_status.remove(&sid);
                }
                self.update_skill_trained_spells(data, id, 0);
                // Quest log cleanup for skill quests belongs to the quest system (M6).
            }
        } else if cur != 0 {
            let Some(slot) = (0..PLAYER_MAX_SKILLS).find(|&i| self.skills[i].index == 0) else { return };
            if !data.maps.skill_lines.contains_key(&sid) {
                return;
            }
            self.skills[slot].index = u32::from(id) | (u32::from(step) << 16);
            self.skills[slot].value = u32::from(cur) | (u32::from(max) << 16);
            let state = if existing.is_some() { SKILL_CHANGED } else { SKILL_NEW };
            self.skill_status.insert(sid, (slot, state));
            self.skills[slot].bonus = 0;
            self.update_skill_trained_spells(data, id, cur);
        }
    }

    /** @brief `UpdateSkillTrainedSpells`: spells a skill teaches at a value. */
    fn update_skill_trained_spells(&mut self, data: &BookData, id: u16, cur: u16) {
        let abilities: Vec<_> = data.maps.abilities_of_skill(u32::from(id)).copied().collect();
        for a in abilities {
            if cur == 0 {
                self.remove_spell(data, a.spell_id, false, true, false);
                continue;
            }
            if a.learn_on_get_skill == 0
                || (a.race_mask != 0 && a.race_mask & self.race_mask() == 0)
                || (a.class_mask != 0 && a.class_mask & self.class_mask() == 0)
            {
                continue;
            }
            if u32::from(cur) < a.req_skill_value {
                self.remove_spell(data, a.spell_id, false, true, false);
            } else if !self.in_world {
                self.add_spell(data, a.spell_id, true, true, true, false);
            } else {
                self.learn_spell(data, a.spell_id, true);
            }
        }
    }

    /** @brief `UpdateSpellTrainedSkills`: skills a spell teaches (or takes away). */
    fn update_spell_trained_skills(&mut self, data: &BookData, spell: u32, apply: bool, hard_reset: bool) {
        // SpellMgr::LoadSpellSkillBonuses: Paladin Two-Handed Weapon Specialization.
        const BONUSES: [(u32, u32, i16); 9] = [
            (20111, 55, 1),
            (20111, 160, 1),
            (20111, 172, 1),
            (20112, 55, 2),
            (20112, 160, 2),
            (20112, 172, 2),
            (20113, 55, 3),
            (20113, 160, 3),
            (20113, 172, 3),
        ];
        for &(s, skill, amount) in &BONUSES {
            if s == spell && self.has_skill(skill) {
                // Defense bonus updates belong to the stat system.
                self.modify_skill_bonus(skill, if apply { amount } else { -amount }, true);
            }
        }
        if let Some(n) = data.maps.learn_skills.get(&spell).copied() {
            if apply {
                let value = n.value.max(self.skill_value_pure(u32::from(n.skill)));
                let max = (if n.max_value == 0 { self.skill_max_for_level() } else { n.max_value })
                    .max(self.skill_max_pure(u32::from(n.skill)));
                self.set_skill(data, n.skill, value, max, n.step);
            } else {
                let mut prev = data.maps.prev_in_chain(spell);
                if prev == 0 {
                    self.set_skill(data, n.skill, 0, 0, 0);
                } else {
                    let mut prev_skill = data.maps.learn_skills.get(&prev).copied();
                    while prev_skill.is_none() && prev != 0 {
                        prev = data.maps.prev_in_chain(prev);
                        prev_skill = data.maps.learn_skills.get(&data.maps.first_in_chain(prev)).copied();
                    }
                    match prev_skill {
                        None => self.set_skill(data, n.skill, 0, 0, 0),
                        Some(p) => {
                            let value = p.value.min(self.skill_value_pure(u32::from(p.skill)));
                            let max = (if p.max_value == 0 { self.skill_max_for_level() } else { p.max_value })
                                .min(self.skill_max_pure(u32::from(p.skill)));
                            self.set_skill(data, p.skill, value, max, p.step);
                        }
                    }
                }
            }
            return;
        }
        let abilities: Vec<_> = data.maps.abilities_of_spell(spell).copied().collect();
        for a in abilities {
            let Some(skill) = data.maps.skill_lines.get(&a.skill_id).copied() else { continue };
            let sid = skill.id as u16;
            if apply {
                if self.has_skill(skill.id) {
                    continue;
                }
                let Some(rc) = data.maps.race_class_info(skill.id, self.race, self.class).copied() else { continue };
                if a.learn_on_get_skill == ABILITY_LEARNED_ON_GET_RACE_OR_CLASS_SKILL
                    || rc.flags == (SKILL_FLAG_ALWAYS_MAX_VALUE | SKILL_FLAG_MONO_VALUE)
                    || (skill.id == SKILL_POISONS && a.max_value == 0)
                    || (skill.id == SKILL_LOCKPICKING && a.max_value == 0)
                {
                    match skill_range_type(data, &skill, &rc) {
                        SkillRange::Language => self.set_skill(data, sid, 300, 300, 0),
                        SkillRange::Level => {
                            let max = self.skill_max_for_level();
                            let mut value = if rc.flags & SKILL_FLAG_ALWAYS_MAX_VALUE != 0 { max } else { 1 };
                            if skill.category == SKILL_CATEGORY_WEAPON
                                && let Some(&saved) = self.forgotten_skills.get(&skill.id)
                                && saved <= max
                            {
                                value = saved;
                            }
                            self.set_skill(data, sid, value, max, 0);
                        }
                        SkillRange::Mono => self.set_skill(data, sid, 1, 1, 0),
                        SkillRange::Rank => {}
                    }
                }
            } else if (a.learn_on_get_skill == ABILITY_LEARNED_ON_GET_RACE_OR_CLASS_SKILL
                && skill.category != SKILL_CATEGORY_CLASS)
                || ((skill.id == SKILL_POISONS || skill.id == SKILL_LOCKPICKING) && a.max_value == 0)
            {
                if !hard_reset
                    && (skill.category == SKILL_CATEGORY_SECONDARY || skill.category == SKILL_CATEGORY_PROFESSION)
                    && (is_profession_skill(data.maps, skill.id) || a.race_mask != 0)
                {
                    continue;
                }
                if skill.category == SKILL_CATEGORY_WEAPON {
                    let v = self.skill_value_pure(skill.id);
                    let saved = self.forgotten_skills.entry(skill.id).or_insert(0);
                    if v > *saved {
                        *saved = v;
                    }
                }
                self.set_skill(data, sid, 0, 0, 0);
                // AutoUnequipWeaponsIfNeed belongs to the inventory (M6).
            }
        }
    }

    /** @brief `IsNeedCastPassiveLikeSpellAtLearn` in the current form, aura states clear (loading). */
    fn need_cast_at_learn(&self, s: &SpellEntry) -> bool {
        if crate::aura::need_cast_at_form_apply(s, self.form) {
            return true;
        }
        if s.attributes & SPELL_ATTR_PASSIVE == 0 {
            return false;
        }
        let need = s.stances == 0 || (self.form == 0 && s.attributes_ex2 & SPELL_ATTR_EX2_NOT_NEED_SHAPESHIFT != 0);
        need && (s.caster_aura_state == 0 || self.aura_state & (1 << (s.caster_aura_state - 1)) != 0)
    }

    /** @brief `CastSpell(this, id, true)` at learn time: records the cast and runs the effects that change
     * the spell book (learn spell, skill step). */
    fn cast_on_self(&mut self, data: &BookData, id: u32) {
        let Some(s) = data.spells.get(id) else { return };
        self.casts.push(AuraOp::Cast(id));
        for i in 0..MAX_EFFECT_INDEX {
            match s.effect[i] {
                SPELL_EFFECT_LEARN_SPELL => self.learn_spell(data, s.effect_trigger_spell[i], false),
                SPELL_EFFECT_SKILL_STEP => {
                    let damage = effect_value_simple(s, i);
                    if damage < 0 {
                        continue;
                    }
                    let skill = s.effect_misc_value[i] as u16;
                    let step = damage as u16;
                    let current = self.skill_value_pure(u32::from(skill)).max(1);
                    self.set_skill(data, skill, current, step.wrapping_mul(75), step);
                }
                _ => {}
            }
        }
    }

    /** @brief `Player::LearnSpell`. */
    pub fn learn_spell(&mut self, data: &BookData, id: u32, dependent: bool) {
        let known = self.spells.get(&id).copied();
        let disabled = known.is_some_and(|s| s.disabled);
        let active = if disabled { known.is_some_and(|s| s.active) } else { true };
        // Packets (SMSG_LEARNED_SPELL) are sent by the session layer in world.
        self.add_spell(data, id, active, true, dependent, false);
    }

    /** @brief `Player::AddSpell`; returns true when the client should be told about a newly shown spell. */
    pub fn add_spell(&mut self, data: &BookData, id: u32, mut active: bool, learning: bool, dependent: bool, disabled: bool) -> bool {
        let Some(info) = data.spells.get(id) else { return false };
        if !data.maps.is_spell_valid(data.spells, info) {
            return false;
        }
        let mut state = if learning { PLAYERSPELL_NEW } else { PLAYERSPELL_UNCHANGED };
        let mut disabled_case = false;
        let mut superceded_old = false;
        let loading = !self.in_world && !learning;

        if let Some(cur) = self.spells.get(&id).copied() {
            let mut dependent_set = false;
            let next = data.maps.spell_book_successor(id);
            if next != 0 && self.has_spell(next) {
                active = false;
            }
            let mut sp = cur;
            if sp.state != PLAYERSPELL_REMOVED && sp.active == active && sp.dependent == dependent && sp.disabled == disabled {
                if loading {
                    sp.state = PLAYERSPELL_UNCHANGED;
                    self.put(id, sp);
                }
                return false;
            }
            if sp.state != PLAYERSPELL_REMOVED && !sp.dependent && dependent {
                sp.dependent = dependent;
                if sp.state != PLAYERSPELL_NEW {
                    sp.state = PLAYERSPELL_CHANGED;
                }
                dependent_set = true;
            }
            if sp.active != active && sp.state != PLAYERSPELL_REMOVED && !sp.disabled {
                sp.active = active;
                if loading && !dependent_set {
                    sp.state = PLAYERSPELL_UNCHANGED;
                } else if sp.state != PLAYERSPELL_NEW {
                    sp.state = PLAYERSPELL_CHANGED;
                }
                self.put(id, sp);
                if active && self.need_cast_at_learn(info) {
                    self.cast_on_self(data, id);
                }
                return active;
            }
            if sp.disabled != disabled && sp.state != PLAYERSPELL_REMOVED {
                if sp.state != PLAYERSPELL_NEW {
                    sp.state = PLAYERSPELL_CHANGED;
                }
                sp.disabled = disabled;
                self.put(id, sp);
                if disabled {
                    return false;
                }
                disabled_case = true;
            } else {
                match sp.state {
                    PLAYERSPELL_UNCHANGED => {
                        self.put(id, sp);
                        return false;
                    }
                    PLAYERSPELL_REMOVED => {
                        self.del(&id);
                        state = PLAYERSPELL_CHANGED;
                    }
                    _ => {
                        if loading && !dependent_set {
                            sp.state = PLAYERSPELL_UNCHANGED;
                        }
                        self.put(id, sp);
                        return false;
                    }
                }
            }
        }

        let talent_pos = data.maps.talent_pos.get(&id).copied();
        if !disabled_case {
            if let Some((talent, _)) = talent_pos {
                if let Some(t) = data.maps.talents.get(&talent).copied() {
                    for rank in t.rank_id {
                        if rank != 0 && rank != id {
                            self.remove_spell(data, rank, false, false, false);
                        }
                    }
                }
            } else {
                let prev = data.maps.prev_in_chain(id);
                if prev != 0 {
                    if !self.in_world || disabled {
                        self.add_spell(data, prev, active, true, true, disabled);
                    } else {
                        self.learn_spell(data, prev, true);
                    }
                }
            }
            let mut new = PlayerSpell { state, active, dependent, disabled };
            if new.active && !new.disabled {
                let ids: Vec<u32> = self.spells.keys().copied().collect();
                for other in ids {
                    let mut ps = self.spells[&other];
                    if ps.state == PLAYERSPELL_REMOVED {
                        continue;
                    }
                    let next = data.maps.spell_book_successor(other);
                    if next != 0 && ps.active {
                        if next == id {
                            ps.active = false;
                            if ps.state != PLAYERSPELL_NEW {
                                ps.state = PLAYERSPELL_CHANGED;
                            }
                            superceded_old = true;
                        } else if other == id {
                            new.active = false;
                            if new.state != PLAYERSPELL_NEW {
                                new.state = PLAYERSPELL_CHANGED;
                            }
                            ps.disabled = false;
                            ps.state = PLAYERSPELL_CHANGED;
                        }
                        self.put(other, ps);
                    }
                }
            }
            self.put(id, new);
            if new.disabled {
                return false;
            }
        }

        if talent_pos.is_some() {
            self.used_talent_count += data.maps.talent_cost(id);
            self.update_free_talent_points();
        }
        if self.free_primary_professions != 0 && self.is_primary_profession_first_rank(data, id) {
            self.free_primary_professions -= 1;
        }

        // Talents with a learn effect, and passives: cast now.
        if (talent_pos.is_some() && info.has_effect(SPELL_EFFECT_LEARN_SPELL)) || self.need_cast_at_learn(info) {
            self.cast_on_self(data, id);
        } else if info.has_effect(SPELL_EFFECT_SKILL_STEP) {
            self.cast_on_self(data, id);
            return false;
        }

        self.update_spell_trained_skills(data, id, true, false);

        let learns: Vec<_> = data.maps.learn_spells.get(&id).cloned().unwrap_or_default();
        for n in learns {
            if n.auto_learned {
                continue;
            }
            if !self.in_world || !n.active {
                self.add_spell(data, n.spell, n.active, true, true, false);
            } else {
                self.learn_spell(data, n.spell, true);
            }
        }
        active && !disabled && !superceded_old
    }

    /** @brief `SpellMgr::IsPrimaryProfessionFirstRankSpell`. */
    fn is_primary_profession_first_rank(&self, data: &BookData, id: u32) -> bool {
        let Some(s) = data.spells.get(id) else { return false };
        s.effect[1] == SPELL_EFFECT_SKILL
            && is_primary_profession_skill(data.maps, s.effect_misc_value[1] as u32)
            && data.maps.rank(id) == 1
    }

    /** @brief `Player::RemoveSpell`. */
    pub fn remove_spell(&mut self, data: &BookData, id: u32, mut disabled: bool, learn_low_rank: bool, hard_reset: bool) {
        if !self.spells.contains_key(&id) {
            return;
        }
        let children: Vec<_> = data.maps.learn_spells.get(&id).cloned().unwrap_or_default();
        for c in children {
            let passive = data.spells.get(c.spell).is_some_and(SpellEntry::is_passive);
            self.remove_spell(data, c.spell, !passive, !passive, false);
        }
        let Some(ps) = self.spells.get(&id).copied() else { return };
        if ps.state == PLAYERSPELL_REMOVED || (disabled && ps.disabled) {
            return;
        }
        let talent_pos = data.maps.talent_pos.get(&id).copied();
        if disabled && talent_pos.is_some() {
            disabled = false;
        }
        let nexts: Vec<u32> = data.maps.chains_next.get(&id).cloned().unwrap_or_default();
        for n in nexts {
            if self.has_spell(n) && !data.maps.talent_pos.contains_key(&n) {
                let passive = data.spells.get(n).is_some_and(SpellEntry::is_passive);
                self.remove_spell(data, n, !passive, false, false);
            }
        }
        // C++ re-checks the old reference's state here (it stays valid in the node-based map).
        let Some(mut cur) = self.spells.get(&id).copied() else { return };
        if cur.state == PLAYERSPELL_REMOVED {
            return;
        }
        let (cur_active, cur_dependent) = (cur.active, cur.dependent);
        if disabled {
            cur.disabled = true;
            if cur.state != PLAYERSPELL_NEW {
                cur.state = PLAYERSPELL_CHANGED;
            }
            self.put(id, cur);
        } else if cur.state == PLAYERSPELL_NEW {
            self.del(&id);
        } else {
            cur.state = PLAYERSPELL_REMOVED;
            self.put(id, cur);
        }
        // RemoveAurasDueToSpell; pet auras go with the pet system.
        self.casts.push(AuraOp::Remove(id));
        if talent_pos.is_some() {
            let cost = data.maps.talent_cost(id);
            self.used_talent_count = self.used_talent_count.saturating_sub(cost);
            self.update_free_talent_points();
        }
        if self.is_primary_profession_first_rank(data, id) {
            let free = self.free_primary_professions + 1;
            if free <= MAX_PRIMARY_TRADE_SKILL {
                self.free_primary_professions = free;
            }
        }
        self.update_spell_trained_skills(data, id, false, hard_reset);

        let prev = data.maps.prev_in_chain(id);
        if prev != 0 {
            let next = data.maps.spell_book_successor(prev);
            if talent_pos.is_some() {
                if learn_low_rank {
                    self.learn_spell(data, prev, false);
                }
            } else if cur_active && next == id
                && let Some(mut p) = self.spells.get(&prev).copied()
            {
                if p.dependent != cur_dependent {
                    p.dependent = cur_dependent;
                    if p.state != PLAYERSPELL_NEW {
                        p.state = PLAYERSPELL_CHANGED;
                    }
                    self.put(prev, p);
                }
                if cur_active && !p.active && learn_low_rank {
                    self.add_spell(data, prev, true, false, p.dependent, p.disabled);
                }
            }
        }
    }

    /** @brief Known spells (not removed), ascending: what `HandleShapeshiftBoosts` walks. */
    pub fn known_spells(&self) -> Vec<u32> {
        let mut v: Vec<u32> =
            self.spells.iter().filter(|(_, s)| s.state != PLAYERSPELL_REMOVED).map(|(&id, _)| id).collect();
        v.sort_unstable();
        v
    }

    /** @brief `UpdateFreeTalentPoints(false)`: level - 9 plus bonus, minus used (talent rate 1). */
    fn update_free_talent_points(&mut self) {
        if self.level < 10 {
            if self.used_talent_count > 0 {
                self.free_talent_points = 0;
            }
        } else {
            let for_level = self.level - 9 + self.extra_bonus_talent_count;
            self.free_talent_points = for_level.saturating_sub(self.used_talent_count);
            if self.used_talent_count > for_level {
                self.free_talent_points = 0;
            }
        }
    }

    /** @brief The spell book part of `Player::LoadFromDB`, in its order. `skills` are character_skills rows
     * (skill, value, max) in table order, `spells` character_spell rows (spell, active, disabled). */
    pub fn load(
        &mut self,
        data: &BookData,
        skills: &[(u16, u16, u16)],
        forgotten: &[(u16, u16)],
        spells: &[(u32, bool, bool)],
        skill_order: impl Fn(&[u32]) -> Vec<u32>,
    ) {
        self.free_primary_professions = MAX_PRIMARY_TRADE_SKILL;
        // InitStatsForLevel -> UpdateSkillsForLevel runs before any skill is loaded.
        self.load_skills_phase(data, skills, forgotten, skill_order);
        self.load_spells_phase(data, spells);
    }

    /** @brief First half of the load: `_LoadSkills` and `_LoadForgottenSkills` (before saved auras). */
    pub fn load_skills_phase(
        &mut self,
        data: &BookData,
        skills: &[(u16, u16, u16)],
        forgotten: &[(u16, u16)],
        skill_order: impl Fn(&[u32]) -> Vec<u32>,
    ) {
        self.free_primary_professions = MAX_PRIMARY_TRADE_SKILL;
        self.load_skills(data, skills, skill_order);
        self.skill_casts = self.casts.len();
        for &(skill, value) in forgotten {
            if data.maps.skill_lines.contains_key(&u32::from(skill)) {
                self.forgotten_skills.insert(u32::from(skill), value);
            }
        }
    }

    /** @brief Second half: `_LoadSpells`, `InitTalentForLevel`, `LearnDefaultSpells` (after saved auras, in
     * `self.form`). */
    pub fn load_spells_phase(&mut self, data: &BookData, spells: &[(u32, bool, bool)]) {
        for &(id, active, disabled) in spells {
            self.add_spell(data, id, active, false, false, disabled);
        }
        // InitTalentForLevel -> UpdateFreeTalentPoints(true); a reset of over-spent talents is not ported.
        self.update_free_talent_points();
        if let Some(list) = data.default_spells.get(&(self.race, self.class)) {
            for &id in list {
                self.add_spell(data, id, true, true, true, false);
            }
        }
    }

    /** @brief `LearnQuestRewardedSpells(quest)`: casts the quest's reward spell if it teaches an unknown spell
     * (not a second profession specialization). */
    pub fn learn_quest_rewarded_spell(&mut self, data: &BookData, spell: u32) {
        let Some(info) = data.spells.get(spell) else { return };
        let found = (0..MAX_EFFECT_INDEX)
            .any(|i| info.effect[i] == SPELL_EFFECT_LEARN_SPELL && !self.has_spell(info.effect_trigger_spell[i]));
        if !found {
            return;
        }
        let learned = info.effect_trigger_spell[0];
        if data.maps.rank(learned) > 1 && !self.has_spell(learned) {
            let first = data.maps.first_in_chain(learned);
            if !self.has_spell(first) {
                return;
            }
            let Some(l) = data.spells.get(learned) else { return };
            if l.effect[0] == SPELL_EFFECT_TRADE_SKILL && l.effect[1] == 0 {
                for (&other, ps) in &self.spells {
                    if ps.state == PLAYERSPELL_REMOVED || other == learned {
                        continue;
                    }
                    let Some(o) = data.spells.get(other) else { return };
                    if o.effect[0] != SPELL_EFFECT_TRADE_SKILL || o.effect[1] != 0 {
                        continue;
                    }
                    if data.maps.first_in_chain(other) != first {
                        continue;
                    }
                    if !data.maps.is_high_rank_of(learned, other) {
                        return;
                    }
                }
            }
        }
        self.cast_on_self(data, spell);
    }

    /** @brief Loads a character's book from the character database (rows in the C++ query order). */
    pub fn load_from_db(
        data: &BookData,
        c: &mut tw_db::mysql::PooledConn,
        guid: u32,
        race: u8,
        class: u8,
        level: u32,
        extra_bonus_talents: u32,
    ) -> Result<Self, String> {
        use tw_db::mysql::prelude::Queryable;
        let e = |e: tw_db::mysql::Error| e.to_string();
        let skills: Vec<(u16, u16, u16)> =
            c.exec("SELECT skill, value, max FROM character_skills WHERE guid = ?", (guid,)).map_err(e)?;
        let forgotten: Vec<(u16, u16)> =
            c.exec("SELECT skill, value FROM character_forgotten_skills WHERE guid = ?", (guid,)).map_err(e)?;
        let spells: Vec<(u32, bool, bool)> =
            c.exec("SELECT spell, active, disabled FROM character_spell WHERE guid = ?", (guid,)).map_err(e)?;
        let mut book = SpellBook::new(race, class, level);
        book.extra_bonus_talent_count = extra_bonus_talents;
        // UpdateSkillTrainedSpells runs over the loaded skills in libstdc++ unordered_map order.
        book.load(data, &skills, &forgotten, &spells, tw_common::stdorder::unordered_map_order);
        Ok(book)
    }

    /** @brief The character's saved spells (`character_spell`), in query order. */
    pub fn saved_spells(c: &mut tw_db::mysql::PooledConn, guid: u32) -> Result<Vec<(u32, bool, bool)>, String> {
        use tw_db::mysql::prelude::Queryable;
        c.exec("SELECT spell, active, disabled FROM character_spell WHERE guid = ?", (guid,)).map_err(|e| e.to_string())
    }

    /** @brief The first load phase from the database (skills, forgotten skills). */
    #[allow(clippy::too_many_arguments)]
    pub fn load_skills_from_db(
        data: &BookData,
        c: &mut tw_db::mysql::PooledConn,
        guid: u32,
        race: u8,
        class: u8,
        level: u32,
        extra_bonus_talents: u32,
    ) -> Result<Self, String> {
        use tw_db::mysql::prelude::Queryable;
        let e = |e: tw_db::mysql::Error| e.to_string();
        let skills: Vec<(u16, u16, u16)> =
            c.exec("SELECT skill, value, max FROM character_skills WHERE guid = ?", (guid,)).map_err(e)?;
        let forgotten: Vec<(u16, u16)> =
            c.exec("SELECT skill, value FROM character_forgotten_skills WHERE guid = ?", (guid,)).map_err(e)?;
        let mut book = SpellBook::new(race, class, level);
        book.extra_bonus_talent_count = extra_bonus_talents;
        book.load_skills_phase(data, &skills, &forgotten, tw_common::stdorder::unordered_map_order);
        Ok(book)
    }

    /** @brief `_LoadSkills`; `skill_order` gives the C++ `unordered_map` order of the loaded skills. */
    fn load_skills(&mut self, data: &BookData, rows: &[(u16, u16, u16)], skill_order: impl Fn(&[u32]) -> Vec<u32>) {
        let mut count = 0usize;
        let mut loaded: HashMap<u32, u16> = HashMap::new();
        let mut inserted: Vec<u32> = Vec::new();
        for &(skill, mut value, mut max) in rows {
            let sid = u32::from(skill);
            let Some(line) = data.maps.skill_lines.get(&sid).copied() else { continue };
            let Some(rc) = data.maps.race_class_info(sid, self.race, self.class).copied() else { continue };
            match skill_range_type(data, &line, &rc) {
                SkillRange::Language => {
                    value = 300;
                    max = 300;
                }
                SkillRange::Mono => {
                    value = 1;
                    max = 1;
                }
                SkillRange::Level => max = self.skill_max_for_level(),
                SkillRange::Rank => {}
            }
            if value == 0 {
                continue;
            }
            self.skills[count] = SkillSlot { index: sid, value: u32::from(value) | (u32::from(max) << 16), bonus: 0 };
            self.skill_status.entry(sid).or_insert((count, SKILL_UNCHANGED));
            if loaded.insert(sid, value).is_none() {
                inserted.push(sid);
            }
            count += 1;
            if count >= PLAYER_MAX_SKILLS {
                break;
            }
        }
        for sid in skill_order(&inserted) {
            let v = loaded[&sid];
            self.update_skill_trained_spells(data, sid as u16, v);
        }
    }
}

/** @brief The effect value of a spell cast without caster modifiers: base points plus the base dice (one-sided
 * dice for the learn effects this is used for). */
fn effect_value_simple(s: &SpellEntry, i: usize) -> i32 {
    s.simple_value(i)
}

