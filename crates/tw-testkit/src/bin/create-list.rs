/*!
 * @brief Lists the create blocks in a capture or packet dump, one per line: "guid entry kind movement-flags",
 * in the order they were sent. Two lists side by side show which objects two servers put into view.
 * `create-list <file>`.
 */

use tw_proto::Packet;
use tw_proto::update::update_payload;
use tw_proto::update_block::{Block, Payload};

/** @brief Entry point. */
fn main() {
    let path = std::env::args().nth(1).expect("usage: create-list <file>");
    let text = std::fs::read_to_string(path).expect("readable file");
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
        let Ok(payload) = Payload::read(&payload) else {
            continue;
        };
        for block in payload.blocks {
            if let Block::Create {
                kind,
                guid,
                movement,
                values,
                ..
            } = block
            {
                let entry = values.fields().find(|(i, _)| *i == 3).map_or(0, |(_, v)| v);
                println!("{guid:#018x} {entry} {kind} {:#04x}", movement.flags);
            }
        }
    }
}
