/*!
 * @brief L2 parity: loads the spell store from the twrs world copy and compares it line by line with the C++
 * dump (`oracle.py run NAME --tables` writes `oracle/run/NAME/tables/spells.txt`).
 *
 * Usage: spell-check <cpp spells.txt> [rust dump out]
 */

use tw_db::DbInfo;
use tw_game::spell::SpellStore;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cpp = std::fs::read_to_string(&args[1]).expect("C++ dump");
    let cnf = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/tortoise-rs/my.cnf");
    let pool = DbInfo::from_mycnf(&cnf, "twrs_world").expect("my.cnf").pool(2).expect("db");
    let t = std::time::Instant::now();
    let store = SpellStore::load(&pool).expect("load");
    eprintln!("loaded {} spells in {:.1} s", store.iter().count(), t.elapsed().as_secs_f32());
    let rust = store.dump();
    if let Some(out) = args.get(2) {
        std::fs::write(out, &rust).expect("write");
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (cpp.lines().collect(), rust.lines().collect());
    let mut diffs = 0;
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        if x != y {
            diffs += 1;
            if diffs <= 10 {
                println!("line {}:\n  C++  {x}\n  Rust {y}", i + 1);
            }
        }
    }
    println!("{} C++ lines, {} Rust lines, {} differ", a.len(), b.len(), diffs + a.len().abs_diff(b.len()));
    std::process::exit(i32::from(diffs != 0 || a.len() != b.len()));
}
