/*!
 * @brief Corpse loot in the world (M5 step 5): loot made at the kill for the killer (`Unit::Kill`), the
 * loot window (`Player::SendLoot` with owner rights), money (`HandleLootMoneyOpcode`), release
 * (`DoLootRelease`) and the shorter corpse time of a looted corpse (`AllLootRemovedFromCorpse`).
 * Not yet: taking items (inventory storage), group loot, tapping, skinning.
 */

use tw_db::mysql::prelude::Queryable;
use tw_proto::update_fields::unit::*;
use tw_world::loot::{LOOT_CORPSE, Looter};

use super::*;

/** @brief `UNIT_DYNFLAG_LOOTABLE`. */
pub const UNIT_DYNFLAG_LOOTABLE: u32 = 0x01;
/** @brief `UNIT_FLAG_LOOTING`. */
const UNIT_FLAG_LOOTING: u32 = 0x0000_0400;
/** @brief `MAX_MONEY_AMOUNT`. */
const MAX_MONEY_AMOUNT: u32 = 0x7FFF_FFFF;
/** @brief `INTERACTION_DISTANCE`: the shortest loot distance. */
const INTERACTION_DISTANCE: f32 = 5.0;
/** @brief `LOOT_ERROR_DIDNT_KILL`. */
const LOOT_ERROR_DIDNT_KILL: u8 = 0;
/** @brief `LOOT_ERROR_TOO_FAR`. */
const LOOT_ERROR_TOO_FAR: u8 = 4;

/** @brief `Corpse.Decay.*` and `Rate.Corpse.Decay.Looted`. */
#[derive(Clone, Debug)]
pub struct CorpseDecay {
    /** @brief Seconds by rank: normal, elite, rare elite, world boss, rare. */
    pub by_rank: [u32; 5],
    /** @brief Looted corpse time as a share of the decay time; 0 means a third of the respawn time. */
    pub looted_rate: f32,
}

impl Default for CorpseDecay {
    fn default() -> Self {
        Self { by_rank: [300, 600, 1200, 3600, 900], looted_rate: 0.0 }
    }
}

/** @brief A solo looter: no quest needs items yet (the quest log is M6). */
struct Solo(u32);

impl Looter for Solo {
    fn guid_low(&self) -> u32 {
        self.0
    }
    fn has_quest_for_item(&self, _item: u32) -> bool {
        false
    }
    fn knows_quest(&self, _quest: u32) -> bool {
        false
    }
}

/** @brief `Player::GetTeam` from the race (ChrRaces team): Alliance 469, Horde 67. */
fn team_of(race: u8) -> u32 {
    match race {
        2 | 5 | 6 | 8 | 9 => 67,
        _ => 469,
    }
}

/** @brief `SendLootError`: SMSG_LOOT_RESPONSE with type 0 and an error. */
fn loot_error(guid: u64, error: u8) -> Packet {
    let mut w = Writer::new();
    w.u64(guid).u8(0).u8(error);
    Packet::new(op::SMSG_LOOT_RESPONSE, w.into_bytes())
}

/** @brief SMSG_LOOT_RELEASE_RESPONSE. */
fn loot_release(guid: u64) -> Packet {
    let mut w = Writer::new();
    w.u64(guid).u8(1);
    Packet::new(op::SMSG_LOOT_RELEASE_RESPONSE, w.into_bytes())
}

impl World {
    /** @brief At the kill: corpse time, lootable flag and the killer's loot (`DealDamage` + `Unit::Kill`). */
    pub(super) fn make_corpse_loot(&mut self, index: usize, killer: u32, now: i64) {
        let Some(entry) = self.creatures.unit(index).map(|c| c.entry) else { return };
        let Some(t) = self.creatures.data().template(entry) else { return };
        let (loot_id, gold, rank) = (t.loot_id, (t.gold_min, t.gold_max), t.rank as usize);
        let Some(p) = self.sessions.get(&killer).and_then(|s| s.player.as_ref()) else { return };
        let (looter, team, player_guid) = (Solo(p.guid as u32), team_of(p.race), p.guid);
        let loot = self.loot_tables.creature_loot(loot_id, gold, team, &looter, &self.items, &mut self.rng);
        let decay = i64::from(self.corpse_decay.by_rank.get(rank).copied().unwrap_or(self.corpse_decay.by_rank[0]));
        let Some(c) = self.creatures.unit_mut(index) else { return };
        if loot_id != 0 || gold.1 > 0 {
            c.fields.set(UNIT_DYNAMIC_FLAGS, c.fields.get(UNIT_DYNAMIC_FLAGS) | UNIT_DYNFLAG_LOOTABLE);
        }
        c.loot = Some(loot);
        c.looter = player_guid;
        c.corpse_until = now + decay;
    }

    /** @brief CMSG_LOOT: the loot window of a corpse (`Player::SendLoot`, LOOT_CORPSE). */
    pub(super) fn loot_open(&mut self, account: u32, guid: u64) -> Vec<Packet> {
        let out = self.loot_open_inner(account, guid);
        // Loot reports from the real client could not be reproduced with the probe: say what happened.
        let what: Vec<String> = out.iter().map(|p| format!("{} {}", op::name(p.opcode), p.body.len())).collect();
        eprintln!("mangosd-rs: loot request {guid:#x} from account {account} -> {what:?}");
        out
    }

    /** @brief `loot_open` without the log line. */
    fn loot_open_inner(&mut self, account: u32, guid: u64) -> Vec<Packet> {
        let Some(index) = self.creatures.index_of(guid) else { return vec![loot_release(guid)] };
        let ms = self.world_ms();
        let Some(p) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else { return Vec::new() };
        if p.combat.dead {
            return Vec::new();
        }
        let (me, my_pos) = (p.guid, [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]]);
        let my_reach = f32::from_bits(p.fields.get(UNIT_FIELD_COMBATREACH)).max(1.5);
        let Some(c) = self.creatures.unit_mut(index) else { return vec![loot_error(guid, LOOT_ERROR_DIDNT_KILL)] };
        if c.died_at.is_none() {
            return vec![loot_error(guid, LOOT_ERROR_DIDNT_KILL)];
        }
        let pos = c.position(ms);
        // GetMaxLootDistance, compared in 3D without object sizes.
        let max = (my_reach + 1.333_333_4 + f32::from_bits(c.fields.get(UNIT_FIELD_COMBATREACH)).max(1.5))
            .max(INTERACTION_DISTANCE);
        let d2 = (my_pos[0] - pos[0]).powi(2) + (my_pos[1] - pos[1]).powi(2) + (my_pos[2] - pos[2]).powi(2);
        if d2 > max * max {
            return vec![loot_error(guid, LOOT_ERROR_TOO_FAR)];
        }
        if c.loot.is_none() {
            return vec![loot_release(guid)];
        }
        let mut w = Writer::new();
        w.u64(guid).u8(LOOT_CORPSE);
        match &c.loot {
            Some(loot) if c.looter == me => {
                w.bytes(&self.loot_tables.view(loot, &Solo(me as u32), &self.items));
            }
            // NONE_PERMISSION: no gold, no items.
            _ => {
                w.u32(0).u8(0);
            }
        }
        let p = self.player_mut(account).expect("player");
        p.loot_guid = Some(guid);
        p.fields.set(UNIT_FIELD_FLAGS, p.fields.get(UNIT_FIELD_FLAGS) | UNIT_FLAG_LOOTING);
        vec![Packet::new(op::SMSG_LOOT_RESPONSE, w.into_bytes())]
    }

    /** @brief CMSG_LOOT_MONEY: the whole gold to the solo looter, the window is told it is gone. */
    pub(super) fn loot_money(&mut self, account: u32) -> Vec<Packet> {
        let Some(guid) = self.player_mut(account).and_then(|p| p.loot_guid) else { return Vec::new() };
        let Some(index) = self.creatures.index_of(guid) else { return Vec::new() };
        let me = self.player_mut(account).map_or(0, |p| p.guid);
        let Some(c) = self.creatures.unit_mut(index) else { return Vec::new() };
        if c.died_at.is_none() || c.looter != me {
            return Vec::new();
        }
        let Some(loot) = &mut c.loot else { return Vec::new() };
        let gold = std::mem::take(&mut loot.gold);
        let p = self.player_mut(account).expect("player");
        let money = (p.fields.get(PLAYER_FIELD_COINAGE).saturating_add(gold)).min(MAX_MONEY_AMOUNT);
        p.fields.set(PLAYER_FIELD_COINAGE, money);
        let low = p.guid as u32;
        if let Err(e) = self
            .chars
            .get_conn()
            .and_then(|mut c| c.exec_drop("UPDATE characters SET money = ? WHERE guid = ?", (money, low)))
        {
            eprintln!("mangosd-rs: saving money of {low}: {e}");
        }
        vec![Packet::new(op::SMSG_LOOT_CLEAR_MONEY, Vec::new())]
    }

    /** @brief CMSG_LOOT_RELEASE (`DoLootRelease` for a creature). */
    pub(super) fn loot_release(&mut self, account: u32) -> Vec<Packet> {
        let now = unix_now();
        let Some(p) = self.player_mut(account) else { return Vec::new() };
        let Some(guid) = p.loot_guid.take() else { return Vec::new() };
        p.fields.set(UNIT_FIELD_FLAGS, p.fields.get(UNIT_FIELD_FLAGS) & !UNIT_FLAG_LOOTING);
        let reply = vec![loot_release(guid)];
        let Some(index) = self.creatures.index_of(guid) else { return reply };
        let respawn_secs = i64::from(self.creatures.spawn(index).respawn_secs.0);
        let rate = self.corpse_decay.looted_rate;
        let rank = self.creatures.unit(index).and_then(|c| self.creatures.data().template(c.entry)).map_or(0, |t| t.rank);
        let corpse_secs = i64::from(self.corpse_decay.by_rank.get(rank as usize).copied().unwrap_or(300));
        let Some(c) = self.creatures.unit_mut(index) else { return reply };
        if c.died_at.is_none() || !c.loot.as_ref().is_some_and(|l| l.is_looted()) {
            return reply;
        }
        // AllLootRemovedFromCorpse: a looted corpse goes sooner.
        let looted = if rate > 0.0 { (corpse_secs as f32 * rate) as i64 } else { respawn_secs / 3 };
        let died = c.died_at.unwrap_or(now);
        let left = c.corpse_until - now;
        if died + respawn_secs >= now {
            if respawn_secs > corpse_secs || left > looted {
                c.corpse_until = now + looted;
            }
        } else {
            c.corpse_until = now;
        }
        c.fields.set(UNIT_DYNAMIC_FLAGS, c.fields.get(UNIT_DYNAMIC_FLAGS) & !UNIT_DYNFLAG_LOOTABLE);
        c.loot = None;
        self.pending_values.insert(index);
        reply
    }
}
