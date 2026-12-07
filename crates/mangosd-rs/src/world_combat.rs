/*!
 * @brief Melee combat in the world (M5 step 5): players start and stop auto attack, both sides swing on their
 * attack timers with the `tw-game::melee` formulas, creatures fight back and evade, die, give kill XP (with
 * level ups) and respawn. Changed fields reach every client that sees the unit as values updates.
 *
 * Creatures chase in straight lines (SMSG_MONSTER_MOVE, no path finding yet) and run home when they give up.
 * Not yet: loot, player death beyond "dead until release" (release brings the player back where it fell), spells.
 */

use std::collections::BTreeSet;

use tw_game::melee::{self, Combatant};
use tw_game::stats::FieldStore;
use tw_kernel::fields::{Fields, NoRewrite, Viewer};
use tw_proto::update_block::Block;
use tw_proto::update_fields::unit::*;

use super::*;

/** @brief `NOMINAL_MELEE_RANGE`. */
const NOMINAL_MELEE_RANGE: f32 = 5.0;
/** @brief A creature gives up when it is this far from its spawn point. */
const LEASH: f32 = 40.0;
/** @brief `baseMoveSpeed[MOVE_RUN]`. */
const BASE_RUN_SPEED: f32 = 7.0;
/** @brief MoveSplineFlag::Runmode, which C++ adds to every monster move. */
const SPLINE_RUNMODE: u32 = 0x100;
const UNIT_FLAG_IN_COMBAT: u32 = 0x0008_0000;
const UNIT_DYNFLAG_DEAD: u32 = 0x20;

/** @brief Field store view of `tw-kernel` fields. */
struct Fs<'a>(&'a Fields);

impl FieldStore for Fs<'_> {
    fn get(&self, index: u16) -> u32 {
        self.0.get(index)
    }
    fn set(&mut self, _index: u16, _value: u32) {}
}

/** @brief Combat state of a player. */
#[derive(Clone, Debug, Default)]
pub struct PlayerCombat {
    pub target: Option<u64>,
    pub swing_ms: i32,
    pub dead: bool,
}

fn f32_field(f: &Fields, i: u16) -> f32 {
    f32::from_bits(f.get(i))
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/** @brief `CanReachWithMeleeAttack`: both combat reaches plus 4/3, at least the nominal range. */
fn in_melee(a: &Fields, a_pos: [f32; 3], b: &Fields, b_pos: [f32; 3]) -> bool {
    let reach = (f32_field(a, UNIT_FIELD_COMBATREACH) + f32_field(b, UNIT_FIELD_COMBATREACH) + 4.0 / 3.0)
        .max(NOMINAL_MELEE_RANGE);
    dist(a_pos, b_pos) <= reach
}

/** @brief Whether the attacker stands in the victim's back half (not in its 180 degree front arc). */
fn behind(victim_pos: [f32; 4], attacker: [f32; 3]) -> bool {
    let angle = (attacker[1] - victim_pos[1]).atan2(attacker[0] - victim_pos[0]);
    let mut d = angle - victim_pos[3];
    while d > std::f32::consts::PI {
        d -= 2.0 * std::f32::consts::PI;
    }
    while d < -std::f32::consts::PI {
        d += 2.0 * std::f32::consts::PI;
    }
    d.abs() > std::f32::consts::FRAC_PI_2
}

/** @brief SMSG_ATTACKSTART: attacker, victim (full GUIDs). */
fn attack_start(attacker: u64, victim: u64) -> Packet {
    let mut w = Writer::new();
    w.u64(attacker).u64(victim);
    Packet::new(op::SMSG_ATTACKSTART, w.into_bytes())
}

/** @brief SMSG_ATTACKSTOP: attacker, victim (packed), 0. */
fn attack_stop(attacker: u64, victim: u64) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, attacker);
    melee::write_packed_guid(&mut b, victim);
    b.extend_from_slice(&0u32.to_le_bytes());
    Packet::new(op::SMSG_ATTACKSTOP, b)
}

/** @brief SMSG_MONSTER_MOVE for a straight line (one point). */
fn monster_move(guid: u64, m: &crate::creatures::Motion) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, guid);
    for v in m.from {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&m.id.to_le_bytes());
    b.push(0); // MonsterMoveNormal
    b.extend_from_slice(&SPLINE_RUNMODE.to_le_bytes());
    b.extend_from_slice(&m.duration_ms.to_le_bytes());
    b.extend_from_slice(&1u32.to_le_bytes());
    for v in m.to {
        b.extend_from_slice(&v.to_le_bytes());
    }
    Packet::new(op::SMSG_MONSTER_MOVE, b)
}

/** @brief SMSG_MONSTER_MOVE with MonsterMoveStop at a position. */
fn monster_stop(guid: u64, at: [f32; 3], id: u32) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, guid);
    for v in at {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&id.to_le_bytes());
    b.push(1); // MonsterMoveStop
    Packet::new(op::SMSG_MONSTER_MOVE, b)
}

impl World {
    /** @brief World time in ms (spline clock). */
    fn world_ms(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /** @brief Starts a straight run of creature `index` to `to` and tells its viewers. */
    fn run_to(&mut self, index: usize, to: [f32; 3]) {
        let ms = self.world_ms();
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let speed = {
            let Some(c) = self.creatures.unit(index) else { return };
            BASE_RUN_SPEED * self.creatures.data().template(c.entry).map_or(1.0, |t| t.speed_run.max(0.1))
        };
        self.spline_id = self.spline_id.wrapping_add(1);
        let id = self.spline_id;
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let from4 = c.position(ms);
        let from = [from4[0], from4[1], from4[2]];
        let d = dist(from, to);
        if d < 0.1 {
            return;
        }
        let m = crate::creatures::Motion { from, to, start_ms: ms, duration_ms: (d / speed * 1000.0) as u32, id };
        c.motion = Some(m);
        self.send_to_viewers(guid, &monster_move(guid, &m));
    }

    /** @brief Stops a running creature where it is now. */
    fn stop_moving(&mut self, index: usize) {
        let ms = self.world_ms();
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let Some(m) = c.motion else { return };
        let at = c.position(ms);
        c.pos = at;
        c.motion = None;
        self.send_to_viewers(guid, &monster_stop(guid, [at[0], at[1], at[2]], m.id));
    }

    /** @brief The player combatant snapshot. */
    fn player_combatant(p: &InWorld) -> Combatant {
        let f = &p.fields;
        let fs = Fs(f);
        let stats = &p.stats;
        let level = f.get(UNIT_FIELD_LEVEL);
        let weapon_skill = [stats.weapon_skill(&fs, 0), stats.weapon_skill(&fs, 1), stats.weapon_skill(&fs, 2)];
        let shield = stats.offhand_item.is_some_and(|i| i.class == 4 && !i.broken);
        Combatant {
            guid: p.guid,
            is_player: true,
            level,
            weapon_skill,
            defense_skill: stats.skill_value(95),
            standing: f.get(UNIT_FIELD_BYTES_1) & 0xFF == 0,
            crit_pct: [
                f32_field(f, PLAYER_CRIT_PERCENTAGE),
                f32_field(f, PLAYER_CRIT_PERCENTAGE),
                f32_field(f, PLAYER_RANGED_CRIT_PERCENTAGE),
            ],
            dodge_pct: f32_field(f, PLAYER_DODGE_PERCENTAGE),
            parry_pct: f32_field(f, PLAYER_PARRY_PERCENTAGE),
            block_pct: f32_field(f, PLAYER_BLOCK_PERCENTAGE),
            can_parry: stats.can_parry
                && (stats.weapon(&fs, 0, true, true).is_some() || stats.weapon(&fs, 1, true, true).is_some()),
            can_block: stats.can_block && shield,
            shield_block_value: stats.shield_block_value(&fs),
            has_offhand_weapon: stats.weapon(&fs, 1, true, true).is_some(),
            wand_user: matches!(p.class, 5 | 8 | 9),
            damage: [
                (f32_field(f, UNIT_FIELD_MINDAMAGE), f32_field(f, UNIT_FIELD_MAXDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINOFFHANDDAMAGE), f32_field(f, UNIT_FIELD_MAXOFFHANDDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINRANGEDDAMAGE), f32_field(f, UNIT_FIELD_MAXRANGEDDAMAGE)),
            ],
            armor: f.get(UNIT_FIELD_RESISTANCES) as i32,
            mod_melee_hit: stats.total_aura_modifier(tw_game::defines::aura::SPELL_AURA_MOD_HIT_CHANCE) as f32,
            melee_school_mask: 1,
            ..Combatant::default()
        }
    }

    /** @brief The creature combatant snapshot (skills are level x 5). */
    fn creature_combatant(&self, index: usize) -> Option<Combatant> {
        let b = self.creatures.unit(index)?;
        let f = &b.fields;
        let level = f.get(UNIT_FIELD_LEVEL);
        let flags_extra = self.creatures.data().template(b.entry).map_or(0, |t| t.flags_extra);
        Some(Combatant {
            guid: tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index)),
            level,
            weapon_skill: [level * 5; 3],
            defense_skill: level * 5,
            standing: true,
            damage: [
                (f32_field(f, UNIT_FIELD_MINDAMAGE), f32_field(f, UNIT_FIELD_MAXDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINOFFHANDDAMAGE), f32_field(f, UNIT_FIELD_MAXOFFHANDDAMAGE)),
                (f32_field(f, UNIT_FIELD_MINRANGEDDAMAGE), f32_field(f, UNIT_FIELD_MAXRANGEDDAMAGE)),
            ],
            armor: f.get(UNIT_FIELD_RESISTANCES) as i32,
            // CREATURE_FLAG_EXTRA_NO_PARRY 0x1, NO_BLOCK 0x10, NO_CRUSH 0x20 (flags_extra).
            no_parry: flags_extra & 0x1 != 0,
            no_block: flags_extra & 0x10 != 0,
            no_crush: flags_extra & 0x20 != 0,
            melee_school_mask: 1,
            ..Combatant::default()
        })
    }

    /** @brief Sends a packet to every client that sees `guid` (and to the unit itself if it is a player). */
    fn send_to_viewers(&mut self, guid: u64, packet: &Packet) {
        for s in self.sessions.values_mut() {
            if let Some(p) = &s.player
                && (p.guid == guid || p.visible.contains(&guid))
            {
                s.outbox.push(packet.clone());
            }
        }
    }

    /** @brief CMSG_ATTACKSWING: start auto attack against a creature in view. */
    pub(super) fn attack_swing(&mut self, account: u32, target: u64) -> Vec<Packet> {
        let Some(index) = self.creatures.index_of(target) else { return Vec::new() };
        let alive = self.creatures.unit(index).is_some_and(|b| b.died_at.is_none() && b.fields.get(UNIT_FIELD_HEALTH) > 0);
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        if !alive || p.combat.dead {
            return Vec::new();
        }
        p.combat.target = Some(target);
        p.fields.set(UNIT_FIELD_TARGET, target as u32);
        p.fields.set(UNIT_FIELD_TARGET + 1, (target >> 32) as u32);
        let guid = p.guid;
        self.send_to_viewers(guid, &attack_start(guid, target));
        Vec::new()
    }

    /** @brief CMSG_ATTACKSTOP. */
    pub(super) fn attack_stop_handler(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let Some(target) = p.combat.target.take() else { return Vec::new() };
        let guid = p.guid;
        self.send_to_viewers(guid, &attack_stop(guid, target));
        Vec::new()
    }

    /** @brief CMSG_REPOP_REQUEST: until corpses and spirit healers exist, the player gets up where it fell. */
    pub(super) fn repop(&mut self, account: u32) -> Vec<Packet> {
        if let Some(p) = self.player_mut(account)
            && p.combat.dead
        {
            p.combat.dead = false;
            let max = p.fields.get(UNIT_FIELD_MAXHEALTH);
            p.fields.set(UNIT_FIELD_HEALTH, (max / 2).max(1));
            let dyn_flags = p.fields.get(UNIT_DYNAMIC_FLAGS) & !UNIT_DYNFLAG_DEAD;
            p.fields.set(UNIT_DYNAMIC_FLAGS, dyn_flags);
        }
        Vec::new()
    }

    /** @brief One combat pass per tick: player swings, creature swings, deaths, decay and respawns. */
    pub(super) fn update_combat(&mut self) {
        let dt = TICK.as_millis() as i32;
        let now = unix_now();
        let mut changed_creatures: BTreeSet<usize> = BTreeSet::new();
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();

        // Players swing at their targets.
        for &account in &accounts {
            let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { continue };
            let Some(target) = p.combat.target else { continue };
            let Some(index) = self.creatures.index_of(target) else {
                self.attack_stop_handler(account);
                continue;
            };
            let p_pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            let swing = p.combat.swing_ms - dt;
            let attack_time = f32_field(&p.fields, UNIT_FIELD_BASEATTACKTIME) as i32;
            let Some(c) = self.creatures.unit(index) else { continue };
            if c.died_at.is_some() {
                self.attack_stop_handler(account);
                continue;
            }
            let ms = self.world_ms();
            let c_pos = {
                let c = self.creatures.unit_mut(index).expect("creature");
                let q = c.position(ms);
                [q[0], q[1], q[2]]
            };
            let Some(c) = self.creatures.unit(index) else { continue };
            let p = self.sessions[&account].player.as_ref().expect("player");
            let reach = in_melee(&p.fields, p_pos, &c.fields, c_pos);
            let p = self.player_mut(account).expect("player");
            p.combat.swing_ms = swing.max(0);
            if swing > 0 || !reach {
                continue;
            }
            p.combat.swing_ms = attack_time.max(100);
            let attacker = Self::player_combatant(p);
            let Some(victim) = self.creature_combatant(index) else { continue };
            let r = melee::calculate(&attacker, &victim, melee::BASE_ATTACK, false, &mut self.rng);
            let packet = Packet::new(op::SMSG_ATTACKERSTATEUPDATE, melee::attacker_state_update(attacker.guid, victim.guid, &r));
            self.send_to_viewers(attacker.guid, &packet);
            let c = self.creatures.unit_mut(index).expect("creature");
            let health = c.fields.get(UNIT_FIELD_HEALTH).saturating_sub(r.damage);
            c.fields.set(UNIT_FIELD_HEALTH, health);
            changed_creatures.insert(index);
            if c.fight.is_none() && health > 0 {
                // AttackedBy: the creature turns on its attacker.
                c.fight = Some(Fight { target: attacker.guid, swing_ms: 0 });
                let flags = c.fields.get(UNIT_FIELD_FLAGS) | UNIT_FLAG_IN_COMBAT;
                c.fields.set(UNIT_FIELD_FLAGS, flags);
                c.fields.set(UNIT_FIELD_TARGET, attacker.guid as u32);
                c.fields.set(UNIT_FIELD_TARGET + 1, (attacker.guid >> 32) as u32);
                self.send_to_viewers(victim.guid, &attack_start(victim.guid, attacker.guid));
            }
            if health == 0 {
                self.creature_died(index, account, now);
            }
        }

        // Creatures swing back, give up, or decay.
        for index in self.creatures.active() {
            let Some(c) = self.creatures.unit(index) else { continue };
            if let Some(died) = c.died_at {
                if now - died >= crate::creatures::CORPSE_DECAY {
                    self.creatures.despawn(index, now);
                    self.refresh_views();
                }
                continue;
            }
            let Some(fight) = c.fight else { continue };
            let home = self.creatures.spawn(index).pos;
            let ms = self.world_ms();
            let c_pos = self.creatures.unit_mut(index).expect("creature").position(ms);
            let Some(c) = self.creatures.unit(index) else { continue };
            let target = self
                .sessions
                .iter()
                .find(|(_, s)| s.player.as_ref().is_some_and(|p| p.guid == fight.target && !p.combat.dead))
                .map(|(&a, _)| a);
            let Some(account) = target else {
                self.evade(index);
                changed_creatures.insert(index);
                continue;
            };
            let p = self.sessions[&account].player.as_ref().expect("player");
            let p_pos3 = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            let p_pos4 = p.movement.pos;
            if dist([c_pos[0], c_pos[1], c_pos[2]], [home[0], home[1], home[2]]) > LEASH
                || dist(p_pos3, [home[0], home[1], home[2]]) > LEASH + 10.0
            {
                self.evade(index);
                changed_creatures.insert(index);
                continue;
            }
            let reach = in_melee(&c.fields, [c_pos[0], c_pos[1], c_pos[2]], &p.fields, p_pos3);
            let attack_time = f32::from_bits(c.fields.get(UNIT_FIELD_BASEATTACKTIME)) as i32;
            // Chase: run to just inside melee reach of the target; stop once there.
            if !reach {
                let r = (f32_field(&c.fields, UNIT_FIELD_COMBATREACH) + f32_field(&p.fields, UNIT_FIELD_COMBATREACH)
                    + 4.0 / 3.0)
                    .max(NOMINAL_MELEE_RANGE)
                    * 0.7;
                let dx = c_pos[0] - p_pos3[0];
                let dy = c_pos[1] - p_pos3[1];
                let len = (dx * dx + dy * dy).sqrt().max(0.001);
                let dest = [p_pos3[0] + dx / len * r, p_pos3[1] + dy / len * r, p_pos3[2]];
                let retarget = c.motion.is_none_or(|m| dist(m.to, dest) > 1.0);
                if retarget {
                    self.run_to(index, dest);
                }
            } else if c.motion.is_some() {
                self.stop_moving(index);
            }
            let swing = fight.swing_ms - dt;
            if let Some(cm) = self.creatures.unit_mut(index) {
                cm.fight = Some(Fight { swing_ms: swing.max(0), ..fight });
            }
            if swing > 0 || !reach {
                continue;
            }
            let Some(attacker) = self.creature_combatant(index) else { continue };
            let p = self.sessions[&account].player.as_ref().expect("player");
            let victim = Self::player_combatant(p);
            let from_behind = behind(p_pos4, [c_pos[0], c_pos[1], c_pos[2]]);
            let r = melee::calculate(&attacker, &victim, melee::BASE_ATTACK, from_behind, &mut self.rng);
            if let Some(cm) = self.creatures.unit_mut(index) {
                cm.fight = Some(Fight { target: fight.target, swing_ms: attack_time.max(100) });
            }
            let packet = Packet::new(op::SMSG_ATTACKERSTATEUPDATE, melee::attacker_state_update(attacker.guid, victim.guid, &r));
            self.send_to_viewers(attacker.guid, &packet);
            let p = self.player_mut(account).expect("player");
            let health = p.fields.get(UNIT_FIELD_HEALTH).saturating_sub(r.damage);
            p.fields.set(UNIT_FIELD_HEALTH, health);
            if health == 0 {
                // Player died: combat ends on both sides.
                p.combat.dead = true;
                let dyn_flags = p.fields.get(UNIT_DYNAMIC_FLAGS) | UNIT_DYNFLAG_DEAD;
                p.fields.set(UNIT_DYNAMIC_FLAGS, dyn_flags);
                if let Some(t) = p.combat.target.take() {
                    let g = p.guid;
                    self.send_to_viewers(g, &attack_stop(g, t));
                }
                self.evade(index);
                changed_creatures.insert(index);
            }
        }

        if self.creatures.release_respawns(now) {
            self.refresh_views();
        }
        self.flush_values(&changed_creatures);
    }

    /** @brief A creature gives up: full health, out of combat, no target. */
    fn evade(&mut self, index: usize) {
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        let Some(c) = self.creatures.unit_mut(index) else { return };
        let Some(fight) = c.fight.take() else { return };
        let max = c.fields.get(UNIT_FIELD_MAXHEALTH);
        c.fields.set(UNIT_FIELD_HEALTH, max);
        let flags = c.fields.get(UNIT_FIELD_FLAGS) & !UNIT_FLAG_IN_COMBAT;
        c.fields.set(UNIT_FIELD_FLAGS, flags);
        c.fields.set(UNIT_FIELD_TARGET, 0);
        c.fields.set(UNIT_FIELD_TARGET + 1, 0);
        self.send_to_viewers(guid, &attack_stop(guid, fight.target));
        // Back to the spawn point.
        let home = self.creatures.spawn(index).pos;
        self.run_to(index, [home[0], home[1], home[2]]);
    }

    /** @brief A creature died to `killer`'s blow: dead flags, combat over, kill XP. */
    fn creature_died(&mut self, index: usize, killer: u32, now: i64) {
        let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(index));
        self.stop_moving(index);
        let (level, entry) = {
            let Some(c) = self.creatures.unit_mut(index) else { return };
            c.died_at = Some(now);
            c.fight = None;
            let flags = c.fields.get(UNIT_FIELD_FLAGS) & !UNIT_FLAG_IN_COMBAT;
            c.fields.set(UNIT_FIELD_FLAGS, flags);
            c.fields.set(UNIT_DYNAMIC_FLAGS, c.fields.get(UNIT_DYNAMIC_FLAGS) | UNIT_DYNFLAG_DEAD);
            c.fields.set(UNIT_FIELD_TARGET, 0);
            c.fields.set(UNIT_FIELD_TARGET + 1, 0);
            (c.fields.get(UNIT_FIELD_LEVEL), c.entry)
        };
        let elite = self.creatures.data().template(entry).is_some_and(|t| t.rank != 0 && t.rank != 4);
        let mult = self.creatures.data().xp_multiplier.get(&entry).copied().unwrap_or(1.0);
        let Some(p) = self.player_mut(killer) else { return };
        if let Some(t) = p.combat.target.take() {
            let g = p.guid;
            self.send_to_viewers(g, &attack_stop(g, t));
        }
        let p = self.player_mut(killer).expect("player");
        let player_level = p.fields.get(UNIT_FIELD_LEVEL);
        let xp = tw_game::xp::gain(player_level, level, elite, mult, 1.0, 1.0);
        if xp > 0 && player_level < 60 {
            self.give_xp(killer, xp, guid);
        }
    }

    /** @brief `Player::GiveXP` for a kill: rested bonus, log packet, level ups. */
    fn give_xp(&mut self, account: u32, xp: u32, victim: u64) {
        let Some(p) = self.player_mut(account) else { return };
        // GetXPRestBonus: at most half the kill XP from the rested pool.
        let rest = p.fields.get(PLAYER_REST_STATE_EXPERIENCE);
        let rested = rest.min(xp * 50 / 100);
        if rested > 0 {
            p.fields.set(PLAYER_REST_STATE_EXPERIENCE, rest - rested);
        }
        let mut w = Writer::new();
        w.u64(victim).u32(xp + rested).u8(0).u32(xp).f32(1.0);
        let log = Packet::new(op::SMSG_LOG_XPGAIN, w.into_bytes());
        let mut new_xp = p.fields.get(PLAYER_XP) + xp + rested;
        let mut level = p.fields.get(UNIT_FIELD_LEVEL);
        let mut next = p.fields.get(PLAYER_NEXT_LEVEL_XP);
        let mut levels = 0;
        while new_xp >= next && level < 60 && next > 0 {
            new_xp -= next;
            level += 1;
            levels += 1;
            next = self.player_data.xp_for_level(level);
        }
        let p = self.player_mut(account).expect("player");
        p.fields.set(PLAYER_XP, new_xp);
        let guid = p.guid;
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.push(log);
        }
        if levels > 0 {
            self.level_up(account, guid, level, new_xp);
        }
    }

    /** @brief `GiveLevel`: saves level and XP, rebuilds the player as LoadFromDB would at the new level (stats,
     * skills, auras), sends SMSG_LEVELUP_INFO and refills health and mana. */
    fn level_up(&mut self, account: u32, guid: u64, level: u32, xp: u32) {
        let low = guid as u32;
        let old = self.sessions[&account].player.as_ref().map(|p| p.fields.clone());
        if let Err(e) = self.chars.get_conn().and_then(|mut c| {
            use tw_db::mysql::prelude::Queryable;
            c.exec_drop("UPDATE characters SET level = ?, xp = ? WHERE guid = ?", (level, xp, low))
        }) {
            eprintln!("mangosd-rs: level up of {low}: {e}");
            return;
        }
        let loaded = {
            let ld = tw_world::login_state::LoginData {
                game: &self.game,
                player: &self.player_data,
                items: &self.items,
                quests: &self.quests,
            };
            let Ok(mut conn) = self.chars.get_conn() else { return };
            match tw_world::login_state::LoadedPlayer::load(&ld, &self.chars, &mut conn, low, unix_now()) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("mangosd-rs: reload of {low} after level up: {e}");
                    return;
                }
            }
        };
        let Some(p) = self.player_mut(account) else { return };
        let mut fields = loaded.fields;
        let max_health = fields.get(UNIT_FIELD_MAXHEALTH);
        fields.set(UNIT_FIELD_HEALTH, max_health);
        let max_mana = fields.get(UNIT_FIELD_MAXPOWER1);
        fields.set(UNIT_FIELD_POWER1, max_mana);
        // Keep the mirror of what the client already has, so only differences go out.
        if let Some(old) = &old {
            fields.adopt_mirror(old);
        }
        let mut w = Writer::new();
        let old_f = old.as_ref().unwrap_or(&fields);
        w.u32(level)
            .u32(fields.get(UNIT_FIELD_MAXHEALTH).saturating_sub(old_f.get(UNIT_FIELD_MAXHEALTH)))
            .u32(fields.get(UNIT_FIELD_MAXPOWER1).saturating_sub(old_f.get(UNIT_FIELD_MAXPOWER1)))
            .u32(0)
            .u32(0)
            .u32(0)
            .u32(0);
        for s in 0..5u16 {
            w.u32(fields.get(UNIT_FIELD_STAT0 + s).saturating_sub(old_f.get(UNIT_FIELD_STAT0 + s)));
        }
        p.fields = fields;
        p.stats = loaded.stats;
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.push(Packet::new(op::SMSG_LEVELUP_INFO, w.into_bytes()));
        }
    }

    /** @brief Forces every player's view to be recomputed (spawns appeared or vanished). */
    fn refresh_views(&mut self) {
        for s in self.sessions.values_mut() {
            if let Some(p) = s.player.as_mut() {
                p.seen_from = None;
            }
        }
    }

    /** @brief Values updates of changed creatures and players to the clients that see them. */
    fn flush_values(&mut self, creatures: &BTreeSet<usize>) {
        let mut updates: Vec<(u64, Vec<u8>, Vec<u8>)> = Vec::new(); // guid, block for others, block for self
        for &i in creatures {
            let guid = tw_world::creature::CreatureData::full_guid(self.creatures.spawn(i));
            let Some(c) = self.creatures.unit_mut(i) else { continue };
            if c.fields.changed().next().is_none() {
                continue;
            }
            let v = c.fields.update_values(Viewer { is_self: false, game_master: false }, false, &NoRewrite);
            let mut w = Writer::new();
            Block::Values { guid, values: v }.write(&mut w);
            let b = w.into_bytes();
            updates.push((guid, b.clone(), b));
            c.fields.sync_mirror();
        }
        for s in self.sessions.values_mut() {
            let Some(p) = s.player.as_mut() else { continue };
            if p.fields.changed().next().is_none() {
                continue;
            }
            let others = p.fields.update_values(Viewer { is_self: false, game_master: false }, false, &NoRewrite);
            let me = p.fields.update_values(Viewer { is_self: true, game_master: false }, false, &NoRewrite);
            let (mut wo, mut ws) = (Writer::new(), Writer::new());
            Block::Values { guid: p.guid, values: others }.write(&mut wo);
            Block::Values { guid: p.guid, values: me }.write(&mut ws);
            updates.push((p.guid, wo.into_bytes(), ws.into_bytes()));
            p.fields.sync_mirror();
        }
        for (guid, others, me) in updates {
            for s in self.sessions.values_mut() {
                let Some(p) = &s.player else { continue };
                let block = if p.guid == guid {
                    me.clone()
                } else if p.visible.contains(&guid) {
                    others.clone()
                } else {
                    continue;
                };
                let mut data = UpdateData::default();
                data.add_block(block);
                s.outbox.push(data.packet(false));
            }
        }
    }
}
