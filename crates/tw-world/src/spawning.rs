/*!
 * @brief Which spawns of `creature` and `gameobject` exist right now: game events (`game_event_creature`,
 * `game_event_gameobject`: positive event = only while it runs, negative = only while it does not) and
 * pools (`PoolGroup::SpawnObject`: a pool spawns up to `max_limit` of its members, rolling explicit chances
 * first, then equal chances; mother pools pick child pools the same way).
 *
 * The pool rolls use this server's own generator, so the chosen members differ from the C++ server's until
 * the random stream is shared (M5). Hard-coded (scripted) events count as inactive.
 */

use std::collections::{BTreeMap, BTreeSet, HashSet};

use tw_common::rng::MtRand;
use tw_db::mysql::prelude::Queryable;
use tw_db::mysql::{Pool, Row};

/** @brief `default_year_length` in minutes: yearly events get leap-day correction. */
const YEAR_MINUTES: i64 = 525_600;
/** @brief Seconds per day. */
const DAY: i64 = 86_400;

/** @brief One `game_event` row. */
#[derive(Clone, Debug)]
pub struct GameEvent {
    pub entry: u32,
    pub start: i64,
    pub end: i64,
    pub occurence: i64,
    pub length: i64,
    pub hardcoded: bool,
    pub disabled: bool,
    pub required_phase: u32,
}

impl GameEvent {
    /** @brief `CheckOneGameEvent` with the leap-day correction of `LoadFromDB`. */
    pub fn active(&self, now: i64, content_phase: u32) -> bool {
        if self.hardcoded
            || self.disabled
            || self.required_phase > content_phase
            || self.length == 0
        {
            return false;
        }
        let leap = if self.occurence == YEAR_MINUTES && self.length < YEAR_MINUTES {
            leap_days_between(self.start, now)
        } else {
            0
        };
        self.start <= now
            && now < self.end
            && (now - self.start - leap * DAY).rem_euclid(self.occurence * 60) < self.length * 60
    }
}

/** @brief Year (UTC) of a unix time, Hinnant's civil-from-days. */
fn year_of(unix: i64) -> i64 {
    let z = unix.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(m <= 2)
}

/** @brief Leap years from the start year up to (not including) the current year, as `LoadFromDB` counts. */
fn leap_days_between(start: i64, now: i64) -> i64 {
    let leap = |y: i64| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    (year_of(start)..year_of(now)).filter(|&y| leap(y)).count() as i64
}

/** @brief A pool member: an object guid or a child pool, with its chance (0 = equal chance). */
#[derive(Clone, Copy, Debug)]
enum Member {
    Creature(u32),
    GameObject(u32),
    Pool(u32),
}

/** @brief Spawns hidden at the moment: by events, or pooled and not chosen. */
#[derive(Default, Debug)]
pub struct Hidden {
    pub creatures: HashSet<u32>,
    pub gameobjects: HashSet<u32>,
}

/** @brief Column `i` of a row, or the type's default for NULL or a failed conversion. */
fn col<T: tw_db::mysql::prelude::FromValue + Default>(row: &mut Row, i: usize) -> T {
    row.take_opt(i).and_then(Result::ok).unwrap_or_default()
}

/** @brief Works out the hidden spawns for `now` (unix seconds) and a content phase. */
pub fn hidden_spawns(
    world: &Pool,
    now: i64,
    content_phase: u32,
    seed: u32,
) -> Result<Hidden, String> {
    let e = |e: tw_db::mysql::Error| e.to_string();
    let mut c = world.get_conn().map_err(e)?;
    let events: Vec<GameEvent> = c
        .query::<Row, _>(
            "SELECT entry, UNIX_TIMESTAMP(start_time), UNIX_TIMESTAMP(end_time), occurence, length, \
             hardcoded, disabled, required_phase FROM game_event",
        )
        .map_err(e)?
        .into_iter()
        .map(|mut r| GameEvent {
            entry: col(&mut r, 0),
            start: col(&mut r, 1),
            end: col(&mut r, 2),
            occurence: col(&mut r, 3),
            length: col(&mut r, 4),
            hardcoded: col::<u8>(&mut r, 5) != 0,
            disabled: col::<u8>(&mut r, 6) != 0,
            required_phase: col(&mut r, 7),
        })
        .collect();
    let active: HashSet<i64> = events
        .iter()
        .filter(|ev| ev.active(now, content_phase))
        .map(|ev| i64::from(ev.entry))
        .collect();
    let mut hidden = Hidden::default();
    let event_hidden = |event: i64| {
        if event > 0 {
            !active.contains(&event)
        } else {
            active.contains(&-event)
        }
    };
    for (guid, event) in c
        .query::<(u32, i64), _>("SELECT guid, event FROM game_event_creature")
        .map_err(e)?
    {
        if event_hidden(event) {
            hidden.creatures.insert(guid);
        }
    }
    for (guid, event) in c
        .query::<(u32, i64), _>("SELECT guid, event FROM game_event_gameobject")
        .map_err(e)?
    {
        if event_hidden(event) {
            hidden.gameobjects.insert(guid);
        }
    }

    // Pools: members per pool in load order (guid order, as C++ fills its groups from ordered queries).
    let limits: BTreeMap<u32, u32> = c
        .query("SELECT entry, max_limit FROM pool_template")
        .map_err(e)?
        .into_iter()
        .collect();
    let mut members: BTreeMap<u32, Vec<(Member, f32)>> = BTreeMap::new();
    let mut pooled_creatures = BTreeSet::new();
    let mut pooled_objects = BTreeSet::new();
    let creature_rows: Vec<(u32, u32, f32)> = c
        .query(
            "SELECT guid, pool_entry, chance FROM pool_creature UNION ALL \
             SELECT c.guid, p.pool_entry, p.chance FROM pool_creature_template p \
             JOIN creature c ON c.id = p.id ORDER BY 1",
        )
        .map_err(e)?;
    for (guid, pool, chance) in creature_rows {
        pooled_creatures.insert(guid);
        members
            .entry(pool)
            .or_default()
            .push((Member::Creature(guid), chance));
    }
    let object_rows: Vec<(u32, u32, f32)> = c
        .query(
            "SELECT guid, pool_entry, chance FROM pool_gameobject UNION ALL \
             SELECT g.guid, p.pool_entry, p.chance FROM pool_gameobject_template p \
             JOIN gameobject g ON g.id = p.id ORDER BY 1",
        )
        .map_err(e)?;
    for (guid, pool, chance) in object_rows {
        pooled_objects.insert(guid);
        members
            .entry(pool)
            .or_default()
            .push((Member::GameObject(guid), chance));
    }
    let mut children = HashSet::new();
    let pool_rows: Vec<(u32, u32, f32)> = c
        .query("SELECT pool_id, mother_pool, chance FROM pool_pool ORDER BY pool_id")
        .map_err(e)?;
    for (pool, mother, chance) in pool_rows {
        children.insert(pool);
        members
            .entry(mother)
            .or_default()
            .push((Member::Pool(pool), chance));
    }

    let mut rng = MtRand::from_seed(seed);
    let mut spawned_creatures = HashSet::new();
    let mut spawned_objects = HashSet::new();
    for &pool in limits.keys().filter(|p| !children.contains(p)) {
        spawn_pool(
            pool,
            &limits,
            &members,
            &mut rng,
            &mut spawned_creatures,
            &mut spawned_objects,
        );
    }
    hidden.creatures.extend(
        pooled_creatures
            .into_iter()
            .filter(|g| !spawned_creatures.contains(g)),
    );
    hidden.gameobjects.extend(
        pooled_objects
            .into_iter()
            .filter(|g| !spawned_objects.contains(g)),
    );
    Ok(hidden)
}

/**
 * @brief `PoolManager::SpawnPool`: each member kind (pools, game objects, creatures) is its own group
 * with the pool's limit; each group rolls `limit` times (`RollOne`).
 */
fn spawn_pool(
    pool: u32,
    limits: &BTreeMap<u32, u32>,
    members: &BTreeMap<u32, Vec<(Member, f32)>>,
    rng: &mut MtRand,
    creatures: &mut HashSet<u32>,
    objects: &mut HashSet<u32>,
) {
    let limit = limits.get(&pool).copied().unwrap_or(0);
    let all = members.get(&pool).cloned().unwrap_or_default();
    // C++ order: SpawnPoolGroup<Pool>, <GameObject>, <Creature>.
    for group in 0..3 {
        let entries: Vec<(Member, f32)> = all
            .iter()
            .copied()
            .filter(|(m, _)| {
                matches!(
                    (group, m),
                    (0, Member::Pool(_)) | (1, Member::GameObject(_)) | (2, Member::Creature(_))
                )
            })
            .collect();
        if entries.is_empty() {
            continue;
        }
        let mut taken: HashSet<usize> = HashSet::new();
        for _ in 0..limit {
            let Some(i) = roll_one(&entries, &taken, rng) else {
                continue;
            };
            taken.insert(i);
            match entries[i].0 {
                Member::Creature(g) => {
                    creatures.insert(g);
                }
                Member::GameObject(g) => {
                    objects.insert(g);
                }
                Member::Pool(p) => spawn_pool(p, limits, members, rng, creatures, objects),
            }
        }
    }
}

/** @brief `PoolGroup::RollOne`: explicit chances by one roll in [0, 100), else a random equal-chance entry. */
fn roll_one(entries: &[(Member, f32)], taken: &HashSet<usize>, rng: &mut MtRand) -> Option<usize> {
    let explicit: Vec<usize> = (0..entries.len()).filter(|&i| entries[i].1 > 0.0).collect();
    if !explicit.is_empty() {
        let mut roll = rng.frand(0.0, 100.0);
        for &i in &explicit {
            roll -= entries[i].1;
            if roll < 0.0 && !taken.contains(&i) {
                return Some(i);
            }
        }
    }
    let equal: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].1 == 0.0 && !taken.contains(&i))
        .collect();
    if equal.is_empty() {
        return None;
    }
    Some(equal[rng.urand(0, equal.len() as u32 - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Years from unix time, leap days between. */
    fn years() {
        assert_eq!(year_of(0), 1970);
        assert_eq!(year_of(1_796_630_400), 2026); // 2026-12-07
        // 2005 up to 2026: 2008, 2012, 2016, 2020, 2024.
        assert_eq!(leap_days_between(1_104_537_600, 1_796_630_400), 5);
    }

    #[test]
    /** @brief A weekly two-hour event, inside and outside its window. */
    fn weekly_window() {
        let ev = GameEvent {
            entry: 1,
            start: 0,
            end: i64::MAX,
            occurence: 7 * 24 * 60,
            length: 120,
            hardcoded: false,
            disabled: false,
            required_phase: 0,
        };
        assert!(ev.active(3600, 4));
        assert!(!ev.active(3 * 3600, 4));
        assert!(ev.active(7 * DAY + 60, 4));
    }
}
