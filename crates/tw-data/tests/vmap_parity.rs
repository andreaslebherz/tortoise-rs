/*!
 * @brief L1/L2 vmap parity: line of sight and model heights equal the reference VMapManager2 (linked from
 * the oracle sources by tools/oracle/vmap_kat.cpp), for 5000 seeded ground-level queries and 5000 queries
 * inside and around buildings on each continent.
 */

use std::path::Path;

use tw_data::vmap::{MapTree, ParityQuery, parity_queries, parity_queries_in_models};

/** @brief Data directories of this server; the tests are skipped where they are absent. */
const MAPS: &str = "/home/dandyman/tortoise-wow/server/data/maps";
const VMAPS: &str = "/home/dandyman/tortoise-wow/server/data/vmaps";

/** @brief Loads a map with all its tiles. */
fn load(map: u32) -> MapTree {
    let mut tree = MapTree::open(VMAPS, map)
        .expect("vmtree")
        .expect("map has vmaps");
    tree.load_all_tiles().expect("tiles");
    tree
}

/** @brief Line by line comparison of sight and height answers with the C++ output. */
fn compare(tree: &MapTree, map: u32, queries: &[ParityQuery], reference: &str) {
    let mut lines = reference.lines();
    for (i, q) in queries.iter().enumerate() {
        let los = tree.in_line_of_sight(q.a, q.b);
        let h = tree.height(q.a.0, q.a.1, q.probe_z, q.probe_dist);
        let got = format!("{} {:08x}", u8::from(los), h.to_bits());
        assert_eq!(
            Some(got.as_str()),
            lines.next(),
            "map {map} query {i}: {q:?}"
        );
    }
    assert!(lines.next().is_none());
}

/** @brief Ground-level queries on one map. */
fn ground(map: u32, seed: u64, reference: &str) {
    if Path::new(VMAPS).exists() {
        let tree = load(map);
        compare(
            &tree,
            map,
            &parity_queries(Path::new(MAPS), map, 5000, seed),
            reference,
        );
    }
}

/** @brief Queries inside and around building bounds on one map. */
fn buildings(map: u32, seed: u64, reference: &str) {
    if Path::new(VMAPS).exists() {
        let tree = load(map);
        compare(
            &tree,
            map,
            &parity_queries_in_models(&tree, map, 5000, seed),
            reference,
        );
    }
}

#[test]
/** @brief Eastern Kingdoms, ground level. */
fn eastern_kingdoms() {
    ground(0, 900, include_str!("vmap_cpp_0.txt"));
}

#[test]
/** @brief Kalimdor, ground level. */
fn kalimdor() {
    ground(1, 901, include_str!("vmap_cpp_1.txt"));
}

#[test]
/** @brief Eastern Kingdoms, inside and around buildings. */
fn eastern_kingdoms_buildings() {
    buildings(0, 950, include_str!("vmap_cpp_models_0.txt"));
}

#[test]
/** @brief Kalimdor, inside and around buildings. */
fn kalimdor_buildings() {
    buildings(1, 951, include_str!("vmap_cpp_models_1.txt"));
}

#[test]
#[ignore]
/** @brief Diagnostic: how much of map 0 loads. */
fn load_stats() {
    let tree = load(0);
    println!(
        "spawns loaded: {}, models (ok, failed): {:?}",
        tree.loaded_spawns(),
        tree.model_stats()
    );
    for n in tree.failed_models().iter().take(5) {
        println!("failed: {n}");
    }
}
