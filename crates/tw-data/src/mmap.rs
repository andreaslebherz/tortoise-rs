/*!
 * @brief Navigation meshes (`mmaps/MMM.mmap`, `MMMYYXX.mmtile`, version 6) loaded into Detour, with path
 * queries in world coordinates, as `MMapManager` loads them.
 */

use std::path::{Path, PathBuf};

use detour_sys::{NavMesh, NavQuery};

/** @brief 'MMAP' tile magic. */
const MMAP_MAGIC: u32 = 0x4d4d_4150;
/** @brief Tile format version the server expects. */
const MMAP_VERSION: u32 = 6;
/** @brief Detour navmesh data version (DT_NAVMESH_VERSION). */
const DT_NAVMESH_VERSION: u32 = 7;

/** @brief World point to Detour's axis order (y, z, x). */
pub fn to_detour(p: (f32, f32, f32)) -> [f32; 3] {
    [p.1, p.2, p.0]
}

/** @brief Detour point back to world (x, y, z). */
pub fn from_detour(p: [f32; 3]) -> (f32, f32, f32) {
    (p[2], p[0], p[1])
}

/** @brief The navigation mesh of one map. */
pub struct MoveMap {
    dir: PathBuf,
    map: u32,
    mesh: NavMesh,
    tiles: usize,
    loaded: std::collections::HashSet<(u32, u32)>,
}

impl MoveMap {
    /** @brief Opens `MMM.mmap`; `Ok(None)` when the map has no navmesh. */
    pub fn open(dir: impl AsRef<Path>, map: u32) -> Result<Option<Self>, String> {
        let dir = dir.as_ref().to_path_buf();
        let params = match std::fs::read(dir.join(format!("{map:03}.mmap"))) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mesh = NavMesh::new(&params)
            .ok_or_else(|| format!("navmesh parameters of map {map} refused"))?;
        Ok(Some(Self {
            dir,
            map,
            mesh,
            tiles: 0,
            loaded: std::collections::HashSet::new(),
        }))
    }

    /** @brief Loads tile (x, y) if it exists; `Ok(false)` when absent. Header checks as in C++. */
    pub fn load_tile(&mut self, x: u32, y: u32) -> Result<bool, String> {
        let path = self.dir.join(format!("{:03}{y:02}{x:02}.mmtile", self.map));
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(false);
        };
        let word = |i: usize| {
            bytes
                .get(i * 4..i * 4 + 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4")))
        };
        let (magic, dt, version, size) = (word(0), word(1), word(2), word(3));
        if magic != Some(MMAP_MAGIC)
            || dt != Some(DT_NAVMESH_VERSION)
            || version != Some(MMAP_VERSION)
        {
            return Err(format!("{} has a wrong header", path.display()));
        }
        let size = size.unwrap_or(0) as usize;
        let data = bytes
            .get(20..20 + size)
            .ok_or_else(|| format!("{} is truncated", path.display()))?;
        if !self.mesh.add_tile(data) {
            return Err(format!("Detour refused {}", path.display()));
        }
        self.tiles += 1;
        Ok(true)
    }

    /** @brief Loads every tile of the map present on disk. */
    pub fn load_all_tiles(&mut self) -> Result<usize, String> {
        for x in 0..64 {
            for y in 0..64 {
                self.load_tile(x, y)?;
            }
        }
        Ok(self.tiles)
    }

    /** @brief A query over the mesh with the node pool of `MMapManager` (2048). */
    pub fn query(&self) -> Option<NavQuery<'_>> {
        NavQuery::new(&self.mesh, 2048)
    }

    /** @brief Loads tile (x, y) unless it is loaded; `Ok(false)` when absent on disk. */
    pub fn ensure_tile(&mut self, x: u32, y: u32) -> Result<bool, String> {
        if self.loaded.contains(&(x, y)) {
            return Ok(true);
        }
        let ok = self.load_tile(x, y)?;
        if ok {
            self.loaded.insert((x, y));
        }
        Ok(ok)
    }

    /** @brief Corner points of a walkable path between two world points, or `None` when there is none. */
    pub fn path(&self, from: (f32, f32, f32), to: (f32, f32, f32)) -> Option<Vec<(f32, f32, f32)>> {
        let query = NavQuery::new(&self.mesh, 4096)?;
        let extents = [3.0, 5.0, 3.0];
        let start = query.nearest_poly(to_detour(from), extents, 0xffff, 0)?;
        let end = query.nearest_poly(to_detour(to), extents, 0xffff, 0)?;
        let points = query.path(start, end, 0xffff, 0, 256)?;
        Some(points.into_iter().map(from_detour).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Brill (Tirisfal Glades): a walkable path between two street points (skipped without data). */
    fn brill_path() {
        let dir = "/home/dandyman/tortoise-wow/server/data/mmaps";
        let Some(mut nav) = MoveMap::open(dir, 0).expect("open") else {
            return;
        };
        // Brill is in tile file 0002731 (file order map, y, x: x 31, y 27); load the neighbourhood.
        for x in 30..=32 {
            for y in 26..=28 {
                nav.load_tile(x, y).expect("tile");
            }
        }
        let path = nav
            .path((2253.0, 260.0, 34.0), (2290.0, 300.0, 33.0))
            .expect("path");
        assert!(path.len() >= 2, "{path:?}");
        let (first, last) = (path[0], path[path.len() - 1]);
        assert!(
            (first.0 - 2253.0).abs() < 5.0 && (last.1 - 300.0).abs() < 5.0,
            "{path:?}"
        );
    }
}

#[cfg(test)]
mod load_all {
    use super::*;

    #[test]
    #[ignore]
    /** @brief Diagnostic: every tile of both continents loads into Detour. */
    fn continents_load() {
        for map in [0, 1] {
            let mut nav = MoveMap::open("/home/dandyman/tortoise-wow/server/data/mmaps", map)
                .expect("open")
                .expect("map");
            println!("map {map}: {} tiles", nav.load_all_tiles().expect("tiles"));
        }
    }
}
