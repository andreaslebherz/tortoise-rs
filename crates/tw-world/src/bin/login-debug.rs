/*!
 * @brief Debug aid: prints the spell book casts and the final holders of one character's Rust login.
 * Usage: login-debug <guid>
 */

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
    let guid: u32 = std::env::args().nth(1).and_then(|g| g.parse().ok()).expect("guid");
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let cnf = home.join(".config/tortoise-rs/my.cnf");
    let world = DbInfo::from_mycnf(&cnf, "twrs_world").unwrap().pool(2).unwrap();
    let chars = DbInfo::from_mycnf(&cnf, "twrs_char").unwrap().pool(2).unwrap();
    let game = GameData::load(&home.join("tortoise-wow/server/data/dbc"), &world).expect("game data");
    let items = ItemData::load(&world).expect("items");
    let quests = tw_game::quest_log::load_quests(&world).expect("quests");
    let pdata = tw_world::player::PlayerData::load(&dbc_dir(), &world).expect("player data");
    let d = LoginData { game: &game, player: &pdata, items: &items, quests: &quests };
    let mut c = chars.get_conn().unwrap();
    let p = LoadedPlayer::load(&d, &chars, &mut c, guid, ORACLE_NOW).unwrap();
    println!("skill casts {} of {}: {:?}", p.book.skill_casts, p.book.casts.len(), p.book.casts);
    println!("delayed: {:?}", p.auras.delayed);
    println!("INIT {:?}", p.book.initial_spells());
    for (op, b) in &p.auras.packets {
        let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
        println!("PKT {op:04x} {hex}");
    }
    for l in p.aura_lines() {
        println!("{l}");
    }
}
