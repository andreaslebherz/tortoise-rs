/*!
 * @brief Builds a character's own create-block fields with the M4 player builder and compares them with the
 * C++ block of that character in a capture (`world-probe ... <capture>` entering the world with it).
 * Prints, per field group, how many fields match, differ, or are missing on either side.
 * `player-check <character guid> <capture file>`.
 */

use std::collections::BTreeMap;
use std::path::PathBuf;

use tw_db::DbInfo;
use tw_kernel::fields::{NoRewrite, Viewer};
use tw_proto::Packet;
use tw_proto::update::update_payload;
use tw_proto::update_block::{Block, Payload};
use tw_world::player::PlayerData;

/** @brief Field name for an index: the nearest constant at or below it (`UNIT_FIELD_STAT0+2`). */
fn group(index: usize) -> &'static str {
    use tw_proto::update_fields::{object, unit};
    let marks: &[(u16, &str)] = &[
        (object::OBJECT_FIELD_GUID, "object"),
        (unit::UNIT_FIELD_CHARM, "unit links"),
        (unit::UNIT_FIELD_HEALTH, "health/power"),
        (unit::UNIT_FIELD_LEVEL, "level/faction/bytes"),
        (unit::UNIT_FIELD_FLAGS, "unit flags"),
        (unit::UNIT_FIELD_AURA, "auras"),
        (unit::UNIT_FIELD_BASEATTACKTIME, "attack times"),
        (unit::UNIT_FIELD_BOUNDINGRADIUS, "model"),
        (unit::UNIT_FIELD_MINDAMAGE, "damage"),
        (unit::UNIT_FIELD_BYTES_1, "bytes1/pet"),
        (unit::UNIT_DYNAMIC_FLAGS, "dyn/cast"),
        (unit::UNIT_FIELD_STAT0, "stats/resist"),
        (unit::UNIT_FIELD_BASE_MANA, "base hp/mana/ap"),
        (unit::PLAYER_DUEL_ARBITER, "player bytes"),
        (unit::PLAYER_QUEST_LOG_1_1, "quest log"),
        (unit::PLAYER_VISIBLE_ITEM_1_CREATOR, "visible items"),
        (unit::PLAYER_FIELD_INV_SLOT_HEAD, "inventory"),
        (unit::PLAYER_FARSIGHT, "misc"),
        (unit::PLAYER_XP, "xp"),
        (unit::PLAYER_SKILL_INFO_1_1, "skills"),
        (unit::PLAYER_CHARACTER_POINTS1, "points/percentages"),
        (unit::PLAYER_EXPLORED_ZONES_1, "explored zones"),
        (unit::PLAYER_REST_STATE_EXPERIENCE, "rest/coinage/stat mods"),
        (unit::PLAYER_FIELD_BYTES, "field bytes/ammo"),
        (unit::PLAYER_FIELD_BUYBACK_PRICE_1, "buyback"),
        (unit::PLAYER_FIELD_YESTERDAY_KILLS, "honor"),
        (unit::PLAYER_FIELD_WATCHED_FACTION_INDEX, "watched faction"),
    ];
    marks
        .iter()
        .rev()
        .find(|(i, _)| usize::from(*i) <= index)
        .map_or("?", |(_, n)| n)
}

/** @brief Entry point. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let guid: u32 = args[1].parse().expect("character guid");
    let capture = std::fs::read_to_string(&args[2]).expect("capture");
    let theirs: BTreeMap<usize, u32> = capture
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split(' ').collect();
            let (op, hex) = (p.get(1)?, p.get(2)?);
            let body = (0..hex.len() / 2)
                .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
                .collect();
            update_payload(&Packet::new(u16::from_str_radix(op, 16).ok()?, body))
        })
        .filter_map(|payload| Payload::read(&payload).ok())
        .flat_map(|p| p.blocks)
        .find_map(|b| match b {
            Block::Create {
                guid: g, values, ..
            } if g == u64::from(guid) => Some(values.fields().collect()),
            _ => None,
        })
        .expect("no create block for the character in the capture");

    let cnf =
        PathBuf::from(std::env::var("HOME").expect("HOME")).join(".config/tortoise-rs/my.cnf");
    let pool = |db: &str| {
        DbInfo::from_mycnf(&cnf, db)
            .expect("credentials")
            .pool(2)
            .expect("db")
    };
    let data_dir =
        PathBuf::from(std::env::var("HOME").expect("HOME")).join("tortoise-wow/server/data/dbc");
    let world = pool("twrs_world");
    let chars = pool("twrs_char");
    let data = PlayerData::load(&data_dir, &world).expect("player data");
    let game = tw_game::data::GameData::load(&data_dir, &world).expect("game data");
    let items = tw_world::item::ItemData::load(&world).expect("items");
    let quests = tw_game::quest_log::load_quests(&world).expect("quests");
    let ld = tw_world::login_state::LoginData { game: &game, player: &data, items: &items, quests: &quests };
    let mut conn = chars.get_conn().expect("conn");
    let loaded = tw_world::login_state::LoadedPlayer::load(&ld, &chars, &mut conn, guid, std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))
        .expect("load");
    let ours: BTreeMap<usize, u32> = loaded.fields
        .create_values(
            Viewer {
                is_self: true,
                game_master: false,
            },
            false,
            &NoRewrite,
        )
        .fields()
        .collect();

    let mut table: BTreeMap<&str, [u32; 4]> = BTreeMap::new();
    let mut differ = Vec::new();
    for i in theirs
        .keys()
        .chain(ours.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
    {
        let slot = match (theirs.get(&i), ours.get(&i)) {
            (Some(a), Some(b)) if a == b => 0,
            (Some(_), Some(_)) => 1,
            (Some(_), None) => 2,
            _ => 3,
        };
        if slot == 1 || slot == 3 {
            differ.push((i, theirs.get(&i).copied(), ours.get(&i).copied()));
        }
        table.entry(group(i)).or_default()[slot] += 1;
    }
    println!(
        "{:24} {:>6} {:>6} {:>8} {:>8}",
        "group", "equal", "differ", "C++ only", "Rust only"
    );
    for (g, [eq, df, cpp, rs]) in &table {
        println!("{g:24} {eq:6} {df:6} {cpp:8} {rs:8}");
    }
    for (i, a, b) in differ {
        println!("  field {i:#06x} {}: C++ {a:?} Rust {b:?}", group(i));
    }
}
