/*!
 * @brief Terrain tiles (`maps/MMMYYXX.map`, version "z1.4"): ground height, area and liquid, as `GridMap`.
 *
 * Heights are stored per tile as a 129x129 corner grid (V9) and a 128x128 centre grid (V8), as floats or
 * as 8/16-bit steps above a base height. A point's height comes from the triangle of the cell it falls in.
 * Float operations keep the C++ order so results match bit for bit (the reference is built without FMA).
 */

use std::path::Path;

/** @brief Yards per grid tile. */
pub const SIZE_OF_GRIDS: f32 = 533.333_3;
/** @brief Height cells per tile side. */
pub const MAP_RESOLUTION: i32 = 128;
/** @brief Height returned where there is none (`INVALID_HEIGHT_VALUE`). */
pub const INVALID_HEIGHT_VALUE: f32 = -200_000.0;

/** @brief Height samples in the precision the file uses. */
enum Heights {
    Flat,
    Float {
        v9: Vec<f32>,
        v8: Vec<f32>,
    },
    U16 {
        v9: Vec<u16>,
        v8: Vec<u16>,
        step: f32,
    },
    U8 {
        v9: Vec<u8>,
        v8: Vec<u8>,
        step: f32,
    },
}

/** @brief Liquid data of a tile. */
struct Liquid {
    global_entry: u16,
    global_flags: u8,
    off_x: u8,
    off_y: u8,
    width: u8,
    height: u8,
    level: f32,
    entries: Option<Vec<u16>>,
    flags: Option<Vec<u8>>,
    map: Option<Vec<f32>>,
}

/** @brief One loaded terrain tile. */
pub struct GridMap {
    grid_area: u16,
    area_map: Option<Vec<u16>>,
    grid_height: f32,
    heights: Heights,
    liquid: Option<Liquid>,
}

/** @brief Little-endian reader over the file bytes; out-of-range reads are errors. */
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    /** @brief u32 at an offset. */
    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.0.get(at..at + 4)?.try_into().ok()?))
    }
    /** @brief u16 at an offset. */
    fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(self.0.get(at..at + 2)?.try_into().ok()?))
    }
    /** @brief f32 at an offset. */
    fn f32(&self, at: usize) -> Option<f32> {
        self.u32(at).map(f32::from_bits)
    }
    /** @brief A run of u16 values. */
    fn u16s(&self, at: usize, n: usize) -> Option<Vec<u16>> {
        (0..n).map(|i| self.u16(at + i * 2)).collect()
    }
    /** @brief A run of f32 values. */
    fn f32s(&self, at: usize, n: usize) -> Option<Vec<f32>> {
        (0..n).map(|i| self.f32(at + i * 4)).collect()
    }
    /** @brief A run of bytes. */
    fn u8s(&self, at: usize, n: usize) -> Option<Vec<u8>> {
        self.0.get(at..at + n).map(<[u8]>::to_vec)
    }
}

/** @brief Four-character code as stored (little-endian u32 of the ASCII bytes). */
const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*s)
}

/** @brief Tile file name, `MMMYYXX.map`, as the C++ server builds it. */
pub fn tile_file(map: u32, gx: u32, gy: u32) -> String {
    format!("{map:03}{gy:02}{gx:02}.map")
}

impl GridMap {
    /** @brief Loads a tile; `Ok(None)` when the file does not exist (that tile has no terrain). */
    pub fn open(path: impl AsRef<Path>) -> Result<Option<Self>, String> {
        match std::fs::read(path.as_ref()) {
            Ok(bytes) => Self::parse(&bytes).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    /** @brief Parses tile bytes. */
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let b = Bytes(bytes);
        let bad = |what: &str| format!("bad map file: {what}");
        if b.u32(0) != Some(fourcc(b"MAPS")) || b.u32(4) != Some(fourcc(b"z1.4")) {
            return Err(bad("magic or version"));
        }
        let header = |i: usize| {
            b.u32(8 + i * 4)
                .map(|v| v as usize)
                .ok_or_else(|| bad("header"))
        };
        let (area_at, height_at, liquid_at) = (header(0)?, header(2)?, header(4)?);
        let mut tile = Self {
            grid_area: 0,
            area_map: None,
            grid_height: INVALID_HEIGHT_VALUE,
            heights: Heights::Flat,
            liquid: None,
        };
        if area_at != 0 {
            if b.u32(area_at) != Some(fourcc(b"AREA")) {
                return Err(bad("area"));
            }
            let flags = b.u16(area_at + 4).ok_or_else(|| bad("area"))?;
            tile.grid_area = b.u16(area_at + 6).ok_or_else(|| bad("area"))?;
            if flags & 1 == 0 {
                tile.area_map = Some(b.u16s(area_at + 8, 256).ok_or_else(|| bad("area map"))?);
            }
        }
        if height_at != 0 {
            if b.u32(height_at) != Some(fourcc(b"MHGT")) {
                return Err(bad("height"));
            }
            let flags = b.u32(height_at + 4).ok_or_else(|| bad("height"))?;
            tile.grid_height = b.f32(height_at + 8).ok_or_else(|| bad("height"))?;
            let max = b.f32(height_at + 12).ok_or_else(|| bad("height"))?;
            let data = height_at + 16;
            tile.heights = if flags & 1 != 0 {
                Heights::Flat
            } else if flags & 2 != 0 {
                Heights::U16 {
                    v9: b.u16s(data, 129 * 129).ok_or_else(|| bad("v9"))?,
                    v8: b
                        .u16s(data + 129 * 129 * 2, 128 * 128)
                        .ok_or_else(|| bad("v8"))?,
                    step: (max - tile.grid_height) / 65535.0,
                }
            } else if flags & 4 != 0 {
                Heights::U8 {
                    v9: b.u8s(data, 129 * 129).ok_or_else(|| bad("v9"))?,
                    v8: b
                        .u8s(data + 129 * 129, 128 * 128)
                        .ok_or_else(|| bad("v8"))?,
                    step: (max - tile.grid_height) / 255.0,
                }
            } else {
                Heights::Float {
                    v9: b.f32s(data, 129 * 129).ok_or_else(|| bad("v9"))?,
                    v8: b
                        .f32s(data + 129 * 129 * 4, 128 * 128)
                        .ok_or_else(|| bad("v8"))?,
                }
            };
        }
        if liquid_at != 0 {
            if b.u32(liquid_at) != Some(fourcc(b"MLIQ")) {
                return Err(bad("liquid"));
            }
            let get = |o: usize| b.0.get(liquid_at + o).copied().ok_or_else(|| bad("liquid"));
            let flags = get(4)?;
            let mut liquid = Liquid {
                global_flags: get(5)?,
                global_entry: b.u16(liquid_at + 6).ok_or_else(|| bad("liquid"))?,
                off_x: get(8)?,
                off_y: get(9)?,
                width: get(10)?,
                height: get(11)?,
                level: b.f32(liquid_at + 12).ok_or_else(|| bad("liquid"))?,
                entries: None,
                flags: None,
                map: None,
            };
            let mut at = liquid_at + 16;
            if flags & 1 == 0 {
                liquid.entries = Some(b.u16s(at, 256).ok_or_else(|| bad("liquid entries"))?);
                liquid.flags = Some(b.u8s(at + 512, 256).ok_or_else(|| bad("liquid flags"))?);
                at += 512 + 256;
            }
            if flags & 2 == 0 {
                let n = usize::from(liquid.width) * usize::from(liquid.height);
                liquid.map = Some(b.f32s(at, n).ok_or_else(|| bad("liquid heights"))?);
            }
            tile.liquid = Some(liquid);
        }
        Ok(tile)
    }

    /** @brief Area id at a point (`getArea`). */
    pub fn area(&self, x: f32, y: f32) -> u16 {
        let Some(map) = &self.area_map else {
            return self.grid_area;
        };
        let x = 16.0 * (32.0 - x / SIZE_OF_GRIDS);
        let y = 16.0 * (32.0 - y / SIZE_OF_GRIDS);
        let (lx, ly) = ((x as i32 & 15) as usize, (y as i32 & 15) as usize);
        map[lx * 16 + ly]
    }

    /** @brief Ground height at a point (`getHeight`). */
    pub fn height(&self, x: f32, y: f32) -> f32 {
        let res = MAP_RESOLUTION as f32;
        let mut x = res * (32.0 - x / SIZE_OF_GRIDS);
        let mut y = res * (32.0 - y / SIZE_OF_GRIDS);
        let (mut xi, mut yi) = (x as i32, y as i32);
        x -= xi as f32;
        y -= yi as f32;
        xi &= MAP_RESOLUTION - 1;
        yi &= MAP_RESOLUTION - 1;
        let (xi, yi) = (xi as usize, yi as usize);
        let upper = x + y < 1.0;
        let left = x > y;
        match &self.heights {
            Heights::Flat => self.grid_height,
            Heights::Float { v9, v8 } => {
                let h = |dx: usize, dy: usize| v9[(xi + dx) * 129 + yi + dy];
                let h5 = 2.0 * v8[xi * 128 + yi];
                let (a, b, c) = match (upper, left) {
                    (true, true) => (h(1, 0) - h(0, 0), h5 - h(0, 0) - h(1, 0), h(0, 0)),
                    (true, false) => (h5 - h(0, 0) - h(0, 1), h(0, 1) - h(0, 0), h(0, 0)),
                    (false, true) => (h(1, 0) + h(1, 1) - h5, h(1, 1) - h(1, 0), h5 - h(1, 1)),
                    (false, false) => (h(1, 1) - h(0, 1), h(0, 1) + h(1, 1) - h5, h5 - h(1, 1)),
                };
                a * x + b * y + c
            }
            Heights::U16 { v9, v8, step } => {
                let h = |dx: usize, dy: usize| i32::from(v9[(xi + dx) * 129 + yi + dy]);
                let h5 = 2 * i32::from(v8[xi * 128 + yi]);
                Self::int_height(upper, left, h, h5, x, y) * step + self.grid_height
            }
            Heights::U8 { v9, v8, step } => {
                let h = |dx: usize, dy: usize| i32::from(v9[(xi + dx) * 129 + yi + dy]);
                let h5 = 2 * i32::from(v8[xi * 128 + yi]);
                Self::int_height(upper, left, h, h5, x, y) * step + self.grid_height
            }
        }
    }

    /** @brief Triangle interpolation over integer samples: `(float)(a*x + b*y + c)` as in C++. */
    fn int_height(
        upper: bool,
        left: bool,
        h: impl Fn(usize, usize) -> i32,
        h5: i32,
        x: f32,
        y: f32,
    ) -> f32 {
        let (a, b, c) = match (upper, left) {
            (true, true) => (h(1, 0) - h(0, 0), h5 - h(0, 0) - h(1, 0), h(0, 0)),
            (true, false) => (h5 - h(0, 0) - h(0, 1), h(0, 1) - h(0, 0), h(0, 0)),
            (false, true) => (h(1, 0) + h(1, 1) - h5, h(1, 1) - h(1, 0), h5 - h(1, 1)),
            (false, false) => (h(1, 1) - h(0, 1), h(0, 1) + h(1, 1) - h5, h5 - h(1, 1)),
        };
        a as f32 * x + b as f32 * y + c as f32
    }

    /** @brief Liquid surface height at a point (`getLiquidLevel`). */
    pub fn liquid_level(&self, x: f32, y: f32) -> f32 {
        let Some(liquid) = &self.liquid else {
            return INVALID_HEIGHT_VALUE;
        };
        let Some(map) = &liquid.map else {
            return liquid.level;
        };
        let res = MAP_RESOLUTION as f32;
        let x = res * (32.0 - x / SIZE_OF_GRIDS);
        let y = res * (32.0 - y / SIZE_OF_GRIDS);
        let cx = (x as i32 & (MAP_RESOLUTION - 1)) - i32::from(liquid.off_y);
        let cy = (y as i32 & (MAP_RESOLUTION - 1)) - i32::from(liquid.off_x);
        if cx < 0 || cx >= i32::from(liquid.height) || cy < 0 || cy >= i32::from(liquid.width) {
            return INVALID_HEIGHT_VALUE;
        }
        map[cx as usize * usize::from(liquid.width) + cy as usize]
    }

    /** @brief Liquid type flags at a point (`getTerrainType`). */
    pub fn terrain_type(&self, x: f32, y: f32) -> u8 {
        let Some(liquid) = &self.liquid else {
            return 0;
        };
        let Some(flags) = &liquid.flags else {
            return liquid.global_flags;
        };
        let x = 16.0 * (32.0 - x / SIZE_OF_GRIDS);
        let y = 16.0 * (32.0 - y / SIZE_OF_GRIDS);
        flags[(x as i32 & 15) as usize * 16 + (y as i32 & 15) as usize]
    }

    /** @brief Liquid entry (type id) at a point, or the tile's global entry. */
    pub fn liquid_entry(&self, x: f32, y: f32) -> u16 {
        let Some(liquid) = &self.liquid else {
            return 0;
        };
        let Some(entries) = &liquid.entries else {
            return liquid.global_entry;
        };
        let x = 16.0 * (32.0 - x / SIZE_OF_GRIDS);
        let y = 16.0 * (32.0 - y / SIZE_OF_GRIDS);
        entries[(x as i32 & 15) as usize * 16 + (y as i32 & 15) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief The tile size constant has the same bits as the C++ `533.33333f`. */
    fn grid_size_bits() {
        assert_eq!(SIZE_OF_GRIDS.to_bits(), 0x4405_5555);
    }

    #[test]
    /** @brief A real Eastern Kingdoms tile loads and gives plausible ground near Brill (skipped without data). */
    fn real_tile() {
        let dir = "/home/dandyman/tortoise-wow/server/data/maps";
        // Brill, Tirisfal Glades (x 2253, y 260): file 0002731; the file name orders the two grid indices
        // the other way round from the world axes they are computed from.
        let Some(tile) = GridMap::open(Path::new(dir).join(tile_file(0, 31, 27))).expect("parse")
        else {
            return;
        };
        let z = tile.height(2253.0, 260.0);
        assert!((20.0..80.0).contains(&z), "height {z}");
        assert_ne!(tile.area(2253.0, 260.0), 0);
    }
}
