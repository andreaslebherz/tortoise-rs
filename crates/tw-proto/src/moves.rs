/*!
 * @brief `SMSG_COMPRESSED_MOVES`, as `MovementData` builds it: movement packets, each stored as a one-byte
 * size (body + 2), the opcode and the body, zlib-compressed with the uncompressed size in front.
 */

use crate::Packet;
use crate::opcodes::SMSG_COMPRESSED_MOVES;

/** @brief Packs movement packets into one `SMSG_COMPRESSED_MOVES`; `None` when one is too large for a size byte. */
pub fn compressed_moves(packets: &[Packet]) -> Option<Packet> {
    let mut raw = Vec::new();
    for p in packets {
        let size = u8::try_from(p.body.len() + 2).ok()?;
        raw.push(size);
        raw.extend_from_slice(&p.opcode.to_le_bytes());
        raw.extend_from_slice(&p.body);
    }
    let mut body = (raw.len() as u32).to_le_bytes().to_vec();
    body.extend_from_slice(&miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
    Some(Packet::new(SMSG_COMPRESSED_MOVES, body))
}

/** @brief The movement packets inside an `SMSG_COMPRESSED_MOVES`; `None` when it does not inflate cleanly. */
pub fn split_moves(packet: &Packet) -> Option<Vec<Packet>> {
    let size = u32::from_le_bytes(packet.body.get(..4)?.try_into().ok()?) as usize;
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(packet.body.get(4..)?).ok()?;
    if raw.len() != size {
        return None;
    }
    let mut out = Vec::new();
    let mut at = 0;
    while at < raw.len() {
        let len = usize::from(*raw.get(at)?);
        let opcode = u16::from_le_bytes(raw.get(at + 1..at + 3)?.try_into().ok()?);
        let body = raw.get(at + 3..at + 1 + len)?.to_vec();
        out.push(Packet::new(opcode, body));
        at += 1 + len;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Two packets survive the round trip in order. */
    fn round_trip() {
        let a = Packet::new(0x0dd, vec![1, 2, 3]);
        let b = Packet::new(0x2be, vec![9; 40]);
        let p = compressed_moves(&[a.clone(), b.clone()]).expect("fits");
        let back = split_moves(&p).expect("inflates");
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].opcode, &back[0].body), (a.opcode, &a.body));
        assert_eq!((back[1].opcode, &back[1].body), (b.opcode, &b.body));
    }
}
