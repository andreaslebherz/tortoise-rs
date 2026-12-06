/*!
 * @brief Headless player: logs in through realmd, authenticates on the world port, creates a character
 * if the account has none, enters the world and counts the packets the server sends.
 * `world-probe <realmd host:port> <world host:port> <user> <password> [seconds] [capture file]`
 */

use std::process::ExitCode;
use std::time::Duration;

use tw_testkit::auth_client::login;
use tw_testkit::world_client::{CHAR_CREATE_SUCCESS, WorldSession};

/** @brief Runs the session; returns a description of the first failure. */
fn run(args: &[String]) -> Result<(), String> {
    let seconds: u64 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(10);
    let session = login(&args[1], &args[3], &args[4])?;
    println!("realmd login ok as {}", session.login);
    let mut world = WorldSession::connect(&args[2], &session.login, &session.key)?;
    if let Some(path) = args.get(6) {
        world.capture_to(std::path::Path::new(path))?;
    }
    println!("world auth ok");
    let mut characters = world.characters()?;
    if characters.is_empty() {
        let code = world.create_character("Rsprobe", 5, 1)?; // undead warrior
        println!("character created, code {code:#04x}");
        if code != CHAR_CREATE_SUCCESS {
            return Err(format!("character creation refused, code {code:#04x}"));
        }
        characters = world.characters()?;
    }
    let character = characters
        .first()
        .ok_or("no character after creation")?
        .clone();
    println!(
        "entering world as {} (guid {:#x}, race {}, class {}, level {}, map {}, zone {})",
        character.name,
        character.guid,
        character.race,
        character.class,
        character.level,
        character.map,
        character.zone
    );
    world.enter_world(character.guid)?;
    println!("in world; listening {seconds} s");
    let histogram = world.listen(Duration::from_secs(seconds));
    let total: u32 = histogram.values().sum();
    println!("{total} packets in {} kinds:", histogram.len());
    let mut sorted: Vec<_> = histogram.into_iter().collect();
    sorted.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    for (name, count) in sorted.iter().take(25) {
        println!("  {count:6} {name}");
    }
    Ok(())
}

/** @brief Entry point. */
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 5 {
        eprintln!(
            "usage: world-probe <realmd host:port> <world host:port> <user> <password> [seconds]"
        );
        return ExitCode::from(2);
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("world-probe: {e}");
            ExitCode::from(1)
        }
    }
}
