/*!
 * @brief Prints the vmap parity queries for tools/oracle/vmap_kat.cpp: "map x1 y1 z1 x2 y2 z2 hz dist" as hex bits.
 * `vmap-queries <maps dir> <map> <count> <seed> [<vmaps dir>]`
 */

use std::path::Path;

use tw_data::vmap::{MapTree, parity_queries, parity_queries_in_models};

/** @brief Entry point. */
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (map, count, seed) = (
        a[2].parse().expect("map"),
        a[3].parse().expect("count"),
        a[4].parse().expect("seed"),
    );
    // optional fifth argument: a vmaps directory, to aim the queries at building bounds instead
    let queries = match a.get(5) {
        Some(vmaps) => {
            let mut tree = MapTree::open(vmaps, map)
                .expect("vmtree")
                .expect("map has vmaps");
            tree.load_all_tiles().expect("tiles");
            parity_queries_in_models(&tree, map, count, seed)
        }
        None => parity_queries(Path::new(&a[1]), map, count, seed),
    };
    for q in queries {
        let f = |v: f32| format!("{:08x}", v.to_bits());
        println!(
            "{} {} {} {} {} {} {} {} {}",
            q.map,
            f(q.a.0),
            f(q.a.1),
            f(q.a.2),
            f(q.b.0),
            f(q.b.1),
            f(q.b.2),
            f(q.probe_z),
            f(q.probe_dist)
        );
    }
}
