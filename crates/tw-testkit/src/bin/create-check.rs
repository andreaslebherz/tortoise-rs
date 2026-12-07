/*!
 * @brief Rebuilds the values part of every create block in an oracle packet dump from the object's fields
 * at build time (`C` lines, written for the dumped account) with the kernel's rules, and counts the fields
 * that differ. Differences are expected only where C++ rewrites values per viewer from game state.
 * `create-check <trace.txt.packets>`.
 */

use std::collections::{BTreeMap, HashMap};

use tw_kernel::fields::{Fields, NoRewrite, Viewer};
use tw_proto::Packet;
use tw_proto::update::{flag, update_payload};
use tw_proto::update_block::{Block, Payload};

/** @brief Entry point. */
fn main() {
    let path = std::env::args().nth(1).expect("dump file");
    let text = std::fs::read_to_string(&path).expect("readable dump");
    let mut snapshots: HashMap<u64, (u64, Vec<(u16, u32)>)> = HashMap::new();
    let (mut blocks, mut exact, mut unknown, mut stale) = (0u32, 0u32, 0u32, 0u32);
    let mut differing: BTreeMap<usize, u32> = BTreeMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.first() {
            Some(&"C") if parts.len() >= 3 => {
                let (Ok(tick), Ok(guid)) = (parts[1].parse::<u64>(), parts[2].parse::<u64>())
                else {
                    continue;
                };
                let fields = parts[3..]
                    .iter()
                    .filter_map(|kv| kv.split_once('='))
                    .filter_map(|(k, v)| Some((k.parse().ok()?, v.parse().ok()?)))
                    .collect();
                snapshots.insert(guid, (tick, fields));
            }
            Some(&"D") if parts.len() == 5 => {
                let tick: u64 = parts[1].parse().unwrap_or(0);
                let opcode = u16::from_str_radix(parts[3], 16).unwrap_or(0);
                let body: Vec<u8> = (0..parts[4].len() / 2)
                    .filter_map(|i| u8::from_str_radix(&parts[4][2 * i..2 * i + 2], 16).ok())
                    .collect();
                let Some(payload) = update_payload(&Packet::new(opcode, body)) else {
                    continue;
                };
                let Ok(decoded) = Payload::read(&payload) else {
                    continue;
                };
                for block in decoded.blocks {
                    let Block::Create {
                        guid,
                        type_id,
                        movement,
                        values,
                        ..
                    } = block
                    else {
                        continue;
                    };
                    blocks += 1;
                    let Some((seen, snapshot)) = snapshots.get(&guid) else {
                        unknown += 1;
                        continue;
                    };
                    // The note is written when the block is built, the packet when it is sent (same tick).
                    if *seen != tick {
                        stale += 1;
                        continue;
                    }
                    let mut fields = Fields::new(type_id);
                    for &(i, v) in snapshot {
                        if usize::from(i) < fields.len() {
                            fields.set(i, v);
                        }
                    }
                    let viewer = Viewer {
                        is_self: movement.flags & flag::SELF != 0,
                        game_master: false,
                    };
                    let ours = fields.create_values(
                        viewer,
                        movement.flags & flag::TRANSPORT != 0,
                        &NoRewrite,
                    );
                    if ours == values {
                        exact += 1;
                        continue;
                    }
                    let theirs: BTreeMap<usize, u32> = values.fields().collect();
                    let mine: BTreeMap<usize, u32> = ours.fields().collect();
                    for i in theirs.keys().chain(mine.keys()) {
                        if theirs.get(i) != mine.get(i) {
                            *differing.entry(*i).or_insert(0) += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    println!(
        "{blocks} create blocks: {exact} identical, {} differ, {unknown} without snapshot, {stale} after the snapshot tick",
        blocks - exact - unknown - stale
    );
    let mut top: Vec<_> = differing.into_iter().collect();
    top.sort_by_key(|e| std::cmp::Reverse(e.1));
    for (index, count) in top.iter().take(15) {
        println!("  field {index:4} ({index:#05x}) differs in {count} blocks");
    }
}
