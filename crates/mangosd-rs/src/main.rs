/*!
 * @brief mangosd-rs: world server for the 1.12 client. So far: the world socket (challenge, session-key
 * proof, header encryption, addon reply, ping), the character list, entering an empty world with the M4
 * player, name queries, movement and logout, against the same databases as the C++ mangosd.
 */

mod creatures;
mod net;
mod world;

use std::net::TcpListener;
use std::sync::mpsc;

use tw_common::Config;
use tw_db::DbInfo;
use tw_world::char_enum::WorldEnumData;
use tw_world::player::PlayerData;

/** @brief Prints the message and exits with status 1. */
fn fail(message: String) -> ! {
    eprintln!("mangosd-rs: {message}");
    std::process::exit(1);
}

/** @brief Opens a pool for one of the `...Database.Info` settings. */
fn open(config: &Config, key: &str, connections: usize) -> tw_db::mysql::Pool {
    let Some(db) = DbInfo::parse(&config.string(key, "")) else {
        fail(format!("{key} is missing or malformed"));
    };
    db.pool(connections)
        .unwrap_or_else(|e| fail(format!("cannot connect to {db:?}: {e}")))
}

/** @brief Entry point: `mangosd-rs [-c mangosd.conf]`. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = match args.iter().position(|a| a == "-c") {
        Some(i) if i + 1 < args.len() => args[i + 1].clone(),
        _ => "mangosd.conf".to_owned(),
    };
    let config = Config::load(&path).unwrap_or_else(|e| fail(format!("cannot read {path}: {e}")));
    let login = open(&config, "LoginDatabase.Info", 4);
    let chars = open(&config, "CharacterDatabase.Info", 2);
    let world_db = open(&config, "WorldDatabase.Info", 2);
    let enum_data = WorldEnumData::load(&world_db)
        .unwrap_or_else(|e| fail(format!("cannot load static data: {e}")));
    let dbc_dir = std::path::PathBuf::from(config.string("DataDir", ".")).join("dbc");
    let player_data = PlayerData::load(&dbc_dir, &world_db)
        .unwrap_or_else(|e| fail(format!("cannot load player data: {e}")));
    let motd = config.string("Motd", "Welcome to the Tortoise RS realm.");
    let creature_data = tw_world::creature::CreatureData::load(&dbc_dir, &world_db)
        .unwrap_or_else(|e| fail(format!("cannot load creatures: {e}")));
    let creatures = creatures::Creatures::new(
        creature_data,
        &chars,
        config.value("Visibility.Distance.Continents", 100.0f32),
    )
    .unwrap_or_else(|e| fail(format!("cannot index creatures: {e}")));

    let bind = format!(
        "{}:{}",
        config.string("BindIP", "0.0.0.0"),
        config.value("WorldServerPort", 8085u16)
    );
    let listener =
        TcpListener::bind(&bind).unwrap_or_else(|e| fail(format!("cannot listen on {bind}: {e}")));
    println!("mangosd-rs: listening on {bind}");

    let (events_tx, events_rx) = mpsc::channel();
    std::thread::spawn(move || net::listen(listener, login, events_tx));
    world::World::new(chars, enum_data, player_data, motd, creatures).run(&events_rx);
}
