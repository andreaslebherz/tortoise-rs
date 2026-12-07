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
struct Built {
    entry: u32,
    fields: Fields,
    /** @brief Dead until its respawn time: not shown to the living. */
    waiting: bool,
}

/** @brief Spawns by map and the creatures built from them. */
pub struct Creatures {
    data: CreatureData,
    /** @brief Map id -> spawn indices (into `data.spawns`) by cell. */
    by_map: HashMap<u32, SpatialIndex<usize>>,
    /** @brief Spawn index -> creature; `None` for a spawn that cannot be built. */
    built: HashMap<usize, Option<Built>>,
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
        Ok(Self {
            data,
            by_map,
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
                    if !waiting {
                        // LoadCreatureAddon: the addon's (or template's) auras.
                        let auras = data.default_auras(spawn.guid, choice.entry).to_vec();
                        let guid = tw_world::creature::CreatureData::full_guid(spawn);
                        tw_world::creature::apply_default_auras(&mut fields, game, guid, choice.level, &auras);
                    }
                    Some(Built { entry: choice.entry, fields, waiting })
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
            let guid = CreatureData::full_guid(spawn);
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
            {
                out.insert(guid, i);
            }
        }
        out
    }

    /** @brief The create block of a built spawn. */
    pub fn create_block(&self, index: usize, ms_time: u32) -> Option<Vec<u8>> {
        let b = self.built.get(&index)?.as_ref()?;
        Some(
            self.data
                .create_block(&self.data.spawns[index], b.entry, &b.fields, ms_time),
        )
    }

    /** @brief The answer to CMSG_CREATURE_QUERY. */
    pub fn query_response(&self, entry: u32) -> tw_proto::Packet {
        self.data.query_response(entry)
    }

    /** @brief Visibility distance in yards. */
    pub fn range(&self) -> f32 {
        self.range
    }
}
