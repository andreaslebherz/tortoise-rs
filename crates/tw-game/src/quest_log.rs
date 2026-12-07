/*!
 * @brief Quest status rows and the quest log slots `Player::_LoadQuestStatus` fills at login. The quest
 * system proper (accept, progress, reward) is M6.
 */

use std::collections::HashMap;

use tw_db::CRow;
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, PooledConn};

pub const MAX_QUEST_LOG_SIZE: usize = 20;
pub const QUEST_STATUS_COMPLETE: u32 = 1;
pub const QUEST_STATUS_INCOMPLETE: u32 = 3;
pub const QUEST_STATUS_FAILED: u32 = 5;
const MAX_QUEST_STATUS: u32 = 6;
const QUEST_STATE_COMPLETE: u32 = 1;
const QUEST_STATE_FAIL: u32 = 2;

/** @brief The quest template columns login needs. */
#[derive(Clone, Copy, Debug, Default)]
pub struct QuestInfo {
    pub repeatable: bool,
    pub timed: bool,
    pub rew_spell_cast: u32,
}

/** @brief Quest templates by id. */
pub fn load_quests(world: &Pool) -> Result<HashMap<u32, QuestInfo>, String> {
    let mut c = world.get_conn().map_err(|e| e.to_string())?;
    let rows: Vec<(u32, u32, u32, u32)> = c
        .query("SELECT entry, SpecialFlags, LimitTime, RewSpellCast FROM quest_template")
        .map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .map(|(id, flags, limit, spell)| {
            (id, QuestInfo { repeatable: flags & 1 != 0, timed: limit > 0, rew_spell_cast: spell })
        })
        .collect())
}

/** @brief Quest log: per slot (quest id, counters + state, timer); plus rewarded quests' spells. */
#[derive(Clone, Debug, Default)]
pub struct QuestLog {
    pub slots: [(u32, u32, u32); MAX_QUEST_LOG_SIZE],
    /** @brief `RewSpellCast` of rewarded quests, in load order (`LearnQuestRewardedSpells`). */
    pub rewarded_spells: Vec<u32>,
}

impl QuestLog {
    /** @brief `_LoadQuestStatus`, rows in table order. */
    pub fn load(c: &mut PooledConn, guid: u32, quests: &HashMap<u32, QuestInfo>) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let rows: Vec<CRow> = c
            .exec_iter(
                "SELECT quest, status, rewarded, explored, timer, mobcount1, mobcount2, mobcount3, mobcount4 \
                 FROM character_queststatus WHERE guid = ?",
                (guid,),
            )
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        let mut log = QuestLog::default();
        let mut slot = 0;
        for r in rows {
            let id = r.u32(0);
            let Some(q) = quests.get(&id) else { continue };
            let status = if r.u32(1) < MAX_QUEST_STATUS { r.u32(1) } else { 0 };
            let rewarded = r.u32(2) as u8 > 0;
            let explored = r.u32(3) as u8 > 0;
            let mut time = r.u64(4) as u32;
            if !(q.timed && !rewarded && status != 0) {
                time = 0;
            }
            if slot < MAX_QUEST_LOG_SIZE
                && matches!(status, QUEST_STATUS_INCOMPLETE | QUEST_STATUS_COMPLETE | QUEST_STATUS_FAILED)
                && (!rewarded || q.repeatable)
            {
                let mut state = 0u32;
                if explored || status == QUEST_STATUS_COMPLETE {
                    state |= QUEST_STATE_COMPLETE << 24;
                }
                if status == QUEST_STATUS_FAILED {
                    state |= QUEST_STATE_FAIL << 24;
                }
                for k in 0..4 {
                    let count = r.u32(5 + k);
                    if count != 0 {
                        state &= !(0x3F << (k * 6));
                        state |= u32::from(count as u8) << (k * 6);
                    }
                }
                log.slots[slot] = (id, state, time);
                slot += 1;
            }
            if rewarded && q.rew_spell_cast != 0 {
                log.rewarded_spells.push(q.rew_spell_cast);
            }
        }
        Ok(log)
    }
}
