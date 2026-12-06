/*!
 * @brief L1/L2 terrain parity: height, area, liquid level and terrain type at 1000 seeded points on every
 * tile match the reference GridMap code bit for bit (digests in tests/maps_cpp.txt from
 * tools/oracle/map_kat.sh, compiled from the C++ source with -ffp-contract=off). Tiles the C++ loader
 * rejects must be rejected too.
 */

use std::path::Path;

use tw_data::terrain::{GridMap, SIZE_OF_GRIDS};

/** @brief This server's terrain tiles; the test is skipped where they are absent. */
const MAPS_DIR: &str = "/home/dandyman/tortoise-wow/server/data/maps";

/** @brief splitmix64 step, as in the harness. */
fn next(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/** @brief FNV-1a over bytes, continuing from h. */
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[test]
/** @brief All 2805 tiles: same digest, or rejected by both loaders. */
fn matches_cpp_gridmap() {
    if !Path::new(MAPS_DIR).exists() {
        return;
    }
    let reference = include_str!("maps_cpp.txt");
    let (mut matched, mut rejected) = (0, 0);
    for (t, line) in reference.lines().enumerate() {
        let (name, expected) = line.split_once(' ').expect("name and digest");
        let bytes = std::fs::read(Path::new(MAPS_DIR).join(name)).expect(name);
        let parsed = GridMap::parse(&bytes);
        if expected == "bad" {
            assert!(
                parsed.is_err(),
                "{name}: C++ rejects this tile, Rust loaded it"
            );
            rejected += 1;
            continue;
        }
        let grid = parsed.unwrap_or_else(|e| panic!("{name}: {e}"));
        let gy: u32 = name[3..5].parse().expect("gy");
        let gx: u32 = name[5..7].parse().expect("gx");
        let mut seed = 0x5eed_0000u64 + t as u64;
        let mut h = 0xcbf29ce484222325u64;
        for _ in 0..1000 {
            let u = (next(&mut seed) >> 40) as f32 / (1u32 << 24) as f32;
            let v = (next(&mut seed) >> 40) as f32 / (1u32 << 24) as f32;
            let x = (32.0 - gx as f32 - u) * SIZE_OF_GRIDS;
            let y = (32.0 - gy as f32 - v) * SIZE_OF_GRIDS;
            h = fnv(h, &x.to_le_bytes());
            h = fnv(h, &y.to_le_bytes());
            h = fnv(h, &grid.height(x, y).to_le_bytes());
            h = fnv(h, &grid.liquid_level(x, y).to_le_bytes());
            h = fnv(h, &grid.area(x, y).to_le_bytes());
            h = fnv(h, &[grid.terrain_type(x, y)]);
        }
        assert_eq!(format!("{h:016x}"), expected, "{name}");
        matched += 1;
    }
    assert_eq!(matched + rejected, 2805);
}
