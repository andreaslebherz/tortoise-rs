/*!
 * @brief Builds every creature the oracle sent the dumped account a create block for (the `C` lines of a
 * packet dump) with the M4 creature builder and compares all fields. The random draws (id, level, model)
 * are taken from the oracle's fields; everything else must follow from the database.
 * `creature-check <trace.txt.packets>`.
 */

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use tw_db::DbInfo;
use tw_proto::update_fields::unit;
use tw_world::creature::{Choice, CreatureData, HIGHGUID_UNIT};

/** @brief Field label: a name for single fields, a group name with offset for arrays. */
fn label(index: u16) -> String {
    use unit::*;
    let marks: &[(u16, &str)] = &[
        (0, "OBJECT"),
        (UNIT_FIELD_HEALTH, "HEALTH"),
        (UNIT_FIELD_POWER1, "POWER"),
        (UNIT_FIELD_MAXHEALTH, "MAXHEALTH"),
        (UNIT_FIELD_MAXPOWER1, "MAXPOWER"),
        (UNIT_FIELD_LEVEL, "LEVEL"),
        (UNIT_FIELD_FACTIONTEMPLATE, "FACTION"),
        (UNIT_FIELD_BYTES_0, "BYTES_0"),
        (UNIT_VIRTUAL_ITEM_DISPLAY, "VIRTUAL_ITEM_DISPLAY"),
        (UNIT_VIRTUAL_ITEM_INFO, "VIRTUAL_ITEM_INFO"),
        (UNIT_FIELD_FLAGS, "UNIT_FLAGS"),
        (UNIT_FIELD_AURA, "AURA"),
        (UNIT_FIELD_AURASTATE, "AURASTATE"),
        (UNIT_FIELD_BASEATTACKTIME, "ATTACKTIME"),
        (UNIT_FIELD_BOUNDINGRADIUS, "BOUNDINGRADIUS"),
        (UNIT_FIELD_COMBATREACH, "COMBATREACH"),
        (UNIT_FIELD_DISPLAYID, "DISPLAYID"),
        (UNIT_FIELD_NATIVEDISPLAYID, "NATIVEDISPLAYID"),
        (UNIT_FIELD_MOUNTDISPLAYID, "MOUNTDISPLAYID"),
        (UNIT_FIELD_MINDAMAGE, "DAMAGE"),
        (UNIT_FIELD_BYTES_1, "BYTES_1"),
        (UNIT_FIELD_PETNUMBER, "PET"),
        (UNIT_DYNAMIC_FLAGS, "DYNAMIC_FLAGS"),
        (UNIT_CHANNEL_SPELL, "CHANNEL_SPELL"),
        (UNIT_MOD_CAST_SPEED, "CAST_SPEED"),
        (UNIT_CREATED_BY_SPELL, "CREATED_BY_SPELL"),
        (UNIT_NPC_FLAGS, "NPC_FLAGS"),
        (UNIT_NPC_EMOTESTATE, "EMOTESTATE"),
        (UNIT_TRAINING_POINTS, "TRAINING_POINTS"),
        (UNIT_FIELD_STAT0, "STAT"),
        (UNIT_FIELD_RESISTANCES, "RESISTANCES"),
        (UNIT_FIELD_BASE_MANA, "BASE_MANA"),
        (UNIT_FIELD_BASE_HEALTH, "BASE_HEALTH"),
        (UNIT_FIELD_BYTES_2, "BYTES_2"),
        (UNIT_FIELD_ATTACK_POWER, "ATTACK_POWER"),
        (UNIT_FIELD_RANGED_ATTACK_POWER, "RANGED_ATTACK_POWER"),
        (UNIT_FIELD_MINRANGEDDAMAGE, "RANGED_DAMAGE"),
    ];
    let (start, name) = marks
        .iter()
        .rev()
        .find(|(i, _)| *i <= index)
        .copied()
        .unwrap_or((0, "?"));
    if index == start {
        name.to_string()
    } else {
        format!("{name}+{}", index - start)
    }
}

/** @brief Fields a fight changes: the target, health (and the low-health aura states), the in-combat flag. */
fn is_runtime(k: u16, cpp: u32, ours: u32) -> bool {
    const UNIT_FLAG_IN_COMBAT: u32 = 0x0008_0000;
    match k {
        unit::UNIT_FIELD_TARGET | 17 => true,
        // Lost in a fight or regenerated since the spawn (a template with min > max spawns below its maximum).
        unit::UNIT_FIELD_HEALTH | unit::UNIT_FIELD_AURASTATE => true,
        unit::UNIT_FIELD_FLAGS => cpp ^ ours == UNIT_FLAG_IN_COMBAT,
        _ => false,
    }
}

/** @brief Fields a creature's auras set (stances, shapeshifts): left to the aura system (M5). */
fn aura_driven(k: u16) -> bool {
    use unit::*;
    (UNIT_FIELD_AURA..=UNIT_FIELD_AURASTATE).contains(&k)
        || matches!(k, UNIT_FIELD_BYTES_0 | UNIT_FIELD_BYTES_1)
        || (UNIT_FIELD_POWER1..=UNIT_FIELD_POWER5).contains(&k)
        || (UNIT_FIELD_MAXPOWER1..=UNIT_FIELD_MAXPOWER5).contains(&k)
}

/** @brief Entry point. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dump = std::fs::read_to_string(&args[1]).expect("packet dump");
    // Last C line per creature GUID (a creature seen twice keeps its latest fields).
    let mut theirs: BTreeMap<u64, BTreeMap<u16, u32>> = BTreeMap::new();
    for line in dump.lines().filter(|l| l.starts_with("C ")) {
        let mut parts = line.split(' ').skip(2);
        let guid: u64 = parts.next().and_then(|g| g.parse().ok()).expect("guid");
        if guid >> 48 != HIGHGUID_UNIT {
            continue;
        }
        let fields = parts
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.parse().expect("index"), v.parse().expect("value")))
            .collect();
        theirs.insert(guid, fields);
    }

    let home = PathBuf::from(std::env::var("HOME").expect("HOME"));
    let world = DbInfo::from_mycnf(&home.join(".config/tortoise-rs/my.cnf"), "twrs_world")
        .expect("credentials")
        .pool(2)
        .expect("db");
    let data =
        CreatureData::load(&home.join("tortoise-wow/server/data/dbc"), &world).expect("data");
    let game = tw_game::data::GameData::load(&home.join("tortoise-wow/server/data/dbc"), &world).expect("game data");
    let spawns: HashMap<u32, usize> = data
        .spawns
        .iter()
        .enumerate()
        .map(|(i, s)| (s.guid, i))
        .collect();

    let mut equal = 0;
    let mut differ: BTreeMap<u16, u32> = BTreeMap::new();
    let mut examples: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    let mut unknown = 0;
    let mut explained = 0;
    for (guid, cpp) in &theirs {
        let Some(&i) = spawns.get(&((guid & 0xFF_FFFF) as u32)) else {
            unknown += 1;
            continue;
        };
        let spawn = &data.spawns[i];
        let get = |k: u16| cpp.get(&k).copied().unwrap_or(0);
        let choice = Choice {
            entry: get(3),
            level: get(unit::UNIT_FIELD_LEVEL),
            display: get(unit::UNIT_FIELD_NATIVEDISPLAYID),
        };
        let dead = get(unit::UNIT_FIELD_HEALTH) == 0;
        let Some(mut fields) = data.build_fields(spawn, choice, dead) else {
            unknown += 1;
            continue;
        };
        if !dead {
            let auras = data.default_auras(spawn.guid, choice.entry).to_vec();
            tw_world::creature::apply_default_auras(
                &mut fields,
                &game,
                tw_world::creature::CreatureData::full_guid(spawn),
                choice.level,
                &auras,
            );
        }
        let ours: BTreeMap<u16, u32> = (0..unit::UNIT_END)
            .map(|k| (k, fields.get(k)))
            .filter(|(_, v)| *v != 0)
            .collect();
        let mut same = true;
        let mut runtime_only = true;
        let has_auras = get(unit::UNIT_FIELD_AURA) != 0;
        for k in cpp
            .keys()
            .chain(ours.keys())
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
        {
            let (a, b) = (get(k), ours.get(&k).copied().unwrap_or(0));
            if a != b && !is_runtime(k, a, b) && !(has_auras && aura_driven(k)) {
                runtime_only = false;
                if std::env::var_os("SHOW").is_some() {
                    println!(
                        "unexplained {guid} entry {} {} C++ {a:#x} Rust {b:#x}",
                        choice.entry,
                        label(k)
                    );
                }
            }
            if a != b {
                same = false;
                *differ.entry(k).or_default() += 1;
                let ex = examples.entry(k).or_default();
                if ex.len() < 3 {
                    ex.push(format!("entry {} C++ {a:#x} Rust {b:#x}", choice.entry));
                }
            }
        }
        equal += usize::from(same);
        explained += usize::from(!same && runtime_only);
    }
    println!(
        "{} creatures, {equal} identical, {} differ, {unknown} not built",
        theirs.len(),
        theirs.len() - equal - unknown
    );
    println!(
        "{explained} of the differing ones differ only in combat state (target, health, in-combat flag) \
         or in fields their auras set (aura slots, aura state, shapeshift byte, power type)"
    );
    for (k, n) in &differ {
        println!("  {:24} {n:5}  {}", label(*k), examples[k].join("; "));
    }
}
