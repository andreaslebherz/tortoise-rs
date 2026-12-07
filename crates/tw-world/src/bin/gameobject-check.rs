/*!
 * @brief Builds every game object the oracle sent the dumped account a create block for (`C` lines of a
 * packet dump) and compares all fields. Dynamic flags are per viewer and not in the `C` lines.
 * `gameobject-check <trace.txt.packets>`.
 */

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use tw_db::DbInfo;
use tw_proto::update_fields::game_object as go;
use tw_world::gameobject::{GameObjectData, HIGHGUID_GAMEOBJECT};

/** @brief Entry point. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dump = std::fs::read_to_string(&args[1]).expect("packet dump");
    let mut theirs: BTreeMap<u64, BTreeMap<u16, u32>> = BTreeMap::new();
    for line in dump.lines().filter(|l| l.starts_with("C ")) {
        let mut parts = line.split(' ').skip(2);
        let guid: u64 = parts.next().and_then(|g| g.parse().ok()).expect("guid");
        if guid >> 48 != HIGHGUID_GAMEOBJECT {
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
    let data = GameObjectData::load(&world).expect("data");
    let spawns: HashMap<u32, usize> = data
        .spawns
        .iter()
        .enumerate()
        .map(|(i, s)| (s.guid, i))
        .collect();
    let mut equal = 0;
    let mut unknown = 0;
    let mut differ: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for (guid, cpp) in &theirs {
        let Some(fields) = spawns
            .get(&((guid & 0xFF_FFFF) as u32))
            .and_then(|&i| data.build_fields(&data.spawns[i]))
        else {
            unknown += 1;
            continue;
        };
        let get = |k: u16| cpp.get(&k).copied().unwrap_or(0);
        let keys: BTreeSet<u16> = (0..go::GAMEOBJECT_END)
            .filter(|&k| k != go::GAMEOBJECT_DYN_FLAGS && (get(k) != 0 || fields.get(k) != 0))
            .collect();
        let mut same = true;
        for k in keys {
            let (a, b) = (get(k), fields.get(k));
            if a != b {
                same = false;
                differ
                    .entry(k)
                    .or_default()
                    .push(format!("entry {} C++ {a:#x} Rust {b:#x}", get(3)));
            }
        }
        equal += usize::from(same);
    }
    println!(
        "{} game objects, {equal} identical, {} differ, {unknown} not built",
        theirs.len(),
        theirs.len() - equal - unknown
    );
    for (k, ex) in &differ {
        println!(
            "  field {k:#04x} {:4}  {}",
            ex.len(),
            ex.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
        );
    }
}
