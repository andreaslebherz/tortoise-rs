/*!
 * @brief A character's reputation list as `ReputationMgr::LoadFromDB` builds it and
 * `SendInitialReputations` sends it (SMSG_INITIALIZE_FACTIONS). Forced reactions from auras are left out
 * until auras exist.
 */

use std::collections::BTreeMap;

use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, Row, params};
use tw_proto::opcodes::SMSG_INITIALIZE_FACTIONS;
use tw_proto::{Packet, Writer};

/** @brief Faction state flags (`FactionFlags`). */
const FACTION_FLAG_VISIBLE: u32 = 0x01;
const FACTION_FLAG_AT_WAR: u32 = 0x02;
const FACTION_FLAG_HIDDEN: u32 = 0x04;
const FACTION_FLAG_INVISIBLE_FORCED: u32 = 0x08;
const FACTION_FLAG_PEACE_FORCED: u32 = 0x10;
const FACTION_FLAG_INACTIVE: u32 = 0x20;
/** @brief `ReputationMgr::PointsInRank` and `Reputation_Cap`. */
const POINTS_IN_RANK: [i32; 8] = [36000, 3000, 3000, 3000, 6000, 12000, 21000, 1000];
const REPUTATION_CAP: i32 = 42999;
/** @brief `REP_HATED`, `REP_HOSTILE`. */
const REP_HATED: u8 = 0;
const REP_HOSTILE: u8 = 1;
/** @brief The packet announces 64 entries; this core writes list ids up to 69 (Turtle's added factions). */
const ANNOUNCED: u32 = 64;
const WRITTEN: usize = 69;

/** @brief One row of the `faction` table (Faction.dbc in the database). */
#[derive(Clone, Debug, Default)]
pub struct Faction {
    pub id: u32,
    pub list_id: i32,
    pub race_mask: [u32; 4],
    pub class_mask: [u32; 4],
    pub base_value: [i32; 4],
    pub flags: [u32; 4],
}

impl Faction {
    /** @brief `GetIndexFitTo`: the first of the four slots that matches race and class. */
    fn index_for(&self, race_mask: u32, class_mask: u32) -> Option<usize> {
        (0..4).find(|&i| {
            (self.race_mask[i] == 0 || self.race_mask[i] & race_mask != 0)
                && (self.class_mask[i] == 0 || self.class_mask[i] & class_mask != 0)
        })
    }
}

/** @brief `ReputationToRank`. */
fn rank(standing: i32) -> u8 {
    let mut limit = REPUTATION_CAP + 1;
    for i in (0..8).rev() {
        limit -= POINTS_IN_RANK[i];
        if standing >= limit {
            return i as u8;
        }
    }
    0
}

/** @brief All factions by id. */
pub struct Factions {
    by_id: BTreeMap<u32, Faction>,
}

/** @brief Column `i` of a row, or the type's default for NULL or a failed conversion. */
fn col<T: tw_db::mysql::prelude::FromValue + Default>(row: &mut Row, i: usize) -> T {
    row.take_opt(i).and_then(Result::ok).unwrap_or_default()
}

impl Factions {
    /** @brief Loads the `faction` table. */
    pub fn load(world: &Pool) -> Result<Self, String> {
        let by_id = world
            .get_conn()
            .map_err(|e| e.to_string())?
            .query::<Row, _>(
                "SELECT id, reputation_list_id, base_rep_race_mask1, base_rep_race_mask2, \
                 base_rep_race_mask3, base_rep_race_mask4, base_rep_class_mask1, base_rep_class_mask2, \
                 base_rep_class_mask3, base_rep_class_mask4, base_rep_value1, base_rep_value2, \
                 base_rep_value3, base_rep_value4, reputation_flags1, reputation_flags2, \
                 reputation_flags3, reputation_flags4 FROM faction",
            )
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|mut r| {
                let mut f = Faction {
                    id: col(&mut r, 0),
                    list_id: col(&mut r, 1),
                    ..Faction::default()
                };
                for i in 0..4 {
                    f.race_mask[i] = col(&mut r, 2 + i);
                    f.class_mask[i] = col(&mut r, 6 + i);
                    f.base_value[i] = col(&mut r, 10 + i);
                    f.flags[i] = col(&mut r, 14 + i);
                }
                (f.id, f)
            })
            .collect();
        Ok(Self { by_id })
    }

    /**
     * @brief The list a character logs in with: list id -> (flags, standing). `stored` are the rows of
     * `character_reputation` (faction, standing, flags) in the order the database returns them.
     */
    pub fn initial_list(
        &self,
        race: u8,
        class: u8,
        stored: &[(u32, i32, u32)],
    ) -> BTreeMap<i32, (u32, i32)> {
        let race_mask = 1u32 << (u32::from(race).saturating_sub(1));
        let class_mask = 1u32 << (u32::from(class).saturating_sub(1));
        let base = |f: &Faction| {
            f.index_for(race_mask, class_mask)
                .map_or(0, |i| f.base_value[i])
        };
        // Initialize: every faction with a list id, default flags for this race and class.
        let mut list: BTreeMap<i32, (u32, i32)> = self
            .by_id
            .values()
            .filter(|f| f.list_id >= 0)
            .map(|f| {
                let flags = f.index_for(race_mask, class_mask).map_or(0, |i| f.flags[i]);
                (f.list_id, (flags, 0))
            })
            .collect();
        for &(id, standing, db_flags) in stored {
            let Some(f) = self.by_id.get(&id).filter(|f| f.list_id >= 0) else {
                continue;
            };
            let state = list.entry(f.list_id).or_insert((0, 0));
            state.1 = standing;
            let flags = &mut state.0;
            let locked = *flags & (FACTION_FLAG_INVISIBLE_FORCED | FACTION_FLAG_HIDDEN) != 0;
            if db_flags & FACTION_FLAG_VISIBLE != 0 && !locked {
                *flags |= FACTION_FLAG_VISIBLE;
            }
            if db_flags & FACTION_FLAG_INACTIVE != 0
                && !locked
                && *flags & FACTION_FLAG_VISIBLE != 0
            {
                *flags |= FACTION_FLAG_INACTIVE;
            }
            // SetAtWar on the state itself: no hidden check; peace-forced blocks war above hated.
            let set_war = |flags: &mut u32, on: bool| {
                if on && *flags & FACTION_FLAG_PEACE_FORCED != 0 && rank(standing) > REP_HATED {
                    return;
                }
                if on {
                    *flags |= FACTION_FLAG_AT_WAR;
                } else {
                    *flags &= !FACTION_FLAG_AT_WAR;
                }
            };
            if db_flags & FACTION_FLAG_AT_WAR != 0 {
                set_war(flags, true);
            } else if *flags & FACTION_FLAG_VISIBLE != 0 {
                set_war(flags, false);
            }
            if rank(base(f) + standing) <= REP_HOSTILE {
                set_war(flags, true);
            }
        }
        list
    }
}

/** @brief A character's stored reputations, in database order. */
pub fn load_stored(chars: &Pool, guid: u32) -> Result<Vec<(u32, i32, u32)>, tw_db::mysql::Error> {
    chars.get_conn()?.exec_map(
        "SELECT faction, standing, flags FROM character_reputation WHERE guid = :guid",
        params! { "guid" => guid },
        |(f, s, fl): (u32, i64, u32)| (f, s as i32, fl),
    )
}

/** @brief SMSG_INITIALIZE_FACTIONS: entries in list-id order, gaps and the tail up to 69 zero-filled. */
pub fn initialize_factions(list: &BTreeMap<i32, (u32, i32)>) -> Packet {
    let mut w = Writer::new();
    w.u32(ANNOUNCED);
    let mut next = 0i32;
    for (&id, &(flags, standing)) in list {
        while next < id {
            w.u8(0).u32(0);
            next += 1;
        }
        w.u8(flags as u8).u32(standing as u32);
        next += 1;
    }
    while next < WRITTEN as i32 {
        w.u8(0).u32(0);
        next += 1;
    }
    Packet::new(SMSG_INITIALIZE_FACTIONS, w.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Rank boundaries: neutral starts at 0, hostile below -3000, exalted at 42000. */
    fn ranks() {
        assert_eq!(rank(0), 3);
        assert_eq!(rank(-1), 2);
        assert_eq!(rank(-3001), 1);
        assert_eq!(rank(42000), 7);
        assert_eq!(rank(-42000), 0);
    }
}
