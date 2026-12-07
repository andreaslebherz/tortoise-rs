/*!
 * @brief Decodes every update packet in oracle packet dumps (`D tick account opcode hex`) and probe captures
 * (`ms opcode hex`) and encodes it again; the codec is right when every payload comes back byte for byte.
 * `update-roundtrip <file>...`; exit 0 when all match.
 */

use std::collections::BTreeMap;
use std::process::ExitCode;

use tw_proto::Packet;
use tw_proto::opcodes::{SMSG_COMPRESSED_UPDATE_OBJECT, SMSG_UPDATE_OBJECT};
use tw_proto::update::update_payload;
use tw_proto::update_block::{Block, Payload};

/** @brief Opcode and body of a dump or capture line, if it is a packet line. */
fn packet_of(line: &str) -> Option<Packet> {
    let parts: Vec<&str> = line.split(' ').collect();
    let (opcode, hex) = match parts.as_slice() {
        ["D", _, _, op, hex] => (*op, *hex),
        [ms, op, hex] if ms.parse::<u64>().is_ok() => (*op, *hex),
        _ => return None,
    };
    let opcode = u16::from_str_radix(opcode, 16).ok()?;
    let body = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16))
        .collect::<Result<_, _>>()
        .ok()?;
    Some(Packet::new(opcode, body))
}

/** @brief Where decoding stops: blocks read before the bad one, its offset and type byte, the next bytes. */
fn locate(payload: &[u8]) -> String {
    let mut r = tw_proto::Reader::new(payload);
    let (Ok(count), Ok(_)) = (r.u32(), r.u8()) else {
        return "no header".into();
    };
    for i in 0..count {
        let at = payload.len() - r.remaining();
        if Block::read(&mut r).is_err() {
            let end = (at + 64).min(payload.len());
            let hex: String = payload[at..end]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            return format!("at block {i}/{count}, offset {at}: {hex}");
        }
    }
    "decodes block by block".into()
}

/** @brief Entry point. */
fn main() -> ExitCode {
    let (mut packets, mut failures) = (0u32, 0u32);
    let mut kinds: BTreeMap<&'static str, u32> = BTreeMap::new();
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("readable file");
        for (n, line) in text.lines().enumerate() {
            let Some(packet) = packet_of(line) else {
                continue;
            };
            if packet.opcode != SMSG_UPDATE_OBJECT && packet.opcode != SMSG_COMPRESSED_UPDATE_OBJECT
            {
                continue;
            }
            packets += 1;
            let Some(payload) = update_payload(&packet) else {
                println!("{path}:{}: cannot inflate", n + 1);
                failures += 1;
                continue;
            };
            match Payload::read(&payload) {
                Ok(decoded) if decoded.write() == payload => {
                    for b in &decoded.blocks {
                        let name = match b {
                            Block::Values { .. } => "values",
                            Block::Movement { .. } => "movement",
                            Block::Create { kind: 2, .. } => "create",
                            Block::Create { .. } => "create2",
                            Block::OutOfRange(_) => "out of range",
                            Block::NearObjects(_) => "near objects",
                        };
                        *kinds.entry(name).or_insert(0) += 1;
                    }
                }
                Ok(_) => {
                    println!("{path}:{}: re-encoded payload differs", n + 1);
                    failures += 1;
                }
                Err(e) => {
                    println!("{path}:{}: decode error {e} {}", n + 1, locate(&payload));
                    failures += 1;
                }
            }
        }
    }
    println!("{packets} update packets, {failures} failures; blocks: {kinds:?}");
    if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
