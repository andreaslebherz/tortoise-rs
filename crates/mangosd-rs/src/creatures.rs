/*!
 * @brief Creatures of the open world as M4 has them: standing at their spawn points, fields built on first
 * sight, found through each map's cell index.
 */

use std::collections::{BTreeMap, BTreeSet, HashMap};

use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;
use tw_kernel::fields::Fields;
use tw_kernel::spatial::SpatialIndex;
use tw_proto::update_fields::unit;
use tw_world::creature::{CreatureData, SPAWN_FLAG_DISABLED};

/** @brief `Visibility.Distance.Grey.Unit`: extra yards before a visible unit goes out of range. */
const GREY_DISTANCE: f32 = 1.0;
/** @brief Upper bound of two bounding radii, to preselect spawns before their fields exist. */
const SIZE_MARGIN: f32 = 20.0;

/** @brief A creature built from a spawn. */
pub struct Built {
    pub entry: u32,
    /** @brief The object guid with the chosen entry. */
    pub guid: u64,
    pub fields: Fields,
    /** @brief Dead until its respawn time: not shown to the living. */
    pub waiting: bool,
    /** @brief In melee combat: the target and the swing timer. */
    pub fight: Option<Fight>,
    /** @brief Died at (unix seconds); the corpse stays until the decay time. */
    pub died_at: Option<i64>,
    /** @brief Position at the end of the last finished move (x, y, z, orientation). */
    pub pos: [f32; 4],
    /** @brief A running move. */
    pub motion: Option<Motion>,
    /** @brief Corpse loot, made at the kill. */
    pub loot: Option<tw_world::loot::Loot>,
    /** @brief Player GUID with the loot right (the killer). */
    pub looter: u64,
    /** @brief Corpse stays until (unix seconds). */
    pub corpse_until: i64,
    /** @brief Aura state (default auras); None while waiting for a respawn. */
    pub auras: Option<tw_game::aura::UnitAuras>,
    /** @brief Running from fear (`FleeingMovementGenerator`). */
    pub flee: Option<Flee>,
    /** @brief The AI spell list (made at the first fight update). */
    pub ai: Option<crate::world::creature_cast::CreatureAi>,
    /** @brief The spell being cast. */
    pub cast: Option<crate::world::creature_cast::CreatureCast>,
    /** @brief `m_regenTimer`. */
    pub regen_ms: i32,
    /** @brief `m_lastManaUseTimer`: the five-second rule after a cast that cost mana. */
    pub last_mana_use_ms: u32,
}

/** @brief State of `FearMovementGenerator<Creature>` (untimed: fear auras pass no time). */
#[derive(Clone, Copy, Debug)]
pub struct Flee {
    /** @brief The unit it runs from (`i_frightGuid`). */
    pub fright: u64,
    /** @brief `i_nextCheckTime`: ms until the next flee point may be picked. */
    pub next_check_ms: i32,
    /** @brief `i_initialFleeTime`: while running, the first point leads away from the fright. */
    pub initial_ms: i32,
    /** @brief `_timeInitDone`. */
    pub time_init_done: bool,
    /** @brief `_pointInitDone`. */
    pub point_init_done: bool,
}

/** @brief A linear spline along path points, timed as `MoveSpline` times it. */
#[derive(Clone, Debug)]
pub struct Motion {
    /** @brief Path points; the first is where the move started. */
    pub points: Vec<[f32; 3]>,
    /** @brief Time (ms after start) at each point, as `Spline::initLengths` with `CommonInitializer`. */
    pub times: Vec<u32>,
    pub start_ms: u32,
    pub id: u32,
    /** @brief Final facing angle (MoveSplineFlag::Final_Angle), if any. */
    pub facing: Option<f32>,
}

impl Motion {
    /** @brief A move along `points` at `speed` yards per second. */
    pub fn new(points: Vec<[f32; 3]>, speed: f32, start_ms: u32, id: u32, facing: Option<f32>) -> Self {
        let inv = 1000.0f32 / speed;
        // C++ starts the clock at 1 ms (minimal_duration) and adds each segment in an int32 += float.
        let mut time: i32 = 1;
        let mut times = vec![0u32];
        for w in points.windows(2) {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            time = (time as f32 + len * inv) as i32;
            times.push(time as u32);
        }
        Self { points, times, start_ms, id, facing }
    }

    /** @brief Total duration (ms). */
    pub fn duration(&self) -> u32 {
        self.times.last().copied().unwrap_or(0)
    }

    /** @brief The last point. */
    pub fn destination(&self) -> [f32; 3] {
        *self.points.last().expect("a spline has points")
    }

    /** @brief Position and facing `t` ms after the start (`ComputePosition` of a linear spline). */
    fn at(&self, t: u32) -> [f32; 4] {
        let n = self.points.len();
        let seg = (0..n - 1).rev().find(|&i| self.times[i] <= t).unwrap_or(0);
        let (a, b) = (self.points[seg], self.points[seg + 1]);
        let seg_time = self.times[seg + 1] as i32 - self.times[seg] as i32;
        let u = if seg_time > 0 { (t as i32 - self.times[seg] as i32) as f32 / seg_time as f32 } else { 1.0 };
        let p = |i: usize| a[i] + (b[i] - a[i]) * u;
        [p(0), p(1), p(2), (b[1] - a[1]).atan2(b[0] - a[0])]
    }
}

impl Built {
    /** @brief Where the creature is at world time `ms`, without folding a finished move. */
    pub fn peek_position(&self, ms: u32) -> [f32; 4] {
        match &self.motion {
            Some(m) if ms.wrapping_sub(m.start_ms) < m.duration() => m.at(ms.wrapping_sub(m.start_ms)),
            Some(m) => {
                let mut end = m.at(m.duration());
                if let Some(o) = m.facing {
                    end[3] = o;
                }
                end
            }
            None => self.pos,
        }
    }

    /** @brief Where the creature is at world time `ms` (moves that ended are folded into `pos`). */
    pub fn position(&mut self, ms: u32) -> [f32; 4] {
        if let Some(m) = &self.motion {
            let t = ms.wrapping_sub(m.start_ms);
            if t < m.duration() {
                return m.at(t);
            }
            let mut end = m.at(m.duration());
            if let Some(o) = m.facing {
                end[3] = o;
            }
            self.pos = end;
            self.motion = None;
        }
        self.pos
    }

    /** @brief Whether a move is still running at world time `ms` (`!movespline->Finalized()`). */
    pub fn moving(&mut self, ms: u32) -> bool {
        self.position(ms);
        self.motion.is_some()
    }
}

/** @brief A creature's melee fight. */
#[derive(Clone, Copy, Debug, Default)]
pub struct Fight {
    pub target: u64,
    pub swing_ms: i32,
    /** @brief Chase: target position when the last path was built (`m_fTargetLast*`). */
    pub chase_last: [f32; 3],
    /** @brief Chase: ms until the next distance check (`m_checkDistanceTimer`). */
    pub chase_check_ms: i32,
    /** @brief Chase: a new path is wanted (`m_bRecalculateTravel`). */
    pub recalc: bool,
    /** @brief Chase: build the path on this update (`SetNeedAsyncUpdate`). */
    pub need_path: bool,
    /** @brief Where the creature stood when combat began (`m_combatStart*`). */
    pub combat_start: [f32; 3],
    /** @brief Last leash extension (unix seconds). */
    pub leash_ext: i64,
    /** @brief Ms until a standing chaser extends its leash again (`m_leashExtensionTimer`). */
    pub leash_timer_ms: i32,
    /** @brief The last chase path reached the target (`IsReachable`). */
    pub reachable: bool,
    /** @brief Ms the target has been unreachable (`m_TargetNotReachableTimer`). */
    pub unreachable_ms: i32,
    /** @brief `CSTATE_ALREADY_CALL_ASSIST`: assistance was called (or the creature came to assist). */
    pub called_assist: bool,
    /** @brief Ms until the next `CallForHelp` check (`m_callForHelpTimer`). */
    pub help_timer_ms: i32,
    /** @brief When this creature joined its target's hostile list; higher is newer (`insertFirst`). */
    pub hate_seq: u64,
}

/** @brief Spawns by map and the creatures built from them. */
pub struct Creatures {
    data: CreatureData,
    /** @brief Map id -> spawn indices (into `data.spawns`) by cell. */
    by_map: HashMap<u32, SpatialIndex<usize>>,
    /** @brief Spawn index -> creature; `None` for a spawn that cannot be built. */
    built: HashMap<usize, Option<Built>>,
    /** @brief Spawn low guid -> spawn index. */
    by_low: HashMap<u32, usize>,
    /** @brief Spawn guid -> respawn time (unix seconds) from `creature_respawn`. */
    respawn: HashMap<u32, i64>,
    /** @brief Visibility distance in yards. */
    range: f32,
}

impl Creatures {
    /** @brief Indexes the existing spawns by map and reads pending respawn times of the open world. */
    pub fn new(
        data: CreatureData,
        hidden: &std::collections::HashSet<u32>,
        chars: &Pool,
        range: f32,
    ) -> Result<Self, String> {
        let mut by_map: HashMap<u32, SpatialIndex<usize>> = HashMap::new();
        for (i, s) in data.spawns.iter().enumerate() {
            // Event-bound and unchosen pooled spawns do not exist at the moment.
            if s.spawn_flags & SPAWN_FLAG_DISABLED == 0 && !hidden.contains(&s.guid) {
                by_map
                    .entry(s.map)
                    .or_default()
                    .insert(i, s.pos[0], s.pos[1]);
            }
        }
        let respawn = chars
            .get_conn()
            .map_err(|e| e.to_string())?
            .query_map(
                "SELECT guid, respawntime FROM creature_respawn WHERE instance = 0",
                |(g, t): (u32, i64)| (g, t),
            )
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
        let by_low = data.spawns.iter().enumerate().map(|(i, s)| (s.guid, i)).collect();
        Ok(Self {
            data,
            by_map,
            by_low,
            built: HashMap::new(),
            respawn,
            range,
        })
    }

    /** @brief Builds a spawn's creature once; later calls return the cached one. */
    fn build(&mut self, index: usize, now: i64, game: &tw_game::data::GameData) -> Option<&Built> {
        let data = &self.data;
        let respawn = &self.respawn;
        self.built
            .entry(index)
            .or_insert_with(|| {
                let spawn = &data.spawns[index];
                let waiting = respawn.get(&spawn.guid).is_some_and(|&t| t > now);
                let built = data.choose(spawn).and_then(|choice| {
                    let mut fields = data.build_fields(spawn, choice, waiting)?;
                    let mut unit_auras = None;
                    if !waiting {
                        // LoadCreatureAddon: the addon's (or template's) auras.
                        let auras = data.default_auras(spawn.guid, choice.entry).to_vec();
                        let guid = tw_world::creature::CreatureData::unit_guid(choice.entry, spawn.guid);
                        unit_auras = Some(tw_world::creature::apply_default_auras(
                            &mut fields,
                            game,
                            guid,
                            choice.level,
                            &auras,
                        ));
                    }
                    fields.sync_mirror();
                    Some(Built {
                        entry: choice.entry,
                        guid: tw_world::creature::CreatureData::unit_guid(choice.entry, spawn.guid),
                        fields,
                        waiting,
                        fight: None,
                        died_at: None,
                        pos: spawn.pos,
                        motion: None,
                        loot: None,
                        looter: 0,
                        corpse_until: 0,
                        auras: unit_auras,
                        flee: None,
                        ai: None,
                        cast: None,
                        regen_ms: 200,
                        last_mana_use_ms: 0,
                    })
                });
                if built.is_none() {
                    eprintln!(
                        "mangosd-rs: creature spawn {} (ids {:?}) cannot be built",
                        spawn.guid, spawn.ids
                    );
                }
                built
            })
            .as_ref()
    }

    /**
     * @brief The creatures a living player at `pos` sees (`isWithinVisibilityDistanceOf`: 2D distance
     * within range plus both bounding radii, one grey yard more for those already visible), by full GUID.
     */
    #[allow(clippy::too_many_arguments)]
    pub fn view(
        &mut self,
        map: u32,
        pos: [f32; 3],
        bounding: f32,
        visible: &BTreeSet<u64>,
        rewarded: &BTreeSet<u32>,
        now: i64,
        game: &tw_game::data::GameData,
        viewer_dead: bool,
    ) -> BTreeMap<u64, usize> {
        let outer = self.range + GREY_DISTANCE + bounding + SIZE_MARGIN;
        let candidates: Vec<usize> = self
            .by_map
            .get(&map)
            .map(|idx| idx.near(pos[0], pos[1], outer))
            .unwrap_or_default()
            .into_iter()
            .map(|(_, &i, _)| i)
            .collect();
        let mut out = BTreeMap::new();
        for i in candidates {
            let range = self.range;
            let Some(b) = self.build(i, now, game) else {
                continue;
            };
            let (entry, waiting) = (b.entry, b.waiting);
            let npc_flags = b.fields.get(unit::UNIT_NPC_FLAGS);
            let own = f32::from_bits(b.fields.get(unit::UNIT_FIELD_BOUNDINGRADIUS));
            let spawn = &self.data.spawns[i];
            let guid = CreatureData::unit_guid(entry, spawn.guid);
            let grey = if visible.contains(&guid) {
                GREY_DISTANCE
            } else {
                0.0
            };
            let max = range + grey + own + bounding;
            let d2 = (spawn.pos[0] - pos[0]).powi(2) + (spawn.pos[1] - pos[1]).powi(2);
            if d2 < max * max
                && self
                    .data
                    .visible_to_living(spawn, entry, npc_flags, waiting, rewarded)
                    // Spirit healers and guides are invisible for the living only.
                    || (viewer_dead && d2 < max * max && self.data.visible_to_living(spawn, entry, 0, waiting, rewarded))
            {
                out.insert(guid, i);
            }
        }
        out
    }

    /** @brief The create block of a built spawn. */
    pub fn create_block(&mut self, index: usize, ms_time: u32) -> Option<Vec<u8>> {
        let b = self.built.get_mut(&index)?.as_mut()?;
        // The block carries where the creature is now (it may have moved from its spawn point).
        let mut spawn = self.data.spawns[index].clone();
        spawn.pos = b.position(ms_time);
        Some(self.data.create_block(&spawn, b.entry, &b.fields, ms_time))
    }

    /** @brief The answer to CMSG_CREATURE_QUERY. */
    pub fn query_response(&self, entry: u32) -> tw_proto::Packet {
        self.data.query_response(entry)
    }

    /** @brief The spawn index of a built creature by full GUID. */
    pub fn index_of(&self, guid: u64) -> Option<usize> {
        let &i = self.by_low.get(&((guid & 0xFF_FFFF) as u32))?;
        self.unit(i).filter(|b| b.guid == guid).map(|_| i)
    }

    /** @brief The object guid of a spawn: the built creature's, else one with the spawn's first id. */
    pub fn guid(&self, index: usize) -> u64 {
        self.unit(index).map_or_else(|| CreatureData::full_guid(&self.data.spawns[index]), |b| b.guid)
    }

    /** @brief A built creature. */
    pub fn unit(&self, index: usize) -> Option<&Built> {
        self.built.get(&index)?.as_ref()
    }

    /** @brief A built creature, mutable. */
    pub fn unit_mut(&mut self, index: usize) -> Option<&mut Built> {
        self.built.get_mut(&index)?.as_mut()
    }

    /** @brief Spawn indices of all built creatures. */
    pub fn built_indices(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.built.iter().filter(|(_, b)| b.is_some()).map(|(&i, _)| i).collect();
        v.sort_unstable();
        v
    }

    /** @brief Spawn indices of built creatures that fight or lie dead (the combat pass visits them). */
    pub fn active(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .built
            .iter()
            .filter(|(_, b)| b.as_ref().is_some_and(|b| b.fight.is_some() || b.died_at.is_some()))
            .map(|(&i, _)| i)
            .collect();
        v.sort_unstable();
        v
    }

    /** @brief The spawn of an index. */
    pub fn spawn(&self, index: usize) -> &tw_world::creature::CreatureSpawn {
        &self.data.spawns[index]
    }

    /** @brief Static creature data. */
    pub fn data(&self) -> &CreatureData {
        &self.data
    }

    /** @brief After the corpse decays: hidden until the respawn time (spawntimesecs), then rebuilt. */
    pub fn despawn(&mut self, index: usize, now: i64) {
        let spawn = &self.data.spawns[index];
        // C++ draws urand(min, max); the minimum keeps respawns predictable until the world RNG is wired.
        let secs = i64::from(spawn.respawn_secs.0.max(1));
        self.respawn.insert(spawn.guid, now + secs);
        self.built.remove(&index);
    }

    /** @brief Spawns whose respawn time passed are released (rebuilt fresh on next sight). */
    pub fn release_respawns(&mut self, now: i64) -> bool {
        let due: Vec<u32> = self.respawn.iter().filter(|(_, t)| **t <= now).map(|(&g, _)| g).collect();
        if due.is_empty() {
            return false;
        }
        for g in &due {
            self.respawn.remove(g);
        }
        // Cached "waiting" builds of these spawns are dropped so the next sight builds them alive.
        let spawns = &self.data.spawns;
        self.built.retain(|&i, b| !(b.as_ref().is_some_and(|b| b.waiting) && due.contains(&spawns[i].guid)));
        true
    }

    /** @brief Visibility distance in yards. */
    pub fn range(&self) -> f32 {
        self.range
    }
}
