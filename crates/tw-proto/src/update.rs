/*!
 * @brief Object update packets (`SMSG_UPDATE_OBJECT`, `SMSG_COMPRESSED_UPDATE_OBJECT`) as `UpdateData`,
 * `UpdateMask` and `Object::Build*Update` produce them.
 */

use crate::Packet;
use crate::buffer::Writer;
use crate::opcodes::{SMSG_COMPRESSED_UPDATE_OBJECT, SMSG_UPDATE_OBJECT};

/** @brief Update block types (`OBJECT_UPDATE_TYPE`). */
pub mod kind {
    pub const VALUES: u8 = 0;
    pub const MOVEMENT: u8 = 1;
    pub const CREATE_OBJECT: u8 = 2;
    pub const CREATE_OBJECT2: u8 = 3;
    pub const OUT_OF_RANGE_OBJECTS: u8 = 4;
    pub const NEAR_OBJECTS: u8 = 5;
}

/** @brief Movement block flags (`OBJECT_UPDATE_FLAGS`). */
pub mod flag {
    pub const SELF: u8 = 0x01;
    pub const TRANSPORT: u8 = 0x02;
    pub const MELEE_ATTACKING: u8 = 0x04;
    pub const HIGHGUID: u8 = 0x08;
    pub const ALL: u8 = 0x10;
    pub const LIVING: u8 = 0x20;
    pub const HAS_POSITION: u8 = 0x40;
}

/** @brief Packets above this many bytes are compressed (`UpdateData::BuildPacket`). */
pub const COMPRESS_ABOVE: usize = 100;

/** @brief Which update fields a block carries: 32 per block, sent as little-endian words. */
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateMask {
    words: Vec<u32>,
    count: usize,
}

impl UpdateMask {
    /** @brief Mask for `count` fields, all clear. */
    pub fn new(count: usize) -> Self {
        Self {
            words: vec![0; count.div_ceil(32)],
            count,
        }
    }
    /** @brief Marks a field. */
    pub fn set(&mut self, index: usize) {
        self.words[index / 32] |= 1 << (index % 32);
    }
    /** @brief Whether a field is marked. */
    pub fn get(&self, index: usize) -> bool {
        self.words[index / 32] & (1 << (index % 32)) != 0
    }
    /** @brief Marks every non-zero field (`_SetCreateBits` for the object itself or non-players). */
    pub fn from_nonzero(values: &[u32]) -> Self {
        let mut m = Self::new(values.len());
        for (i, &v) in values.iter().enumerate() {
            if v != 0 {
                m.set(i);
            }
        }
        m
    }
    /** @brief Keeps only fields also set in `other` (players' visual fields for other viewers). */
    pub fn and(&mut self, other: &Self) {
        for (a, b) in self.words.iter_mut().zip(&other.words) {
            *a &= *b;
        }
    }
    /** @brief Writes block count, mask words and the marked values (`BuildValuesUpdate`'s generic path). */
    pub fn write_values(&self, w: &mut Writer, values: &[u32]) {
        w.u8(self.words.len() as u8);
        for word in &self.words {
            w.u32(*word);
        }
        for (i, v) in values.iter().enumerate().take(self.count) {
            if self.get(i) {
                w.u32(*v);
            }
        }
    }
}

/** @brief Position and movement state (`MovementInfo`), written as `MovementInfo::Write`. */
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MovementInfo {
    pub flags: u32,
    pub time: u32,
    pub pos: [f32; 4],
    pub transport: Option<(u64, [f32; 4])>,
    pub pitch: f32,
    pub fall_time: u32,
    pub jump: [f32; 4],
    pub spline_elevation: f32,
}

/** @brief Movement flags that add fields to `MovementInfo`. */
pub mod move_flag {
    pub const ON_TRANSPORT: u32 = 0x0200_0000;
    pub const SWIMMING: u32 = 0x0020_0000;
    pub const JUMPING: u32 = 0x0000_2000;
    pub const SPLINE_ELEVATION: u32 = 0x0400_0000;
}

impl MovementInfo {
    /** @brief Serialises the movement info. */
    pub fn write(&self, w: &mut Writer) {
        w.u32(self.flags).u32(self.time);
        for v in self.pos {
            w.f32(v);
        }
        if self.flags & move_flag::ON_TRANSPORT != 0 {
            let (guid, tpos) = self.transport.unwrap_or_default();
            w.u64(guid);
            for v in tpos {
                w.f32(v);
            }
        }
        if self.flags & move_flag::SWIMMING != 0 {
            w.f32(self.pitch);
        }
        w.u32(self.fall_time);
        if self.flags & move_flag::JUMPING != 0 {
            for v in self.jump {
                w.f32(v);
            }
        }
        if self.flags & move_flag::SPLINE_ELEVATION != 0 {
            w.f32(self.spline_elevation);
        }
    }
}

/** @brief Blocks collected for one receiver, turned into one packet (`UpdateData`). */
#[derive(Default)]
pub struct UpdateData {
    blocks: Vec<u8>,
    count: u32,
    out_of_range: Vec<u64>,
}

impl UpdateData {
    /** @brief Adds one complete block. */
    pub fn add_block(&mut self, block: Vec<u8>) {
        self.blocks.extend_from_slice(&block);
        self.count += 1;
    }
    /** @brief Marks objects the receiver no longer sees. */
    pub fn add_out_of_range(&mut self, guid: u64) {
        self.out_of_range.push(guid);
    }
    /** @brief True when there is nothing to send. */
    pub fn is_empty(&self) -> bool {
        self.count == 0 && self.out_of_range.is_empty()
    }
    /** @brief Uncompressed payload: block count, transport flag, out-of-range list, blocks. */
    pub fn payload(&self, has_transport: bool) -> Vec<u8> {
        let mut w = Writer::new();
        let extra = u32::from(!self.out_of_range.is_empty());
        w.u32(self.count + extra).u8(u8::from(has_transport));
        if !self.out_of_range.is_empty() {
            w.u8(kind::OUT_OF_RANGE_OBJECTS)
                .u32(self.out_of_range.len() as u32);
            for g in &self.out_of_range {
                w.packed_guid(*g);
            }
        }
        w.bytes(&self.blocks);
        w.into_bytes()
    }
    /** @brief The packet; payloads above 100 bytes are zlib-compressed with their size in front. */
    pub fn packet(&self, has_transport: bool) -> Packet {
        let payload = self.payload(has_transport);
        if payload.len() <= COMPRESS_ABOVE {
            return Packet::new(SMSG_UPDATE_OBJECT, payload);
        }
        let mut w = Writer::new();
        w.u32(payload.len() as u32)
            .bytes(&miniz_oxide::deflate::compress_to_vec_zlib(&payload, 6));
        Packet::new(SMSG_COMPRESSED_UPDATE_OBJECT, w.into_bytes())
    }
}

/** @brief Payload of an update packet whatever its form: decompresses `SMSG_COMPRESSED_UPDATE_OBJECT`. */
pub fn update_payload(packet: &Packet) -> Option<Vec<u8>> {
    match packet.opcode {
        SMSG_UPDATE_OBJECT => Some(packet.body.clone()),
        SMSG_COMPRESSED_UPDATE_OBJECT => {
            let size = u32::from_le_bytes(packet.body.get(..4)?.try_into().ok()?) as usize;
            let data = miniz_oxide::inflate::decompress_to_vec_zlib(packet.body.get(4..)?).ok()?;
            (data.len() == size).then_some(data)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Mask words, block count and value order; small packets stay plain, large ones compress and inflate back. */
    fn mask_and_packet() {
        let values = vec![
            0u32, 7, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 5,
        ];
        let mask = UpdateMask::from_nonzero(&values);
        let mut w = Writer::new();
        mask.write_values(&mut w, &values);
        assert_eq!(
            w.into_bytes(),
            [
                2, 0x0a, 0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0, 9, 0, 0, 0, 5, 0, 0, 0
            ]
        );

        let mut small = UpdateData::default();
        small.add_block(vec![1, 2, 3]);
        assert_eq!(small.packet(false).opcode, SMSG_UPDATE_OBJECT);

        let mut big = UpdateData::default();
        big.add_block(vec![7; 500]);
        let p = big.packet(false);
        assert_eq!(p.opcode, SMSG_COMPRESSED_UPDATE_OBJECT);
        assert_eq!(update_payload(&p).expect("inflates"), big.payload(false));
    }
}
