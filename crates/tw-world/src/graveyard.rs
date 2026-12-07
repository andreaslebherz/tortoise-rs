/*!
 * @brief Graveyards as `ObjectMgr` keeps them: WorldSafeLocs.dbc positions, `game_graveyard_zone` links
 * (multimap order) with their team, `world_safe_locs_facing`, and `GetClosestGraveYard` for open-world maps.
 */

use std::collections::HashMap;
use std::path::Path;

use tw_data::dbc::DbcFile;
use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;

/** @brief A WorldSafeLocs.dbc entry. */
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafeLoc {
    pub id: u32,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/** @brief Graveyard links by zone and safe locations. */
pub struct Graveyards {
    locs: HashMap<u32, SafeLoc>,
    /** @brief Zone -> (safe loc id, team 0/67/469) in insertion order, as the C++ multimap keeps equal keys. */
    by_zone: HashMap<u32, Vec<(u32, u32)>>,
    facing: HashMap<u32, f32>,
}

impl Graveyards {
    /** @brief Loads the DBC and both tables (`LoadGraveyardZones`, `LoadWorldSafeLocsFacing`). */
    pub fn load(dbc_dir: &Path, world: &Pool) -> Result<Self, String> {
        let name = "WorldSafeLocs.dbc";
        let format = tw_data::dbc_formats::DBC_FILES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, f)| *f)
            .ok_or_else(|| format!("no format for {name}"))?;
        let dbc = DbcFile::open(dbc_dir.join(name), format).map_err(|e| format!("{name}: {e}"))?;
        let locs: HashMap<u32, SafeLoc> = (0..dbc.len())
            .map(|r| {
                let l = SafeLoc { id: dbc.u32(r, 0), map: dbc.u32(r, 1), x: dbc.f32(r, 2), y: dbc.f32(r, 3), z: dbc.f32(r, 4) };
                (l.id, l)
            })
            .collect();
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let mut by_zone: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for (id, zone, team) in
            c.query::<(u32, u32, u32), _>("SELECT `id`, `ghost_zone`, `faction` FROM `game_graveyard_zone`").map_err(e)?
        {
            // Area checks (zone exists and is a zone) are left to the data; the C++ logs and skips such rows.
            if !locs.contains_key(&id) || !matches!(team, 0 | 67 | 469) {
                continue;
            }
            let links = by_zone.entry(zone).or_default();
            if !links.iter().any(|&(g, _)| g == id) {
                links.push((id, team));
            }
        }
        let facing = c
            .query::<(u32, f32), _>("SELECT `id`, `orientation` FROM `world_safe_locs_facing`")
            .map_err(e)?
            .into_iter()
            .collect();
        Ok(Self { locs, by_zone, facing })
    }

    /** @brief `GetWorldSafeLocFacing` (0 when none). */
    pub fn facing(&self, id: u32) -> f32 {
        self.facing.get(&id).copied().unwrap_or(0.0)
    }

    /**
     * @brief `GetClosestGraveYard` for a point in a zone: the nearest linked graveyard of the team on the
     * same map (3D), else one on another map (instance entrances are not modelled: the last such link).
     */
    pub fn closest(&self, zone: u32, map: u32, p: [f32; 3], team: u32) -> Option<SafeLoc> {
        let links = self.by_zone.get(&zone)?;
        let mut near: Option<(f32, SafeLoc)> = None;
        let mut far = None;
        for &(id, t) in links {
            let Some(&e) = self.locs.get(&id) else { continue };
            if t != 0 && team != 0 && t != team {
                continue;
            }
            if e.map != map {
                far = Some(e);
                continue;
            }
            let d2 = (e.x - p[0]) * (e.x - p[0]) + (e.y - p[1]) * (e.y - p[1]) + (e.z - p[2]) * (e.z - p[2]);
            if near.is_none_or(|(d, _)| d2 < d) {
                near = Some((d2, e));
            }
        }
        near.map(|(_, e)| e).or(far)
    }
}
