/*!
 * @brief Compares the aura holders of every player in a C++ `players.txt` dump ("A" lines, end of
 * `Player::LoadFromDB`) with the Rust login state built from the twrs character copy (restored with
 * `oracle.py restore`).
 *
 * Usage: aura-check <tables dir> [guid]
 */

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use tw_db::DbInfo;
use tw_game::data::GameData;
use tw_world::item::ItemData;
use tw_world::login_state::{LoadedPlayer, LoginData, ORACLE_NOW};

/** @brief The server's DBC directory. */
fn dbc_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap()).join("tortoise-wow/server/data/dbc")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tables = PathBuf::from(&args[1]);
    let only: Option<u32> = args.get(2).and_then(|g| g.parse().ok());
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let dbc = home.join("tortoise-wow/server/data/dbc");
    let cnf = home.join(".config/tortoise-rs/my.cnf");
    let world = DbInfo::from_mycnf(&cnf, "twrs_world").unwrap().pool(2).unwrap();
    let chars = DbInfo::from_mycnf(&cnf, "twrs_char").unwrap().pool(2).unwrap();
    let game = GameData::load(&dbc, &world).expect("game data");
    let items = ItemData::load(&world).expect("items");
    let quests = tw_game::quest_log::load_quests(&world).expect("quests");
    let pdata = tw_world::player::PlayerData::load(&dbc_dir(), &world).expect("player data");
    let d = LoginData { game: &game, player: &pdata, items: &items, quests: &quests };

    let text = std::fs::read_to_string(tables.join("players.txt")).expect("players.txt");
    let mut players: Vec<(u32, Vec<String>)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("P ") {
            players.push((rest.split(' ').next().unwrap().parse().unwrap(), Vec::new()));
        } else if line.starts_with("A ") {
            players.last_mut().unwrap().1.push(line.to_string());
        }
    }
    let mut c = chars.get_conn().unwrap();
    let (mut equal, mut total, mut shown) = (0, 0, 0);
    // spell -> (C++ only, Rust only) counts
    let mut by_spell: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    let (mut lines_cpp, mut lines_eq) = (0, 0);
    for (guid, cpp) in &players {
        if only.is_some_and(|g| g != *guid) {
            continue;
        }
        total += 1;
        let p = LoadedPlayer::load(&d, &chars, &mut c, *guid, ORACLE_NOW).unwrap();
        let rust = p.aura_lines();
        lines_cpp += cpp.len();
        let mut rc: HashMap<&str, usize> = HashMap::new();
        for l in &rust {
            *rc.entry(l.as_str()).or_default() += 1;
        }
        for l in cpp {
            if let Some(n) = rc.get_mut(l.as_str())
                && *n > 0
            {
                *n -= 1;
                lines_eq += 1;
            }
        }
        if rust == *cpp {
            equal += 1;
            continue;
        }
        let spell = |l: &str| l.split(' ').nth(1).unwrap().parse::<u32>().unwrap();
        let (a, b): (std::collections::HashSet<&String>, std::collections::HashSet<&String>) =
            (cpp.iter().collect(), rust.iter().collect());
        for x in a.difference(&b) {
            by_spell.entry(spell(x)).or_default().0 += 1;
        }
        for x in b.difference(&a) {
            by_spell.entry(spell(x)).or_default().1 += 1;
        }
        if shown < 4 || only.is_some() {
            shown += 1;
            println!("guid {guid} (race {} class {} level {}):", p.row.race, p.row.class, p.row.level);
            for x in a.difference(&b) {
                println!("  C++  {x}");
            }
            for x in b.difference(&a) {
                println!("  Rust {x}");
            }
        }
    }
    let mut top: Vec<_> = by_spell.into_iter().collect();
    top.sort_by_key(|(s, (a, b))| (std::cmp::Reverse(a + b), *s));
    println!("spells differing most (C++ only lines, Rust only lines):");
    for (s, (a, b)) in top.iter().take(25) {
        let name = game.spells.get(*s).map_or("?", |x| x.name.as_str());
        println!("  {s:6} {name:32} {a:4} {b:4}");
    }
    println!("{lines_eq}/{lines_cpp} holder lines equal; {equal}/{total} players with all holders equal (incl. order)");
}
