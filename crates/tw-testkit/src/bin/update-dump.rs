/*!
 * @brief Prints every update block of a capture's update packets between two capture lines: block kind,
 * GUID, type, position and "index=value" per field. `update-dump <capture> [first line] [last line]`.
 */

use tw_proto::Packet;
use tw_proto::update::update_payload;
use tw_proto::update_block::{Block, Payload};

/** @brief Entry point. */
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[1]).expect("readable capture");
    let first: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1);
    let last: usize = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(usize::MAX);
    for (n, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l)) {
        if n < first || n > last {
            continue;
        }
        let mut parts = line.split(' ');
        let (Some(_), Some(opcode), body) = (parts.next(), parts.next(), parts.next().unwrap_or("")) else { continue };
        let Ok(opcode) = u16::from_str_radix(opcode, 16) else { continue };
        let body: Vec<u8> = (0..body.len() / 2).filter_map(|i| u8::from_str_radix(&body[i * 2..i * 2 + 2], 16).ok()).collect();
        let Some(data) = update_payload(&Packet::new(opcode, body)) else { continue };
        let Ok(payload) = Payload::read(&data) else {
            println!("line {n}: undecodable update");
            continue;
        };
        for b in payload.blocks {
            match b {
                Block::Values { guid, values } => {
                    let f: Vec<String> = values.fields().map(|(i, v)| format!("{i:#x}={v:#x}")).collect();
                    println!("line {n}: VALUES {guid:#x} {}", f.join(" "));
                }
                Block::Create { kind, guid, type_id, movement, values } => {
                    let f: Vec<String> = values.fields().map(|(i, v)| format!("{i:#x}={v:#x}")).collect();
                    println!(
                        "line {n}: CREATE{kind} {guid:#x} type {type_id} flags {:#x} pos {:?} {}",
                        movement.flags,
                        movement.position.or(movement.living.as_ref().map(|l| l.info.pos)),
                        f.join(" ")
                    );
                }
                Block::Movement { guid, .. } => println!("line {n}: MOVEMENT {guid:#x}"),
                Block::OutOfRange(g) => println!("line {n}: OUT_OF_RANGE {g:x?}"),
                Block::NearObjects(g) => println!("line {n}: NEAR {g:x?}"),
            }
        }
    }
}
