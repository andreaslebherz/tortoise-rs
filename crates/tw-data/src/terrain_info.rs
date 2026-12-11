/*!
 * @brief The terrain of one map as `TerrainInfo` and `Map` see it: ground tiles, collision models and the
 * navigation mesh, loaded per grid on demand, with the height, line of sight and walk-hit queries movement
 * needs.
 */

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use detour_sys::{DT_STRAIGHTPATH_ALL_CROSSINGS, Filter};

use crate::mmap::MoveMap;
use crate::pathfind::{PathEnv, Point, find_walk_poly, nav};
use crate::terrain::{GridMap, INVALID_HEIGHT_VALUE, SIZE_OF_GRIDS, tile_file};
use crate::vmap::MapTree;

/** @brief Heights at or below this are "no height" (`INVALID_HEIGHT`). */
pub const INVALID_HEIGHT: f32 = -100_000.0;
/** @brief Default height search distance (`DEFAULT_HEIGHT_SEARCH`). */
pub const DEFAULT_HEIGHT_SEARCH: f32 = 10.0;
/** @brief Height a unit can jump (`JUMP_HEIGHT`). */
const JUMP_HEIGHT: f32 = 0.6;

/** @brief Ground, models and navmesh of one map. */
pub struct TerrainInfo {
    map: u32,
    maps_dir: PathBuf,
    grids: HashMap<(u32, u32), Option<GridMap>>,
    vmap: Option<MapTree>,
    nav: Option<MoveMap>,
}

/** @brief Grid index pair of a world point, in the order all three tile loaders take it (Brill: 31, 27). */
fn grid_of(x: f32, y: f32) -> Option<(u32, u32)> {
    let a = 32.0 - x / SIZE_OF_GRIDS;
    let b = 32.0 - y / SIZE_OF_GRIDS;
    if !(0.0..64.0).contains(&a) || !(0.0..64.0).contains(&b) {
        return None;
    }
    Some((b as u32, a as u32))
}

impl TerrainInfo {
    /** @brief Opens the map under a data directory (`maps`, `vmaps`, `mmaps`); missing parts stay absent. */
    pub fn open(data_dir: impl AsRef<Path>, map: u32) -> Result<Self, String> {
        let d = data_dir.as_ref();
        Ok(Self {
            map,
            maps_dir: d.join("maps"),
            grids: HashMap::new(),
            vmap: MapTree::open(d.join("vmaps"), map)?,
            nav: MoveMap::open(d.join("mmaps"), map)?,
        })
    }

    /** @brief Map id. */
    pub fn map(&self) -> u32 {
        self.map
    }

    /** @brief The navigation mesh, when the map has one. */
    pub fn move_map(&self) -> Option<&MoveMap> {
        self.nav.as_ref()
    }

    /** @brief Loads the ground tile, models and navmesh of the 3x3 grids around a point, as active grids load. */
    pub fn ensure_around(&mut self, x: f32, y: f32) {
        let Some((gx, gy)) = grid_of(x, y) else {
            return;
        };
        for i in gx.saturating_sub(1)..=(gx + 1).min(63) {
            for j in gy.saturating_sub(1)..=(gy + 1).min(63) {
                if self.grids.contains_key(&(i, j)) {
                    continue;
                }
                let grid = GridMap::open(self.maps_dir.join(tile_file(self.map, i, j)))
                    .ok()
                    .flatten();
                self.grids.insert((i, j), grid);
                if let Some(v) = &mut self.vmap {
                    let _ = v.load_tile(i, j);
                }
                if let Some(n) = &mut self.nav {
                    let _ = n.ensure_tile(i, j);
                }
            }
        }
    }

    /** @brief The loaded ground tile under a point (`GetGrid`, without loading). */
    fn grid(&self, x: f32, y: f32) -> Option<&GridMap> {
        self.grids.get(&grid_of(x, y)?)?.as_ref()
    }

    /** @brief `GetHeightStatic`: ground or model floor at or below z + 2. */
    pub fn height_static(
        &self,
        x: f32,
        y: f32,
        z: f32,
        use_vmaps: bool,
        mut max_search: f32,
    ) -> f32 {
        let mut map_height = INVALID_HEIGHT_VALUE;
        let mut vmap_height = INVALID_HEIGHT_VALUE;
        let z2 = z + 2.0;
        if let Some(g) = self.grid(x, y) {
            map_height = g.height(x, y);
        }
        if use_vmaps && let Some(v) = &self.vmap {
            // Search at least down to the ground, or a point high above it finds no floor.
            if map_height > INVALID_HEIGHT && z2 - map_height > max_search {
                max_search = z2 - map_height + 1.0;
            }
            vmap_height = v.height(x, y, z2, max_search);
            if vmap_height <= INVALID_HEIGHT {
                vmap_height = v.height(x, y, z2, 10000.0);
            }
            if vmap_height <= INVALID_HEIGHT && map_height > INVALID_HEIGHT && z2 < map_height {
                vmap_height = v.height(x, y, map_height + 2.0, DEFAULT_HEIGHT_SEARCH);
            }
        }
        if vmap_height > INVALID_HEIGHT {
            if map_height > INVALID_HEIGHT {
                if z < map_height || vmap_height > map_height {
                    return vmap_height;
                }
                return map_height;
            }
            return vmap_height;
        }
        map_height
    }

    /** @brief `Map::GetHeight` without dynamic objects (doors and the like are not modelled yet). */
    pub fn height(&self, x: f32, y: f32, z: f32) -> f32 {
        self.height_static(x, y, z, true, DEFAULT_HEIGHT_SEARCH)
    }

    /** @brief Static line of sight between two points (`IsInLineOfSight`, models only). */
    pub fn in_line_of_sight(&self, a: Point, b: Point) -> bool {
        self.vmap
            .as_ref()
            .is_none_or(|v| v.in_line_of_sight((a[0], a[1], a[2]), (b[0], b[1], b[2])))
    }

    /**
     * @brief Ground-tile liquid level and depth at a point when the point is in or near it; models' liquid
     * and the liquid type rules of `getLiquidStatus` are not ported yet.
     */
    fn grid_liquid(&self, p: Point) -> Option<(f32, f32)> {
        let g = self.grid(p[0], p[1])?;
        if g.terrain_type(p[0], p[1]) == 0 && g.liquid_entry(p[0], p[1]) == 0 {
            return None;
        }
        let level = g.liquid_level(p[0], p[1]);
        let ground = self.height_static(p[0], p[1], p[2], true, 50.0);
        (level > INVALID_HEIGHT && level > ground).then_some((level, ground))
    }

    /** @brief `IsSwimmable` (radius 1.5) on ground-tile liquid. */
    pub fn is_swimmable(&self, p: Point) -> bool {
        let Some((level, ground)) = self.grid_liquid(p) else {
            return false;
        };
        // In, under, walking on, or just above the water (ABOVE_WATER within jump height).
        p[2] <= level + JUMP_HEIGHT && level - ground > 1.5
    }

    /**
     * @brief `Map::GetWalkHitPosition`: how far a straight walk from src toward dest gets on the navmesh;
     * the result is snapped to the floor. `None` when the navmesh has no answer.
     */
    pub fn walk_hit_position(
        &self,
        src: Point,
        dest: Point,
        allowed: u16,
        z_search: f32,
        on_steep_slope: bool,
    ) -> Option<Point> {
        let query = self.nav.as_ref()?.query()?;
        let point = [src[1], src[2], src[0]];
        let mut end = [dest[1], dest[2], dest[0]];
        let mut filter = Filter {
            include: allowed,
            exclude: 0,
        };
        if !on_steep_slope {
            filter.exclude = nav::STEEP_SLOPES;
        }
        let (start_ref, closest) = find_walk_poly(&query, point, filter, z_search);
        if start_ref == 0 {
            return None;
        }
        filter.exclude = nav::STEEP_SLOPES;
        let (_, normal, visited) = query.raycast(start_ref, closest, end, filter, 50).ok()?;
        if visited.is_empty() {
            return None;
        }
        for i in 0..3 {
            end[i] += normal[i] * 0.5;
        }
        end = query.closest_point_on_poly(*visited.last()?, end).ok()?.0;
        let (st, pts) =
            query.find_straight_path(closest, end, &visited, 20, DT_STRAIGHTPATH_ALL_CROSSINGS);
        if detour_sys::failed(st) {
            return None;
        }
        // Navmesh heights are coarse; lift a yard, then let the floor height settle it.
        let mut dst = [src[0], src[1], src[2] + 1.0];
        for p in &pts {
            dst = [p.pos[2], p.pos[0], p.pos[1] + 1.0];
            // C++ stops at the first dynamic object hit here; there are none yet.
        }
        dst[2] = self.height(dst[0], dst[1], dst[2]);
        Some(dst)
    }

    /**
     * @brief `Map::GetWalkRandomPosition` without transport: a random navmesh point near `p` (up to `max_radius`),
     * then a straight walk of a random length taken from it, floored by the static height. Off the navmesh the
     * point is a plain random one around `p`. `rand_exc` is the server's `randExc` (Detour gets it as
     * `rand_norm_f`). `None` when the result leaves the map.
     */
    pub fn walk_random_position(&self, p: Point, max_radius: f32, allowed: u16, rand_exc: &mut dyn FnMut() -> f64) -> Option<Point> {
        let radius = max_radius * rand_exc() as f32;
        let mut point = [p[1], p[2], p[0]];
        let mut end = [0f32; 3];
        let mut ok = false;
        if let Some(query) = self.nav.as_ref().and_then(|n| n.query()) {
            let filter = Filter { include: allowed, exclude: nav::STEEP_SLOPES };
            let (start_ref, closest) = find_walk_poly(&query, point, filter, 10.0);
            if start_ref != 0
                && let Ok((_, rp)) = query.random_point_around_circle(start_ref, closest, max_radius, filter, &mut || rand_exc() as f32)
            {
                point = rp;
                if valid_map_coord(point[2], point[0], point[1]) {
                    let d = ((p[0] - point[2]).powi(2) + (p[1] - point[0]).powi(2)).sqrt();
                    end = [p[1] + radius * (p[1] - point[0]) / d, p[2], p[0] + radius * (p[0] - point[2]) / d];
                    if let Ok((_, normal, visited)) = query.raycast(start_ref, closest, end, filter, 10)
                        && let Some(&last) = visited.last()
                    {
                        for i in 0..3 {
                            end[i] += normal[i] * 0.5;
                        }
                        if let Ok((e, _)) = query.closest_point_on_poly(last, end)
                            && valid_map_coord(e[2], e[0], e[1])
                        {
                            end = e;
                            ok = true;
                        }
                    }
                }
            }
        }
        if !ok {
            // GetNearPoint2DAroundPosition with frand(0, 2 pi).
            let angle = (rand_exc() * f64::from(std::f32::consts::PI * 2.0)) as f32;
            end[2] = normalize_map_coord(point[2] + radius * angle.cos());
            end[0] = normalize_map_coord(point[0] + radius * angle.sin());
            end[1] = point[1];
        }
        if !valid_map_coord(end[2], end[0], end[1]) {
            return None;
        }
        let (x, y, mut z) = (end[2], end[0], end[1]);
        let h = self.height(x, y, z);
        if h > z {
            z = h;
        }
        Some([x, y, z])
    }
}

/** @brief `MAP_HALFSIZE` (32 grids of 533.33 yards). */
const MAP_HALFSIZE: f32 = 32.0 * SIZE_OF_GRIDS;

/** @brief `MaNGOS::IsValidMapCoord(x, y, z)`. */
pub fn valid_map_coord(x: f32, y: f32, z: f32) -> bool {
    let c = |v: f32| v.is_finite() && v.abs() <= MAP_HALFSIZE - 0.5;
    c(x) && c(y) && z.abs() <= 400_000.0
}

/** @brief `MaNGOS::NormalizeMapCoord`: inside the map by half a yard. */
fn normalize_map_coord(c: f32) -> f32 {
    c.clamp(-(MAP_HALFSIZE - 0.5), MAP_HALFSIZE - 0.5)
}

/** @brief Path finding environment of a unit on this terrain. */
pub struct TerrainEnv<'t> {
    /** @brief The map's terrain. */
    pub terrain: &'t TerrainInfo,
}

impl PathEnv for TerrainEnv<'_> {
    fn is_swimmable(&self, p: Point) -> bool {
        self.terrain.is_swimmable(p)
    }
    fn collides(&self, a: Point, b: Point) -> bool {
        // FindCollisionModel asks whether a model lies between the points, which is what blocks sight.
        !self.terrain.in_line_of_sight(a, b)
    }
    fn liquid_level(&self, p: Point) -> Option<f32> {
        self.terrain.grid_liquid(p).map(|(level, _)| level)
    }
    fn ground_z(&self, p: Point) -> f32 {
        self.terrain.height(p[0], p[1], p[2])
    }
    fn in_no_movement_area(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Brill: ground tiles load around a point and give a plausible height (skipped without data). */
    fn brill_height() {
        let dir = "/home/dandyman/tortoise-wow/server/data";
        if !Path::new(dir).join("maps").exists() {
            return;
        }
        let mut t = TerrainInfo::open(dir, 0).expect("open");
        t.ensure_around(2253.0, 260.0);
        let grid = t.grid(2253.0, 260.0).map(|g| g.height(2253.0, 260.0));
        let h = t.height(2253.0, 260.0, 60.0);
        assert!(grid.is_some(), "no ground tile loaded");
        assert!((20.0..80.0).contains(&h), "height {h}, grid {grid:?}");
    }
}
