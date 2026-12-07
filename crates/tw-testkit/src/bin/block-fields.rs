/*!
 * @brief Prints the create blocks for one GUID found in a capture or dump: block type, movement flags and
 * "index value" per field. `block-fields <file> <guid>` (guid decimal or 0x-hex).
 */

use tw_proto::Packet;
use tw_proto::update::update_payload;
use tw_proto::update_block::{Block, Payload};

/** @brief Entry point. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[1]).expect("readable file");
    let guid = args[2]
        .strip_prefix("0x")
        .map(|h| u64::from_str_radix(h, 16))
        .unwrap_or_else(|| args[2].parse())
        .expect("guid");
    for line in text.lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let (op, hex) = match parts.as_slice() {
            ["D", _, _, op, hex] | [_, op, hex] => (*op, *hex),
            _ => continue,
        };
        let Ok(opcode) = u16::from_str_radix(op, 16) else {
            continue;
        };
        let body: Vec<u8> = (0..hex.len() / 2)
            .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
            .collect();
        let Some(payload) = update_payload(&Packet::new(opcode, body)) else {
            continue;
        };
        let Ok(decoded) = Payload::read(&payload) else {
            continue;
        };
        for block in decoded.blocks {
            if let Block::Create {
                kind,
                guid: g,
                type_id,
                movement,
                values,
            } = block
                && g == guid
            {
                println!(
                    "create kind {kind} type {type_id} movement flags {:#04x} {:?}",
                    movement.flags,
                    movement.living.as_ref().map(|l| (l.info.flags, l.speeds))
                );
                for (i, v) in values.fields() {
                    println!("{i} {v}");
                }
            }
        }
    }
}
