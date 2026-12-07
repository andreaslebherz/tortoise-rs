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
    // Optional fight (PROBE_FIGHT=1): walk next to the nearest creature without NPC flags and auto attack it,
    // then report swings, kill XP and level ups.
    if std::env::var_os("PROBE_FIGHT").is_some() {
        return fight(&mut world, &character, seconds);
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

/** @brief A heartbeat at a position (movement flags 0). */
fn heartbeat(pos: [f32; 4]) -> Vec<u8> {
    let mut body = 0u32.to_le_bytes().to_vec();
    body.extend_from_slice(&0u32.to_le_bytes());
    for v in pos {
        body.extend_from_slice(&v.to_le_bytes());
    }
    body.extend_from_slice(&0u32.to_le_bytes());
    body
}

/** @brief The PROBE_FIGHT script. */
fn fight(
    world: &mut tw_testkit::world_client::WorldSession,
    character: &tw_testkit::world_client::Character,
    seconds: u64,
) -> Result<(), String> {
    use tw_proto::update_block::{Block, Payload};
    use tw_proto::update_fields::unit;
    let packets = world.collect(Duration::from_secs(3));
    // creature guid -> (position, level, npc flags, health)
    let mut creatures: Vec<(u64, [f32; 4], u32, u32, u32)> = Vec::new();
    for p in &packets {
        let Some(data) = tw_proto::update::update_payload(p) else { continue };
        let Ok(payload) = Payload::read(&data) else { continue };
        for b in payload.blocks {
            if let Block::Create { guid, movement, values, .. } = b
                && guid >> 48 == 0xF130
                && let Some(living) = movement.living
            {
                let fields: std::collections::BTreeMap<usize, u32> = values.fields().collect();
                let get = |i: u16| fields.get(&usize::from(i)).copied().unwrap_or(0);
                creatures.push((guid, living.info.pos, get(unit::UNIT_FIELD_LEVEL), get(unit::UNIT_NPC_FLAGS), get(unit::UNIT_FIELD_HEALTH)));
            }
        }
    }
    let me = character.pos;
    let d = |p: [f32; 4]| ((p[0] - me[0]).powi(2) + (p[1] - me[1]).powi(2)).sqrt();
    let target = creatures
        .iter()
        .filter(|c| c.3 == 0 && c.4 > 0 && c.2 <= u32::from(character.level) + 2 && c.2 + 8 >= u32::from(character.level))
        .min_by(|a, b| a.4.cmp(&b.4).then(d(a.1).total_cmp(&d(b.1))))
        .ok_or("no creature to fight in view")?;
    println!("fighting {:#x} (level {}, health {}) {:.1} yards away", target.0, target.2, target.4, d(target.1));
    let pos = [target.1[0] + 1.5, target.1[1], target.1[2], std::f32::consts::PI];
    world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(pos))?;
    world.send(op::CMSG_SET_SELECTION, target.0.to_le_bytes().to_vec())?;
    world.send(op::CMSG_ATTACKSWING, target.0.to_le_bytes().to_vec())?;
    // PROBE_KITE=<yards>: after 3 s of melee, step back so the creature has to chase.
    let mut packets = Vec::new();
    if let Some(yards) = std::env::var("PROBE_KITE").ok().and_then(|v| v.parse::<f32>().ok()) {
        packets = world.collect(Duration::from_secs(3));
        let back = [pos[0] + yards, pos[1], pos[2], pos[3]];
        world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(back))?;
        println!("stepped back {yards} yards to ({:.1}, {:.1}, {:.1})", back[0], back[1], back[2]);
    }
    packets.extend(world.collect(Duration::from_secs(seconds)));
    let moves: Vec<tw_proto::Packet> = packets
        .iter()
        .flat_map(|p| match p.opcode {
            op::SMSG_COMPRESSED_MOVES => tw_proto::moves::split_moves(p).unwrap_or_default(),
            _ => vec![p.clone()],
        })
        .collect();
    for p in moves.iter().filter(|p| p.opcode == op::SMSG_MONSTER_MOVE) {
        let mut r = tw_proto::Reader::new(&p.body);
        if read_packed(&mut r) != target.0 {
            continue;
        }
        let start: Vec<f32> = (0..3).map(|_| r.f32().unwrap_or(0.0)).collect();
        let id = r.u32().unwrap_or(0);
        let kind = r.u8().unwrap_or(0);
        if kind == 1 {
            println!("monster move {id}: stop at ({:.1}, {:.1}, {:.1})", start[0], start[1], start[2]);
            continue;
        }
        if kind == 4 {
            let _ = r.f32();
        }
        let _flags = r.u32();
        let duration = r.u32().unwrap_or(0);
        let count = r.u32().unwrap_or(0);
        let dest: Vec<f32> = (0..3).map(|_| r.f32().unwrap_or(0.0)).collect();
        println!(
            "monster move {id}: ({:.1}, {:.1}, {:.1}) -> ({:.1}, {:.1}, {:.1}), {count} points, {duration} ms, type {kind}",
            start[0], start[1], start[2], dest[0], dest[1], dest[2]
        );
    }
    let (mut mine, mut theirs, mut my_damage, mut their_damage) = (0, 0, 0u64, 0u64);
    for p in &packets {
        match p.opcode {
            op::SMSG_ATTACKERSTATEUPDATE => {
                let mut r = tw_proto::Reader::new(&p.body);
                let hit = r.u32().unwrap_or(0);
                let attacker = read_packed(&mut r);
                let _victim = read_packed(&mut r);
                let damage = r.u32().unwrap_or(0);
                if attacker == character.guid {
                    mine += 1;
                    my_damage += u64::from(damage);
                } else {
                    theirs += 1;
                    their_damage += u64::from(damage);
                }
                let _ = hit;
            }
            op::SMSG_LOG_XPGAIN => {
                let mut r = tw_proto::Reader::new(&p.body);
                let _victim = r.u64();
                println!("XP gain {}", r.u32().unwrap_or(0));
            }
            op::SMSG_LEVELUP_INFO => println!("LEVEL UP to {}", tw_proto::Reader::new(&p.body).u32().unwrap_or(0)),
            _ => {}
        }
    }
    println!("my swings {mine} ({my_damage} damage), creature swings {theirs} ({their_damage} damage)");
    // Loot the corpse after a kill: window, money, release.
    if packets.iter().any(|p| p.opcode == op::SMSG_LOG_XPGAIN) {
        world.send(op::CMSG_LOOT, target.0.to_le_bytes().to_vec())?;
        for p in world.collect(Duration::from_secs(1)) {
            if p.opcode == op::SMSG_LOOT_RESPONSE {
                let mut r = tw_proto::Reader::new(&p.body);
                let _ = r.u64();
                let kind = r.u8().unwrap_or(0);
                let gold = r.u32().unwrap_or(0);
                let n = r.u8().unwrap_or(0);
                println!("loot type {kind}: {gold} copper, {n} items");
                for _ in 0..n {
                    let slot = r.u8().unwrap_or(0);
                    let item = r.u32().unwrap_or(0);
                    let count = r.u32().unwrap_or(0);
                    let (_display, _zero, prop) = (r.u32(), r.u32(), r.u32().unwrap_or(0));
                    let _ = r.u8();
                    println!("  slot {slot}: item {item} x{count} (random property {prop})");
                }
            }
        }
        world.send(op::CMSG_LOOT_MONEY, Vec::new())?;
        world.send(op::CMSG_LOOT_RELEASE, target.0.to_le_bytes().to_vec())?;
        for p in world.collect(Duration::from_secs(1)) {
            if matches!(p.opcode, op::SMSG_LOOT_CLEAR_MONEY | op::SMSG_LOOT_RELEASE_RESPONSE) {
                println!("got {}", tw_proto::opcodes::name(p.opcode));
            }
        }
    }
    Ok(())
}

/** @brief Reads a packed GUID. */
fn read_packed(r: &mut tw_proto::Reader) -> u64 {
    let mask = r.u8().unwrap_or(0);
    let mut g = 0u64;
    for i in 0..8 {
        if mask & (1 << i) != 0 {
            g |= u64::from(r.u8().unwrap_or(0)) << (i * 8);
        }
    }
    g
}
