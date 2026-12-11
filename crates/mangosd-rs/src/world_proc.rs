/*!
 * @brief Procs in the world (spell pipeline slice S8c): `WorldObject::ProcDamageAndSpell` after a hit. The
 * attacker's auras (`ProcDamageAndSpellFor(false)`) and then the victim's (`ProcDamageAndSpellFor(true)`) are
 * checked in spell id order (`is_triggered`), then every triggered holder runs its handlers (`handle_holder`)
 * and its actions are applied here, charges dropped, and holders out of charges removed.
 * Triggered casts work for a player on itself or on a creature; creature-owned procs only drop charges,
 * remove auras and despawn until creatures cast (S9). Aura scripts (class procs) are S8d.
 */

use tw_game::aura::{AuraData, UnitAuras};
use tw_game::defines::attr_ex2::SPELL_ATTR_EX2_PROC_COOLDOWN_ON_FAILURE;
use tw_game::defines::aura::SPELL_AURA_MOD_MANA_REGEN_INTERRUPT;
use tw_game::defines::proc_ex::PROC_EX_CRITICAL_HIT;
use tw_game::defines::spellmod::{SPELLMOD_CHANCE_OF_SUCCESS, SPELLMOD_PROC_COOLDOWN};
use tw_game::proc_event::{self, ProcOwner, ProcQuery, TriggerCheck};
use tw_game::proc_handler::{self, ProcAction, ProcAura, ProcContext, ProcHolder, ProcUnit};
use tw_game::scripts::spells::ProcWorld;
use tw_proto::update_fields::unit::*;

use super::combat::Fs;
use super::spell::creature_aura_fields;
use super::*;

/** @brief A unit taking part in a proc. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProcSide {
    Player(u32),
    Creature(usize),
}

/** @brief The event of `ProcDamageAndSpell`. */
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ProcHit {
    pub proc_attacker: u32,
    pub proc_victim: u32,
    pub proc_ex: u32,
    pub amount: u32,
    pub original: i32,
    pub att: usize,
    pub spell: Option<u32>,
    /** @brief The spell was triggered by an aura or an item (`IsTriggeredByAura`, or triggered from an item). */
    pub from_proc: bool,
}

impl ProcHit {
    /** @brief The event of a white swing (`CalculateMeleeDamage` proc flags, absorb included). */
    pub(super) fn swing(r: &tw_game::melee::SwingResult, att: usize) -> Self {
        use tw_game::defines::proc_ex::PROC_EX_ABSORB;
        use tw_game::defines::proc_flag::*;
        let hand = if att == 1 { PROC_FLAG_OFF_HAND_WEAPON_SWING } else { PROC_FLAG_MAIN_HAND_WEAPON_SWING };
        let original = (r.damage + r.absorb) as i32 + r.resist;
        ProcHit {
            proc_attacker: PROC_FLAG_DEAL_MELEE_SWING | hand,
            proc_victim: PROC_FLAG_TAKE_MELEE_SWING | if original > 0 { PROC_FLAG_TAKEN_ANY_DAMAGE } else { 0 },
            proc_ex: tw_game::swing::proc_ex(r) | if r.absorb != 0 { PROC_EX_ABSORB } else { 0 },
            amount: r.damage,
            original,
            att,
            spell: None,
            from_proc: false,
        }
    }
}

/** @brief One holder that passed `is_triggered`. */
struct Triggered {
    owner: ProcSide,
    other: Option<ProcSide>,
    serial: u64,
    flag: u32,
}

/** @brief `AURA_STATE_HEALTHLESS_20_PERCENT` as a field bit. */
const AURASTATE_HEALTHLESS_20: u32 = 1 << 1;
/** @brief `CF_MAGE_MAGE_ARMOR`. */
const CF_MAGE_MAGE_ARMOR: u32 = 28;
/** @brief `SPELLFAMILY_MAGE`. */
const SPELLFAMILY_MAGE: u32 = 3;
/** @brief `POWER_RAGE` in the power type byte. */
const POWER_RAGE_TYPE: u32 = 1;

/** @brief The world as the aura scripts of one proc see it. */
pub(super) struct WorldView<'a> {
    pub(super) w: &'a World,
    pub(super) owner: ProcSide,
    pub(super) other: Option<ProcSide>,
}

impl WorldView<'_> {
    /** @brief The unit a script names. */
    fn side(&self, unit: ProcUnit) -> Option<ProcSide> {
        match unit {
            ProcUnit::Owner => Some(self.owner),
            ProcUnit::Victim => self.other,
            ProcUnit::Unit(g) => self.w.side_of(g),
        }
    }

    /** @brief Position and orientation of a unit now. */
    fn pos(&self, side: ProcSide) -> Option<[f32; 4]> {
        match side {
            ProcSide::Player(a) => self.w.sessions.get(&a)?.player.as_ref().map(|p| p.movement.pos),
            ProcSide::Creature(i) => self.w.creatures.unit(i).map(|c| c.peek_position(self.w.world_ms())),
        }
    }

    /** @brief Health percent of a unit. */
    fn pct(&self, side: ProcSide) -> f32 {
        self.w.side_fields(side).map_or(0.0, |f| {
            let max = f.get(UNIT_FIELD_MAXHEALTH);
            if max == 0 { 0.0 } else { f.get(UNIT_FIELD_HEALTH) as f32 * 100.0 / max as f32 }
        })
    }

    /** @brief The combatant snapshot of a unit facing `level`. */
    fn combatant(&self, side: ProcSide, level: u32) -> Option<tw_game::melee::Combatant> {
        match side {
            ProcSide::Player(a) => self.w.sessions.get(&a)?.player.as_ref().map(|p| World::player_combatant(&self.w.game, p)),
            ProcSide::Creature(i) => self.w.creature_combatant(i, level),
        }
    }
}

impl ProcWorld for WorldView<'_> {
    fn has_aura(&self, unit: ProcUnit, spell: u32) -> bool {
        self.side(unit).and_then(|s| self.w.side_auras(s)).is_some_and(|ua| ua.holders.iter().any(|h| h.spell == spell))
    }

    fn victim_guid(&self) -> u64 {
        self.other.map_or(0, |o| self.w.side_guid(o))
    }

    fn power_cost(&self, spell: &tw_game::spell::SpellEntry) -> u32 {
        let ProcSide::Player(a) = self.owner else { return 0 };
        self.w.sessions.get(&a).and_then(|s| s.player.as_ref()).map_or(0, |p| World::spell_power_cost(&self.w.game, p, spell))
    }

    fn owner_power_type(&self) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| f.get(UNIT_FIELD_BYTES_0) >> 24)
    }

    fn owner_power(&self, power: u32) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| f.get(UNIT_FIELD_POWER1 + power as u16))
    }

    fn spell_simple_value(&self, spell: u32, eff: usize) -> i32 {
        self.w.game.spells.get(spell).map_or(0, |s| s.simple_value(eff))
    }

    fn owner_moving(&self) -> bool {
        match self.owner {
            ProcSide::Player(a) => self.w.player(a).is_some_and(|p| p.movement.flags & super::combat::MOVEFLAG_MASK_MOVING != 0),
            // Creature movement splines are not checked yet.
            ProcSide::Creature(_) => false,
        }
    }

    fn owner_stat(&self, stat: u32) -> f32 {
        self.w.side_fields(self.owner).map_or(0.0, |f| f.get(UNIT_FIELD_STAT0 + stat as u16) as f32)
    }

    fn owner_max_power(&self, power: u32) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| f.get(UNIT_FIELD_MAXPOWER1 + power as u16))
    }

    fn owner_create_mana(&self) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| f.get(UNIT_FIELD_BASE_MANA))
    }

    fn owner_create_health(&self) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| f.get(UNIT_FIELD_BASE_HEALTH))
    }

    fn current_spell(&self) -> Option<tw_game::scripts::spells::CurrentSpell> {
        let ProcSide::Player(a) = self.owner else { return None };
        let c = self.w.sessions.get(&a)?.player.as_ref()?.casting.current.as_ref()?;
        // Spell::m_absorbed is not tracked yet.
        Some(tw_game::scripts::spells::CurrentSpell { spell: c.spell, cast: c.serial, absorbed: 0 })
    }

    fn aura_stack(&self, unit: ProcUnit, spell: u32, eff: usize) -> Option<(u32, i32)> {
        let side = self.side(unit)?;
        let ua = self.w.side_auras(side)?;
        ua.holders.iter().filter(|h| h.spell == spell).find_map(|h| h.auras[eff].as_ref().map(|a| (h.stack, a.amount)))
    }

    fn game_time(&self) -> i64 {
        super::unix_now()
    }

    fn ms_time(&self) -> u32 {
        self.w.world_ms()
    }

    fn owner_state(&self, script: &'static str) -> [i64; 4] {
        let guid = self.w.side_guid(self.owner);
        self.w.proc_script_state.get(&(guid, script)).copied().unwrap_or_default()
    }

    fn unit_alive(&self, unit: ProcUnit) -> bool {
        self.side(unit).is_some_and(|s| self.w.side_alive(s))
    }

    fn unit_has_cooldown(&self, unit: ProcUnit, spell: u32) -> bool {
        self.side(unit).is_some_and(|s| self.w.side_has_cooldown(s, spell))
    }

    fn owner_is_player(&self) -> bool {
        matches!(self.owner, ProcSide::Player(_))
    }

    fn victim_alive(&self) -> bool {
        self.other.is_some_and(|o| self.w.side_alive(o))
    }

    fn owner_chance_mod(&self, spell: &tw_game::spell::SpellEntry, chance: f32) -> f32 {
        let mut v = chance;
        if let ProcSide::Player(a) = self.owner
            && let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref())
        {
            let g = &self.w.game;
            let ad = AuraData { spells: &g.spells, maps: &g.maps, rules: &g.rules };
            p.auras.apply_spell_mod_f32(&ad, spell, SPELLMOD_CHANCE_OF_SUCCESS, &mut v);
        }
        v
    }

    fn owner_guid(&self) -> u64 {
        self.w.side_guid(self.owner)
    }

    fn unit_auras(&self, unit: ProcUnit) -> Vec<tw_game::scripts::spells::AuraView> {
        let Some(ua) = self.side(unit).and_then(|s| self.w.side_auras(s)) else { return Vec::new() };
        let mut out = Vec::new();
        for h in &ua.holders {
            let s = self.w.game.spells.get(h.spell);
            for a in h.auras.iter().flatten() {
                out.push(tw_game::scripts::spells::AuraView {
                    eff: a.eff,
                    spell: h.spell,
                    family: s.map_or(0, |s| s.spell_family_name),
                    family_flags: s.map_or(0, |s| s.spell_family_flags),
                    icon: s.map_or(0, |s| s.spell_icon_id),
                    caster: h.caster,
                    aura_type: a.aura_type,
                    amount: a.amount,
                    misc: a.misc,
                    stack: h.stack,
                });
            }
        }
        out
    }

    fn owner_combo_points(&self) -> u32 {
        let ProcSide::Player(a) = self.owner else { return 0 };
        self.w.sessions.get(&a).and_then(|s| s.player.as_ref()).map_or(0, |p| u32::from(p.combat.combo_points))
    }

    fn owner_form(&self) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| (f.get(UNIT_FIELD_BYTES_1) >> 16) & 0xFF)
    }

    fn owner_spell_crit(&self, school: u32) -> f32 {
        let ProcSide::Player(a) = self.owner else { return 0.0 };
        let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref()) else { return 0.0 };
        tw_game::spell_damage::player_spell_crit(&World::player_combatant(&self.w.game, p), p.class, school)
    }

    fn lowest_hp_friend(&self, radius: f32) -> Option<u64> {
        // MostHPMissingInRangeCheck over players only (creatures do not take this path yet): alive, not hostile,
        // in range, more than 1 health missing; the most missing wins, the first found on a tie.
        let me = self.pos(self.owner)?;
        let my_faction = self.w.side_fields(self.owner)?.get(UNIT_FIELD_FACTIONTEMPLATE);
        let mut best: Option<(u32, u64)> = None;
        for s in self.w.sessions.values() {
            let Some(p) = s.player.as_ref() else { continue };
            let (hp, max) = (p.fields.get(UNIT_FIELD_HEALTH), p.fields.get(UNIT_FIELD_MAXHEALTH));
            let q = p.movement.pos;
            let d = ((q[0] - me[0]).powi(2) + (q[1] - me[1]).powi(2) + (q[2] - me[2]).powi(2)).sqrt();
            let faction = p.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
            if hp == 0 || d > radius || self.w.factions_hostile(my_faction, faction) || max - hp <= 1 {
                continue;
            }
            if best.is_none_or(|b| max - hp > b.0) {
                best = Some((max - hp, p.guid));
            }
        }
        best.map(|b| b.1)
    }

    fn spell_duration(&self, spell: &tw_game::spell::SpellEntry) -> i32 {
        // CalculateDuration with the owner as caster: combo points (players), then SPELLMOD_DURATION.
        let game = &self.w.game;
        let mut duration = game.rules.duration(spell);
        if duration == -1 {
            return duration;
        }
        let max = game.rules.max_duration(spell);
        if let ProcSide::Player(a) = self.owner
            && let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref())
        {
            if duration != max {
                duration += (max - duration) * i32::from(p.combat.combo_points) / 5;
            }
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            p.auras.apply_spell_mod_i32(&ad, spell, tw_game::defines::spellmod::SPELLMOD_DURATION, &mut duration);
            duration = duration.max(0);
        }
        duration
    }

    fn unit_exists(&self, unit: ProcUnit) -> bool {
        self.side(unit).is_some()
    }

    fn victim_is_player(&self) -> bool {
        matches!(self.other, Some(ProcSide::Player(_)))
    }

    fn owner_cooldown_spells(&self) -> Vec<u32> {
        let ProcSide::Player(a) = self.owner else { return Vec::new() };
        let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref()) else { return Vec::new() };
        let mut v: Vec<u32> = p.casting.cooldowns.keys().copied().collect();
        v.sort_unstable();
        v
    }

    fn owner_mainhand(&self) -> Option<(u32, bool)> {
        let ProcSide::Player(a) = self.owner else { return None };
        let w = self.w.sessions.get(&a)?.player.as_ref()?.stats.weapons[0]?;
        // Item::isOneHandedWeapon: axe, mace, sword, exotic, fist, dagger.
        Some((w.delay, w.class == 2 && matches!(w.subclass, 0 | 4 | 7 | 11 | 13 | 15)))
    }

    fn owner_spell_mod(&self, spell: &tw_game::spell::SpellEntry, op: u32, value: f32) -> f32 {
        let ProcSide::Player(a) = self.owner else { return value };
        let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref()) else { return value };
        let game = &self.w.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let mut v = value;
        p.auras.apply_spell_mod_f32(&ad, spell, op, &mut v);
        v
    }

    fn owner_spell_power(&self, school_mask: u32) -> i32 {
        let ProcSide::Player(a) = self.owner else { return 0 };
        let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref()) else { return 0 };
        tw_game::spell_damage::base_damage_done(&World::player_combatant(&self.w.game, p), &self.w.game.spells, school_mask)
    }

    fn owner_holder(&self, spell: u32) -> Option<tw_game::scripts::spells::HolderView> {
        let h = self.w.side_auras(self.owner)?.holders.iter().find(|h| h.spell == spell)?;
        let proc_charges = self.w.game.spells.get(spell).map_or(0, |s| s.proc_charges);
        Some(tw_game::scripts::spells::HolderView { charges: h.charges, caster: h.caster, proc_charges })
    }

    fn owner_spell_mod_int(&self, spell: u32, op: u32, value: i32) -> i32 {
        let ProcSide::Player(a) = self.owner else { return value };
        let Some(spell) = self.w.game.spells.get(spell) else { return value };
        let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref()) else { return value };
        let game = &self.w.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let mut v = value;
        p.auras.apply_spell_mod_i32(&ad, spell, op, &mut v);
        v
    }

    fn victim_attackable(&self) -> bool {
        // IsValidAttackTarget reduced to what the world knows: a living victim of a hostile faction.
        let Some(v) = self.other else { return false };
        let (Some(a), Some(b)) = (self.w.side_fields(self.owner), self.w.side_fields(v)) else { return false };
        self.w.side_alive(v) && self.w.factions_hostile(a.get(UNIT_FIELD_FACTIONTEMPLATE), b.get(UNIT_FIELD_FACTIONTEMPLATE))
    }

    fn is_positive(&self, spell: &tw_game::spell::SpellEntry) -> bool {
        spell.is_positive_spell(&self.w.game.spells)
    }

    fn owner_weapon_enchant(&self, _: bool) -> u32 {
        // Temporary enchantments (Rockbiter) come with M6 items.
        0
    }

    fn owner_offhand_shield(&self) -> bool {
        let ProcSide::Player(a) = self.owner else { return false };
        self.w.sessions.get(&a).and_then(|s| s.player.as_ref()).and_then(|p| p.stats.offhand_item).is_some_and(|i| i.class == 4 && i.subclass == 6)
    }

    fn owner_health(&self) -> u32 {
        self.w.side_fields(self.owner).map_or(0, |f| f.get(UNIT_FIELD_HEALTH))
    }

    fn owner_absorb_resist(&self, _: ProcUnit, _: &tw_game::spell::SpellEntry, _: u32) -> (u32, i32) {
        // Absorb auras and resist rolls for damage outside a spell hit come with S9.
        (0, 0)
    }

    fn unit_has_spell(&self, unit: ProcUnit, spell: u32) -> bool {
        match self.side(unit) {
            Some(ProcSide::Player(_)) => self.side(unit).and_then(|s| self.w.side_auras(s)).is_some_and(|ua| ua.known_spells.contains(&spell)),
            _ => false,
        }
    }

    fn victim_power_type(&self) -> u32 {
        self.other.and_then(|o| self.w.side_fields(o)).map_or(0, |f| f.get(UNIT_FIELD_BYTES_0) >> 24)
    }

    fn victim_class(&self) -> u32 {
        self.other.and_then(|o| self.w.side_fields(o)).map_or(0, |f| (f.get(UNIT_FIELD_BYTES_0) >> 8) & 0xff)
    }

    fn owner_extra_attacks_locked(&self) -> bool {
        // Extra attacks are not modelled yet, so they are never locked.
        false
    }

    fn owner_demon(&self) -> Option<u64> {
        // No pets or charms in the world yet.
        None
    }

    fn unit_within(&self, unit: ProcUnit, dist: f32) -> bool {
        // Bounding radii are left out: a yard at 100 yards does not matter here.
        let (Some(a), Some(b)) = (self.pos(self.owner), self.side(unit).and_then(|s| self.pos(s))) else { return false };
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() <= dist
    }

    fn owner_base_power_cost(&self, spell: &tw_game::spell::SpellEntry) -> u32 {
        let ProcSide::Player(a) = self.owner else { return 0 };
        let Some(p) = self.w.sessions.get(&a).and_then(|s| s.player.as_ref()) else { return 0 };
        let f = &p.fields;
        let skill = self.w.game.maps.skill_line_of_spell(spell.id).map(|sk| p.stats.skill_value(sk));
        let rank = tw_game::cast::spell_rank(spell, true, f.get(UNIT_FIELD_LEVEL), skill) as i32;
        let mut cost = (spell.mana_cost as i32).wrapping_add((spell.mana_cost_per_level as i32).wrapping_mul(rank / 5 - spell.base_level as i32));
        if spell.mana_cost_percentage != 0 {
            let pct = spell.mana_cost_percentage;
            cost = cost.wrapping_add(match spell.power_type {
                0xFFFF_FFFE => (pct.wrapping_mul(f.get(UNIT_FIELD_BASE_HEALTH)) / 100) as i32,
                0 => (pct.wrapping_mul(f.get(UNIT_FIELD_BASE_MANA)) / 100) as i32,
                1..=4 => (pct.wrapping_mul(f.get(UNIT_FIELD_MAXPOWER1 + spell.power_type as u16)) / 100) as i32,
                _ => return 0,
            });
        }
        cost.max(0) as u32
    }

    fn victim_creature_immune_mask(&self) -> Option<u32> {
        let Some(ProcSide::Creature(i)) = self.other else { return None };
        let c = self.w.creatures.unit(i)?;
        self.w.creatures.data().template(c.entry).map(|t| t.mechanic_immune_mask)
    }

    fn owner_agility(&self) -> f32 {
        self.w.side_fields(self.owner).map_or(0.0, |f| f32::from_bits(f.get(UNIT_FIELD_STAT0 + 1)))
    }

    fn owner_faces_victim(&self) -> bool {
        let (Some(me), Some(o)) = (self.pos(self.owner), self.other.and_then(|o| self.pos(o))) else { return false };
        !super::combat::behind(me, [o[0], o[1], o[2]])
    }

    fn owner_can_react(&self) -> bool {
        use tw_game::defines::aura::{SPELL_AURA_FEIGN_DEATH, SPELL_AURA_MOD_CONFUSE, SPELL_AURA_MOD_FEAR, SPELL_AURA_MOD_STUN};
        // UNIT_STAT_CAN_NOT_REACT: stunned, feigning death, confused or fleeing.
        !self.w.side_auras(self.owner).is_some_and(|ua| {
            ua.holders
                .iter()
                .flat_map(|h| h.auras.iter().flatten())
                .any(|a| matches!(a.aura_type, SPELL_AURA_MOD_STUN | SPELL_AURA_FEIGN_DEATH | SPELL_AURA_MOD_FEAR | SPELL_AURA_MOD_CONFUSE))
        })
    }

    fn victim_health_pct(&self) -> f32 {
        self.other.map_or(0.0, |o| self.pct(o))
    }

    fn random_enemy_near_owner(&self, radius: f32, rng: &mut tw_common::rng::MtRand) -> Option<u64> {
        let ProcSide::Player(a) = self.owner else { return None };
        let p = self.w.sessions.get(&a)?.player.as_ref()?;
        let me = p.movement.pos;
        let my_faction = p.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
        let except = match self.other {
            Some(ProcSide::Creature(i)) => Some(tw_world::creature::CreatureData::full_guid(self.w.creatures.spawn(i))),
            _ => None,
        };
        let ms = self.w.world_ms();
        let targets: Vec<u64> = p
            .visible
            .iter()
            .copied()
            .filter(|&g| Some(g) != except)
            .filter(|&g| {
                let Some(i) = self.w.creatures.index_of(g) else { return false };
                let Some(c) = self.w.creatures.unit(i) else { return false };
                if c.died_at.is_some() {
                    return false;
                }
                let q = c.peek_position(ms);
                let d = ((q[0] - me[0]).powi(2) + (q[1] - me[1]).powi(2) + (q[2] - me[2]).powi(2)).sqrt();
                let faction = c.fields.get(UNIT_FIELD_FACTIONTEMPLATE);
                d - f32::from_bits(c.fields.get(UNIT_FIELD_BOUNDINGRADIUS)) <= radius
                    && (self.w.factions_hostile(faction, my_faction) || self.w.factions_hostile(my_faction, faction))
            })
            .collect();
        if targets.is_empty() {
            return None;
        }
        Some(targets[rng.urand(0, targets.len() as u32 - 1) as usize])
    }

    fn health_pct(&self, guid: u64) -> f32 {
        self.w.side_of(guid).map_or(0.0, |s| self.pct(s))
    }

    fn armor_reduced_100(&self, guid: Option<u64>) -> u32 {
        let unit = match guid {
            Some(g) => self.w.side_of(g),
            None => self.other,
        };
        let Some(unit) = unit else { return 100 };
        let level = self.w.side_fields(unit).map_or(1, |f| f.get(UNIT_FIELD_LEVEL));
        let Some(a) = self.combatant(self.owner, level) else { return 100 };
        let Some(v) = self.combatant(unit, a.level) else { return 100 };
        tw_game::melee::armor_reduced(&a, &v, 100)
    }
}

/** @brief `TWRS_TRACE_PROCS=1`: log every proc that fires. */
pub(super) fn trace_procs() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TWRS_TRACE_PROCS").is_some())
}

impl World {
    /** @brief The unit's auras, if it has any. */
    pub(super) fn side_auras(&self, side: ProcSide) -> Option<&UnitAuras> {
        match side {
            ProcSide::Player(a) => self.sessions.get(&a)?.player.as_ref().map(|p| &p.auras),
            ProcSide::Creature(i) => self.creatures.unit(i)?.auras.as_ref(),
        }
    }

    /** @brief The unit's auras for a change. */
    pub(super) fn side_auras_mut(&mut self, side: ProcSide) -> Option<&mut UnitAuras> {
        match side {
            ProcSide::Player(a) => self.sessions.get_mut(&a)?.player.as_mut().map(|p| &mut p.auras),
            ProcSide::Creature(i) => self.creatures.unit_mut(i)?.auras.as_mut(),
        }
    }

    /** @brief The unit's GUID (0 if gone). */
    pub(super) fn side_guid(&self, side: ProcSide) -> u64 {
        match side {
            ProcSide::Player(a) => self.sessions.get(&a).and_then(|s| s.player.as_ref()).map_or(0, |p| p.guid),
            ProcSide::Creature(i) => tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i)),
        }
    }

    /** @brief The unit with this GUID: a player in the world or a spawned creature. */
    pub(super) fn side_of(&self, guid: u64) -> Option<ProcSide> {
        if let Some(i) = self.creatures.index_of(guid) {
            return Some(ProcSide::Creature(i));
        }
        self.sessions.iter().find(|(_, s)| s.player.as_ref().is_some_and(|p| p.guid == guid)).map(|(&a, _)| ProcSide::Player(a))
    }

    /** @brief The unit's fields. */
    fn side_fields(&self, side: ProcSide) -> Option<&tw_kernel::fields::Fields> {
        match side {
            ProcSide::Player(a) => self.sessions.get(&a)?.player.as_ref().map(|p| &p.fields),
            ProcSide::Creature(i) => self.creatures.unit(i).map(|c| &c.fields),
        }
    }

    /** @brief Alive (`IsAlive`). */
    fn side_alive(&self, side: ProcSide) -> bool {
        match side {
            ProcSide::Player(a) => self.sessions.get(&a).and_then(|s| s.player.as_ref()).is_some_and(|p| !p.combat.dead),
            ProcSide::Creature(i) => self.creatures.unit(i).is_some_and(|c| c.died_at.is_none()),
        }
    }

    /** @brief `HasSpellCooldown` for proc cooldowns. */
    fn side_has_cooldown(&self, side: ProcSide, spell: u32) -> bool {
        let now = unix_now();
        match side {
            ProcSide::Player(a) => {
                self.sessions.get(&a).and_then(|s| s.player.as_ref()).is_some_and(|p| p.casting.cooldowns.get(&spell).is_some_and(|c| c.0 > now))
            }
            ProcSide::Creature(i) => self.creature_proc_cooldowns.get(&(i, spell)).is_some_and(|&t| t > now),
        }
    }

    /** @brief `AddSpellCooldown(spell, 0, now + seconds)`. */
    fn side_add_cooldown(&mut self, side: ProcSide, spell: u32, seconds: u32) {
        let end = unix_now() + i64::from(seconds);
        match side {
            ProcSide::Player(a) => {
                if let Some(p) = self.player_mut(a) {
                    p.casting.cooldowns.insert(spell, (end, 0, 0));
                }
            }
            ProcSide::Creature(i) => {
                self.creature_proc_cooldowns.insert((i, spell), end);
            }
        }
    }

    /** @brief `WorldObject::ProcDamageAndSpell` of a unit attacker. */
    pub(super) fn proc_damage_and_spell(&mut self, attacker: ProcSide, victim: Option<ProcSide>, hit: ProcHit) {
        let mut list = Vec::new();
        if hit.proc_attacker != 0 {
            self.proc_for(attacker, victim, false, hit.proc_attacker, hit.proc_ex, &hit, &mut list);
        }
        if let Some(v) = victim
            && self.side_alive(v)
            && hit.proc_victim != 0
        {
            // A sitting victim of white hits procs no crit charges.
            let standing = self.side_fields(v).is_some_and(|f| f.get(UNIT_FIELD_BYTES_1) & 0xFF == 0);
            let ex = if hit.spell.is_none() && !standing { hit.proc_ex & !PROC_EX_CRITICAL_HIT } else { hit.proc_ex };
            self.proc_for(v, Some(attacker), true, hit.proc_victim, ex, &hit, &mut list);
        }
        self.handle_triggers(&hit, list);
    }

    /** @brief `Unit::ProcDamageAndSpellFor` (aura part): the owner's holders the event triggers. */
    #[allow(clippy::too_many_arguments)]
    fn proc_for(&mut self, owner: ProcSide, other: Option<ProcSide>, is_victim: bool, flag: u32, ex: u32, hit: &ProcHit, out: &mut Vec<Triggered>) {
        let mut rng = std::mem::replace(&mut self.rng, tw_common::rng::MtRand::from_seed(0));
        let mut states = Vec::new();
        let failed = self.proc_checks(owner, other, is_victim, flag, ex, hit, &mut rng, out, &mut states);
        self.rng = rng;
        for (spell, seconds) in failed {
            self.side_add_cooldown(owner, spell, seconds);
        }
        if let Some(ua) = self.side_auras_mut(owner) {
            for (serial, state) in states {
                if let Some(h) = ua.holders.iter_mut().find(|h| h.serial == serial) {
                    h.script_state = state;
                }
            }
        }
    }

    /** @brief The checks of `proc_for`; returns the cooldowns of failed rolls (`PROC_COOLDOWN_ON_FAILURE`) and
     * collects the aura scripts' new holder states. */
    #[allow(clippy::too_many_arguments)]
    fn proc_checks(
        &self,
        owner: ProcSide,
        other: Option<ProcSide>,
        is_victim: bool,
        flag: u32,
        ex: u32,
        hit: &ProcHit,
        rng: &mut tw_common::rng::MtRand,
        out: &mut Vec<Triggered>,
        states: &mut Vec<(u64, u64)>,
    ) -> Vec<(u32, u32)> {
        let mut failed = Vec::new();
        let Some(ua) = self.side_auras(owner) else { return failed };
        let mut holders: Vec<&tw_game::aura::Holder> = ua.holders.iter().collect();
        // The holder map is ordered by spell id.
        holders.sort_by_key(|h| h.spell);
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let owner_info = self.proc_owner(owner, other, hit.att);
        for h in holders {
            if hit.spell == Some(h.spell) {
                continue;
            }
            let Some(s) = game.spells.get(h.spell) else { continue };
            if s.attributes_ex2 & SPELL_ATTR_EX2_PROC_COOLDOWN_ON_FAILURE != 0 && self.side_has_cooldown(owner, h.spell) {
                continue;
            }
            // Spell mods with charges are used up by the spells they modify.
            if h.auras.iter().flatten().any(|a| a.spell_mod.as_ref().is_some_and(|m| m.charges > 0)) {
                continue;
            }
            let chance_mod = |v: &mut f32| ua.apply_spell_mod_f32(&ad, s, SPELLMOD_CHANCE_OF_SUCCESS, v);
            let o = ProcOwner { chance_mod: ua.is_player.then_some(&chance_mod as &dyn Fn(&mut f32)), ..owner_info };
            let q = ProcQuery {
                aura_spell: s,
                aura_on_caster: h.caster == ua.guid,
                proc_spell: hit.spell.and_then(|id| game.spells.get(id)),
                proc_flag: flag,
                proc_extra: ex,
                is_victim,
                triggered_by_aura_or_item: hit.from_proc,
                att: hit.att,
            };
            let view = WorldView { w: self, owner, other };
            let (check, state) = proc_event::is_triggered_scripted(&game.procs, &o, &q, h.script_state, &game.maps, &view, rng);
            if let Some(state) = state {
                states.push((h.serial, state));
            }
            match check {
                TriggerCheck::Ok => out.push(Triggered { owner, other, serial: h.serial, flag }),
                TriggerCheck::RollFailed => {
                    let cooldown = game.procs.get(h.spell).map_or(0, |e| e.cooldown);
                    if s.attributes_ex2 & SPELL_ATTR_EX2_PROC_COOLDOWN_ON_FAILURE != 0 && cooldown != 0 {
                        failed.push((h.spell, cooldown));
                    }
                }
                TriggerCheck::Failed => {}
            }
        }
        failed
    }

    /** @brief What `IsTriggeredAtSpellProcEvent` asks of the owner (without the chance mod). */
    fn proc_owner(&self, owner: ProcSide, other: Option<ProcSide>, att: usize) -> ProcOwner<'static> {
        let fields = self.side_fields(owner);
        let attack_time = fields.map_or(2000, |f| f32::from_bits(f.get(UNIT_FIELD_BASEATTACKTIME + att.min(1) as u16)) as u32);
        let mut o = ProcOwner {
            is_player: false,
            extra_attacks: false,
            attack_time,
            weapon: None,
            can_use_weapon: false,
            shield: None,
            outdoors: true,
            honor_or_xp_target: false,
            chance_mod: None,
        };
        if let ProcSide::Player(a) = owner
            && let Some(p) = self.sessions.get(&a).and_then(|s| s.player.as_ref())
        {
            let item = |i: Option<tw_game::stats::EquippedItem>| i.map(|w| (w.class as i32, w.subclass, w.broken));
            o.is_player = true;
            o.weapon = item(p.stats.weapons[att.min(2)]);
            o.can_use_weapon = p.stats.can_use_weapon(&Fs(&p.fields), att.min(2));
            o.shield = item(p.stats.offhand_item);
            let level = p.fields.get(UNIT_FIELD_LEVEL);
            o.honor_or_xp_target = match other {
                Some(ProcSide::Creature(i)) => self.creatures.unit(i).is_some_and(|c| c.fields.get(UNIT_FIELD_LEVEL) > tw_game::xp::gray_level(level)),
                Some(ProcSide::Player(_)) => true,
                None => false,
            };
        }
        o
    }

    /** @brief `Unit::HandleTriggers`: handlers of every triggered holder, charges, removal of spent holders. */
    fn handle_triggers(&mut self, hit: &ProcHit, list: Vec<Triggered>) {
        let mut removed: Vec<(u32, ProcSide)> = Vec::new();
        let mut touched: Vec<ProcSide> = Vec::new();
        for t in list {
            let mut rng = std::mem::replace(&mut self.rng, tw_common::rng::MtRand::from_seed(0));
            let result = self.run_holder(&t, hit, &mut rng);
            self.rng = rng;
            let Some((spell, out)) = result else { continue };
            if trace_procs() {
                eprintln!("mangosd-rs: proc {spell} of {:?} (flag {:#x}, ex {:#x}): {:?}, charge {}", t.owner, t.flag, hit.proc_ex, out.actions, out.drop_charge);
            }
            for a in &out.actions {
                if let ProcAction::HolderState { state } = *a {
                    if let Some(h) = self.side_auras_mut(t.owner).and_then(|ua| ua.holders.iter_mut().find(|h| h.serial == t.serial)) {
                        h.script_state = state;
                    }
                    continue;
                }
                self.apply_proc_action(t.owner, t.other, a);
            }
            if out.drop_charge && self.side_auras_mut(t.owner).is_some_and(|ua| ua.drop_charge(t.serial)) {
                removed.push((spell, t.owner));
            }
            touched.push(t.owner);
        }
        removed.sort_by_key(|&(spell, _)| spell);
        removed.dedup();
        for (spell, side) in removed {
            self.with_auras(side, |ua, ad| ua.remove_spell(ad, spell));
        }
        touched.dedup();
        for side in touched {
            self.sync_side_auras(side);
        }
    }

    /** @brief The handlers of one triggered holder (still there): its spell and outcome. */
    fn run_holder(&self, t: &Triggered, hit: &ProcHit, rng: &mut tw_common::rng::MtRand) -> Option<(u32, proc_handler::HolderOutcome)> {
        let ua = self.side_auras(t.owner)?;
        let h = ua.holders.iter().find(|h| h.serial == t.serial)?;
        let game = &self.game;
        let s = game.spells.get(h.spell)?;
        let event = game.procs.get(h.spell);
        let mut cooldown = event.map_or(0, |e| e.cooldown) as i32;
        if cooldown != 0 && ua.is_player {
            let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
            ua.apply_spell_mod_i32(&ad, s, SPELLMOD_PROC_COOLDOWN, &mut cooldown);
        }
        let holder = ProcHolder {
            spell: s,
            caster: h.caster,
            cast_item: h.cast_item,
            charges: h.charges,
            auras: std::array::from_fn(|i| h.auras[i].as_ref().map(|a| ProcAura { aura_type: a.aura_type, amount: a.amount, misc: a.misc })),
            event,
            script_state: h.script_state,
        };
        let has_cooldown = |id: u32| self.side_has_cooldown(t.owner, id);
        let view = WorldView { w: self, owner: t.owner, other: t.other };
        let proc_spell = hit.spell.and_then(|id| game.spells.get(id));
        let ctx = ProcContext {
            proc_spell,
            proc_cast_time: proc_spell.map_or(0, |p| Self::spell_timing(game, p).cast),
            proc_flag: t.flag,
            proc_extra: hit.proc_ex,
            amount: hit.amount,
            original_amount: hit.original,
            ..self.proc_context_units(t.owner, t.other, &has_cooldown, &view)
        };
        Some((s.id, proc_handler::handle_holder(&ctx, &holder, cooldown.max(0) as u32, rng)))
    }

    /** @brief The unit part of the handler context (the event part is filled by the caller). */
    fn proc_context_units<'a>(
        &'a self,
        owner: ProcSide,
        other: Option<ProcSide>,
        has_cooldown: &'a dyn Fn(u32) -> bool,
        world: &'a dyn ProcWorld,
    ) -> ProcContext<'a> {
        let f = self.side_fields(owner);
        let ua = self.side_auras(owner);
        let mage_armor = ua.is_some_and(|ua| {
            ua.holders.iter().any(|h| {
                h.auras.iter().flatten().any(|a| a.aura_type == SPELL_AURA_MOD_MANA_REGEN_INTERRUPT)
                    && self.game.spells.get(h.spell).is_some_and(|s| s.spell_family_name == SPELLFAMILY_MAGE && s.spell_family_flags & (1 << CF_MAGE_MAGE_ARMOR) != 0)
            })
        });
        let other_fields = other.and_then(|o| self.side_fields(o));
        ProcContext {
            spells: &self.game.spells,
            rules: &self.game.rules,
            proc_spell: None,
            proc_cast_time: 0,
            proc_flag: 0,
            proc_extra: 0,
            amount: 0,
            original_amount: 0,
            owner_is_player: matches!(owner, ProcSide::Player(_)),
            owner_is_creature: matches!(owner, ProcSide::Creature(_)),
            owner_alive: self.side_alive(owner),
            owner_level: f.map_or(1, |f| f.get(UNIT_FIELD_LEVEL)),
            owner_uses_rage: f.is_some_and(|f| (f.get(UNIT_FIELD_BYTES_0) >> 24) == POWER_RAGE_TYPE),
            owner_max_health: f.map_or(0, |f| f.get(UNIT_FIELD_MAXHEALTH)),
            owner_has_mage_armor: mage_armor,
            owner_casting: match owner {
                ProcSide::Player(a) => self.sessions.get(&a).and_then(|s| s.player.as_ref()).is_some_and(|p| p.casting.current.is_some()),
                ProcSide::Creature(_) => false,
            },
            victim_exists: other.is_some(),
            victim_alive: other.is_some_and(|o| self.side_alive(o)),
            victim_is_owner: other == Some(owner),
            target_healthless_20: other_fields.is_some_and(|f| f.get(UNIT_FIELD_AURASTATE) & AURASTATE_HEALTHLESS_20 != 0),
            has_cooldown,
            world,
        }
    }

    /** @brief Runs `f` on the unit's auras with the aura data (split borrow of the world). */
    pub(super) fn with_auras(&mut self, side: ProcSide, f: impl FnOnce(&mut UnitAuras, &AuraData)) {
        let game = &self.game;
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        let ua = match side {
            ProcSide::Player(a) => self.sessions.get_mut(&a).and_then(|s| s.player.as_mut()).map(|p| &mut p.auras),
            ProcSide::Creature(i) => self.creatures.unit_mut(i).and_then(|c| c.auras.as_mut()),
        };
        if let Some(ua) = ua {
            f(ua, &ad);
        }
    }

    /** @brief Fields, stats and slots of the unit after its auras changed. */
    pub(super) fn sync_side_auras(&mut self, side: ProcSide) {
        match side {
            ProcSide::Player(a) => {
                let game = &self.game;
                let Some(p) = self.sessions.get_mut(&a).and_then(|s| s.player.as_mut()) else { return };
                tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
                p.auras.packets.clear();
            }
            ProcSide::Creature(i) => {
                let Some(c) = self.creatures.unit_mut(i) else { return };
                let Some(mut ua) = c.auras.take() else { return };
                ua.events.clear();
                ua.packets.clear();
                creature_aura_fields(&mut c.fields, &ua);
                c.auras = Some(ua);
                self.pending_values.insert(i);
                self.recalc_creature_stats(i);
            }
        }
    }

    /** @brief Runs `OnBeforeApply` / `OnAfterApply` of the scripted auras changed since the last call, on players
     * and creatures, and applies their intents (which may change more auras: a few rounds). */
    pub(super) fn run_aura_scripts(&mut self) {
        for _ in 0..8 {
            let mut sides: Vec<ProcSide> = self
                .sessions
                .iter()
                .filter(|(_, s)| s.player.as_ref().is_some_and(|p| !p.auras.script_events.is_empty()))
                .map(|(&a, _)| ProcSide::Player(a))
                .collect();
            sides.extend(
                self.creatures
                    .active()
                    .into_iter()
                    .filter(|&i| self.creatures.unit(i).and_then(|c| c.auras.as_ref()).is_some_and(|ua| !ua.script_events.is_empty()))
                    .map(ProcSide::Creature),
            );
            if sides.is_empty() {
                return;
            }
            for side in sides {
                let Some(events) = self.side_auras_mut(side).map(|ua| std::mem::take(&mut ua.script_events)) else { continue };
                let mut actions = Vec::new();
                {
                    let view = WorldView { w: self, owner: side, other: None };
                    for ev in &events {
                        let Some(spell) = self.game.spells.get(ev.spell) else { continue };
                        let hk = tw_game::scripts::spells::AuraHook {
                            spell,
                            eff: ev.aura.eff,
                            apply: ev.apply,
                            remove_mode: ev.remove_mode,
                            caster: ev.caster,
                            stack: ev.stack,
                            duration: ev.duration,
                            aura_type: ev.aura.aura_type,
                            amount: ev.aura.amount,
                            misc: ev.aura.misc,
                            period: ev.aura.periodic,
                            script_state: ev.script_state,
                            tick: 0,
                            initial_absorb: ev.aura.initial_absorb,
                        };
                        let before = actions.len();
                        tw_game::scripts::spells::on_after_apply(&hk, &view, &mut actions);
                        if trace_procs() {
                            eprintln!(
                                "aura script {} spell {} eff {} apply {} mode {} -> {:?}",
                                spell.script_name, ev.spell, ev.aura.eff, ev.apply, ev.remove_mode, &actions[before..]
                            );
                        }
                    }
                }
                for a in &actions {
                    self.apply_proc_action(side, None, a);
                }
                if trace_procs() && !actions.is_empty() {
                    let spells: Vec<u32> = self.side_auras(side).map_or(Vec::new(), |ua| ua.holders.iter().map(|h| h.spell).collect());
                    eprintln!("aura script intents applied, holders now {spells:?}");
                }
            }
        }
    }

    /** @brief One handler action in the world. */
    pub(super) fn apply_proc_action(&mut self, owner: ProcSide, other: Option<ProcSide>, a: &ProcAction) {
        let unit = |u: ProcUnit| match u {
            ProcUnit::Owner => Some(owner),
            ProcUnit::Victim => other,
            ProcUnit::Unit(g) => self.side_of(g),
        };
        match *a {
            ProcAction::Cast { caster, target, spell, cast_item, .. } => self.proc_cast(unit(caster), unit(target), spell, [None; 3], cast_item),
            ProcAction::CastCustom { caster, target, spell, bp, cast_item, .. } => self.proc_cast(unit(caster), unit(target), spell, bp, cast_item),
            ProcAction::TriggerDamage { spell, eff } => {
                if let (ProcSide::Player(account), Some(ProcSide::Creature(i))) = (owner, other) {
                    let Some(s) = self.game.spells.get(spell).cloned() else { return };
                    let Some(guid) = self.creatures.unit(i).map(|_| tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i))) else { return };
                    let Some((_, miss)) = self.roll_spell_target(account, &s, guid) else { return };
                    let hit = spell::PendingHit { due_ms: 0, account, spell, target: guid, crit: false, miss, bp: [None; 3], trigger_eff: Some(eff), from_proc: true };
                    self.apply_spell_hit(&hit);
                } else {
                    self.report_proc(spell, "triggered damage needs a creature caster or a player target (S9)");
                }
            }
            ProcAction::SpellDamage { spell, .. } => {
                self.report_proc(spell, "script damage from an aura caster needs creature spell damage (S9)");
            }
            ProcAction::RemoveAuras { unit: u, spell, caster, mode } => {
                let Some(side) = unit(u) else { return };
                self.with_auras(side, |ua, ad| {
                    match caster {
                        None => ua.remove_spell_by(ad, spell, mode),
                        Some(c) => ua.remove_spell_by_caster(ad, spell, c),
                    }
                    // Deliberate deviation: C++ passives stack with themselves, so Shadowmeld's 21009 lands next
                    // to the learned 21009 and RemoveAurasDueToSpell takes both; the learned one stays lost until
                    // relog. Put a learned passive back once a script removal leaves no holder of it.
                    let passive = ad.spells.get(spell).is_some_and(|s| s.attributes & tw_game::defines::attr::SPELL_ATTR_PASSIVE != 0);
                    if passive && ua.known_spells.binary_search(&spell).is_ok() && !ua.holders.iter().any(|h| h.spell == spell) {
                        ua.cast_self(ad, spell, 0);
                    }
                });
            }
            ProcAction::RemoveAuraType { unit: u, aura_type } => {
                let Some(side) = unit(u) else { return };
                self.with_auras(side, |ua, ad| {
                    let serials: Vec<u64> =
                        ua.holders.iter().filter(|h| h.auras.iter().flatten().any(|a| a.aura_type == aura_type)).map(|h| h.serial).collect();
                    for serial in serials {
                        ua.remove_holder(ad, serial);
                    }
                });
            }
            ProcAction::DealHeal { caster, target, spell, amount } => {
                let caster_guid = unit(caster).map_or(0, |c| self.side_guid(c));
                if let Some(ProcSide::Player(account)) = unit(target)
                    && let Some(p) = self.player_mut(account)
                    && !p.combat.dead
                {
                    let (cur, max) = (p.fields.get(UNIT_FIELD_HEALTH), p.fields.get(UNIT_FIELD_MAXHEALTH));
                    p.fields.set(UNIT_FIELD_HEALTH, cur.saturating_add(amount).min(max));
                    let guid = p.guid;
                    self.send_to_viewers(guid, &Packet::new(op::SMSG_SPELLHEALLOG, tw_game::spell_damage::heal_log(guid, caster_guid, spell, amount, false)));
                } else {
                    self.report_proc(spell, "script heals on creatures are not applied yet");
                }
            }
            ProcAction::RemoveSpell { spell } => {
                self.with_auras(owner, |ua, ad| ua.remove_spell(ad, spell));
            }
            ProcAction::RemoveByCasterSpell { spell, caster } => {
                self.with_auras(owner, |ua, ad| ua.remove_spell_by_caster(ad, spell, caster));
            }
            ProcAction::RemoveFromStack { spell } => {
                self.with_auras(owner, |ua, ad| ua.remove_from_stack(ad, spell));
            }
            ProcAction::RewardRage { amount } => {
                if let ProcSide::Player(account) = owner {
                    self.reward_rage(account, amount, false);
                }
            }
            ProcAction::Cooldown { spell, seconds } => self.side_add_cooldown(owner, spell, seconds),
            ProcAction::AddToCurrentSpell { spell } => self.report_proc(spell, "combo points after the finisher are not ported"),
            ProcAction::UnitCooldown { unit: u, spell, seconds } => {
                if let Some(side) = unit(u) {
                    self.side_add_cooldown(side, spell, seconds);
                }
            }
            ProcAction::RefreshAura { target, spell, caster } => {
                if let Some(side) = unit(target) {
                    self.with_auras(side, |ua, _| {
                        if let Some(h) = ua.holders.iter_mut().find(|h| h.spell == spell && h.caster == caster) {
                            h.duration = h.max_duration;
                        }
                    });
                    self.sync_side_auras(side);
                }
            }
            ProcAction::ClearCooldown { spell } => {
                if let ProcSide::Player(account) = owner
                    && let Some(p) = self.player_mut(account)
                    && p.casting.cooldowns.remove(&spell).is_some()
                {
                    let mut b = spell.to_le_bytes().to_vec();
                    b.extend_from_slice(&p.guid.to_le_bytes());
                    if let Some(s) = self.sessions.get_mut(&account) {
                        s.outbox.push(Packet::new(op::SMSG_CLEAR_COOLDOWN, b));
                    }
                }
            }
            // Creature owners keep their health: none of the scripts that heal this way run on creatures yet.
            ProcAction::Heal { amount, spell } => {
                if let ProcSide::Player(account) = owner
                    && let Some(p) = self.player_mut(account)
                    && !p.combat.dead
                {
                    let (cur, max) = (p.fields.get(UNIT_FIELD_HEALTH), p.fields.get(UNIT_FIELD_MAXHEALTH));
                    p.fields.set(UNIT_FIELD_HEALTH, cur.saturating_add(amount).min(max));
                    let guid = p.guid;
                    self.send_to_viewers(guid, &Packet::new(op::SMSG_SPELLHEALLOG, tw_game::spell_damage::heal_log(guid, guid, spell, amount, false)));
                }
            }
            ProcAction::ModifyHealth { amount } => {
                if let ProcSide::Player(account) = owner
                    && let Some(p) = self.player_mut(account)
                    && !p.combat.dead
                {
                    let (cur, max) = (p.fields.get(UNIT_FIELD_HEALTH), p.fields.get(UNIT_FIELD_MAXHEALTH));
                    p.fields.set(UNIT_FIELD_HEALTH, cur.saturating_add_signed(amount).min(max));
                }
            }
            ProcAction::HolderState { .. } => {}
            ProcAction::SetCharges { spell, charges } => {
                self.with_auras(owner, |ua, _| {
                    if let Some(h) = ua.holders.iter_mut().find(|h| h.spell == spell) {
                        h.charges = charges;
                    }
                });
                self.sync_side_auras(owner);
            }
            ProcAction::DropCharge { spell } => {
                self.with_auras(owner, |ua, _| {
                    if let Some(h) = ua.holders.iter_mut().find(|h| h.spell == spell) {
                        h.charges = h.charges.saturating_sub(1);
                    }
                });
                self.sync_side_auras(owner);
            }
            // All holders of the spell go; the shields this serves exist once per unit.
            ProcAction::RemoveHolder { spell } => {
                self.with_auras(owner, |ua, ad| ua.remove_spell(ad, spell));
                self.sync_side_auras(owner);
            }
            ProcAction::SetAuraAmount { spell, eff, amount } => {
                self.with_auras(owner, |ua, ad| {
                    if let Some(stack) = ua.holders.iter().find(|h| h.spell == spell).map(|h| h.stack) {
                        ua.restack(ad, spell, eff, stack, Some(amount));
                    }
                });
                self.sync_side_auras(owner);
            }
            ProcAction::Kill { unit: u, spell } => match unit(u) {
                Some(ProcSide::Player(account)) => {
                    if self.player(account).is_some_and(|p| !p.combat.dead) {
                        self.kill_player(account);
                    }
                }
                _ => self.report_proc(spell, "Kill of a creature by a script is not ported yet"),
            },
            // Regen is worked out from the auras every tick, so the new amount needs no reapply.
            ProcAction::ModifyAuraAmount { spell, eff, amount } => {
                if let Some(a) = self
                    .side_auras_mut(owner)
                    .and_then(|ua| ua.holders.iter_mut().find(|h| h.spell == spell))
                    .and_then(|h| h.auras[eff].as_mut())
                {
                    a.amount = amount;
                }
            }
            // The original caster (threat, credit) is not modelled yet: the cast goes out as the caster's own.
            ProcAction::CastAs { caster, target, spell, .. } => self.proc_cast(unit(caster), unit(target), spell, [None; 3], 0),
            ProcAction::Energize { spell, amount, power } => {
                if let ProcSide::Player(account) = owner
                    && let Some(p) = self.player_mut(account)
                    && !p.combat.dead
                {
                    let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + power as u16);
                    let idx = UNIT_FIELD_POWER1 + power as u16;
                    p.fields.set(idx, p.fields.get(idx).saturating_add(amount).min(max));
                    let guid = p.guid;
                    let mut b = Vec::new();
                    tw_game::spell_damage::pack_guid(&mut b, guid);
                    tw_game::spell_damage::pack_guid(&mut b, guid);
                    b.extend_from_slice(&spell.to_le_bytes());
                    b.extend_from_slice(&power.to_le_bytes());
                    b.extend_from_slice(&amount.to_le_bytes());
                    self.send_to_viewers(guid, &Packet::new(op::SMSG_SPELLENERGIZELOG, b));
                }
            }
            // Chance-on-hit item spells come with M6 (items).
            ProcAction::ItemCombatSpell { .. } => {}
            ProcAction::ModifyPower { power, delta } => {
                if let ProcSide::Player(account) = owner
                    && let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut())
                {
                    let i = UNIT_FIELD_POWER1 + power as u16;
                    let max = p.fields.get(UNIT_FIELD_MAXPOWER1 + power as u16) as i64;
                    let v = (p.fields.get(i) as i64 + delta as i64).clamp(0, max);
                    p.fields.set(i, v as u32);
                }
            }
            ProcAction::StackAura { target, spell, eff, stack, amount } => {
                if let Some(side) = unit(target) {
                    self.with_auras(side, |ua, ad| ua.restack(ad, spell, eff, stack, amount));
                    self.sync_side_auras(side);
                }
            }
            ProcAction::OwnerState { script, state } => {
                let guid = self.side_guid(owner);
                self.proc_script_state.insert((guid, script), state);
            }
            ProcAction::Despawn => {
                if let ProcSide::Creature(i) = owner {
                    self.creatures.despawn(i, unix_now());
                    self.refresh_views();
                }
            }
        }
    }

    /** @brief A triggered cast of a proc: a player on itself (auras, heals, energize) or on a creature (the
     * creature spell hit path with its own hit roll). */
    pub(super) fn proc_cast(&mut self, caster: Option<ProcSide>, target: Option<ProcSide>, spell: u32, bp: [Option<i32>; 3], cast_item: u64) {
        let Some(s) = self.game.spells.get(spell).cloned() else { return };
        if let Some(ProcSide::Player(account)) = caster {
            self.refresh_self_values(account);
        }
        match (caster, target) {
            (Some(ProcSide::Player(account)), Some(ProcSide::Player(t))) if account == t => {
                use tw_game::defines::effect::{SPELL_EFFECT_ENERGIZE, SPELL_EFFECT_HEAL};
                // Every effect of the spell runs (Resurgence: two auras and a mana energize).
                if s.effect.contains(&SPELL_EFFECT_HEAL) {
                    self.heal_player_bp(account, &s, account, bp);
                }
                if s.effect.contains(&SPELL_EFFECT_ENERGIZE) {
                    self.self_energize_bp(account, &s, bp);
                }
                let game = &self.game;
                let Some(p) = self.sessions.get_mut(&account).and_then(|x| x.player.as_mut()) else { return };
                let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
                p.auras.cast_self_custom(&ad, spell, cast_item, bp);
                self.sync_side_auras(ProcSide::Player(account));
            }
            (Some(ProcSide::Player(account)), Some(ProcSide::Creature(i))) => {
                let Some(guid) = self.creatures.unit(i).map(|_| tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i))) else { return };
                let Some((crit, miss)) = self.roll_spell_target(account, &s, guid) else { return };
                let me = self.player_mut(account).map_or(0, |p| p.guid);
                let (hits, misses): (Vec<u64>, Vec<(u64, u8)>) = if miss == 0 { (vec![guid], vec![]) } else { (vec![], vec![(guid, miss)]) };
                let t = tw_game::cast::CastTargets { mask: tw_game::defines::target_flag::TARGET_FLAG_UNIT, unit: guid, ..Default::default() };
                let go = Packet::new(op::SMSG_SPELL_GO, tw_game::cast::spell_go(me, spell, 0, &hits, &misses, &t));
                self.send_to_viewers(me, &go);
                let hit = spell::PendingHit { due_ms: 0, account, spell, target: guid, crit, miss, bp, trigger_eff: None, from_proc: true };
                self.apply_spell_hit(&hit);
            }
            // A creature's proc aura on its victim (Withered Touch): the aura effects only.
            (Some(ProcSide::Creature(i)), Some(ProcSide::Player(account)))
                if (0..3).all(|k| s.effect[k] == 0 || tw_game::spell::is_effect_applies_aura(s.effect[k])) =>
            {
                let Some(guid) = self.creatures.unit(i).map(|_| tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i))) else { return };
                let go = Packet::new(
                    op::SMSG_SPELL_GO,
                    tw_game::cast::spell_go(guid, spell, 0, &[self.player(account).map_or(0, |p| p.guid)], &[], &Default::default()),
                );
                self.send_to_viewers(guid, &go);
                self.apply_creature_aura_bp(account, guid, spell, bp);
            }
            _ => self.report_proc(spell, "triggered cast between these units needs creature casts or player targets (S9)"),
        }
    }

    /** @brief The proc part of `Spell::DoAllEffectOnTarget` for a player's spell on a creature:
     * `m_canTrigger`, the spell's proc masks (`TAKEN_ANY_DAMAGE` on damage), suppress attributes. */
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spell_hit_procs(&mut self, account: u32, index: usize, s: &tw_game::spell::SpellEntry, from_proc: bool, ex: u32, amount: u32, original: i32, damaged: bool) {
        use tw_game::defines::attr::{SPELL_ATTR_ON_NEXT_SWING_1, SPELL_ATTR_ON_NEXT_SWING_2};
        use tw_game::defines::attr_ex3::{SPELL_ATTR_EX3_SUPPRESS_CASTER_PROCS, SPELL_ATTR_EX3_SUPPRESS_TARGET_PROCS};
        let kind = proc_event::SpellCastKind { triggered: from_proc, triggered_by_aura: from_proc, ..Default::default() };
        if !proc_event::spell_can_trigger(s, &self.game.spells, kind) {
            return;
        }
        let irritating = self.side_auras(ProcSide::Player(account)).is_some_and(|ua| ua.holders.iter().any(|h| (52535..=52537).contains(&h.spell)));
        let att = if s.dmg_class == tw_game::spell_damage::SPELL_DAMAGE_CLASS_RANGED { 2 } else { 0 };
        let next_swing = s.attributes & (SPELL_ATTR_ON_NEXT_SWING_1 | SPELL_ATTR_ON_NEXT_SWING_2) != 0;
        let (mut attacker, mut victim) = proc_event::spell_proc_masks(s, &self.game.spells, att, next_swing, irritating);
        if damaged {
            victim |= tw_game::defines::proc_flag::PROC_FLAG_TAKEN_ANY_DAMAGE;
        }
        if s.attributes_ex3 & SPELL_ATTR_EX3_SUPPRESS_CASTER_PROCS != 0 {
            attacker = 0;
        }
        if s.attributes_ex3 & SPELL_ATTR_EX3_SUPPRESS_TARGET_PROCS != 0 {
            victim = 0;
        }
        if !damaged && attacker == 0 && victim == 0 {
            return;
        }
        let hit = ProcHit { proc_attacker: attacker, proc_victim: victim, proc_ex: ex, amount, original, att, spell: Some(s.id), from_proc };
        self.proc_damage_and_spell(ProcSide::Player(account), Some(ProcSide::Creature(index)), hit);
    }

    /** @brief Logs a proc effect the port cannot run yet, once per spell. */
    pub(super) fn report_proc(&mut self, spell: u32, why: &str) {
        if self.proc_reported.insert(spell) {
            eprintln!("mangosd-rs: proc spell {spell}: {why}");
        }
    }
}
