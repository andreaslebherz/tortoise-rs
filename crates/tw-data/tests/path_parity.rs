/*!
 * @brief L1 path parity: `PathInfo::calculate` gives the same path type, points and actual end bit for bit
 * as the reference PathFinder.cpp for 500 queries between creature spawns on both continents (answers in
 * tests/path_cpp.txt from tools/oracle/path_kat.sh: dry terrain, no models, a walking creature).
 */

use std::path::Path;

use tw_data::mmap::MoveMap;
use tw_data::pathfind::{Mover, PathEnv, PathInfo, Point};

/** @brief This server's navmeshes; the test is skipped where they are absent. */
const MMAPS_DIR: &str = "/home/dandyman/tortoise-wow/server/data/mmaps";

/** @brief The harness world: no water, no models. */
struct Dry;

impl PathEnv for Dry {
    fn is_swimmable(&self, _: Point) -> bool {
        false
    }
    fn collides(&self, _: Point, _: Point) -> bool {
        false
    }
    fn liquid_level(&self, _: Point) -> Option<f32> {
        None
    }
    fn ground_z(&self, p: Point) -> f32 {
        p[2]
    }
    fn in_no_movement_area(&self) -> bool {
        false
    }
}

/** @brief Hex bit pattern to float. */
fn f(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).expect("hex"))
}

#[test]
/** @brief Every query answers as in C++. */
fn matches_cpp_pathfinder() {
    if !Path::new(MMAPS_DIR).exists() {
        return;
    }
    let mut maps: Vec<(u32, MoveMap)> = Vec::new();
    let mut bad = Vec::new();
    let queries = include_str!("path_queries.txt").lines();
    let answers = include_str!("path_cpp.txt").lines();
    let mut total = 0;
    for (q, want) in queries.zip(answers) {
        total += 1;
        let w: Vec<&str> = q.split(' ').collect();
        let map: u32 = w[0].parse().expect("map");
        if !maps.iter().any(|(m, _)| *m == map) {
            let mut nav = MoveMap::open(MMAPS_DIR, map).expect("open").expect("map");
            nav.load_all_tiles().expect("tiles");
            maps.push((map, nav));
        }
        let nav = &maps.iter().find(|(m, _)| *m == map).expect("loaded").1;
        let query = nav.query().expect("query");
        let mover = Mover {
            can_walk: true,
            can_swim: false,
            can_fly: false,
            is_player: false,
            ignore_pathfinding: false,
        };
        let mut path = PathInfo::new(mover);
        path.set_use_straight_path(w[7] == "1");
        path.calculate(
            Some(&query),
            &Dry,
            [f(w[1]), f(w[2]), f(w[3])],
            [f(w[4]), f(w[5]), f(w[6])],
            false,
        );
        let hex = |v: f32| format!("{:08x}", v.to_bits());
        let mut got = format!("{} {}", path.path_type(), path.points().len());
        for p in path
            .points()
            .iter()
            .chain(std::iter::once(&path.actual_end()))
        {
            got += &format!(" {} {} {}", hex(p[0]), hex(p[1]), hex(p[2]));
        }
        if got != want {
            bad.push(format!("{q}\n  want {want}\n  got  {got}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{}/{total} differ; first:\n{}",
        bad.len(),
        bad.iter().take(3).cloned().collect::<Vec<_>>().join("\n")
    );
}
