/*!
 * @brief Compares two probe captures of the same scenario (C++ first, Rust second) packet by packet, per
 * opcode: how many each server sent and how many Rust packets are byte-identical to a C++ one (multiset
 * match, so order inside an opcode does not matter). Update packets are compared decompressed, block by
 * block, since block order is GUID order on both sides only within one packet.
 * `capture-diff <C++ capture> <Rust capture>`.
 */

use std::collections::BTreeMap;

use tw_proto::Packet;
use tw_proto::opcodes as op;
use tw_proto::update::update_payload;

/** @brief Packets of a capture by opcode; update packets become one entry per decompressed payload. */
fn load(path: &str) -> BTreeMap<u16, Vec<Vec<u8>>> {
    let text = std::fs::read_to_string(path).expect("capture");
    let mut out: BTreeMap<u16, Vec<Vec<u8>>> = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.split(' ');
        let (Some(_), Some(opcode), Some(hex)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(opcode) = u16::from_str_radix(opcode, 16) else {
            continue;
        };
        let body: Vec<u8> = (0..hex.len() / 2)
            .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
            .collect();
        let packet = Packet::new(opcode, body);
        // Compressed and plain update packets compare by content.
        let (key, body) = match update_payload(&packet) {
            Some(payload) => (op::SMSG_UPDATE_OBJECT, payload),
            None => (opcode, packet.body),
        };
        out.entry(key).or_default().push(body);
    }
    out
}

/** @brief Entry point. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (cpp, rust) = (load(&args[1]), load(&args[2]));
    let mut keys: Vec<u16> = cpp.keys().chain(rust.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    println!("{:34} {:>5} {:>5} {:>9}", "opcode", "C++", "Rust", "identical");
    let (mut total_c, mut total_r, mut total_same) = (0, 0, 0);
    for k in keys {
        let c = cpp.get(&k).cloned().unwrap_or_default();
        let r = rust.get(&k).cloned().unwrap_or_default();
        let mut pool = c.clone();
        let mut same = 0;
        for body in &r {
            if let Some(i) = pool.iter().position(|p| p == body) {
                pool.swap_remove(i);
                same += 1;
            }
        }
        total_c += c.len();
        total_r += r.len();
        total_same += same;
        let name = if k == op::SMSG_UPDATE_OBJECT {
            "update objects (decompressed)"
        } else {
            op::name(k)
        };
        println!("{name:34} {:5} {:5} {same:9}", c.len(), r.len());
    }
    println!("{:34} {total_c:5} {total_r:5} {total_same:9}", "total");
}
