/*!
 * @brief Rebuilds the spell book and skill fields of every player in a C++ `players.txt` dump (written at the
 * end of `Player::LoadFromDB` by `oracle.py run NAME --bots N --tables`) from the twrs character copy, which
 * must be restored to the run's snapshot first (`oracle.py restore`), and compares them.
 *
 * Usage: book-check <tables dir> [dbc dir]
 */

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use tw_data::dbc::DbcFile;
use tw_db::DbInfo;
use tw_db::mysql::prelude::Queryable;
use tw_game::spell::SpellStore;
use tw_game::spell_maps::SpellMaps;
use tw_game::spellbook::{BookData, PLAYER_MAX_SKILLS, SpellBook};

/** @brief First field of the skill block and the two character point fields. */
const PLAYER_SKILL_INFO_1_1: u32 = 0x02ce;
const PLAYER_CHARACTER_POINTS1: u32 = 0x044e;
const PLAYER_CHARACTER_POINTS2: u32 = 0x044f;

/** @brief One player of the C++ dump. */
#[derive(Default)]
struct Dumped {
    race: u8,
    class: u8,
    level: u32,
    spells: Vec<String>,
    fields: HashMap<u32, u32>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tables = PathBuf::from(&args[1]);
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let dbc = args.get(2).map(PathBuf::from).unwrap_or_else(|| home.join("tortoise-wow/server/data/dbc"));
    let cnf = home.join(".config/tortoise-rs/my.cnf");
    let world = DbInfo::from_mycnf(&cnf, "twrs_world").expect("my.cnf").pool(2).expect("db");
    let chars = DbInfo::from_mycnf(&cnf, "twrs_char").expect("my.cnf").pool(2).expect("db");
    let store = SpellStore::load(&world).expect("spells");
    let maps = SpellMaps::load(&dbc, &world, &store).expect("maps");
    let mut wc = world.get_conn().unwrap();
    let mut default_spells: HashMap<(u8, u8), Vec<u32>> = HashMap::new();
    for (race, class, spell) in wc.query::<(u8, u8, u32), _>("SELECT race, class, spell FROM playercreateinfo_spell").unwrap() {
        if store.get(spell).is_some() {
            default_spells.entry((race, class)).or_default().push(spell);
        }
    }
    let tiers_fmt = tw_data::dbc_formats::DBC_FILES.iter().find(|(n, _)| *n == "SkillTiers.dbc").map(|(_, f)| *f).unwrap();
    let tiers_dbc = DbcFile::open(dbc.join("SkillTiers.dbc"), tiers_fmt).expect("SkillTiers");
    let skill_tiers: HashSet<u32> = (0..tiers_dbc.len()).map(|r| tiers_dbc.u32(r, 0)).collect();
    let data = BookData { spells: &store, maps: &maps, default_spells: &default_spells, skill_tiers: &skill_tiers };

    let text = std::fs::read_to_string(tables.join("players.txt")).expect("players.txt");
    let mut players: Vec<(u32, Dumped)> = Vec::new();
    for line in text.lines() {
        let mut it = line.split(' ');
        match it.next() {
            Some("P") => {
                let v: Vec<u32> = it.map(|x| x.parse().unwrap()).collect();
                players.push((v[0], Dumped { race: v[1] as u8, class: v[2] as u8, level: v[3], ..Default::default() }));
            }
            Some("S") => players.last_mut().unwrap().1.spells.push(line.to_string()),
            Some("F") => {
                for kv in it {
                    let (k, v) = kv.split_once('=').unwrap();
                    players.last_mut().unwrap().1.fields.insert(k.parse().unwrap(), v.parse().unwrap());
                }
            }
            _ => {}
        }
    }

    let mut cc = chars.get_conn().unwrap();
    let (mut book_ok, mut skills_ok, mut points_ok) = (0, 0, 0);
    let mut shown = 0;
    for (guid, d) in &players {
        let (race, class, level, extra): (u8, u8, u32, u32) = cc
            .exec_first("SELECT race, class, level, extraBonusTalentCount FROM characters WHERE guid = ?", (guid,))
            .unwrap()
            .unwrap();
        assert_eq!((race, class, level), (d.race, d.class, d.level), "guid {guid}: DB not at the run's snapshot");
        let skills: Vec<(u16, u16, u16)> =
            cc.exec("SELECT skill, value, max FROM character_skills WHERE guid = ?", (guid,)).unwrap();
        let forgotten: Vec<(u16, u16)> =
            cc.exec("SELECT skill, value FROM character_forgotten_skills WHERE guid = ?", (guid,)).unwrap();
        let spells: Vec<(u32, bool, bool)> =
            cc.exec("SELECT spell, active, disabled FROM character_spell WHERE guid = ?", (guid,)).unwrap();
        let mut book = SpellBook::new(race, class, level);
        book.extra_bonus_talent_count = extra;
        book.load(&data, &skills, &forgotten, &spells, |ids| ids.to_vec());

        let mut ids: Vec<u32> = book.spells.keys().copied().collect();
        ids.sort_unstable();
        let rust: Vec<String> = ids
            .iter()
            .map(|id| {
                let s = book.spells[id];
                format!("S {id} {} {} {} {}", s.state, u8::from(s.active), u8::from(s.dependent), u8::from(s.disabled))
            })
            .collect();
        let field = |i: u32| d.fields.get(&i).copied().unwrap_or(0);
        let skills_equal = (0..PLAYER_MAX_SKILLS).all(|k| {
            let base = PLAYER_SKILL_INFO_1_1 + 3 * k as u32;
            let s = book.skills[k];
            field(base) == s.index && field(base + 1) == s.value && field(base + 2) == s.bonus
        });
        let points_equal = field(PLAYER_CHARACTER_POINTS1) == book.free_talent_points
            && field(PLAYER_CHARACTER_POINTS2) == book.free_primary_professions;
        book_ok += usize::from(rust == d.spells);
        skills_ok += usize::from(skills_equal);
        points_ok += usize::from(points_equal);
        if (rust != d.spells || !skills_equal || !points_equal) && shown < 6 {
            shown += 1;
            println!("guid {guid} race {race} class {class} level {level}:");
            let (a, b): (HashSet<&String>, HashSet<&String>) = (d.spells.iter().collect(), rust.iter().collect());
            for x in a.difference(&b).take(8) {
                println!("  C++ only  {x}");
            }
            for x in b.difference(&a).take(8) {
                println!("  Rust only {x}");
            }
            for (k, s) in book.skills.iter().enumerate() {
                let base = PLAYER_SKILL_INFO_1_1 + 3 * k as u32;
                let c = (field(base), field(base + 1), field(base + 2));
                if c != (s.index, s.value, s.bonus) {
                    println!("  skill slot {k}: C++ {c:?} Rust {:?}", (s.index, s.value, s.bonus));
                }
            }
            if !points_equal {
                println!(
                    "  points C++ {} {} Rust {} {}",
                    field(PLAYER_CHARACTER_POINTS1),
                    field(PLAYER_CHARACTER_POINTS2),
                    book.free_talent_points,
                    book.free_primary_professions
                );
            }
        }
    }
    let n = players.len();
    println!("{n} players: spell book {book_ok}/{n}, skill fields {skills_ok}/{n}, character points {points_ok}/{n}");
    std::process::exit(i32::from(book_ok != n || skills_ok != n || points_ok != n));
}
