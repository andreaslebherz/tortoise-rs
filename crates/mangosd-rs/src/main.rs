/*!
 * @brief mangosd-rs: world server for the 1.12 client. So far: the world socket (challenge, session-key
 * proof, header encryption, addon reply, ping), the character list, entering an empty world with the M4
 * player, name queries, movement and logout, against the same databases as the C++ mangosd.
 */

mod creatures;
mod gameobjects;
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

/** @brief The built-in channels of `chat_channels` (General, Trade, LocalDefense, ...). */
fn load_channels(
    world: &tw_db::mysql::Pool,
) -> Result<Vec<tw_world::chat::BuiltinChannel>, tw_db::mysql::Error> {
    use tw_db::mysql::prelude::Queryable;
    world.get_conn()?.query_map(
        "SELECT id, flags, name, shortcut FROM chat_channels ORDER BY id",
        |(id, flags, pattern, shortcut)| tw_world::chat::BuiltinChannel {
            id,
            flags,
            pattern,
            shortcut,
        },
    )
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
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    // `Progression.ContentPhase` is the phase index C++ compares event phases with.
    let hidden = tw_world::spawning::hidden_spawns(
        &world_db,
        now,
        config.value("Progression.ContentPhase", 3u32),
        0,
    )
    .unwrap_or_else(|e| fail(format!("cannot resolve events and pools: {e}")));
    let creature_data = tw_world::creature::CreatureData::load(&dbc_dir, &world_db)
        .unwrap_or_else(|e| fail(format!("cannot load creatures: {e}")));
    let creatures = creatures::Creatures::new(
        creature_data,
        &hidden.creatures,
        &chars,
        config.value("Visibility.Distance.Continents", 100.0f32),
    )
    .unwrap_or_else(|e| fail(format!("cannot index creatures: {e}")));
    let gameobject_data = tw_world::gameobject::GameObjectData::load(&world_db)
        .unwrap_or_else(|e| fail(format!("cannot load game objects: {e}")));
    let gameobjects = gameobjects::GameObjects::new(
        gameobject_data,
        &hidden.gameobjects,
        &chars,
        config.value("Visibility.Distance.Continents", 100.0f32),
    )
    .unwrap_or_else(|e| fail(format!("cannot index game objects: {e}")));
    let items = tw_world::item::ItemData::load(&world_db)
        .unwrap_or_else(|e| fail(format!("cannot load items: {e}")));
    let rate = |k: &str| config.value(k, 1.0f32);
    let rates = tw_world::loot::DropRates {
        quality: [
            rate("Rate.Drop.Item.Poor"),
            rate("Rate.Drop.Item.Normal"),
            rate("Rate.Drop.Item.Uncommon"),
            rate("Rate.Drop.Item.Rare"),
            rate("Rate.Drop.Item.Epic"),
            rate("Rate.Drop.Item.Legendary"),
            rate("Rate.Drop.Item.Artifact"),
        ],
        referenced: rate("Rate.Drop.Item.Referenced"),
        money: rate("Rate.Drop.Money"),
    };
    let loot_tables = tw_world::loot::LootTables::load(&dbc_dir, &world_db, &items, rates)
        .unwrap_or_else(|e| fail(format!("cannot load loot: {e}")));
    let corpse_decay = world::CorpseDecay {
        by_rank: [
            config.value("Corpse.Decay.NORMAL", 300u32),
            config.value("Corpse.Decay.ELITE", 600u32),
            config.value("Corpse.Decay.RAREELITE", 1200u32),
            config.value("Corpse.Decay.WORLDBOSS", 3600u32),
            config.value("Corpse.Decay.RARE", 900u32),
        ],
        looted_rate: config.value("Rate.Corpse.Decay.Looted", 0.0f32),
    };
    let graveyards = tw_world::graveyard::Graveyards::load(&dbc_dir, &world_db)
        .unwrap_or_else(|e| fail(format!("cannot load graveyards: {e}")));
    let factions = tw_world::reputation::Factions::load(&world_db)
        .unwrap_or_else(|e| fail(format!("cannot load factions: {e}")));
    let game = tw_game::data::GameData::load(&dbc_dir, &world_db)
        .unwrap_or_else(|e| fail(format!("cannot load spells: {e}")));
    let quests = tw_game::quest_log::load_quests(&world_db)
        .unwrap_or_else(|e| fail(format!("cannot load quests: {e}")));
    let builtin_channels = load_channels(&world_db)
        .unwrap_or_else(|e| fail(format!("cannot load chat channels: {e}")));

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
    world::World::new(world::Setup {
        chars,
        enum_data,
        player_data,
        motd,
        creatures,
        gameobjects,
        items,
        factions,
        builtin_channels,
        game,
        quests,
        data_dir: std::path::PathBuf::from(config.string("DataDir", ".")),
        loot_tables,
        corpse_decay,
        graveyards,
        world_db: world_db.clone(),
        ghost_run_speed: config.value("Death.Ghost.RunSpeed.World", 1.0f32),
        assist: world::AssistConfig {
            radius: config.value("CreatureFamilyAssistanceRadius", 10.0f32).max(0.0),
            delay_ms: config.value("CreatureFamilyAssistanceDelay", 1500u32),
        },
        world_boss_level_diff: config.value("WorldBossLevelDiff", 3u32),
        combat_rates: world::CombatRates {
            rage_income: config.value("Rate.Rage.Income", 1.0f32),
            durability_loss_damage: config.value("DurabilityLossChance.Damage", 0.5f32),
            skill_gain_weapon: config.value("SkillGain.Weapon", 1u32),
            skill_gain_defense: config.value("SkillGain.Defense", 1u32),
            health: config.value("Rate.Health", 1.0f32),
            mana: config.value("Rate.Mana", 1.0f32),
            rage_loss: config.value("Rate.Rage.Loss", 1.0f32),
            energy: config.value("Rate.Energy", 1.0f32),
        },
    })
    .run(&events_rx);
}
