/*!
 * @brief Game objects of the open world as M4 has them: standing at their spawn points, fields built on
 * first sight. Ordinary objects are found through each map's cell index; objects seen from farther than
 * the normal range (large and "infinite" ones, which C++ keeps active) sit in a per-map list checked for
 * every viewer.
 */

use std::collections::{BTreeMap, BTreeSet, HashMap};

use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;
use tw_kernel::fields::Fields;
use tw_kernel::spatial::SpatialIndex;
use tw_world::gameobject::{GO_BOUNDING_RADIUS, GameObjectData};

/** @brief `Visibility.Distance.Grey.Object`: extra yards before a visible object goes out of range. */
const GREY_DISTANCE: f32 = 10.0;

/** @brief Spawns by map and the objects built from them. */
pub struct GameObjects {
    data: GameObjectData,
    /** @brief Map id -> spawn indices (into `data.spawns`) by cell. */
    by_map: HashMap<u32, SpatialIndex<usize>>,
    /** @brief Map id -> spawns whose visibility modifier exceeds the range, checked for every viewer. */
    wide: HashMap<u32, Vec<usize>>,
    /** @brief Spawn index -> fields; `None` for a spawn that cannot be built. */
    built: HashMap<usize, Option<Fields>>,
    /** @brief Spawn guid -> respawn time (unix seconds) from `gameobject_respawn`. */
    respawn: HashMap<u32, i64>,
    range: f32,
}

impl GameObjects {
    /** @brief Indexes enabled spawns by map and reads pending respawn times of the open world. */
    pub fn new(
        data: GameObjectData,
        hidden: &std::collections::HashSet<u32>,
        chars: &Pool,
        range: f32,
    ) -> Result<Self, String> {
        let mut by_map: HashMap<u32, SpatialIndex<usize>> = HashMap::new();
        let mut wide: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, s) in data.spawns.iter().enumerate() {
            // Event-bound and unchosen pooled spawns do not exist at the moment.
            if GameObjectData::enabled(s) && !hidden.contains(&s.guid) {
                if data.visibility_modifier(s) > range {
                    wide.entry(s.map).or_default().push(i);
                } else {
                    by_map
                        .entry(s.map)
                        .or_default()
                        .insert(i, s.pos[0], s.pos[1]);
                }
            }
        }
        let respawn = chars
            .get_conn()
            .map_err(|e| e.to_string())?
            .query_map(
                "SELECT guid, respawntime FROM gameobject_respawn WHERE instance = 0",
                |(g, t): (u32, i64)| (g, t),
            )
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
        Ok(Self {
            data,
            by_map,
            wide,
            built: HashMap::new(),
            respawn,
            range,
        })
    }

    /**
     * @brief The objects a living player at `pos` sees, by full GUID: 2D distance below the larger of the
     * range (plus grey distance for those already visible) and the object's own visibility modifier, plus
     * both bounding radii (`GameObject::IsVisibleForInState`).
     */
    pub fn view(
        &self,
        map: u32,
        pos: [f32; 3],
        bounding: f32,
        visible: &BTreeSet<u64>,
        rewarded: &BTreeSet<u32>,
        now: i64,
    ) -> BTreeMap<u64, usize> {
        let mut out = BTreeMap::new();
        let reach = self.range + GREY_DISTANCE + GO_BOUNDING_RADIUS + bounding;
        let near = self
            .by_map
            .get(&map)
            .map(|idx| idx.near(pos[0], pos[1], reach))
            .unwrap_or_default();
        let wide = self.wide.get(&map).map_or(&[][..], Vec::as_slice);
        for i in near
            .into_iter()
            .map(|(_, &i, _)| i)
            .chain(wide.iter().copied())
        {
            let spawn = &self.data.spawns[i];
            let guid = GameObjectData::full_guid(spawn);
            let grey = if visible.contains(&guid) {
                GREY_DISTANCE
            } else {
                0.0
            };
            let reach = (self.range + grey).max(self.data.visibility_modifier(spawn));
            let max = reach + GO_BOUNDING_RADIUS + bounding;
            let d2 = (spawn.pos[0] - pos[0]).powi(2) + (spawn.pos[1] - pos[1]).powi(2);
            if d2 < max * max
                && self.data.visible_to_player(
                    spawn,
                    self.respawn.get(&spawn.guid).copied(),
                    now,
                    rewarded,
                )
            {
                out.insert(guid, i);
            }
        }
        out
    }

    /** @brief The create block of a spawn, building its fields on first sight. */
    pub fn create_block(&mut self, index: usize) -> Option<Vec<u8>> {
        let spawn = &self.data.spawns[index];
        let fields = self
            .built
            .entry(index)
            .or_insert_with(|| {
                let f = self.data.build_fields(spawn);
                if f.is_none() {
                    eprintln!(
                        "mangosd-rs: game object spawn {} (entry {}) cannot be built",
                        spawn.guid, spawn.id
                    );
                }
                f
            })
            .as_ref()?;
        Some(GameObjectData::create_block(spawn, fields))
    }

    /** @brief The answer to CMSG_GAMEOBJECT_QUERY. */
    pub fn query_response(&self, entry: u32) -> tw_proto::Packet {
        self.data.query_response(entry)
    }
}
