/*!
 * @brief Player death (M5 step 8): `KillPlayer`, release (`BuildPlayerRepop`: ghost aura, corpse, water
 * walk, reclaim delay), the graveyard teleport (`RepopAtGraveyard` after the client acked the forced
 * movement changes), corpse query and reclaim, the spirit healer (gossip, confirm, `SendSpiritResurrect`
 * with resurrection sickness) and the automatic release after six minutes.
 *
 * Not yet: corpses saved for logout as a ghost, bones, durability loss (items are M6), corpses shown to
 * players who come into range later, other maps' graveyards (instances).
 */

use tw_db::mysql::prelude::Queryable;
use tw_game::aura::AuraData;
use tw_game::melee;
use tw_kernel::fields::{Fields, NoRewrite, Viewer, type_id};
use tw_proto::update::kind as block_kind;
use tw_proto::update_block::{Block, MovementBlock};
use tw_proto::update_fields::corpse::*;
use tw_proto::update_fields::object::*;
use tw_proto::update_fields::unit::*;

use super::*;

/** @brief Ghost aura (SPELL_AURA_GHOST, speed). */
const SPELL_GHOST: u32 = 8326;
/** @brief Night elf wisp form. */
const SPELL_WISP: u32 = 20584;
/** @brief `SPELL_ID_PASSIVE_RESURRECTION_SICKNESS`. */
const SPELL_RES_SICKNESS: u32 = 15007;
/** @brief `PLAYER_FLAGS_GHOST`. */
const PLAYER_FLAGS_GHOST: u32 = 0x10;
/** @brief `PLAYER_FIELD_BYTE_RELEASE_TIMER` in PLAYER_FIELD_BYTES byte 0. */
const RELEASE_TIMER: u32 = 0x08;
/** @brief `UNIT_NPC_FLAG_SPIRITHEALER`. */
const UNIT_NPC_FLAG_SPIRITHEALER: u32 = 0x20;
/** @brief `CORPSE_REPOP_TIME`. */
const CORPSE_REPOP_MS: i32 = 6 * 60 * 1000;
/** @brief `DEATH_EXPIRE_STEP`. */
const DEATH_EXPIRE_STEP: i64 = 5 * 60;
/** @brief `copseReclaimDelay`. */
const RECLAIM_DELAY: [i64; 3] = [30, 60, 120];
/** @brief `CORPSE_RECLAIM_RADIUS`. */
const CORPSE_RECLAIM_RADIUS: f32 = 39.0;
/** @brief `baseMoveSpeed` for run and swim. */
const BASE_RUN: f32 = 7.0;
const BASE_SWIM: f32 = 4.722_222;
/** @brief `Death.SicknessLevel`. */
const SICKNESS_LEVEL: u32 = 11;
/** @brief High GUID of corpses. */
const HIGHGUID_CORPSE: u64 = 0xF101_0000_0000_0000;
/** @brief Ms a release waits for the client's acks before the teleport goes anyway. */
const ACK_TIMEOUT_MS: i32 = 2000;

/** @brief Where a player stands between life and death. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Alive,
    /** @brief Dead in the body (release window shown). */
    Dead,
    /** @brief Released: a ghost. */
    Ghost,
}

/** @brief A player's corpse. */
#[derive(Clone, Copy, Debug)]
pub struct Corpse {
    pub guid: u64,
    pub map: u32,
    pub pos: [f32; 4],
    /** @brief Unix seconds of the release (`GetGhostTime`). */
    pub ghost_time: i64,
}

/** @brief Death state of a player. */
#[derive(Clone, Debug, Default)]
pub struct Death {
    pub phase: Phase,
    pub corpse: Option<Corpse>,
    /** @brief Ms until the automatic release (`m_deathTimer`). */
    pub timer_ms: i32,
    /** @brief `m_deathExpireTime` (unix seconds). */
    pub expire: i64,
    /** @brief Movement counter of forced changes (`m_movementCounter`). */
    pub move_counter: u32,
    /** @brief Forced changes the client has not acked yet. */
    pub pending_acks: u32,
    /** @brief Ms the release has waited for acks. */
    pub ack_wait_ms: i32,
    /** @brief Graveyard teleport waiting for the acks (`m_repopAtGraveyardPending`). */
    pub repop_pending: bool,
    /** @brief Near teleport sent, waiting for MSG_MOVE_TELEPORT_ACK: destination. */
    pub teleport: Option<[f32; 4]>,
    /** @brief Corpse words of the equipped items: display id | inventory type << 24. */
    pub equipment: [u32; 19],
    /** @brief Run and swim speed last sent as a forced change; None = the create block's base speeds. */
    pub sent_speeds: Option<(f32, f32)>,
}

/** @brief SMSG_SPELL_GO of a self cast (`Spell::SendSpellGo`: one hit, unit target). */
fn self_spell_go(guid: u64, spell: u32) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, guid);
    melee::write_packed_guid(&mut b, guid);
    b.extend_from_slice(&spell.to_le_bytes());
    b.extend_from_slice(&0x0100u16.to_le_bytes());
    b.push(1);
    b.extend_from_slice(&guid.to_le_bytes());
    b.push(0);
    b.extend_from_slice(&0x0002u16.to_le_bytes());
    melee::write_packed_guid(&mut b, guid);
    Packet::new(op::SMSG_SPELL_GO, b)
}

/** @brief A forced movement change to the player's own client: packed guid, counter, then `tail`. */
fn forced(opcode: u16, guid: u64, counter: u32, tail: &[u8]) -> Packet {
    let mut b = Vec::new();
    melee::write_packed_guid(&mut b, guid);
    b.extend_from_slice(&counter.to_le_bytes());
    b.extend_from_slice(tail);
    Packet::new(opcode, b)
}

/** @brief The largest positive amount of an aura type (`GetMaxPositiveAuraModifier`). */
fn max_positive(auras: &tw_game::aura::UnitAuras, aura_type: u32) -> i32 {
    auras
        .holders
        .iter()
        .flat_map(|h| h.auras.iter().flatten())
        .filter(|a| a.aura_type == aura_type && a.amount > 0)
        .map(|a| a.amount)
        .max()
        .unwrap_or(0)
}

/** @brief `GetTotalAuraModifier`. */
fn total(auras: &tw_game::aura::UnitAuras, aura_type: u32) -> i32 {
    auras.holders.iter().flat_map(|h| h.auras.iter().flatten()).filter(|a| a.aura_type == aura_type).map(|a| a.amount).sum()
}

/**
 * @brief Run and swim speeds (`UpdateSpeed`, the parts ghosts use): the speed auras, times the ghost run
 * rate while the body is still a corpse (the release casts the ghost aura before the death state changes).
 */
fn speeds(auras: &tw_game::aura::UnitAuras, corpse_rate: f32) -> (f32, f32) {
    use tw_game::defines::aura::{SPELL_AURA_MOD_INCREASE_SPEED, SPELL_AURA_MOD_INCREASE_SWIM_SPEED};
    let rate = |m: i32| if m != 0 { (100.0 + m as f32) / 100.0 } else { 1.0 };
    // The strongest slow (GetMaxNegativeAuraModifier(SPELL_AURA_MOD_DECREASE_SPEED)) scales both.
    let slow = auras
        .holders
        .iter()
        .flat_map(|h| h.auras.iter().flatten())
        .filter(|a| a.aura_type == tw_game::defines::aura::SPELL_AURA_MOD_DECREASE_SPEED && a.amount < 0)
        .map(|a| a.amount)
        .min()
        .map_or(1.0, |m| (100.0 + m as f32) / 100.0);
    let run = rate(max_positive(auras, SPELL_AURA_MOD_INCREASE_SPEED)) * corpse_rate * slow;
    let swim = rate(total(auras, SPELL_AURA_MOD_INCREASE_SWIM_SPEED)) * corpse_rate * slow;
    (BASE_RUN * run, BASE_SWIM * swim)
}

/** @brief `GetCorpseReclaimDelay` (PvE, delays on). */
fn reclaim_delay(expire: i64, now: i64) -> i64 {
    let count = if now < expire { ((expire - now) / DEATH_EXPIRE_STEP).min(2) } else { 0 };
    RECLAIM_DELAY[count as usize]
}

impl World {
    /** @brief Runs a self cast through the aura engine and syncs fields and stats; returns its aura packets. */
    fn player_cast_self(&mut self, account: u32, spell: u32) -> Vec<Packet> {
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return Vec::new() };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        p.auras.cast_self(&ad, spell, 0);
        tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        p.auras.packets.drain(..).map(|(o, b)| Packet::new(o, b)).collect()
    }

    /** @brief Removes a spell's auras and syncs. */
    fn player_remove_spell(&mut self, account: u32, spell: u32) {
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return };
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        p.auras.remove_spell(&ad, spell);
        tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        p.auras.packets.clear();
    }

    /** @brief Forced speed changes when the auras' speeds differ from the last ones the client got (speed auras
     * from casts, script amount changes such as the Ghost Wolf talent). */
    pub(super) fn resend_changed_speeds(&mut self, account: u32) -> Vec<Packet> {
        let ghost_rate = self.ghost_run_speed;
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let corpse_rate = if p.death.phase == Phase::Dead { ghost_rate } else { 1.0 };
        if speeds(&p.auras, corpse_rate) == p.death.sent_speeds.unwrap_or((BASE_RUN, BASE_SWIM)) {
            return Vec::new();
        }
        self.send_speeds(account)
    }

    /** @brief Sends forced run and swim speeds matching the auras now (counter per change). */
    pub(super) fn send_speeds(&mut self, account: u32) -> Vec<Packet> {
        let ghost_rate = self.ghost_run_speed;
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let corpse_rate = if p.death.phase == Phase::Dead { ghost_rate } else { 1.0 };
        let (run, swim) = speeds(&p.auras, corpse_rate);
        let guid = p.guid;
        let d = &mut p.death;
        d.sent_speeds = Some((run, swim));
        let a = forced(op::SMSG_FORCE_RUN_SPEED_CHANGE, guid, d.move_counter, &run.to_le_bytes());
        let b = forced(op::SMSG_FORCE_SWIM_SPEED_CHANGE, guid, d.move_counter + 1, &swim.to_le_bytes());
        d.move_counter += 2;
        d.pending_acks += 2;
        vec![a, b]
    }

    /** @brief `KillPlayer` right after the killing blow (the combat side stops attacking). */
    pub(super) fn kill_player(&mut self, account: u32) {
        let now = unix_now();
        let game = &self.game;
        let Some(p) = self.sessions.get_mut(&account).and_then(|s| s.player.as_mut()) else { return };
        p.combat.dead = true;
        p.fields.set(UNIT_FIELD_HEALTH, 0);
        // SetDeathState(JUST_DIED) removes the auras that do not survive death.
        let ad = AuraData { spells: &game.spells, maps: &game.maps, rules: &game.rules };
        p.auras.remove_all_on_death(&ad);
        tw_world::login_state::sync_auras(game, &mut p.auras, &mut p.stats, &mut p.fields);
        p.auras.packets.clear();
        p.fields.set(UNIT_DYNAMIC_FLAGS, 0);
        // Open-world maps show the release timer.
        let bytes = p.fields.get(PLAYER_FIELD_BYTES);
        p.fields.set(PLAYER_FIELD_BYTES, bytes | RELEASE_TIMER);
        let d = &mut p.death;
        d.phase = Phase::Dead;
        d.timer_ms = CORPSE_REPOP_MS;
        // UpdateCorpseReclaimDelay.
        d.expire = if now < d.expire {
            let count = (d.expire - now) / DEATH_EXPIRE_STEP + 1;
            now + count.min(2) * DEATH_EXPIRE_STEP + DEATH_EXPIRE_STEP
        } else {
            now + DEATH_EXPIRE_STEP
        };
    }

    /** @brief CMSG_REPOP_REQUEST and the automatic release: `BuildPlayerRepop`, then the graveyard. */
    pub(super) fn repop(&mut self, account: u32) -> Vec<Packet> {
        let now = unix_now();
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        if p.death.phase != Phase::Dead || p.fields.get(PLAYER_FLAGS) & PLAYER_FLAGS_GHOST != 0 {
            return Vec::new();
        }
        let (guid, race) = (p.guid, p.race);
        let mut out = Vec::new();
        if race == 4 {
            out.push(self_spell_go(guid, SPELL_WISP));
            out.extend(self.player_cast_self(account, SPELL_WISP));
        }
        out.push(self_spell_go(guid, SPELL_GHOST));
        let aura_packets = self.player_cast_self(account, SPELL_GHOST);
        out.extend(self.send_speeds(account));
        out.extend(aura_packets);
        let p = self.player_mut(account).expect("player");
        // HandleAuraGhost.
        p.fields.set(PLAYER_FLAGS, p.fields.get(PLAYER_FLAGS) | PLAYER_FLAGS_GHOST);

        // CreateCorpse at the player's spot, shown to the player and everyone who sees it.
        self.corpse_counter += 1;
        let corpse_guid = HIGHGUID_CORPSE | u64::from(self.corpse_counter);
        let p = self.player_mut(account).expect("player");
        let corpse = Corpse { guid: corpse_guid, map: p.map, pos: p.movement.pos, ghost_time: now };
        let mut f = Fields::new(type_id::CORPSE);
        f.set(OBJECT_FIELD_GUID, corpse_guid as u32);
        f.set(OBJECT_FIELD_GUID + 1, (corpse_guid >> 32) as u32);
        f.set(OBJECT_FIELD_TYPE, 0x81);
        f.set_f32(OBJECT_FIELD_SCALE_X, 1.0);
        f.set(CORPSE_FIELD_OWNER, guid as u32);
        f.set(CORPSE_FIELD_OWNER + 1, (guid >> 32) as u32);
        f.set_f32(CORPSE_FIELD_FACING, corpse.pos[3]);
        for (i, v) in corpse.pos.iter().take(3).enumerate() {
            f.set_f32(CORPSE_FIELD_POS_X + i as u16, *v);
        }
        f.set(CORPSE_FIELD_DISPLAY_ID, p.fields.get(UNIT_FIELD_NATIVEDISPLAYID));
        for (i, &w) in p.death.equipment.iter().enumerate() {
            if w != 0 {
                f.set(CORPSE_FIELD_ITEM + i as u16, w);
            }
        }
        let (pb, pb2) = (p.fields.get(PLAYER_BYTES), p.fields.get(PLAYER_BYTES_2));
        f.set(CORPSE_FIELD_BYTES_1, (u32::from(p.race) << 8) | (u32::from(p.gender) << 16) | ((pb & 0xFF) << 24));
        f.set(CORPSE_FIELD_BYTES_2, (pb >> 8) | ((pb2 & 0xFF) << 24));
        f.set(CORPSE_FIELD_GUILD, p.fields.get(PLAYER_GUILDID));
        let pf = p.fields.get(PLAYER_FLAGS);
        let mut flags = 0x04; // CORPSE_FLAG_UNK2
        if pf & 0x400 != 0 {
            flags |= 0x10; // hide helm
        }
        if pf & 0x800 != 0 {
            flags |= 0x20; // hide cloak
        }
        f.set(CORPSE_FIELD_FLAGS, flags);
        let block = Block::Create {
            kind: block_kind::CREATE_OBJECT2,
            guid: corpse_guid,
            type_id: type_id::CORPSE,
            movement: MovementBlock {
                flags: tw_proto::update::flag::HAS_POSITION | tw_proto::update::flag::ALL,
                living: None,
                position: Some(corpse.pos),
                high_guid: 0,
                all: 1,
                victim: 0,
                transport_time: 0,
            },
            values: f.create_values(Viewer { is_self: false, game_master: false }, false, &NoRewrite),
        };
        let mut w = Writer::new();
        block.write(&mut w);
        let mut data = UpdateData::default();
        data.add_block(w.into_bytes());
        let corpse_packet = data.packet(false);
        p.death.corpse = Some(corpse);

        // Ghost body: 1 health, water walking, always standing.
        p.fields.set(UNIT_FIELD_HEALTH, 1);
        let counter = p.death.move_counter;
        p.death.move_counter += 1;
        p.death.pending_acks += 1;
        let water_walk = forced(op::SMSG_MOVE_WATER_WALK, guid, counter, &[]);
        let delay = reclaim_delay(p.death.expire, now);
        let b1 = p.fields.get(UNIT_FIELD_BYTES_1);
        p.fields.set(UNIT_FIELD_BYTES_1, (b1 & 0x00FF_FFFF) | 0x0100_0000);
        p.death.phase = Phase::Ghost;
        p.death.timer_ms = 0;
        p.death.repop_pending = true;
        p.death.ack_wait_ms = 0;
        // Others see the corpse appear; the owner gets it in order with the rest of the release.
        self.send_to_viewers_except(guid, &corpse_packet);
        out.push(corpse_packet);
        out.push(water_walk);
        out.push(Packet::new(op::SMSG_CORPSE_RECLAIM_DELAY, ((delay * 1000) as u32).to_le_bytes().to_vec()));
        out.push(Packet::new(op::SMSG_CANCEL_COMBAT, Vec::new()));
        out
    }

    /** @brief Client acks of forced movement changes (speed, water walk). */
    pub(super) fn movement_ack(&mut self, account: u32) -> Vec<Packet> {
        if let Some(p) = self.player_mut(account) {
            p.death.pending_acks = p.death.pending_acks.saturating_sub(1);
        }
        Vec::new()
    }

    /** @brief Per tick: automatic release, and the graveyard teleport once the client acked the changes. */
    pub(super) fn update_death(&mut self) {
        let dt = TICK.as_millis() as i32;
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();
        for account in accounts {
            let Some(p) = self.player_mut(account) else { continue };
            let d = &mut p.death;
            if d.phase == Phase::Dead && d.timer_ms > 0 {
                d.timer_ms -= dt;
                if d.timer_ms <= 0 {
                    let out = self.repop(account);
                    self.push_to(account, out);
                }
                continue;
            }
            if d.repop_pending {
                d.ack_wait_ms += dt;
                if d.pending_acks == 0 || d.ack_wait_ms >= ACK_TIMEOUT_MS {
                    d.repop_pending = false;
                    let out = self.repop_at_graveyard(account);
                    self.push_to(account, out);
                }
            }
        }
    }

    /** @brief Queues packets for one session. */
    fn push_to(&mut self, account: u32, packets: Vec<Packet>) {
        if let Some(s) = self.sessions.get_mut(&account) {
            s.outbox.extend(packets);
        }
    }

    /** @brief `RepopAtGraveyard` for a ghost: near teleport to the closest graveyard of the zone. */
    fn repop_at_graveyard(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return Vec::new() };
        let team = if matches!(p.race, 2 | 5 | 6 | 8 | 9) { 67 } else { 469 };
        let at = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
        let Some(grave) = self.graveyards.closest(p.zone, p.map, at, team) else { return Vec::new() };
        if grave.map != p.map {
            // Far teleports (other maps) come with instances.
            return Vec::new();
        }
        let facing = self.graveyards.facing(grave.id);
        let o = if facing != 0.0 { facing } else { p.movement.pos[3] };
        self.teleport_near(account, [grave.x, grave.y, grave.z, o])
    }

    /** @brief `NearTeleportTo`: combat ends, MSG_MOVE_TELEPORT_ACK; the move happens at the client's ack. */
    fn teleport_near(&mut self, account: u32, to: [f32; 4]) -> Vec<Packet> {
        let ms = self.world_ms();
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let counter = p.death.move_counter;
        p.death.move_counter += 1;
        p.death.teleport = Some(to);
        let mut tail = 0u32.to_le_bytes().to_vec();
        tail.extend_from_slice(&ms.to_le_bytes());
        for v in to {
            tail.extend_from_slice(&v.to_le_bytes());
        }
        tail.extend_from_slice(&0u32.to_le_bytes());
        vec![
            Packet::new(op::SMSG_CANCEL_COMBAT, Vec::new()),
            forced(op::MSG_MOVE_TELEPORT_ACK, p.guid, counter, &tail),
        ]
    }

    /** @brief MSG_MOVE_TELEPORT_ACK from the client: the player is at the destination now. */
    pub(super) fn teleport_ack(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        if let Some(to) = p.death.teleport.take() {
            p.movement.pos = to;
            p.seen_from = None;
        }
        Vec::new()
    }

    /** @brief MSG_CORPSE_QUERY. */
    pub(super) fn corpse_query(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let mut w = Writer::new();
        match p.death.corpse {
            Some(c) => {
                w.u8(1).u32(c.map).f32(c.pos[0]).f32(c.pos[1]).f32(c.pos[2]).u32(c.map);
            }
            None => {
                w.u8(0);
            }
        }
        vec![Packet::new(op::MSG_CORPSE_QUERY, w.into_bytes())]
    }

    /** @brief CMSG_RECLAIM_CORPSE: back to life at the corpse with half health. */
    pub(super) fn reclaim_corpse(&mut self, account: u32) -> Vec<Packet> {
        let now = unix_now();
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let Some(c) = p.death.corpse else { return Vec::new() };
        if p.death.phase != Phase::Ghost || c.ghost_time + reclaim_delay(p.death.expire, now) > now {
            return Vec::new();
        }
        let d = (0..3).map(|i| (p.movement.pos[i] - c.pos[i]).powi(2)).sum::<f32>().sqrt();
        if c.map != p.map || d > CORPSE_RECLAIM_RADIUS {
            return Vec::new();
        }
        let mut out = self.resurrect(account, 0.5, false);
        out.extend(self.spawn_bones(account));
        out
    }

    /** @brief `ResurrectPlayer`: ghost auras off, land walk, health and power restored, maybe sickness. */
    fn resurrect(&mut self, account: u32, pct: f32, sickness: bool) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let (guid, race) = (p.guid, p.race);
        let b1 = p.fields.get(UNIT_FIELD_BYTES_1);
        p.fields.set(UNIT_FIELD_BYTES_1, b1 & 0x00FF_FFFF);
        if race == 4 {
            self.player_remove_spell(account, SPELL_WISP);
        }
        self.player_remove_spell(account, SPELL_GHOST);
        let mut out = self.send_speeds(account);
        let p = self.player_mut(account).expect("player");
        p.fields.set(PLAYER_FLAGS, p.fields.get(PLAYER_FLAGS) & !PLAYER_FLAGS_GHOST);
        let bytes = p.fields.get(PLAYER_FIELD_BYTES);
        p.fields.set(PLAYER_FIELD_BYTES, bytes & !RELEASE_TIMER);
        let counter = p.death.move_counter;
        p.death.move_counter += 1;
        out.push(forced(op::SMSG_MOVE_LAND_WALK, guid, counter, &[]));
        let max_health = p.fields.get(UNIT_FIELD_MAXHEALTH);
        p.fields.set(UNIT_FIELD_HEALTH, (max_health as f32 * pct) as u32);
        // Mana, rage, energy (powers 1, 2, 4 in field order 0, 1, 3).
        let max_mana = p.fields.get(UNIT_FIELD_MAXPOWER1);
        p.fields.set(UNIT_FIELD_POWER1, (max_mana as f32 * pct) as u32);
        p.fields.set(UNIT_FIELD_POWER1 + 1, 0);
        let max_energy = p.fields.get(UNIT_FIELD_MAXPOWER1 + 3);
        p.fields.set(UNIT_FIELD_POWER1 + 3, (max_energy as f32 * pct) as u32);
        p.death.phase = Phase::Alive;
        p.combat.dead = false;
        p.seen_from = None;
        let level = p.fields.get(UNIT_FIELD_LEVEL);
        if sickness && level >= SICKNESS_LEVEL {
            out.push(self_spell_go(guid, SPELL_RES_SICKNESS));
            let mut aura_packets = self.player_cast_self(account, SPELL_RES_SICKNESS);
            if level < SICKNESS_LEVEL + 9 {
                // Not the full ten minutes: one minute per level from the start level.
                let ms = (level - SICKNESS_LEVEL + 1) * 60 * 1000;
                let p = self.player_mut(account).expect("player");
                if let Some(h) = p.auras.holders.iter_mut().find(|h| h.spell == SPELL_RES_SICKNESS) {
                    h.duration = ms as i32;
                    let mut b = vec![h.slot];
                    b.extend_from_slice(&ms.to_le_bytes());
                    aura_packets.push(Packet::new(op::SMSG_UPDATE_AURA_DURATION, b));
                }
            }
            out.extend(aura_packets);
        }
        out
    }

    /** @brief `SpawnCorpseBones`: the corpse goes away (bones are not modelled yet). */
    fn spawn_bones(&mut self, account: u32) -> Vec<Packet> {
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let Some(c) = p.death.corpse.take() else { return Vec::new() };
        let guid = p.guid;
        let destroy = Packet::new(op::SMSG_DESTROY_OBJECT, c.guid.to_le_bytes().to_vec());
        self.send_to_viewers_except(guid, &destroy);
        vec![destroy]
    }

    /** @brief CMSG_GOSSIP_HELLO on a spirit healer: its menu ("Return me to life.") for a ghost. */
    pub(super) fn gossip_hello(&mut self, account: u32, guid: u64) -> Vec<Packet> {
        let Some(index) = self.creatures.index_of(guid) else { return Vec::new() };
        let Some(c) = self.creatures.unit(index) else { return Vec::new() };
        if c.fields.get(UNIT_NPC_FLAGS) & UNIT_NPC_FLAG_SPIRITHEALER == 0 {
            return Vec::new();
        }
        let menu = self.creatures.data().template(c.entry).map_or(0, |t| t.gossip_menu_id);
        let ghost = self.player_mut(account).is_some_and(|p| p.death.phase == Phase::Ghost);
        let Ok(mut conn) = self.world_db.get_conn() else { return Vec::new() };
        let text: u32 = conn
            .exec_first("SELECT text_id FROM gossip_menu WHERE entry = ? LIMIT 1", (menu,))
            .ok()
            .flatten()
            .unwrap_or(0);
        let options: Vec<(u32, u8, String, u32)> = conn
            .exec("SELECT id, option_icon, option_text, option_id FROM gossip_menu_option WHERE menu_id = ? ORDER BY id", (menu,))
            .unwrap_or_default();
        let mut w = Writer::new();
        w.u64(guid).u32(text);
        // GOSSIP_OPTION_SPIRITHEALER (6) shows to the dead only; other options of this menu need systems not ported.
        let shown: Vec<_> = options.iter().filter(|o| o.3 == 6 && ghost).collect();
        w.u32(shown.len() as u32);
        for (i, o) in shown.iter().enumerate() {
            w.u32(i as u32).u8(o.1).u8(0).cstring(&o.2);
        }
        w.u32(0);
        vec![Packet::new(op::SMSG_GOSSIP_MESSAGE, w.into_bytes())]
    }

    /** @brief CMSG_GOSSIP_SELECT_OPTION on a spirit healer: it casts Spirit Healer Res, the client confirms. */
    pub(super) fn gossip_select(&mut self, account: u32, guid: u64) -> Vec<Packet> {
        let Some(index) = self.creatures.index_of(guid) else { return Vec::new() };
        let healer = self.creatures.unit(index).is_some_and(|c| c.fields.get(UNIT_NPC_FLAGS) & UNIT_NPC_FLAG_SPIRITHEALER != 0);
        let ghost = self.player_mut(account).is_some_and(|p| p.death.phase == Phase::Ghost);
        if !healer || !ghost {
            return Vec::new();
        }
        vec![
            Packet::new(op::SMSG_GOSSIP_COMPLETE, Vec::new()),
            Packet::new(op::SMSG_SPIRIT_HEALER_CONFIRM, guid.to_le_bytes().to_vec()),
        ]
    }

    /** @brief CMSG_SPIRIT_HEALER_ACTIVATE (`SendSpiritResurrect`). */
    pub(super) fn spirit_healer_activate(&mut self, account: u32, guid: u64) -> Vec<Packet> {
        let ms = self.world_ms();
        let Some(index) = self.creatures.index_of(guid) else { return Vec::new() };
        let Some(c) = self.creatures.unit_mut(index) else { return Vec::new() };
        if c.fields.get(UNIT_NPC_FLAGS) & UNIT_NPC_FLAG_SPIRITHEALER == 0 {
            return Vec::new();
        }
        let hp = c.position(ms);
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        // GetNPCIfCanInteractWith: within interaction distance (plus both sizes in C++; 5 yards here).
        let d = (0..3).map(|i| (p.movement.pos[i] - hp[i]).powi(2)).sum::<f32>().sqrt();
        if p.death.phase != Phase::Ghost || d > 5.0 + 3.0 {
            return Vec::new();
        }
        let team = if matches!(p.race, 2 | 5 | 6 | 8 | 9) { 67 } else { 469 };
        let (zone, map, at) = (p.zone, p.map, [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]]);
        let corpse = p.death.corpse;
        let mut out = self.resurrect(account, 0.5, true);
        // Back to the graveyard nearest the corpse when that is another one.
        let corpse_grave = corpse.and_then(|c| self.graveyards.closest(zone, c.map, [c.pos[0], c.pos[1], c.pos[2]], team));
        out.extend(self.spawn_bones(account));
        if let Some(g) = corpse_grave
            && self.graveyards.closest(zone, map, at, team) != Some(g)
            && g.map == map
        {
            let facing = self.graveyards.facing(g.id);
            out.extend(self.teleport_near(account, [g.x, g.y, g.z, facing]));
        }
        out
    }
}
