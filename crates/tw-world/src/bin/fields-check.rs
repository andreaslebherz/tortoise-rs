/*!
 * @brief Compares every update field of every player in a C++ `players.txt` dump (end of `Player::LoadFromDB`,
 * `oracle.py run NAME --bots N --tables`) with the Rust player built from the twrs character copy (restored to
 * the run's snapshot with `oracle.py restore`). Prints per field group how many players match, and the
 * fields that differ most often.
 *
 * Usage: fields-check <tables dir> [guid | group name]
 *   guid: every differing field of that player; group: the first players that differ in that group
 */

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use tw_db::DbInfo;
use tw_db::mysql::prelude::Queryable;
use tw_game::data::GameData;
use tw_game::spellbook::SpellBook;
use tw_proto::update_fields::unit;
use tw_world::player::{PlayerData, build_fields, load_row};

/** @brief Name of the field group an index belongs to. */
fn group(index: u32) -> &'static str {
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
    marks.iter().rev().find(|(i, _)| u32::from(*i) <= index).map_or("?", |(_, n)| n)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tables = PathBuf::from(&args[1]);
    let only: Option<u32> = args.get(2).and_then(|g| g.parse().ok());
    let watch: Option<&str> = args.get(2).filter(|g| g.parse::<u32>().is_err()).map(String::as_str);
    let mut watched = Vec::new();
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let dbc = home.join("tortoise-wow/server/data/dbc");
    let cnf = home.join(".config/tortoise-rs/my.cnf");
    let world = DbInfo::from_mycnf(&cnf, "twrs_world").unwrap().pool(2).unwrap();
    let chars = DbInfo::from_mycnf(&cnf, "twrs_char").unwrap().pool(2).unwrap();
    let game = GameData::load(&dbc, &world).expect("game data");
    let pdata = PlayerData::load(&dbc, &world).expect("player data");
    let book_data = game.book();
    let items = tw_world::item::ItemData::load(&world).expect("items");
    let quests = tw_game::quest_log::load_quests(&world).expect("quests");

    let text = std::fs::read_to_string(tables.join("players.txt")).expect("players.txt");
    let mut players: Vec<(u32, HashMap<u32, u32>)> = Vec::new();
    for line in text.lines() {
        let mut it = line.split(' ');
        match it.next() {
            Some("P") => players.push((it.next().unwrap().parse().unwrap(), HashMap::new())),
            Some("F") => {
                let f = &mut players.last_mut().unwrap().1;
                for kv in it {
                    let (k, v) = kv.split_once('=').unwrap();
                    f.insert(k.parse().unwrap(), v.parse().unwrap());
                }
            }
            _ => {}
        }
    }
    let mut cc = chars.get_conn().unwrap();
    // group -> (players all equal, players with a difference); field -> players differing
    let mut groups: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    let mut fields: BTreeMap<u32, u32> = BTreeMap::new();
    let (mut all_equal, mut total) = (0, 0);
    for (guid, cpp) in &players {
        if only.is_some_and(|g| g != *guid) {
            continue;
        }
        total += 1;
        let row = load_row(&chars, *guid).unwrap().unwrap();
        let (extra, logout): (u32, i64) = cc
            .exec_first("SELECT extraBonusTalentCount, logout_time FROM characters WHERE guid = ?", (guid,))
            .unwrap()
            .unwrap();
        let mut book =
            SpellBook::load_from_db(&book_data, &mut cc, *guid, row.race, row.class, u32::from(row.level), extra)
                .unwrap();
        let log = tw_game::quest_log::QuestLog::load(&mut cc, *guid, &quests).unwrap();
        for &s in &log.rewarded_spells {
            book.learn_quest_rewarded_spell(&book_data, s);
        }
        let mut f = build_fields(&row, &pdata);
        tw_world::player::apply_quest_log(&mut f, &log);
        tw_world::player::apply_book(&mut f, &book);
        let inv = tw_game::inventory::Inventory::load(&mut cc, *guid, &items, (tw_game::inventory::ORACLE_EPOCH - logout) as u32).unwrap();
        tw_world::player::apply_inventory(&mut f, &inv);
        let mut bad_groups: BTreeMap<&str, bool> = BTreeMap::new();
        for i in 0..u32::from(unit::PLAYER_END) {
            let (a, b) = (cpp.get(&i).copied().unwrap_or(0), f.get(i as u16));
            let g = group(i);
            let e = bad_groups.entry(g).or_insert(false);
            if a != b {
                *e = true;
                *fields.entry(i).or_default() += 1;
                if only.is_some() {
                    println!("field {i:#06x} {g}: C++ {a} ({:?}) Rust {b} ({:?})", f32::from_bits(a), f32::from_bits(b));
                }
            }
        }
        all_equal += u32::from(bad_groups.values().all(|b| !b));
        if let Some(w) = watch
            && bad_groups.get(w) == Some(&true)
        {
            watched.push(*guid);
        }
        for (g, bad) in bad_groups {
            let e = groups.entry(g).or_default();
            if bad { e.1 += 1 } else { e.0 += 1 }
        }
    }
    println!("{:24} {:>7} {:>7}", "group", "equal", "differ");
    for (g, (eq, df)) in &groups {
        println!("{g:24} {eq:7} {df:7}");
    }
    let mut top: Vec<(u32, u32)> = fields.into_iter().collect();
    top.sort_by_key(|&(i, n)| (std::cmp::Reverse(n), i));
    println!("most differing fields:");
    for (i, n) in top.iter().take(40) {
        println!("  {i:#06x} {:22} {n}", group(*i));
    }
    if let Some(w) = watch {
        println!("players differing in {w}: {:?}", &watched[..watched.len().min(10)]);
    }
    println!("{all_equal}/{total} players with every field equal");
}
