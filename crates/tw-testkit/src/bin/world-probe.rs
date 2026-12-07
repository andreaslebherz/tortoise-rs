/*!
 * @brief Headless player: logs in through realmd, authenticates on the world port, creates a character
 * if the account has none, enters the world and counts the packets the server sends.
 * `world-probe <realmd host:port> <world host:port> <user> <password> [seconds] [capture file]`
 */

use std::process::ExitCode;
use std::time::Duration;

use tw_proto::opcodes as op;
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
    // PROBE_CHAR=<name> picks a character; default the first.
    let wanted = std::env::var("PROBE_CHAR").ok();
    let character = characters
        .iter()
        .find(|c| {
            wanted
                .as_ref()
                .is_none_or(|w| c.name.eq_ignore_ascii_case(w))
        })
        .ok_or("no such character")?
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
    // What the 1.12 client asks right after entering, in its order, so captures of both servers compare.
    let guid = character.guid.to_le_bytes().to_vec();
    for (opcode, body) in [
        (op::CMSG_SET_ACTIVE_MOVER, guid),
        (op::CMSG_REQUEST_RAID_INFO, Vec::new()),
        (op::CMSG_GMTICKET_GETTICKET, Vec::new()),
        (op::MSG_QUERY_NEXT_MAIL_TIME, Vec::new()),
        (op::CMSG_BATTLEFIELD_STATUS, Vec::new()),
        (op::CMSG_MEETINGSTONE_INFO, Vec::new()),
        (op::CMSG_ZONEUPDATE, character.zone.to_le_bytes().to_vec()),
    ] {
        world.send(opcode, body)?;
    }
    // Optional item queries, e.g. PROBE_ITEMS=25,999999.
    for entry in std::env::var("PROBE_ITEMS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|e| e.parse::<u32>().ok())
    {
        let mut body = entry.to_le_bytes().to_vec();
        body.extend_from_slice(&0u64.to_le_bytes());
        world.send(op::CMSG_ITEM_QUERY_SINGLE, body)?;
    }
    // Optional game object name queries, e.g. PROBE_OBJECTS=180712,999999.
    for entry in std::env::var("PROBE_OBJECTS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|e| e.parse::<u32>().ok())
    {
        let mut body = entry.to_le_bytes().to_vec();
        body.extend_from_slice(&0u64.to_le_bytes());
        world.send(op::CMSG_GAMEOBJECT_QUERY, body)?;
    }
    // Optional name queries, e.g. PROBE_CREATURES=9460,6491, so both servers' answers can be compared.
    for entry in std::env::var("PROBE_CREATURES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|e| e.parse::<u32>().ok())
    {
        let mut body = entry.to_le_bytes().to_vec();
        body.extend_from_slice(&0u64.to_le_bytes());
        world.send(op::CMSG_CREATURE_QUERY, body)?;
    }
    // Optional chat script (PROBE_CHAT=1): channels, say, whispers, so both servers' answers compare.
    if std::env::var_os("PROBE_CHAT").is_some() {
        let cstr = |s: &str| {
            let mut v = s.as_bytes().to_vec();
            v.push(0);
            v
        };
        let chat = |kind: u32, lang: u32, to: Option<&str>, msg: &str| {
            let mut v = kind.to_le_bytes().to_vec();
            v.extend_from_slice(&lang.to_le_bytes());
            if let Some(to) = to {
                v.extend(cstr(to));
            }
            v.extend(cstr(msg));
            v
        };
        let general = "General - Stranglethorn Vale";
        for (opcode, body) in [
            (op::CMSG_JOIN_CHANNEL, [cstr("rSprobe"), cstr("")].concat()),
            (op::CMSG_JOIN_CHANNEL, [cstr(general), cstr("")].concat()),
            (op::CMSG_JOIN_CHANNEL, [cstr("1bad"), cstr("")].concat()),
            (op::CMSG_MESSAGECHAT, chat(0x00, 1, None, "hello there")),
            (op::CMSG_MESSAGECHAT, chat(0x05, 1, None, "HELLO")),
            (op::CMSG_MESSAGECHAT, chat(0x08, 0, None, "waves")),
            (
                op::CMSG_MESSAGECHAT,
                chat(0x0E, 1, Some("Rsprobe"), "in channel"),
            ),
            (
                op::CMSG_MESSAGECHAT,
                chat(0x0E, 1, Some(general), "in general"),
            ),
            (
                op::CMSG_MESSAGECHAT,
                chat(0x0E, 1, Some("Nochan"), "nobody"),
            ),
            (
                op::CMSG_MESSAGECHAT,
                chat(0x06, 1, Some(&character.name), "to me"),
            ),
            (
                op::CMSG_MESSAGECHAT,
                chat(0x06, 1, Some("Nosuchplayer"), "to nobody"),
            ),
            (op::CMSG_LEAVE_CHANNEL, cstr("Rsprobe")),
            (op::CMSG_LEAVE_CHANNEL, cstr("Rsprobe")),
        ] {
            world.send(opcode, body)?;
        }
    }
    // Optional step (PROBE_MOVE=1): one heartbeat a yard east, for movement relay tests.
    if std::env::var_os("PROBE_MOVE").is_some() {
        std::thread::sleep(Duration::from_millis(1500));
        let mut body = 0u32.to_le_bytes().to_vec(); // movement flags
        body.extend_from_slice(&0u32.to_le_bytes()); // client time
        for v in [
            character.pos[0] + 1.0,
            character.pos[1],
            character.pos[2],
            0.0,
        ] {
            body.extend_from_slice(&v.to_le_bytes());
        }
        body.extend_from_slice(&0u32.to_le_bytes()); // fall time
        world.send(op::MSG_MOVE_HEARTBEAT, body)?;
    }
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
