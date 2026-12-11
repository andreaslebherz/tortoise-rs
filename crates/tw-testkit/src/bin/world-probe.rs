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
    // PROBE_CREATE=<name>:<race>:<class>[,...]: test characters for class features, created once.
    if let Ok(list) = std::env::var("PROBE_CREATE") {
        for entry in list.split(',') {
            let f: Vec<&str> = entry.split(':').collect();
            let [name, race, class] = f[..] else { return Err(format!("bad PROBE_CREATE entry {entry}")) };
            if characters.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
                continue;
            }
            let race = race.parse().map_err(|_| format!("bad race in {entry}"))?;
            let class = class.parse().map_err(|_| format!("bad class in {entry}"))?;
            let code = world.create_character(name, race, class)?;
            println!("created {name}, code {code:#04x}");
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
    // Optional watch (PROBE_WATCH="x,y,z"): stand there and record everything for `seconds`.
    if let Ok(at) = std::env::var("PROBE_WATCH") {
        let v: Vec<f32> = at.split(',').filter_map(|t| t.trim().parse().ok()).collect();
        world.send(op::MSG_MOVE_HEARTBEAT, heartbeat([v[0], v[1], v[2], 0.0]))?;
        println!("watching at ({}, {}, {}) for {seconds} s", v[0], v[1], v[2]);
        let packets = world.collect(Duration::from_secs(seconds));
        println!("{} packets", packets.len());
        return Ok(());
    }
    if std::env::var_os("PROBE_FIGHT").is_some() {
        return fight(&mut world, &character, seconds);
    }
    if let Ok(script) = std::env::var("PROBE_CAST") {
        return cast_script(&mut world, &character, &script);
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

/**
 * @brief The PROBE_CAST script: comma-separated casts, `<spell>` on self or `<spell>@target` on the nearest
 * creature without NPC flags (the probe walks to 15 yards of it, facing it). Each cast waits 4 s and prints
 * the cast packets with their arrival times.
 */
fn cast_script(
    world: &mut tw_testkit::world_client::WorldSession,
    character: &tw_testkit::world_client::Character,
    script: &str,
) -> Result<(), String> {
    use tw_proto::update_block::{Block, Payload};
    use tw_proto::update_fields::unit;
    let packets = world.collect(Duration::from_secs(3));
    let mut creatures: Vec<(u64, [f32; 4], u32)> = Vec::new();
    for p in &packets {
        let Some(data) = tw_proto::update::update_payload(p) else { continue };
        let Ok(payload) = Payload::read(&data) else { continue };
        for b in payload.blocks {
            if let Block::Create { guid, movement, values, .. } = b
                && guid >> 48 == 0xF130
                && let Some(living) = movement.living
            {
                let fields: std::collections::BTreeMap<usize, u32> = values.fields().collect();
                if fields.get(&usize::from(unit::UNIT_NPC_FLAGS)).copied().unwrap_or(0) == 0 {
                    creatures.push((guid, living.info.pos, fields.get(&usize::from(unit::UNIT_FIELD_LEVEL)).copied().unwrap_or(0)));
                }
            }
        }
    }
    let me = character.pos;
    let d = |p: [f32; 4]| ((p[0] - me[0]).powi(2) + (p[1] - me[1]).powi(2)).sqrt();
    let target = creatures.iter().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).copied();
    let start = std::time::Instant::now();
    for step in script.split(',') {
        // `-<spell>` cancels that aura (CMSG_CANCEL_AURA), `w<seconds>` only listens.
        let (cancel, step) = match step.strip_prefix('-') {
            Some(s) => (true, s),
            None => (false, step),
        };
        // `x` cancels the channel (CMSG_CANCEL_CHANNELLING).
        if step == "x" {
            world.send(op::CMSG_CANCEL_CHANNELLING, 0u32.to_le_bytes().to_vec())?;
            println!("{:6} ms cancel channel", start.elapsed().as_millis());
            for p in world.collect(Duration::from_millis(500)) {
                if matches!(p.opcode, op::MSG_CHANNEL_UPDATE | op::SMSG_SPELL_FAILED_OTHER | op::SMSG_SPELL_FAILURE) {
                    let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect();
                    println!("{:6} ms {} {hex}", start.elapsed().as_millis(), tw_proto::opcodes::name(p.opcode));
                }
            }
            continue;
        }
        let wait = step.strip_prefix('w').map(|s| s.parse::<u64>().unwrap_or(4));
        let (spell, on_target) = match step.split_once('@') {
            _ if wait.is_some() => (0, false),
            Some((s, _)) => (s.parse::<u32>().map_err(|e| e.to_string())?, true),
            None => (step.parse::<u32>().map_err(|e| e.to_string())?, false),
        };
        let mut body = spell.to_le_bytes().to_vec();
        if on_target {
            let t = target.ok_or("no creature in view")?;
            // Stand 15 yards from it, facing it.
            let dx = me[0] - t.1[0];
            let dy = me[1] - t.1[1];
            let len = (dx * dx + dy * dy).sqrt().max(0.01);
            // PROBE_CAST_DIST: yards from the target (default 15).
            let yards: f32 = std::env::var("PROBE_CAST_DIST").ok().and_then(|v| v.parse().ok()).unwrap_or(15.0);
            let pos = [t.1[0] + dx / len * yards, t.1[1] + dy / len * yards, t.1[2], (-dy).atan2(-dx)];
            world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(pos))?;
            println!("target {:#x} (level {}) at {yards} yards", t.0, t.2);
            body.extend_from_slice(&0x0002u16.to_le_bytes());
            let mut packed = vec![0u8];
            for i in 0..8 {
                let byte = (t.0 >> (8 * i)) as u8;
                if byte != 0 {
                    packed[0] |= 1 << i;
                    packed.push(byte);
                }
            }
            body.extend_from_slice(&packed);
        } else {
            body.extend_from_slice(&0u16.to_le_bytes());
        }
        if let Some(secs) = wait {
            println!("{:6} ms wait {secs} s", start.elapsed().as_millis());
        } else if cancel {
            world.send(op::CMSG_CANCEL_AURA, spell.to_le_bytes().to_vec())?;
            println!("{:6} ms cancel aura {spell}", start.elapsed().as_millis());
        } else {
            world.send(op::CMSG_CAST_SPELL, body)?;
            println!("{:6} ms cast {spell}{}", start.elapsed().as_millis(), if on_target { " on target" } else { "" });
        }
        let t0 = std::time::Instant::now();
        // PROBE_STEP_MS: listening time after a cast (default 4 s).
        let step_ms: u64 = std::env::var("PROBE_STEP_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
        let window = wait.map_or(Duration::from_millis(step_ms), Duration::from_secs);
        while t0.elapsed() < window {
            for p in world.collect(Duration::from_millis(250)) {
                let t = start.elapsed().as_millis();
                match p.opcode {
                    op::SMSG_SPELL_START | op::SMSG_SPELL_GO | op::SMSG_CAST_RESULT | op::SMSG_SPELL_FAILED_OTHER
                    | op::SMSG_SPELL_FAILURE | op::SMSG_SPELLNONMELEEDAMAGELOG | op::SMSG_UPDATE_AURA_DURATION
                    | op::SMSG_PERIODICAURALOG | op::SMSG_SPELLHEALLOG | op::SMSG_SPELLENERGIZELOG | op::SMSG_ATTACKSTART
                    | op::SMSG_MONSTER_MOVE | op::SMSG_COMPRESSED_MOVES | op::SMSG_FORCE_RUN_SPEED_CHANGE
                    | op::SMSG_FORCE_SWIM_SPEED_CHANGE | op::MSG_CHANNEL_START | op::MSG_CHANNEL_UPDATE | op::SMSG_SPELL_DELAYED => {
                        let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect();
                        println!("{t:6} ms {} {hex}", tw_proto::opcodes::name(p.opcode));
                    }
                    _ => {
                        // Own values: form byte, powers, aura slots.
                        let Some(data) = tw_proto::update::update_payload(&p) else { continue };
                        let Ok(payload) = Payload::read(&data) else { continue };
                        for b in payload.blocks {
                            let Block::Values { guid, values } = b else { continue };
                            if guid == character.guid {
                                let shown: Vec<String> = values
                                    .fields()
                                    .filter(|&(i, _)| {
                                        i == usize::from(unit::UNIT_FIELD_BYTES_1)
                                            || (usize::from(unit::UNIT_FIELD_POWER1)..usize::from(unit::UNIT_FIELD_POWER1) + 5).contains(&i)
                                            || (usize::from(unit::UNIT_FIELD_AURA)..usize::from(unit::UNIT_FIELD_AURA) + 48).contains(&i)
                                            || (usize::from(unit::UNIT_FIELD_STAT0)..usize::from(unit::UNIT_FIELD_STAT0) + 5).contains(&i)
                                            || i == usize::from(unit::UNIT_CHANNEL_SPELL)
                                            || i == usize::from(unit::UNIT_FIELD_CHANNEL_OBJECT)
                                    })
                                    .map(|(i, v)| format!("{i:#x}={v:#x}"))
                                    .collect();
                                if !shown.is_empty() {
                                    println!("{t:6} ms self {}", shown.join(" "));
                                }
                            }
                            // The target's flags and target (fear sets UNIT_FLAG_FLEEING and clears the target).
                            else if target.is_some_and(|t| t.0 == guid) {
                                let shown: Vec<String> = values
                                    .fields()
                                    .filter(|&(i, _)| i == usize::from(unit::UNIT_FIELD_FLAGS) || i == usize::from(unit::UNIT_FIELD_TARGET))
                                    .map(|(i, v)| format!("{i:#x}={v:#x}"))
                                    .collect();
                                if !shown.is_empty() {
                                    println!("{t:6} ms target {}", shown.join(" "));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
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
    let entry: Option<u32> = std::env::var("PROBE_FIGHT_ENTRY").ok().and_then(|v| v.parse().ok());
    let target = creatures
        .iter()
        // PROBE_FIGHT_ENTRY=<entry>: only that creature (the entry sits in bits 24..48 of the guid).
        .filter(|c| entry.is_none_or(|e| (c.0 >> 24) & 0xFF_FFFF == u64::from(e)))
        .filter(|c| c.3 == 0 && c.4 > 0 && c.2 <= u32::from(character.level) + 2 && c.2 + 8 >= u32::from(character.level))
        .min_by(|a, b| a.4.cmp(&b.4).then(d(a.1).total_cmp(&d(b.1))))
        .ok_or("no creature to fight in view")?;
    println!("fighting {:#x} (level {}, health {}) {:.1} yards away", target.0, target.2, target.4, d(target.1));
    let pos = [target.1[0] + 1.5, target.1[1], target.1[2], std::f32::consts::PI];
    world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(pos))?;
    // PROBE_FIGHT_SELF=<spell>[,<spell>...]: cast them on oneself before the fight (stances, shields, buffs).
    let selves: Vec<u32> = std::env::var("PROBE_FIGHT_SELF").map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    for spell in selves {
        let mut body = spell.to_le_bytes().to_vec();
        body.extend_from_slice(&0u16.to_le_bytes());
        world.send(op::CMSG_CAST_SPELL, body)?;
        for p in world.collect(Duration::from_secs(2)) {
            if matches!(p.opcode, op::SMSG_SPELL_GO | op::SMSG_CAST_RESULT) {
                let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect();
                println!("{} {hex}", tw_proto::opcodes::name(p.opcode));
            }
        }
    }
    world.send(op::CMSG_SET_SELECTION, target.0.to_le_bytes().to_vec())?;
    world.send(op::CMSG_ATTACKSWING, target.0.to_le_bytes().to_vec())?;
    // PROBE_KITE=<yards>: after 3 s of melee, step back so the creature has to chase.
    let mut packets = Vec::new();
    if let Some(yards) = std::env::var("PROBE_KITE").ok().and_then(|v| v.parse::<f32>().ok()) {
        packets = world.collect(Duration::from_secs(3));
        if std::env::var_os("PROBE_KITE_RUN").is_some() {
            // Run away at 7 yards/s for `yards` yards: a heartbeat every 250 ms.
            let steps = (yards / 1.75) as usize;
            for k in 1..=steps {
                let at = [pos[0] + 1.75 * k as f32, pos[1], pos[2], 0.0];
                world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(at))?;
                packets.extend(world.collect(Duration::from_millis(250)));
            }
            println!("ran {yards} yards");
        } else {
            let back = [pos[0] + yards, pos[1], pos[2], pos[3]];
            world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(back))?;
            println!("stepped back {yards} yards to ({:.1}, {:.1}, {:.1})", back[0], back[1], back[2]);
        }
    }
    // PROBE_REACT=<spell>: cast it on the target as soon as another unit's SMSG_SPELL_START arrives
    // (interrupt tests: Kick, Counterspell).
    if let Some(spell) = std::env::var("PROBE_REACT").ok().and_then(|v| v.parse::<u32>().ok()) {
        let t0 = std::time::Instant::now();
        let end = t0 + Duration::from_secs(seconds);
        while std::time::Instant::now() < end {
            for p in world.collect(Duration::from_millis(100)) {
                let interesting = matches!(
                    p.opcode,
                    op::SMSG_SPELL_START | op::SMSG_SPELL_GO | op::SMSG_CAST_RESULT | op::SMSG_SPELL_FAILED_OTHER | op::SMSG_SPELLNONMELEEDAMAGELOG
                );
                if interesting {
                    let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect();
                    println!("{:6} ms {} {hex}", t0.elapsed().as_millis(), tw_proto::opcodes::name(p.opcode));
                }
                let caster = tw_proto::Reader::new(&p.body).packed_guid().unwrap_or(0);
                if p.opcode == op::SMSG_SPELL_START && caster != character.guid {
                    let mut body = spell.to_le_bytes().to_vec();
                    body.extend_from_slice(&0x0002u16.to_le_bytes());
                    let mut w = tw_proto::Writer::new();
                    w.packed_guid(target.0);
                    body.extend(w.into_bytes());
                    world.send(op::CMSG_CAST_SPELL, body)?;
                    println!("react: cast {spell}");
                }
                packets.push(p);
            }
        }
    }
    // PROBE_FIGHT_CAST=<spell>[,<spell>...]: cast them in turn on the target every 3 s during the fight
    // (abilities, next-swing spells; e.g. three Sinister Strikes, then Rupture).
    let list: Vec<u32> = std::env::var("PROBE_FIGHT_CAST").map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    if !list.is_empty() {
        let end = std::time::Instant::now() + Duration::from_secs(seconds);
        let mut turn = 0usize;
        while std::time::Instant::now() < end {
            let spell = list[turn % list.len()];
            turn += 1;
            let mut body = spell.to_le_bytes().to_vec();
            body.extend_from_slice(&0x0002u16.to_le_bytes());
            let mut w = tw_proto::Writer::new();
            w.packed_guid(target.0);
            body.extend(w.into_bytes());
            world.send(op::CMSG_CAST_SPELL, body)?;
            for p in world.collect(Duration::from_secs(3)) {
                if matches!(p.opcode, op::SMSG_SPELL_START | op::SMSG_SPELL_GO | op::SMSG_CAST_RESULT | op::SMSG_SPELLNONMELEEDAMAGELOG | op::SMSG_PERIODICAURALOG | op::SMSG_UPDATE_AURA_DURATION | op::SMSG_SPELLHEALLOG | op::SMSG_SPELL_FAILED_OTHER) {
                    let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect();
                    println!("{} {hex}", tw_proto::opcodes::name(p.opcode));
                }
                packets.push(p);
            }
        }
    } else {
        packets.extend(world.collect(Duration::from_secs(seconds)));
    }
    // PROBE_SPELLMODS=1: spell modifier changes during the fight (eff bit, op, total).
    if std::env::var_os("PROBE_SPELLMODS").is_some() {
        for p in packets.iter().filter(|p| matches!(p.opcode, op::SMSG_SET_FLAT_SPELL_MODIFIER | op::SMSG_SET_PCT_SPELL_MODIFIER)) {
            let v = i32::from_le_bytes([p.body[2], p.body[3], p.body[4], p.body[5]]);
            println!("{} bit {} op {} total {v}", tw_proto::opcodes::name(p.opcode), p.body[0], p.body[1]);
        }
    }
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
                    // Sub damage: count, school, coefficient, damage, absorb.
                    let (_, _, _, _) = (r.u8(), r.u32(), r.u32(), r.u32());
                    let absorb = r.u32().unwrap_or(0);
                    if absorb != 0 {
                        println!("incoming swing: {damage} damage, {absorb} absorbed (hit info {hit:#x})");
                    }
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
    // Own value updates: rage (power 2) and skill value words.
    let mut rage = Vec::new();
    let mut skills: std::collections::BTreeMap<usize, u32> = std::collections::BTreeMap::new();
    for p in &packets {
        let Some(data) = tw_proto::update::update_payload(p) else { continue };
        let Ok(payload) = Payload::read(&data) else { continue };
        for b in payload.blocks {
            if let Block::Values { guid, values } = b
                && guid == character.guid
            {
                for (i, v) in values.fields() {
                    if i == usize::from(unit::UNIT_FIELD_POWER1 + 1) {
                        rage.push(v / 10);
                    }
                    let first = usize::from(unit::PLAYER_SKILL_INFO_1_1);
                    if i >= first && i < first + 384 && (i - first) % 3 == 1 {
                        skills.insert((i - first) / 3, v);
                    }
                }
            }
        }
    }
    println!("rage after my value updates: {rage:?}");
    for (slot, v) in skills {
        println!("skill slot {slot} now {}/{}", v & 0xFFFF, v >> 16);
    }
    // PROBE_DIE=1: after dying, release, take the graveyard teleport, run back, wait out the delay, reclaim.
    if std::env::var_os("PROBE_DIE").is_some() {
        return die_and_return(world, character);
    }
    // Loot the corpse after a kill: window, money, release. PROBE_LOOT=1 tries without an XP gain (level 60).
    if packets.iter().any(|p| p.opcode == op::SMSG_LOG_XPGAIN) || std::env::var_os("PROBE_LOOT").is_some() {
        world.send(op::CMSG_LOOT, target.0.to_le_bytes().to_vec())?;
        let mut slots: Vec<u8> = Vec::new();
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
                    slots.push(slot);
                }
            }
        }
        for slot in slots {
            world.send(op::CMSG_AUTOSTORE_LOOT_ITEM, vec![slot])?;
        }
        world.send(op::CMSG_LOOT_MONEY, Vec::new())?;
        world.send(op::CMSG_LOOT_RELEASE, target.0.to_le_bytes().to_vec())?;
        for p in world.collect(Duration::from_secs(1)) {
            if matches!(
                p.opcode,
                op::SMSG_LOOT_CLEAR_MONEY | op::SMSG_LOOT_RELEASE_RESPONSE | op::SMSG_LOOT_REMOVED | op::SMSG_ITEM_PUSH_RESULT
                    | op::SMSG_INVENTORY_CHANGE_FAILURE
            ) {
                let hex: String = p.body.iter().map(|b| format!("{b:02x}")).collect();
                println!("got {} {hex}", tw_proto::opcodes::name(p.opcode));
            }
        }
    }
    Ok(())
}

/** @brief Prints opcode names of a packet batch, compressed moves expanded. */
fn show(phase: &str, packets: &[tw_proto::Packet]) {
    let names: Vec<&str> = packets
        .iter()
        .flat_map(|p| match p.opcode {
            op::SMSG_COMPRESSED_MOVES => tw_proto::moves::split_moves(p).unwrap_or_default(),
            _ => vec![p.clone()],
        })
        .map(|p| tw_proto::opcodes::name(p.opcode))
        .collect();
    println!("{phase}: {}", names.join(" "));
}

/** @brief Movement info with flags 0 at a position (what the acks carry). */
fn still(pos: [f32; 4]) -> Vec<u8> {
    let mut b = 0u32.to_le_bytes().to_vec();
    b.extend_from_slice(&0u32.to_le_bytes());
    for v in pos {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

/** @brief Acks forced movement changes and teleports like a client; a teleport moves `pos`. */
fn ack_moves(
    world: &mut tw_testkit::world_client::WorldSession, packets: &[tw_proto::Packet], me: u64, pos: &mut [f32; 4],
) -> Result<(), String> {
    for p in packets {
        let mut r = tw_proto::Reader::new(&p.body);
        let ack = |counter: u32, tail: &[u8], pos: [f32; 4]| {
            let mut b = me.to_le_bytes().to_vec();
            b.extend_from_slice(&counter.to_le_bytes());
            b.extend_from_slice(&still(pos));
            b.extend_from_slice(tail);
            b
        };
        let speed_ack = match p.opcode {
            op::SMSG_FORCE_RUN_SPEED_CHANGE => Some(op::CMSG_FORCE_RUN_SPEED_CHANGE_ACK),
            op::SMSG_FORCE_RUN_BACK_SPEED_CHANGE => Some(op::CMSG_FORCE_RUN_BACK_SPEED_CHANGE_ACK),
            op::SMSG_FORCE_SWIM_SPEED_CHANGE => Some(op::CMSG_FORCE_SWIM_SPEED_CHANGE_ACK),
            op::SMSG_FORCE_WALK_SPEED_CHANGE => Some(op::CMSG_FORCE_WALK_SPEED_CHANGE_ACK),
            op::SMSG_FORCE_SWIM_BACK_SPEED_CHANGE => Some(op::CMSG_FORCE_SWIM_BACK_SPEED_CHANGE_ACK),
            _ => None,
        };
        if let Some(reply) = speed_ack {
            if read_packed(&mut r) != me {
                continue;
            }
            let counter = r.u32().unwrap_or(0);
            let speed = r.f32().unwrap_or(0.0);
            world.send(reply, ack(counter, &speed.to_le_bytes(), *pos))?;
        } else if matches!(p.opcode, op::SMSG_MOVE_WATER_WALK | op::SMSG_MOVE_LAND_WALK) {
            if read_packed(&mut r) != me {
                continue;
            }
            let counter = r.u32().unwrap_or(0);
            let apply = u32::from(p.opcode == op::SMSG_MOVE_WATER_WALK);
            world.send(op::CMSG_MOVE_WATER_WALK_ACK, ack(counter, &apply.to_le_bytes(), *pos))?;
        } else if p.opcode == op::MSG_MOVE_TELEPORT_ACK {
            let _guid = read_packed(&mut r);
            let counter = r.u32().unwrap_or(0);
            let _flags = r.u32();
            let _time = r.u32();
            for v in pos.iter_mut() {
                *v = r.f32().unwrap_or(0.0);
            }
            println!("teleported to ({:.1}, {:.1}, {:.1}), counter {counter}", pos[0], pos[1], pos[2]);
            let mut b = me.to_le_bytes().to_vec();
            b.extend_from_slice(&counter.to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes());
            world.send(op::MSG_MOVE_TELEPORT_ACK, b)?;
        }
    }
    Ok(())
}

/** @brief The PROBE_DIE script after the fight: release, teleport ack, corpse query, run back, reclaim. */
fn die_and_return(
    world: &mut tw_testkit::world_client::WorldSession,
    character: &tw_testkit::world_client::Character,
) -> Result<(), String> {
    use tw_proto::update_block::{Block, Payload};
    let me = character.guid;
    let mut pos = [character.pos[0], character.pos[1], character.pos[2], 0.0];
    let mut corpse = None;
    let mut healer = None;
    let mut phase = |world: &mut tw_testkit::world_client::WorldSession, name: &str, secs: u64, pos: &mut [f32; 4]| {
        let packets = world.collect(Duration::from_secs(secs));
        show(name, &packets);
        for p in &packets {
            if let Some(data) = tw_proto::update::update_payload(p)
                && let Ok(payload) = Payload::read(&data)
            {
                for b in payload.blocks {
                    if let Block::Create { guid, movement, type_id, values, .. } = &b {
                        if *type_id == 7 {
                            corpse = Some((*guid, movement.position.unwrap_or_default()));
                        }
                        let npc_flags = values
                            .fields()
                            .find(|(i, _)| *i == usize::from(tw_proto::update_fields::unit::UNIT_NPC_FLAGS))
                            .map_or(0, |(_, v)| v);
                        if *type_id == 3 && npc_flags & 0x20 != 0 && let Some(l) = &movement.living {
                            healer = Some((*guid, l.info.pos));
                        }
                    }
                }
            }
        }
        let moves: Vec<tw_proto::Packet> = packets
            .iter()
            .flat_map(|p| match p.opcode {
                op::SMSG_COMPRESSED_MOVES => tw_proto::moves::split_moves(p).unwrap_or_default(),
                _ => vec![p.clone()],
            })
            .collect();
        ack_moves(world, &moves, me, pos)?;
        Ok::<_, String>((corpse, healer))
    };
    world.send(op::CMSG_REPOP_REQUEST, Vec::new())?;
    phase(world, "release", 3, &mut pos)?;
    phase(world, "after acks", 3, &mut pos)?;
    world.send(op::MSG_CORPSE_QUERY, Vec::new())?;
    let (found, spirit) = phase(world, "corpse query", 2, &mut pos)?;
    let Some((corpse_guid, at)) = found else { return Err("no corpse create block seen".into()) };
    // PROBE_DIE=healer: resurrect at the spirit healer instead of running back.
    if std::env::var("PROBE_DIE").as_deref() == Ok("healer") {
        let Some((g, hp)) = spirit else { return Err("no spirit healer in view".into()) };
        println!("spirit healer {g:#x} at ({:.1}, {:.1}, {:.1})", hp[0], hp[1], hp[2]);
        pos = [hp[0] + 1.0, hp[1], hp[2], 0.0];
        world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(pos))?;
        world.send(op::CMSG_GOSSIP_HELLO, g.to_le_bytes().to_vec())?;
        phase(world, "healer hello", 2, &mut pos)?;
        world.send(op::CMSG_SPIRIT_HEALER_ACTIVATE, g.to_le_bytes().to_vec())?;
        phase(world, "healer activate", 3, &mut pos)?;
        return Ok(());
    }
    println!("corpse {corpse_guid:#x} at ({:.1}, {:.1}, {:.1})", at[0], at[1], at[2]);
    pos = [at[0] + 2.0, at[1], at[2], 0.0];
    world.send(op::MSG_MOVE_HEARTBEAT, heartbeat(pos))?;
    phase(world, "at corpse", 30, &mut pos)?;
    world.send(op::CMSG_RECLAIM_CORPSE, corpse_guid.to_le_bytes().to_vec())?;
    phase(world, "reclaim", 3, &mut pos)?;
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
