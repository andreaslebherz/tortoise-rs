/*!
 * @brief L2 parity: loads the spell store and the derived spell maps from the twrs world copy and compares them
 * line by line with the C++ dumps (`oracle.py run NAME --tables` writes `oracle/run/NAME/tables/`).
 *
 * Usage: spell-check <tables dir> [dbc dir]
 */

use std::path::PathBuf;

use tw_db::DbInfo;
use tw_game::spell::SpellStore;
use tw_game::spell_maps::SpellMaps;

/** @brief Compares two dumps, prints the first differences, returns the number of differing lines. */
fn compare(name: &str, cpp: &str, rust: &str) -> usize {
    let (a, b): (Vec<&str>, Vec<&str>) = (cpp.lines().collect(), rust.lines().collect());
    let mut diffs = 0;
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        if x != y {
            diffs += 1;
            if diffs <= 10 {
                println!("{name} line {}:\n  C++  {x}\n  Rust {y}", i + 1);
            }
        }
    }
    let total = diffs + a.len().abs_diff(b.len());
    println!("{name}: {} C++ lines, {} Rust lines, {total} differ", a.len(), b.len());
    total
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tables = PathBuf::from(&args[1]);
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let dbc = args.get(2).map(PathBuf::from).unwrap_or_else(|| home.join("tortoise-wow/server/data/dbc"));
    let pool = DbInfo::from_mycnf(&home.join(".config/tortoise-rs/my.cnf"), "twrs_world").expect("my.cnf").pool(2).expect("db");
    let t = std::time::Instant::now();
    let store = SpellStore::load(&pool).expect("load spells");
    let maps = SpellMaps::load(&dbc, &pool, &store).expect("load maps");
    eprintln!("loaded {} spells and maps in {:.1} s", store.iter().count(), t.elapsed().as_secs_f32());
    let read = |n: &str| std::fs::read_to_string(tables.join(n)).expect(n);
    let d = compare("spells", &read("spells.txt"), &store.dump())
        + compare("spellmaps", &read("spellmaps.txt"), &maps.dump(store.max_id()));
    std::process::exit(i32::from(d != 0));
}
